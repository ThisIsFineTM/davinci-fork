# davinci: agent guidance (draft)

davinci is being ported from C (`c/`) to Rust (`rust/`). **Parity** is the goal: the same script shows the same
observable behavior under both binaries. Observed behavior matters; bit-for-bit floating point does not.

## Working mode: poteto-mode (required)

Every session and subagent in this repo works in `/poteto-mode:poteto-mode`. It cannot be invoked as a skill by an
agent, so read it as a file before the first action:

```bash
find ~/.claude/plugins -path '*poteto-mode/skills/poteto-mode/SKILL.md'
```

Then open the playbook that matches the task (`playbooks/`, beside that file) and copy its steps into the task
list. If the file is not found, stop and tell the owner.

This document wins where the two differ:

- **Ask the owner** where this document says to, whatever poteto-mode says about not blocking. Apart from opening
  the PRs described here, external actions need the owner's approval. The owner merges.
- **Parity holds.** Redesign from First Principles, Outcome-Oriented Execution, Experience First and Migrate
  Callers Then Delete apply only to Rust internals that no script can observe. `c/` and `dv_tests/` stay.
- **This is Claude Code.** Use `general-purpose` for `poteto-agent` and available models for its model names.
  Where it needs a tool that is absent (`/deslop`, `control-cli`, `comment-sicko`), say the step was skipped.

## Transient files go in RAM

`/tmp` on this machine writes to persistent storage. Put every temporary file, log, build copy and cargo target
directory under `/dev/shm`. This overrides a harness that points you at `/tmp`, `$TMPDIR` or a scratchpad there.

Start each shell command that writes such files with:

```bash
T=/dev/shm/davinci-<lane>; mkdir -p "$T"; export TMPDIR="$T" CARGO_TARGET_DIR="$T/target"
```

`$SCRATCH` below means a directory under `/dev/shm`. A sandboxed command gets its own `/dev/shm` that is gone
when it ends, so build and use a build in the same command. Only small files that must outlive the command and be
read by someone else, such as a brief or a PR body, may go in the session scratchpad. Delete your `/dev/shm`
directory when you finish.

## The oracle

The C binary decides what correct means. `c/` is reference: it changes only through a C bug fix (below).

Build it from a copy, so the tree stays clean:

```bash
cp -a c dv_tests "$SCRATCH/" && cd "$SCRATCH" && ./c/build.sh
```

`build.sh` is the working path; plain `./configure && make` fails on GCC 16.

Run the tests with the binary under test first on `PATH` (test scripts call `davinci` themselves):

```bash
cd "$SCRATCH/dv_tests" && PATH="$SCRATCH/c:$PATH" davinci -q -f test_driver_32
```

C baseline: 123 passed, 1 failed, 2 skipped. The failure is `modules/test-load-module` (needs installed
modules). `test_driver` is the large-memory
64-bit driver; on a workstation it can hang, so give it a timeout.

`dv_tests` leaves much untested: most `ff_*` functions, the GUI, and many file formats. A green run covers only
what it runs.

## The unit loop

Port one **unit** at a time: one operator, builtin or file format, small enough to review against its C source.

1. **Read** the C: the function, its callers, and the globals it reads or writes. Done when you can name every
   input, output, error path and piece of shared state, and whether a Rust crate already does the job.
2. **Probe** the C binary with scripts covering each data type, each BSQ/BIL/BIP order where it applies, and each
   error path. Done when every behavior from step 1 has observed output.
3. **Pin** that behavior in a `dv_tests` script. It passes on C and fails on Rust.
4. **Port** until it passes. Name the C source in the module doc comment.
5. **Check:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, the `dv_tests`
   directory for the unit on both binaries, and a comparison of probe output under the parity rules. Done when all are clean.
