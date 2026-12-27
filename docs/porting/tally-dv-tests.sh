#!/bin/sh
# Tally what blocks each dv_tests script on the Rust binary, against the C oracle.
#
# Usage: tally-dv-tests.sh C_DAVINCI RUST_DAVINCI DIFF_TOOL OUT_DIR [DIR_REGEX]
#
#   C_DAVINCI     the oracle, built from a copy of c/ with c/build.sh (AGENTS.md "The oracle")
#   RUST_DAVINCI  rust/target/release/davinci
#   DIFF_TOOL     rust/target/release/davinci-diff
#   OUT_DIR       created; receives dv_tests/ (a copy, so the tree stays clean), per-script outputs under
#                 out/{c,rs}/, parity.txt and summary.md
#   DIR_REGEX     optional: only scripts whose path matches (grep -E), e.g. '^basic/'
#
# Runs the test-* and test64-* scripts the way test_driver does, but with `-q -f NAME`, which both binaries
# accept. Each run is capped at 120 s and 32 GB of address space (the test64 scripts need about 24 GB). Parity comes from davinci-diff, one script per
# run, because its labels are file basenames and several basenames repeat across directories.
set -eu

c_bin=$1
rs_bin=$2
diff_tool=$3
out=$4
filter=${5:-.}

here=$(cd "$(dirname "$0")/../.." && pwd)
src="$here/dv_tests"
mkdir -p "$out/bin-c" "$out/bin-rs"
ln -sf "$(readlink -f "$c_bin")" "$out/bin-c/davinci"
ln -sf "$(readlink -f "$rs_bin")" "$out/bin-rs/davinci"
rm -rf "$out/dv_tests"
cp -a "$src" "$out/dv_tests"
: > "$out/scripts.txt"
(cd "$out/dv_tests" && find . -type f \( -name 'test-*' -o -name 'test64-*' \) -not -path './data/*' \
  | sed 's|^\./||' | sort) | grep -E "$filter" > "$out/scripts.txt"

ulimit -v 33554432
while read -r rel; do
  dir=$(dirname "$rel")
  name=$(basename "$rel")
  for side in c rs; do
    o="$out/out/$side/$rel"
    mkdir -p "$(dirname "$o")"
    rc=0
    (cd "$out/dv_tests/$dir" && PATH="$out/bin-$side:$PATH" timeout -k 5 120 davinci -q -f "$name" \
      >"$o.out" 2>"$o.err" </dev/null) || rc=$?
    echo "$rc" >"$o.rc"
  done
  if "$diff_tool" --reference "$out/bin-c/davinci" --candidate "$out/bin-rs/davinci" --timeout 120 \
      "$out/dv_tests/$rel" >"$o.diff" 2>&1; then
    echo "$rel no-differences"
  else
    echo "$rel differs"
  fi
done < "$out/scripts.txt" > "$out/parity.txt"

python3 - "$out" <<'EOF'
import collections, os, sys
out = sys.argv[1]
rels = [l.strip() for l in open(f"{out}/scripts.txt") if l.strip()]
parity = dict(l.split() for l in open(f"{out}/parity.txt") if l.strip())
def rd(p):
    try:
        return open(p, errors="replace").read()
    except FileNotFoundError:
        return ""
def status(rc):
    return {"0": "pass", "99": "skip", "124": "timeout", "125": "not-ported"}.get(rc, "fail " + rc)
lines = ["# dv_tests tally", "", "| Directory | Scripts | C | Rust | No differences |", "|---|---|---|---|---|"]
by_dir = collections.OrderedDict()
refusals = collections.Counter()
firsts = collections.Counter()
rows = []
for rel in rels:
    d = os.path.dirname(rel) or "."
    crc = rd(f"{out}/out/c/{rel}.rc").strip()
    rrc = rd(f"{out}/out/rs/{rel}.rc").strip()
    msgs = [m[len("not ported: "):] for m in rd(f"{out}/out/rs/{rel}.err").splitlines()
            if m.startswith("not ported: ")]
    kinds = sorted(set(msgs))
    for k in kinds:
        refusals[k] += 1
    firsts[msgs[0] if msgs else ("-" if rrc == "0" else "(no refusal text, rc %s)" % rrc)] += 1
    rows.append((rel, crc, rrc, kinds, parity.get(rel, "?")))
    by_dir.setdefault(d, []).append((crc, rrc, parity.get(rel)))
for d, items in by_dir.items():
    c = collections.Counter(status(x[0]) for x in items)
    r = collections.Counter(status(x[1]) for x in items)
    nd = sum(1 for x in items if x[2] == "no-differences")
    lines.append(f"| {d} | {len(items)} | {dict(c)} | {dict(r)} | {nd} |")
lines += ["", "## Refusal kinds (scripts touching each)", ""]
lines += [f"- {n}: {k}" for k, n in refusals.most_common()]
lines += ["", "## Per script", "", "| Script | C | Rust | Parity | Refusals |", "|---|---|---|---|---|"]
for rel, crc, rrc, kinds, par in rows:
    lines.append(f"| {rel} | {status(crc)} | {status(rrc)} | {par} | {', '.join(kinds) or '-'} |")
open(f"{out}/summary.md", "w").write("\n".join(lines) + "\n")
print("\n".join(lines[:4 + len(by_dir)]))
print(f"no differences: {sum(1 for r in rows if r[4] == 'no-differences')} of {len(rows)}")
EOF
