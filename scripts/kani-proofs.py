#!/usr/bin/env python3
"""Run the Kani proofs, one harness at a time, under limits, skipping proofs that already passed.

Limits per proof: 5 minutes of verification and 32 GiB of memory with no swap (a user cgroup).

A pass is cached under a key made of the Kani version, the workspace manifests and every source file of
the proof's crate and of the workspace crates it depends on. Uncommitted edits count. Any change there
reruns all of that crate's proofs. Failures and timeouts are never cached.

Build output and run logs go to /dev/shm (RAM); only the small pass records stay on disk. Set
CARGO_TARGET_DIR to build somewhere else.

usage: scripts/kani-proofs.py [-p CRATE] [--harness SUBSTRING] [--no-cache]
"""

import argparse
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys

TIMEOUT = os.environ.get("KANI_PROOF_TIMEOUT", "5m")
MEMORY = os.environ.get("KANI_MEM_MAX", "32G")
ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKSPACE = ROOT / "rust"
SCRATCH = pathlib.Path("/dev/shm") / f"davinci-kani-{hashlib.sha256(str(ROOT).encode()).hexdigest()[:8]}"


def output(*cmd, cwd=WORKSPACE):
    return subprocess.run(cmd, cwd=cwd, check=True, capture_output=True, text=True).stdout


def crate_dirs():
    """Each workspace crate's directory and the directories of the workspace crates it needs."""
    meta = json.loads(output("cargo", "metadata", "--no-deps", "--format-version", "1"))
    packages = {p["name"]: p for p in meta["packages"]}
    closure = {}
    for name in packages:
        seen, todo = set(), [name]
        while todo:
            current = todo.pop()
            if current not in seen:
                seen.add(current)
                todo += [d["name"] for d in packages[current]["dependencies"] if d["name"] in packages]
        closure[name] = sorted(pathlib.Path(packages[n]["manifest_path"]).parent for n in seen)
    return closure


def cache_key(dirs, version):
    digest = hashlib.sha256(version.encode())
    files = [WORKSPACE / "Cargo.toml", WORKSPACE / "Cargo.lock"]
    files += (WORKSPACE / ".cargo").glob("*")
    for directory in dirs:
        for path in directory.rglob("*"):
            # Integration tests and build output are not part of a proof.
            if path.relative_to(directory).parts[0] not in ("tests", "target"):
                files.append(path)
    for path in sorted(f for f in files if f.is_file()):
        data = path.read_bytes()
        digest.update(f"{path.relative_to(ROOT)}\0{len(data)}\0".encode())
        digest.update(data)
    return digest.hexdigest()


def list_harnesses():
    """(crate, harness) pairs, read from the table `cargo kani list` prints."""
    run = subprocess.run(["cargo", "kani", "list"], cwd=WORKSPACE, capture_output=True, text=True)
    if run.returncode != 0:
        sys.exit(f"error: `cargo kani list` failed (exit {run.returncode}); no proof was run.\n"
                 f"{run.stderr.strip() or run.stdout.strip()}")
    rows = re.findall(r"^\|\s*\|\s*(\w+)\s*\|\s*([\w:]+)\s*\|$", run.stdout, re.M)
    return [(crate.replace("_", "-"), harness) for crate, harness in rows if crate != "Crate"]


SCOPE_FAILED = re.compile(r"Failed to connect to user scope bus|Failed to start transient scope|Failed to create bus connection")


def scoped(*cmd):
    """Run a command in a user scope with the memory cap. A scope that cannot start is an error, not a proof result."""
    return subprocess.run(
        ["systemd-run", "--user", "--scope", "--quiet", "--collect",
         "-p", f"MemoryMax={MEMORY}", "-p", "MemorySwapMax=0", "-p", "OOMPolicy=kill", "--", *cmd],
        cwd=WORKSPACE, capture_output=True, text=True,
    )


def check_scope():
    """Stop before any proof runs when systemd-run cannot start a user scope."""
    run = scoped("true")
    log = run.stdout + run.stderr
    if run.returncode != 0 or SCOPE_FAILED.search(log):
        sys.exit(f"error: systemd-run could not start a user scope; no proof was run.\n{log.strip()}")


def verify(crate, harness):
    run = scoped(
        "cargo", "kani", "-p", crate, "--exact", "--harness", harness,
        "-Z", "unstable-options", "--harness-timeout", TIMEOUT,
    )
    log = run.stdout + run.stderr
    if SCOPE_FAILED.search(log):
        sys.exit(f"error: systemd-run could not start a user scope for {crate} {harness}; stopping.\n{log.strip()}")
    if run.returncode == 0 and "1 successfully verified harnesses, 0 failures" in log:
        return "PASS", log
    if run.returncode in (137, -9):
        return "OUT OF MEMORY", log
    if re.search(r"timed out|TIMEOUT", log, re.I):
        return "TIMEOUT", log
    return "FAIL", log


def main():
    args = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument("-p", "--package", help="only this crate")
    args.add_argument("--harness", help="only harnesses whose name contains this")
    args.add_argument("--no-cache", action="store_true", help="run every proof again")
    opts = args.parse_args()

    check_scope()
    common = output("git", "rev-parse", "--path-format=absolute", "--git-common-dir", cwd=ROOT).strip()
    cache = pathlib.Path(os.environ.get("KANI_CACHE_DIR", pathlib.Path(common) / "kani-cache"))
    os.environ.setdefault("CARGO_TARGET_DIR", str(SCRATCH / "target"))
    logs = SCRATCH / "logs"
    cache.mkdir(parents=True, exist_ok=True)
    logs.mkdir(parents=True, exist_ok=True)
    version = output("cargo", "kani", "--version")
    dirs = crate_dirs()

    selected = [
        (crate, harness)
        for crate, harness in list_harnesses()
        if opts.package in (None, crate) and (opts.harness is None or opts.harness in harness)
    ]
    if not selected:
        sys.exit("no proofs matched")

    failed = cached = 0
    for crate, harness in selected:
        key = cache_key(dirs[crate], version)
        name = f"{crate}__{harness.replace('::', '.')}"
        passed = cache / f"{name}__{key}"
        if passed.exists() and not opts.no_cache:
            cached += 1
            print(f"CACHED  {crate} {harness}")
            continue
        result, log = verify(crate, harness)
        (logs / f"{name}.log").write_text(log)
        print(f"{result}  {crate} {harness}", flush=True)
        if result != "PASS":
            failed += 1
            print(f"        log: {logs / f'{name}.log'}")
            print("\n".join(f"        | {line}" for line in log.splitlines()[-40:]))
        elif cache_key(dirs[crate], version) == key:  # the sources did not move while Kani ran
            temporary = passed.with_suffix(f".{os.getpid()}.tmp")
            temporary.write_text("PASS\n")
            temporary.rename(passed)

    print(f"{len(selected)} proofs: {len(selected) - failed - cached} passed, {cached} cached, {failed} failed")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