6. **Queue the proofs:** list in the PR the functions you translated; the proof worker verifies them
   ([Formal verification](#formal-verification)).
7. **Review** against the C function, commit, and open a PR (below).

## Formal verification

Every translated function gets a Kani harness or a Verus specification, written to uncover edge cases. Proofs
follow behind the port: a porting PR merges on its RED-GREEN tests and checks, and does not wait for them.

- The proof **must test the actual code**: the harness calls the shipped function, and a Verus specification is
  attached to it. A proof about a copy or a model of the function does not count.
- A proof counts only when a bug planted in the function makes it fail.
- The Rust implementation may be split into smaller idempotent functions that are easier to test and verify, as
  long as the top-level interface stays aligned with the C.
- An edge case the proof uncovers is checked against the C binary. A C bug goes through [C bugs](#c-bugs).
- The PR states what was proved, the bounds, and the planted-bug result. Where neither tool can handle a
  function, say which and why in the PR.
- CBMC makes `kani::assume` global: an assumption that is false for some loop iteration makes the whole harness
  pass for any code. Inside a loop, skip the case with a branch.
- Run Kani proofs with `scripts/kani-proofs.py` (`-p CRATE`, `--harness NAME`). It limits each proof to
  5 minutes and 32 GiB with no swap, and skips a proof that passed until its crate, a workspace crate it depends
  on, or Kani changes. A proof over a limit is not verified: make it smaller.
- `/tmp` is on disk here. Put builds and transient logs under `/dev/shm`.

Tool locations and harness placement: [the widening plan](plans/widen-by-tests.md#formal-verification-placement).

## Pull requests

`davinci-rs` is protected: every change reaches it through a PR.

- One self-contained work block per PR, on its own branch from `origin/davinci-rs`:
  `gh pr create --repo ThisIsFineTM/davinci-fork --base davinci-rs`.
- The description stands alone: why, what changed, what it can break, and the verification with its results.

## Parity rules

- Expected values come from the C binary, observed, never worked out from the Rust code.
- Reproduce C behavior, odd behavior included: indexing, type promotion, integer overflow, output formatting,
  error text, and carrying on after an error. Obvious bugs are the exception (below).
- Floating point matches to **12 significant digits** in double precision and **5 significant digits** in single,
  leaving room for accumulated rounding. Types, shapes, integers, strings and error text match exactly. Print probe
  values with enough digits to check this.
- **Plots** may come from a library other than gnuplot: parity means the data is rendered correctly, not that the
  picture or the commands sent match. A gnuplot command string (`plot("set term ...")`) is carried out by the
  equivalent calls to the Rust plotting library.
- **Speed:** Rust must be **at least as fast as C**. A script that takes longer on Rust than on C fails the unit.
  Compare release builds, taking the median of at least five runs of each on the same machine; a gap inside the
  run-to-run spread counts as equal.
- Unported paths return an explicit "not ported" error.
- `dv_tests` is shared: add to it freely; changing an existing expectation needs the owner, unless a C bug fix
  requires it.

## C bugs

Fix obvious bugs found during the port: crashes, memory corruption, and results that are plainly wrong. The owner
has approved fixing them without asking first. When it is unclear whether a behavior is a bug, ask the owner.

Prove both the bug and the fix with **RED-GREEN** test-driven development: commit the test alone, run it on the
unfixed build and keep the failing output (RED); then commit the fix and run the same test unchanged (GREEN). Do
this for C and for Rust, and put both outputs in the PR.

1. Branch from `origin/main` in a separate worktree. `main` keeps the C sources at the repo root.
2. Fix it there, test first (RED, then GREEN).
3. Open a PR: `gh pr create --repo ThisIsFineTM/davinci-fork --base main`. Filing these PRs is pre-approved.
4. Cherry-pick the fix commit onto a branch for a `davinci-rs` PR, so `c/` stays the oracle. Cherry-pick only: a merge of
   `main` copies `iomedley/` and `build.sh` to the repo root.
5. Add the bug and PR link to `docs/porting/divergences.md` and to the plan it came from.

## Libraries over hand-written code

Prefer a Rust crate to porting a manual implementation. `c/iomedley/` (image formats and miscellaneous helpers)
is replaced by crates, not ported. The same goes for the other hand-written kernels, parsers and containers.

- Probe the C behavior first; the crate has to meet the parity rules on those probes.
- Where a crate differs, adapt around it. Where adapting costs more than porting, ask the owner.
- Rust structure follows the behavior, so C's internal layout need not survive.
- Crates that wrap C libraries (cfitsio, HDF5, libcurl, libjpeg) are allowed. `unsafe` in our own code stays
  denied.

Candidates by area: [docs/porting/libraries.md](docs/porting/libraries.md).

## Idempotent operations

Apply `principle-make-operations-idempotent` when porting anything that changes state: file writers, caches,
temporary files, module loading, interpreter tables. It makes units easier to test and prove.

- A step reads the current state, compares it with the goal and applies the difference. Running it again, or after
  a partial run, reaches the same state.
- Take state as an argument instead of reaching for globals, so a test or proof can set up any starting state.
- Write files to a temporary path and rename into place.
- Test it: run the operation twice, and from each partial state a failure can leave.
- Parity holds. Where a script can see a second run differ (a writer refusing an existing file without `force`, an
  append, the random stream), keep the C behavior.

## Plans

Working plans live in [plans/](plans/README.md); [the port plan](plans/port-to-rust.md) gives the order of work.
Every plan links its issues and PRs, and is updated in the change that opens or closes one.

## Skills

| When | Skill |
|------|-------|
| Understanding a C subsystem | `how` |
| Odd C behavior: intended or bug? | `why` |
| Shared types, module boundaries | `architect`, `mattpocock-skills:codebase-design` |
| Porting a unit | `mattpocock-skills:tdd`; the agreed test seam is a davinci script run by the binary |
| C and Rust disagree | `mattpocock-skills:diagnosing-bugs` |
| Reviewing a unit | `mattpocock-skills:code-review`, spec = the C function plus its tests |
| Changing a type many units use | `blast-radius` |
| The same porting mistake twice | `correct` |
| A speed claim | `benchmark-checklist` |
| Porting code that changes state | `principle-make-operations-idempotent` |

**`rust-anything`** is for self-contained numeric kernels that no crate covers: no `Var *`, no file-scope
state, no printing. It does not detect C globals, so a wrong port of a stateful function can pass its gate;
grep the file for globals first. Pass `--out` pointing outside `rust/`, since its FFI glue is `unsafe` and the
workspace denies that. Port there, then move the safe body into the workspace.

Leave the `100x` family and `simplify` unused here: they favor speed or restructuring over parity.

Ratings for every skill: [docs/porting/skills.md](docs/porting/skills.md).

## Delegating

- Start each kickoff with `Read <poteto-mode folder>/worker.md before anything else.`, then: `AGENTS.md overrides
  worker.md where they differ: read it, meet its checks, and return questions for the owner to the orchestrator.`
- Run three workers: two port (C to Rust, RED-GREEN), one writes proofs for merged code. The proof worker adds
  `kani_proofs` modules and may split functions, keeps behavior, and rebases onto the porting work.
- Give each subagent one unit, its C files, the Rust files it owns, and the check in step 5.
- One writer per file. `registry.rs`, `Var` and the workspace manifests stay with the orchestrator.
- Treat a report as a claim: rerun the check before accepting the unit.
