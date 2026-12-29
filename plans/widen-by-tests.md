# Widen by dv_tests, then cover what the tests miss

Status: draft (written; execution starts on the owner's go)
Mode: poteto-mode, playbook `multi-phase-plan.md`
Parent: [Port davinci to Rust](port-to-rust.md), step 4
Issues: none yet
PRs: [#13](https://github.com/ThisIsFineTM/davinci-fork/pull/13) (merged, `davinci-rs`, this plan and the tallies); [#14](https://github.com/ThisIsFineTM/davinci-fork/pull/14) (rulings R1, R12, R15, open, not merged). Each PR below gets its number when opened.

## What changes

Step 4 of the port: make the Rust binary run every `dv_tests` script with no differences from the C oracle, then
add tests for what the suite does not reach. This document is the plan. It implements nothing.

## Measured

Method: the C oracle built from a copy of `c/` (`c/build.sh`), the Rust `davinci` from `rust/` in release mode.
Every `test-*` and `test64-*` script (150, excluding `dv_tests/data`) was run on both, as the driver runs them, with
`-q -f NAME`. Parity used `davinci-diff`, one script per run. Tallies: [dv-tests tally](../docs/porting/dv-tests-tally.md).
Re-run them after every PR with [tally-dv-tests.sh](../docs/porting/tally-dv-tests.sh).

| Measure | Result |
|---|---|
| Oracle (C), 150 scripts | 146 pass, 2 skip (`io/isis/test-write-isis-cub`, `modules/test-module-function`), 1 fail (`modules/test-load-module`), 1 timeout past 120 s (`sort/test64-sort-asc`) |
| Oracle, official `test_driver_32` | 130 passed, 2 failed, 2 skipped, 134 total. Failed: `modules/test-load-module` and `plot/test-for-gnuplot`. The gnuplot test passes when run alone, so it is flaky on the oracle |
| Rust, 150 scripts | 17 run to completion with no differences; 133 refuse at least once (exit 125) |
| Parity, all 150 | 17 no differences; 133 differ, and all 133 exit 125 (not ported) |
| Refusal kinds (parse level) | `keyword argument` 56 scripts, `for statement` 25, `$NAME`/`$n` 25, `[` 21, `define statement` 21, `*` 16, `.` 14, `function equals` 14, `compound statement` 13, `syscall` 10, `/` 9, `cat` 9, `struct constructor` 9, and 26 more |
| Builtins | 84 of the 267 C builtins (`c/ff.h`) are called by some script; 183 are never called |
| Rust builtins | `exit` only (`davinci-lang/src/eval.rs`). Every other call is refused |
| Array evaluation | Refused at eval level (`operations on arrays and non-integer values`, `printing arrays`). These refusals are hidden behind parse refusals, so they will show up only after the parser families land |

Most refusals come from the parser (`davinci-lang/src/parser.rs`), so the first families to land are operators,
keyword arguments and control flow. The eval-level refusals (arrays, printing, builtins) follow, and the tally
after each PR shows them.

Dropped measurements: the first sweep ran with an 8 GB address-space cap, which made the 1e9-element `test64`
scripts fail on allocation. Those were re-run without the cap; the numbers above are from the re-run.

## Dependency graph and file ownership

```
C-bug PRs (main, cherry-picked to davinci-rs; C1–C8 unblocked, R15 = fix in C) ──┬── C1 ─────────────────► W11 (if / compound statement)
                                                 ├── C2, C3 ──► C4 ─────────────► W22 (parse-error text)
                                                 └── C5..C8 (no dv_tests blocked)

W1 split parser and evaluator (orchestrator)
 └─ language lane, serial, one writer (parser/, eval/, ast.rs, lexer.rs, ufunc.rs, scope.rs):
    W2 ─ W3 ─ W4 ─ W5 ─ W6 ─ W7 ─ W8 ─ W9 ─ W10 ─ W11 ─ W12 ─ W13 ─ W14 ─ W15 ─ W16a ─ W16b
                                          │         │                        │
                                          │         └─ W19 (struct) ─ W17 (member .)
                                          └─ W18 (indexing; R1 = match C) ; W20 (array arithmetic) ─ W21 (printing)
 └─ builtin lane, one module per family, registry edits by orchestrator (registry.rs):
    B1 process ─ B2 source ─ B3 text files ─ B4 equals ─ B5 casts ─ B6 reductions ─ B7 create/clone/random
    B8 printf/grep ─ B9 linalg ─ B10 plot (review-gated) ─ B11 modules ─ B12 math ─ B13 strings/files ─ B14 structs
 └─ io lane, one format per PR (davinci-io/src/<format>.rs, Cargo.toml by orchestrator):
    IO0 load/write dispatch (after B7 and B4) ─ IO1..IO15 (independent of each other)
 └─ test lane (dv_tests only, no Rust): T1 untested formats, T2 xplat tests, T3 driver gates
 └─ proofs: K1 Kani harnesses (after W20), K2 parser no-panic (after W21), K3 Verus (after K1)
```

Rules that follow from the graph:

- **One writer per file.** Every language PR edits `parser/`, `eval/`, or `ast.rs`, so the language lane runs one PR
  at a time. `registry.rs`, `Var` (`davinci-core/src/var.rs`) and the workspace manifests stay with the orchestrator.
  A builtin or format PR that needs a crate asks the orchestrator to add it first.
- **Builders at most two at a time, each on a small PR.** Lane parallelism is therefore: one language builder,
  one builtin or io builder. A format PR can be built and unit-tested before IO0 lands, but its dv_tests scripts can
  only pass once IO0 lets scripts load files. Until then its verification is unit tests and probes against C.
- **Pin first.** Each builtin, format or operator PR commits its pin script in `dv_tests` before the port commit,
  and the pin fails on Rust. The pin is the test seam; no PR expects a new behavior without it.
- **Regression set.** The 17 scripts with no differences today must stay so after every PR. A PR that breaks one
  is not done.

Landing order: W1 first (no dependencies). C1 to C8 can start now (R15 = fix in C, ruled 2026-12-27); C1 lands before W11, and C2 to C4 before W22.
Then the language lane, the builtin lane and the io
lane as their dependencies allow. Review-gated under the playbook (it changes an interaction): **B10**, because
plot and xplot start viewers.

## Common boxes

Every PR below carries these boxes. Its own section names the scripts and the files.

- **Unit:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -p <crate>`, plus the new
  unit tests of the module.
- **Live:** `davinci-diff --reference <C davinci> --candidate <Rust davinci> <script>` on each named script, from
  `dv_tests`, reports `no differences`. The regression set (above) also reports `no differences`.
- **Perf:** metric = wall time of the named scripts on the Rust binary. Trunk baseline = the Rust time on the parent
  commit, measured first, and the C oracle time from the tally. Probe = `tally-dv-tests.sh`. Fails when the head is
  longer than the C time for any named script (release builds, median of at least five runs; owner ruling
  2026-12-28), or more than 2 s slower than trunk.

Acceptance scripts are candidates from the parse-level tally. Eval-level refusals may appear once a script gets past
its parse refusal. A PR is done only when the named scripts report `no differences`. If one still refuses, the PR
names the next blocker and stays open.

## Owner questions (block the PRs marked)

| # | Question | Blocks |
|---|---|---|
| R1 | Script indexing rules (`array.rs:521` awaits a ruling): `x[i]`, `x[,i]`, `x[::2,::2,::2]`. **Ruled 2026-12-27: Rust matches C script indexing exactly, including what index 0 does** (`a[0]` returns the whole array, `a[0,1,1]` returns a whole row, and `a[9]` or `a[-1,1,1]` prints `Illegal range value.` and carries on). | none (resolved); W18 keeps its dependency on W20 |
| R2 | ISIS: reject, narrow to float, or support 8-byte suffix planes for `write_isis` (`SUFFIX_BYTES = 4`); and `write_isis_planes` has no BIL branch. | IO12 |
| R3 | JPEG: a C wrapper (`turbojpeg`, `mozjpeg`) or pure Rust (`zune-jpeg` is not bit-identical)? Probe, or accept differences? | IO8 |
| R4 | Gnuplot command set that `plot(string)` must map (`libraries.md` question 1). Plotting goes to `plotters` (owner ruling 2026-12-26). | B10 |
| R5 | `grep` regex: the `regex` crate (differs from POSIX) or libc `regcomp` (needs an `unsafe` exemption). | B8 |
| R6 | Eigenvector signs for `eigen` and PCA: an adapter over `nalgebra`/`faer`/`russell`, or port `tred2`/`tqli`. | B9 |
| R7 | Are C module loading (`load_module`, `libloading` needs an `unsafe` exemption) and `ImageMagick` (`dvio_magic.c`, not built in the oracle) in scope? | B11, IO |
| R8 | Parser rulings from `divergences.md`: Q3 `while (1) 1` hangs in C (keep the hang?); Q4 deep nesting is nondeterministic in C; Q5 long chained assignment fails at 99 names. | W12, W22, limits |
| R9 | C5 to C8 are filed under the pre-approval in `AGENTS.md`, and the owner merges. Confirm the fix design for entries 6 to 8, since Rust computes entry 6 today. | C5..C8 |
| R10 | Are the `test64-*` scripts in the gate? They need up to 8 GB, and `sort/test64-sort-asc` takes over 120 s on the oracle. | Final gate |
| R11 | Update the `AGENTS.md` baseline (123/1/2) to the measured 130/2/2 on this checkout, with the flaky gnuplot test noted? | Docs only |
| R12 | Install Kani 0.69.0 and Verus (rolling). Both are external tools. **Ruled 2026-12-27: installed.** Kani 0.69.0 at `~/.kani`; Verus 0.2026.12.20.7c69201 at `~/verus/verus` (toolchain 1.100.1). The `verus` in `~/.cargo/bin` is a crates.io placeholder, so call `~/verus/verus` by path. | none (resolved); K1 to K3 keep their other dependencies |
| R13 | Are GUI and display code in scope (`ff_display.c`, xplot, `pause`)? | B10, parent open question |
| R14 | Near-zero FFT bins: compare 12 digits per element or relative to the largest value? Drop the unused DCT/DST in `fft2f.c`? | Numerics (not in this plan's first phase) |
| R15 | The C parser bugs (divergences entries 1 to 8) are documented, not fixed. Fix them in `c/` (each C PR below, then the dependent PR implements the fixed behavior), or reproduce them in Rust (no C PR; the dependent PR matches today's C output)? **Ruled 2026-12-27: fix them in `c/`**, one PR to `main` per bug, then cherry-pick to `davinci-rs`. Per-PR effects: [C bugs](#c-bugs-and-divergences-that-block-a-pr). | none (resolved); C1 to C8 keep their order dependencies |
| R16 | A block on one line, `if (x) { y=3; }`: what does it mean? **Ruled 2026-12-27: match C**, a parse error at top level and in a body. See [divergences.md](../docs/porting/divergences.md), "Ambiguous behaviors", A. | none (resolved); the refused forms (struct, compound, define) wait for their port units |
| R17 | What does an empty `{}` mean: a struct, a block, or a value? **Ruled 2026-12-27: match C.** See [divergences.md](../docs/porting/divergences.md), "Ambiguous behaviors", B. | none (resolved); Rust refuses every form for now |
| R18 | `davinci -q -f missing.dv`: exit status and message. **Ruled 2026-12-27: match C** (exit 0, `error: Could not source file`). Rust matches. See divergences, "Ambiguous behaviors", C. | none (resolved) |

Settled by existing tests, so no ruling is needed unless the owner says otherwise: Q1 (names read late,
`basic/math-op/test-late-name-read` expects `b==0`) and Q2 (unset name in `if` takes the then-branch,
`basic/control-flow/test-if-unset-name` expects `7 7`).

## C bugs and divergences that block a PR

From [divergences.md](../docs/porting/divergences.md), plus one new candidate. Each C fix is its own PR on `main`
(branch from `origin/main`, test that fails without the fix), then cherry-picked to `davinci-rs` (AGENTS.md).

**Ruled 2026-12-27: fix them in `c/` (R15).** C1 to C8 are not blocked. Their order dependencies remain (C3 after C2,
C4 after C3). C9 is a probe, not a C fix. The table below shows what each dependent PR does.

| C PR | Bug | Blocks | Why |
|---|---|---|---|
| C1 | Entry 1: a token after `if` without `else` is lost; also after an `if` whose action calls `eval()`. `eval_buffer` and the ufunc loader loops stay open | W11 | Rust matches the lost token today; W11 implements the fixed behavior and C1 lands first |
| C2 | Entry 2: file-mode error line is one less. **Done on `main` ([#18](https://github.com/ThisIsFineTM/davinci-fork/pull/18)).** | W22 | Rust printed the line one less; [#19](https://github.com/ThisIsFineTM/davinci-fork/pull/19) now prints the fixed line, so W22 needs no line change |
| C3 | Entry 3: a continuation line counts twice | W22 | Rust counts it twice today; W22 prints the fixed line |
| C4 | Entry 4: the caret counts from the statement start | W22 | Rust counts from the statement start today; W22 prints the fixed caret |
| C5 | Entry 5: `x=exit(1)(2)` segfaults | none | Rust refuses (exit 125); fix in C, then W-postfix can call the rule |
| C6 | Entry 6: long `if` chain loses statements | none | Rust computes exit 6 today, so Rust is wrong against the fixed C |
| C7 | Entry 7: long sums (15000+ terms) segfault | none | Rust refuses past 10000 operators |
| C8 | Entry 8: 300 nested calls abort | none | Rust refuses past its nesting limit |
| C9 | New candidate, unprobed: `io/hdf5/test-if-davinci-core-dumps` loads a file three times; the test expects no core file. It passes on the oracle here | IO0 | Probe with a core-pattern in a scratch directory before IO0 relies on it |
| C10 | Entry 9: a function body on the define line fails. Fixed on `main` ([#28](https://github.com/ThisIsFineTM/davinci-fork/pull/28)) and here ([#29](https://github.com/ThisIsFineTM/davinci-fork/pull/29)) | none | User functions are not ported in Rust, so no Rust change |
| C11 | Entry 10: a `}` in a string or comment ends a function body early. Fixed on `main` ([#30](https://github.com/ThisIsFineTM/davinci-fork/pull/30)) and here ([#31](https://github.com/ThisIsFineTM/davinci-fork/pull/31)) | none | User functions are not ported in Rust, so no Rust change |

Open rulings in the same file that block a PR: R8 (Q3 to Q5). R1, R12, R15, R16, R17 and R18 were ruled 2026-12-27 (above). Q1 and Q2 are settled by the tests (above).

Effect of the R15 ruling (fix in C) on the dependent PRs:

| PR | Effect |
|---|---|
| C1 → W11 | C1 lands on `main` and is cherry-picked. W11 implements the fixed behavior (the token after `if` is kept); the C1 script is W11's acceptance. |
| C2 → W22 | C2 landed on `main` ([#18](https://github.com/ThisIsFineTM/davinci-fork/pull/18)). [#19](https://github.com/ThisIsFineTM/davinci-fork/pull/19) (on `davinci-rs`) matches the fixed C: `dv_tests/basic/parse-error/test-line-number-file-mode` and `test-line-number-after-source` pin it, and the lrpar probes and CLI tests carry the new numbers. |
| C3, C4 → W22 | C3 and C4 land in order. W22 prints the fixed caret and the fixed continuation count; the entry 3 and 4 scripts are its acceptance. |
| C5 | C5 lands. Rust refuses `x=exit(1)(2)` (exit 125) until a later PR calls the rule. No dv_tests script is blocked. |
| C6 | C6 lands. The fixed C exits 6 for every n, which is what Rust computes today, so Rust needs no change. |
| C7, C8 | Each lands. Rust's refusals past 10000 operators and past its nesting limit stay until a PR ports the fixed output. |

## Libraries per area

From [libraries.md](../docs/porting/libraries.md). "No crate" means port it. Each choice meets the parity rules on probes first.

| Area | Choice | Where |
|---|---|---|
| Language (parse, lex, eval) | Port (hand parser in `davinci-lang`; owner ruling: keep it and merge). `davinci-lrpar` (PR #11) stays experimental and is not a dependency | W* |
| Process, shell (`syscall`, `system`, `putenv`) | `std::process` (no crate) | B1 |
| Text files (`cat`, `read_lines`, `delim`) | Port | B3 |
| Random (`random`) | Port glibc `drand48`/`rand`, since `rand` crate streams differ | B7 |
| Sort (`sort`) | Port `ff_sort.c` quicksort (tie order comes from it) | B6 |
| Regex (`grep`) | R5 | B8 |
| Linear algebra (`minvert`, `covar`, `eigen`) | `nalgebra` or `faer` or `russell`, eigenvector adapter (R6); or port `tred2`/`tqli` | B9 |
| Plotting (`plot`, `xplot`) | `plotters` with a window backend; command mapping by R4 | B10 |
| Modules | `libloading` (R7) | B11 |
| FITS | `fitsio` (wraps cfitsio, as C does) | IO9 |
| HDF5 | `hdf5-metno` | IO13, IO14 |
| PNG | `png` (EXPAND only) | IO5 |
| GIF | `gif` read; 3-band write: `giflib-rs` (unverified) | IO6 |
| TIFF | `tiff` | IO7 |
| JPEG | R3 | IO8 |
| PNM | Port (C yields 0/1 for PBM; `image` yields 0/255) | IO4 |
| CSV | `csv` for tokenizing; keep C's two-pass type scan | IO10 |
| PDS3, ISIS, VICAR, ENVI, ERS, GRD, GOES, AVIRIS, IMath, THEMIS, SpecPR, TDB | Port (no fitting crate) | IO1..IO12 |
| PDS4 XML | `roxmltree` or `quick-xml` (DTD and whitespace need probes) | later |
| Remote read | `curl` (same options as C) | IO15 |
| Readline | `rustyline` (interactive; not needed for the tests) | later |

## Formal verification placement

From the parent plan's Formal verification section. Harnesses sit beside the code, so `cargo kani` runs with the
crate and the check.

- **Kani:** `#[cfg(kani)] mod kani_proofs { ... }` at the bottom of the module that holds the function (for example
  `davinci-core/src/array.rs` for offsets and indexing, `davinci-lang/src/lexer.rs` for no-panic lexing). Each harness
  calls the real function. Run with `cargo kani -p <crate>`. A harness counts only when a deliberate bug planted in
  the function makes it fail.
- **Verus:** the specification is attached with `verus!` blocks in a separate crate, `rust/crates/davinci-verus`,
  outside the default members, because Verus has its own toolchain. The first target is the array shape and offset
  arithmetic. Verus is installed (R12, ruled 2026-12-27) at `~/verus/verus`.
- **Install:** done (R12, 2026-12-27). Kani 0.69.0 is at `~/.kani`; Verus 0.2026.12.20.7c69201 is at `~/verus/verus`
  (toolchain 1.100.1). The `verus` in `~/.cargo/bin` is a crates.io placeholder, so call `~/verus/verus` by path.
  K1 to K3 keep their other dependencies.

## What the tests miss

The suite is a driver of 150 scripts. It does not cover:

1. **Builtins.** 183 of 267 C builtins are never called. Many are image filters, geometry, statistics, FFT, and
   struct helpers. Examples: `exp log log10 ln pow ceil round atan2 isnan isinf` (math), `strlen strsub contains
   basename dirname fsize filetype` (strings and files), `get_struct insert_struct remove_struct struct` (structs),
   `fft ifft rfft irfft` (FFT), `hstretch convolve gconvolve` (filters), `pack unpack` (binary packing), `getline` and `fexists fremove` (files).
2. **Formats.** No script loads or writes AVIRIS, GOES, GRD, IMath, SpecPR, BMP, PBM. TDB, THEMIS, ERS, raw and
   PDS4 appear only in names or comments; check before relying on them. `io/xplat-io-read` and `io/xplat-io-write`
   are not named `test-*`, so the driver never runs them (T2).
3. **Error paths.** Parse errors appear in two scripts. Divergences entries 1 to 8 (C bugs) are not in the suite,
   so the suite cannot catch a regression there.
4. **Environment.** Tests write to `/tmp` (`test-mempack`), depend on `$TMPDIR`, `ls`, `rm`, `mktemp`, and on
   gnuplot (`plot/test-for-gnuplot` is flaky on the oracle). Results can differ between machines.
5. **Interaction.** `xplot` and `pause` start viewers. The suite cannot test them without a display, so B10 is
   review-gated.
6. **Scale.** The `test64-*` scripts allocate up to 8 GB and are not in the 32-bit driver. They run only in the
   64-bit driver, on a machine with the memory (R10).

Each gap gets a test in its own PR (pin first) or in T1 (below).

## PRs in landing order

Each section lists its dependencies, the files it may touch, the one change it builds, the result you see, and its
boxes. Checkboxes are unchecked until the PR is open and verified.

### C bug fixes (main, then cherry-picked)

#### C1 — `if` without `else` loses a token (C bug, entry 1)

PRs: [#15](https://github.com/ThisIsFineTM/davinci-fork/pull/15) (`main`), [#16](https://github.com/ThisIsFineTM/davinci-fork/pull/16) (`davinci-rs`).

- [x] End of input (entry 1, last bullet): an `if` that is the last line of a script, sourced file or stdin runs.
  PRs: [#21](https://github.com/ThisIsFineTM/davinci-fork/pull/21) (`main`), [#22](https://github.com/ThisIsFineTM/davinci-fork/pull/22) (`davinci-rs`). Tests:
  `basic/parse-error/test-if-last-line`, `test-if-else-last-line`, `test-if-sourced-no-else`. Rust: `an_if_at_end_of_input_runs`
  and the other end-of-input CLI tests in `rust/crates/davinci/tests/cli.rs`.
- [x] Last line with no newline (entry 1, last bullet): a final line of any statement, with no newline, runs and reports
  as with one. PRs: [#24](https://github.com/ThisIsFineTM/davinci-fork/pull/24) (`main`), [#25](https://github.com/ThisIsFineTM/davinci-fork/pull/25) (`davinci-rs`). Tests: `basic/parse-error/test-nonl-*` (six scripts); Rust:
  `a_last_line_with_no_newline_runs_as_with_one`, `exit_as_the_last_line_with_no_newline_exits`,
  `an_incomplete_expression_at_end_of_input_reports_a_parse_error`. Kani proof of `with_final_newline`: verified for every
  script of up to 8 bytes (Kani 0.69.0, 2026-12-27); a planted bug made it fail.
- [x] `eval()` string (entry 1, `eval_buffer`): the token after an `if` without `else` is kept, as in a script. PRs: [#26](https://github.com/ThisIsFineTM/davinci-fork/pull/26)
  (`main`), [#27](https://github.com/ThisIsFineTM/davinci-fork/pull/27) (`davinci-rs`). Tests: `basic/parse-error/test-eval-if-semicolon-token-kept`,
  `test-eval-if-newline-token-kept`. The user-function loader is not changed: see the "Found, awaiting a ruling" table.
- [ ] Depends: none (R15 = fix in C, ruled 2026-12-27). Needed before W11.
- [ ] Files (C): `c/parser.y`, `c/main.c`, `c/parser.c` (regenerate). Test: `dv_tests/basic/parse-error/` new script.
- [ ] Change: the token that ends an `if` line is kept for the next statement.
- [ ] Result: `if (1) a=1` / `)` / `q=2` prints `1`, a parse error, `2` (the control case).
- [ ] Unit: the new script fails on the old C and passes on the fix.
- [ ] Live: the new script and the 150-script tally show no new differences on C.
- [ ] Perf: C oracle wall time for the regression set, trunk vs head; fails above 1.5x.

#### C2 — file-mode line numbers (entry 2)

- [ ] Depends: none. Needed before W22. Files (C): `c/main.c`. Test: new parse-error script.
- [ ] Change: `process_streams` counts the line the same way as the prompt loop.
- [ ] Result: `a=1` / `b=2` / `)` gives `line 3` under `-f`.
- [ ] Unit / Live / Perf: as C1.

#### C3 — continuation line counted twice (entry 3)

- [ ] Depends: C2. Files (C): `c/lexer.l`, `c/main.c`. Test: the entry 3 script, expected `line 3`.
- [ ] Change: `"\\\n"` does not increment `pp_line` again.
- [ ] Result: `c=1 \` / `  \` / `  + )` gives `line 3`.
- [ ] Unit / Live / Perf: as C1.

#### C4 — caret counts from the statement start (entry 4)

- [ ] Depends: C3. Files (C): `c/lexer.l`, `c/parser.y`, `c/main.c`. Test: entry 4 script, caret 6.
- [ ] Change: `pp_count` resets on each line, and comment and continuation text is not counted.
- [ ] Result: the caret sits in column 6 of line 2.
- [ ] Unit / Live / Perf: as C1.

#### C5 — `x=exit(1)(2)` segfaults (entry 5)

- [ ] Depends: none. Files (C): `c/parser.y`, `c/p.c`. Test: new script, expects an error, not a signal.
- [ ] Change: a call on a non-name is an error.
- [ ] Result: `parse error` or a message, exit status not 139.
- [ ] Unit / Live / Perf: as C1. Blocks nothing in `dv_tests`.

#### C6 — long `if` chain loses statements (entry 6)

- [ ] Depends: none. Files (C): `c/parser.y`, `c/main.c`. Test: entry 6 script for n = 10 to 400, exit 6 for all n.
- [ ] Change: the chained `if` keeps both statements.
- [ ] Result: exit 6 for every n.
- [ ] Unit / Live / Perf: as C1. Rust computes exit 6 already, so it gets no fix here.

#### C7 — long sums crash (entry 7)

- [ ] Depends: none. Files (C): the evaluator stack path (`c/p.c`). Test: 15000-term sum exits without a signal.
- [ ] Change: deep operator chains use an explicit stack or report an error.
- [ ] Result: an error message or the correct sum.
- [ ] Unit / Live / Perf: as C1.

#### C8 — deep nested calls abort (entry 8)

- [ ] Depends: none. Files (C): `c/p.c`, `c/parser.y`. Test: 300 nested calls exit without an abort.
- [ ] Change: nesting is bounded with an error.
- [ ] Result: an error message.
- [ ] Unit / Live / Perf: as C1.

#### C10 — a function body on the define line fails (entry 9)

PRs: [#28](https://github.com/ThisIsFineTM/davinci-fork/pull/28) (`main`), [#29](https://github.com/ThisIsFineTM/davinci-fork/pull/29) (`davinci-rs`).

- [x] `define f(x){ y=3; z=4; return(y+z); }` runs as the same body over lines. Tests:
  `basic/test-ufunc/test-define-line-body`, `-no-separator`, `-two-lines`, `-space-before-brace`. The four scripts fail
  on `origin/main` before the fix. Files (C): `c/ufunc.c`.
- [x] Ruled 2026-12-27: match C. A block on one line, `if (x) { y=3; }`, is a parse error, as C gives. See
  [divergences.md](../docs/porting/divergences.md), "Ambiguous behaviors", A (R16).

#### C11 — a `}` in a string or comment ends a function body (entry 10)

PRs: [#30](https://github.com/ThisIsFineTM/davinci-fork/pull/30) (`main`), [#31](https://github.com/ThisIsFineTM/davinci-fork/pull/31) (`davinci-rs`).

- [x] A body with `";}"` or `# }` is saved whole. Tests: `basic/test-ufunc/test-define-body-string-brace`,
  `test-define-body-comment-brace`. Both fail on `origin/main` before the fix. Files (C): `c/lexer.l`, `c/lexer.c`
  (regenerated with flex).

### Language lane (one writer; in this order)

#### W1 — split parser and evaluator by family (orchestrator)

PR: [#17](https://github.com/ThisIsFineTM/davinci-fork/pull/17) (`davinci-rs`).

- [ ] Depends: none. Owner: orchestrator (it touches every language file).
- [ ] Files: `davinci-lang/src/parser.rs` to `parser/{mod,expr,postfix,stmt}.rs`; `eval.rs` to `eval/{mod,ops,call,stmt}.rs`.
- [ ] Change: move code, no behavior change. The `binary` and `additive` levels stay as they are.
- [ ] Result: the tally is unchanged (17 no-difference scripts, the same refusal kinds).
- [ ] Unit: `cargo test -p davinci-lang` and the existing `davinci/tests/cli.rs` pass.
- [ ] Live: the 17-script regression set reports `no differences`.
- [ ] Perf: `basic/` wall time on Rust, trunk vs head; fails above 1.1x.

#### W2 — unary minus

- [x] Depends: W1. Files: `parser/expr.rs` (unary, moved from `postfix.rs`), `eval/ops.rs` (negate), `ast.rs` (`Expr::Neg`).
- [x] Pin: `basic/math-op/test-uminus-types` (new; passes on C, refused on Rust before the port).
- [x] Change: `-x` for a scalar integer in the same format rules as C.
- [x] Result: `x=-3` prints `-3`.
- [ ] Acceptance: `basic/math-op/test-uminus` and `test-sub` report no differences. `test-combined` still refuses at `/`
  (W4), then `*` (W3) and `%` (W5), so it stays open until those land.
- [x] Unit / Live: the common boxes. Perf: under trunk time (both refuse quickly before the port; C takes about 8 ms).
- PR: branch `port-w2-uminus`, opened by the orchestrator (number [#20](https://github.com/ThisIsFineTM/davinci-fork/pull/20)).

#### W3 — multiplication `*`

- [ ] Depends: W2. Files: `parser/expr.rs` (`mult` level), `eval/ops.rs`.
- [ ] Change: `*` on scalar integers, with C's promotion and wrap rules.
- [ ] Acceptance: `basic/math-op/test-mul`, `test-add`, `test-add-mul`, `test-grouping`, `test-precidence`,
  `basic/math-func/test-fmt-conv`.
- [ ] Unit / Live / Perf: the common boxes.
- PR: [#38](https://github.com/ThisIsFineTM/davinci-fork/pull/38) (branch `port-w3-mult`, open). Passes `test-mul`,
  `test-grouping`, `test-precidence` and the pin `test-mul-types`. `test-add` waits for W4 (`/`), `test-add-mul` for
  W7 (floats), `test-fmt-conv` for the float and builtin units.

#### W4 — division `/`

- [x] Depends: W3. Files: `parser/expr.rs` (`mult` level), `eval/ops.rs`, `ast.rs` (`BinOp::Div`). Change: C's integer
  division, division by zero as C prints it. Float division waits for W7: the language has no float values yet.
- [x] Pin: `basic/math-op/test-div-types` (new; passes on C, refused on Rust before the port).
- [ ] Acceptance: `basic/math-op/test-div` reports `no differences`. `test-sub-div` still refuses at the real literal `1.0`
  (W7).
- [x] Unit / Live: the common boxes. Live check on `basic/`: no script that was `no differences` on the parent
  changed. Perf: not measured.
- [x] C bug found: `MIN / -1` traps (SIGFPE). Fixed: `main` [#39](https://github.com/ThisIsFineTM/davinci-fork/pull/39),
  and `c/pp_math.c` in this PR. Test `basic/math-op/test-div-overflow`.
- [x] String operators: `-`, `*`, `/` on two strings give int 0; mixed operands refuse with C's message. Ruled: match C
  (divergences, "Ambiguous behaviors", D).
- PR: branch `port-w4-div`.

#### W5 — modulus `%`

- [x] Depends: W4. Files: `parser/expr.rs` (`mult` level), `eval/ops.rs`, `ast.rs` (`BinOp::Mod`). Change: C's `%` on
  scalar integers: `fmod` on doubles, stored in the promoted format. A zero divisor stores the minimum of int and long,
  and 0 for byte. Long operands lose their low bits above 2^53, as in C.
- [x] Pin: `basic/math-op/test-mod-types` (new; passes on C, refused on Rust before the port).
- [x] Acceptance: `basic/math-op/test-mod` and `test-combined` report `no differences`.
- [x] Unit / Live: the common boxes. Live check: the dv_tests scripts that contain `%` are unchanged against the parent.
  Perf: not measured.
- PR: branch `port-w5-mod`.

#### W6 — power `^`

- [x] Depends: W5. Files: `parser/expr.rs` (`power` level between `mult` and `unary`), `eval/ops.rs` (`power`,
  shared `stored_double` with `%`), `ast.rs` (`BinOp::Pow`). Change: C's `^` on scalar integers. Float results wait for W7.
- [x] Pin: `basic/math-op/test-pow-types` (new; passes on C, refused on Rust before the port).
- [x] Acceptance: `basic/math-op/test-pow` reports `no differences`.
- [x] Unit / Live: the common boxes. Live check: the dv_tests scripts that contain `^` (listed in the PR) and the
  `%` pin are unchanged against the parent, except where a later blocker now shows. Perf: not measured.
- PR: [#42](https://github.com/ThisIsFineTM/davinci-fork/pull/42) (branch `port-w6-pow`).

#### W7 — real literals

- [ ] Depends: W6. Files: `lexer.rs`, `eval/mod.rs`. A double constructor in `davinci-core/src/var.rs` is orchestrator-owned: ask before touching it.
- [x] Change: a real literal is a float, or a double when it does not fit a float, as C `make_sym` (`c/globals.c:61`).
- [ ] Left over: `if` and `exit` on a real value still refuse (C: `if (1.5)` is true, `exit(1.5)` exits 1).
- [ ] Acceptance: `basic/math-func/test-trig`. Blocked by unported builtins (`sin`, `cos`, `tan` and the rest).
- PR: [#43](https://github.com/ThisIsFineTM/davinci-fork/pull/43) (branch `port-w7-real`).
- [ ] Unit / Live / Perf: the common boxes.

#### W8 — concatenation `//` (probe first)

- [x] Depends: W7, B6 for the scripts that use it. Files: `ast.rs`, `parser/expr.rs`, `eval/mod.rs`, `eval/concat.rs`.
- [x] Probe: `//` on strings, numbers, reals, unset names, NULL operands and precedence, on the oracle. Pinned in
  `basic/string-op/test-concat` (RED commit 4d88834, Rust refused with "not ported: operator //").
- [x] Change: string `//` string joins; number with string and unset name give C's messages; a NULL operand gives the
  other one. Two numbers make a 2x1x1 array in C, so they stay "not ported: concatenating numbers". Text stays
  "not ported: concatenating text". Left over: number `//` number (array result) waits for arrays.
- [ ] Acceptance (after B6): `basic/array/test-dim`, `basic/array/text/test-subsetting`, `basic/misc-func/test-length`,
  `sort/test-sort-asc`, `sort/test-sort-by-asc`, `sort/test-sort-by-dsc`, `sort/test-sort-dsc`.
- [x] Unit / Live / Perf: the common boxes. Live: `test-concat` no differences (davinci-diff). Perf: not measured
  (a parser and eval branch; no hot path).
- PR: branch `port-w8-concat` (opening, see the PR).
- [x] Left over, done (branch `port-next1`, PR pending): `//` and `cat()` on numeric cubes of any shape, and `//` on texts
  (C `do_cat`). Pin `basic/array/test-cat-numbers` (RED rc 125, GREEN no differences). Now passing: the four
  `sort/test-sort-{asc,dsc,by-asc,by-dsc}` and `basic/misc-func/test-length`. `basic/array/test-dim` still needs `translate`.

#### W9 — compound assignment `+= -= *= /= ++ --`

- [x] Depends: W3, W4, W7. Files: `ast.rs` (`Expr::Update`), `parser/expr.rs` (`expr_body`), `eval/mod.rs` (`update`, `store`).
- [x] Probe: each form on byte, short, int, long, float, double, literal reals and strings; unset names on either side;
  right side as a whole expression; the value yielded and printed; `(k) += 2`; parse errors with a non-name left side.
  Oracle results pinned in `basic/math-op/test-compound-assign` (RED commit def3861, then ef85d7b; Rust refused with
  "not ported: compound assignment", exit 125). `format()` and string + number are not ported, so the pin reads the
  result type through the value.
- [x] Change: `name OP= e` is `name = name OP e`; the right side runs first and the name is read after it; `++` and `--`
  are `+= 1` and `-= 1` and yield the new value; a failed operation stores nothing. Left over: none in this slice.
- [ ] Acceptance: none alone. The five scripts that use it are `basic/math-op/test-float-long-promotion` (after B5),
  `io/fits/test-advanced_fits.dvrc` (after IO9), and `io/hdf5/test-new-org-dump`, `test-old-org-dump`, `test-old-new-org` (after IO14).
  `test-float-long-promotion` still refuses, at `define` (`not ported: define statement`, a ufunc unit) and then `<<`, `function check`.
- [x] Unit / Live / Perf: the common boxes. Unit: 4 new tests in `eval/mod.rs`; `cargo fmt --check` and
  `cargo clippy --all-targets -- -D warnings` clean; `cargo test -p davinci-lang` 44 passed, `-p davinci` 31 passed.
  Live: the pin and the numeric compound-vs-expansion probes show no differences (davinci-diff); the 43 scripts
  that were `no differences` before stay so, and the pin is the 44th. Perf: not measured (a parser and eval branch; no hot path).
- C bug found, not fixed here: a long with a string loses its digits and reads an uninitialised buffer. `c = long(7);
  c += "x"; c;` prints `"x"` or `"\xe0\xbb" "x"` (the bytes are garbage), and the same binary gives either over six runs
  of one script. `int(3) += "x"` gives `"3x"`, so long should give `"7x"`. Reproducer: `c = long(7); c += "x"; c;`,
  run six times in one script on the oracle.
  Left out of the pin; the fix goes to main as its own PR (owner's C-bug rule).
- PR: branch `port-w9-compound` (opening, see the PR).

#### W10 — keyword arguments in calls

- [x] Depends: W9. Files: `ast.rs` (`CallArg`, `Expr::Call` takes `Vec<CallArg>`), `parser/postfix.rs`, `eval/call.rs`, `davinci-lrpar/src/davinci.y` (one caller line: positional args wrapped as `CallArg`). PR: [#54](https://github.com/ThisIsFineTM/davinci-fork/pull/54).
- [x] Change: `name=value` in a call. C has no `ID_KWARG`: the grammar is `arg: id '=' expr` (`c/parser.y`) → `ID_ARG` → `pp_keyword_to_arg` (`c/p.c`) → `ID_KEYWORD`, matched in `parse_args` (`c/newfunc.c`). Matching: case-insensitive prefix of the alist name; 0 matches or >1 print an error; a keyword overwrites its parameter; a positional fills the first unset one.
- [x] Pin: `dv_tests/basic/keyword-arg/test-keyword-args` (bdb49b2). C rc 0; Rust rc 125 before the port, rc 0 after.
- [ ] Acceptance (after B7 and B2): the keyword scripts stop at the next blocker, not at the keyword. On the port: `basic/array/math-op/test-add`, `-sub`, `-mul`, `-div`, `-mod`, `-pow` → `not ported: function create` (B7). `pca/test-corr`, `pca/test-covar` → `not ported: function source` (B2, before B7).
- [x] Unit / Live: unit tests in `eval/call.rs` (3); parity probes 68 of 73 match C exactly (stdout, stderr, rc); the other 5 print a `syscall` text result and stop at `not ported: printing arrays` (W21). No regressions in 174 `dv_tests` `test-*` scripts against `origin/davinci-rs`. Perf: not measured (no timed script).
- [ ] Found, not fixed (C bug, for main): `read_text` of a missing file returns garbage, and `string()` of that value segfaults. Repro: `a = read_text("no_such_w10")` then `string(a)` → rc 139 (C). The sweep hit it in `basic/misc-func/test-read-text-getline` when run from the `dv_tests` root.

#### W11 — compound statement `{ }`

- [x] Depends: W10; C1 first (R15 = fix in C, ruled 2026-12-27; C1 is #15 on `main`). Files: `parser/stmt.rs`, `eval/stmt.rs`, `ast.rs` (`Stmt::Block`).
- [x] Change: `{ statements }` as one statement; `if (c) { } else { }`. A block runs its statements in order, and its value is the last non-empty statement's, printed once (C keeps only the last value of a statement list). A syntax error anywhere in a block discards all of it. A refused statement inside a block is skipped and the block goes on, so a later syntax error still discards the block. `{ if ...` is a block, as a keyword cannot start a constructor argument. Constructors (`{ 1 }`, `{ a=1 }`) stay "not ported: struct constructor".
- [x] Pin: `basic/control-flow/test-compound-statement` (new; RED 8848801, C rc 0, Rust rc 125 `not ported: compound statement`).
- [x] Acceptance: `basic/control-flow/test-if-test` reports `no differences` (davinci-diff), rc 0.
- [x] Unit / Live / Perf: the common boxes. Unit: `davinci-lang` 54 passed (3 new in `eval/stmt.rs`, 4 new in `parser/stmt.rs`). Live: `davinci-diff` `no differences` on `test-if-test` and the pin. Probe sets: 30 of 30 block probes match C byte for byte; the only other differences are `struct constructor`, which is not ported. Sweep of all 150 `test-*` scripts: no script that passed on `origin/davinci-rs` fails now. Perf: not measured (a parser and eval branch; no hot path).
- PR: [#55](https://github.com/ThisIsFineTM/davinci-fork/pull/55).

#### W12 — `while`

- [x] Depends: W11, W9. Files: `parser/stmt.rs`, `eval/stmt.rs`, and `ast.rs` (`Stmt::While`, `Stmt::Break`, `Stmt::Continue`) and `eval/mod.rs` (`Interp::loop_depth`, `Interp::broken`) for the loop state. Blocked for `while (1)` by R8 (Q3).
- [x] Change: `while (cond) stmt`, `cond` tested before each pass (C `ID_WHILE`). `break` and `continue` (C `ID_BREAK`, `ID_CONT`) are in this PR, since a loop body needs them. A block stops at a pending `break` or `continue`, and then has no value. Conditions: an integer or real scalar by value, a string is true, an unset name is true (no message), a failed condition ends the loop. `break` at top level does nothing; a top-level `continue` stays pending and skips the next block (C quirk, kept). Refused: an array condition (`not ported: while on a non-scalar value`). An empty body runs as an empty statement, as the fixed C does (see below).
- [x] One-line block: `while(i<3) { i+=1; }`, `{ s.a = 1; }` were parse errors in Rust: after `{ expr` an assignment operator now starts a block, as C's grammar does (`parser/stmt.rs` `brace_is_compound`). Pin `basic/control-flow/test-one-line-block` (RED rc 1, GREEN rc 0). Branch `port-callref`.
- [x] Pin: `basic/control-flow/test-while-details` (new; RED 7b61d05: C rc 0, Rust rc 125 `not ported: while statement`).
- [x] Acceptance: `basic/control-flow/test-while-loop` reports `no differences`, rc 0 (was rc 125). W14's acceptance `basic/control-flow/test-break` still needs `for` (W13).
- [x] R8: `while (1)` is not pinned. The loop runs a constant condition as C does, so `while (1) 1` hangs as in C. Owner ruling needed on Q3 (keep the hang); the Rust loop has no special case.
- [x] C bug (fixed): an empty body with a true condition segfaulted (`i=0` / `while((i+=1)<3);` gave rc 139 before the fix, and `while(i<3);` too). Fixed in `c/p.c` on `davinci-rs` (branch `fix-c-empty-while-rs`) and `p.c` on `main` (branch `fix-c-empty-while`); PRs [#61](https://github.com/ThisIsFineTM/davinci-fork/pull/61) and [#62](https://github.com/ThisIsFineTM/davinci-fork/pull/62). Test `basic/control-flow/test-while-empty-body`. Rust runs the empty body as an empty statement now. See [divergences.md](../docs/porting/divergences.md), "Fixed in C".
- [x] Unit / Live / Perf: the common boxes. Unit: `davinci-lang` 61 passed (3 new in `parser/stmt.rs`, 4 new in `eval/stmt.rs`). Live: `davinci-diff` `no differences` on `test-while-loop` and the pin. Pin output: C and Rust bytes identical. Probes: about 85 C scripts covering the list above. Sweep on head: 51 of 178 `test-*` scripts match C, 127 differ (refusals of other units). The base sweep was not run. No script without a `while`, `break` or `continue` token can change, and those with the tokens were refused on base too (`test-break`, `test-for-loop`, three `break`-in-`for` scripts). Perf: C 4 ms, base 0 ms, head 0 ms (5 runs each, `test-while-loop` and the pin).
- PR: [#58](https://github.com/ThisIsFineTM/davinci-fork/pull/58).

#### W13 — `for`

- [x] Depends: W12. Files: `parser/stmt.rs` (`for_statement`, `expr_stmt`), `eval/stmt.rs` (`run_for`, `for_passes`, `cond_holds`, which `while` shares), `ast.rs` (`Stmt::For`). Change: `for(init; cond; step) body` (C `iteration_statement`; `c/p.c` ID_LIST and ID_WHILE/ID_FOR). `init` runs once and its value is dropped. `cond` is tested before each pass; a missing `cond` loops until a `break`. `step` runs after the body and after a `continue`, not after a `break`. A pending `break` or `continue` at top level skips the whole loop, init included (C's ID_LIST checks `broken` first; a `while` is not skipped). Refused: an array condition (`not ported: for on a non-scalar value`).
- [x] Pin: `basic/control-flow/test-for-details` (new; RED 2826f04: C rc 0, Rust rc 125 `not ported: for statement`).
- [x] Acceptance: `basic/control-flow/test-for-loop` reports `no differences`, rc 0 (was rc 125). `basic/control-flow/test-break` (W14's acceptance) also reports `no differences`, rc 0.
- [x] W12 follow-up in this PR (commit b85e8a7): a `while` whose body ends the input with no newline runs the body as C does (`i=0` / `while(i<2) i++`, no trailing newline). The Rust `while` read the body as a plain statement and dropped it; the body now reads as an if body. Tests: parser `a_while_body_may_end_at_the_end_of_input`, eval `a_while_body_at_the_end_of_input_runs` (both RED before the change).
- [x] C behaviour seen, not pinned: `i=2147483646` / `for(;i<=2147483647;i++)` runs forever in C (the probe hit its timeout; cause not checked, likely the int overflow); `for(i=0;"";i++)` runs forever, as a string is never zero. Owner to rule whether these need a divergence entry.
- [x] Unit / Live / Perf: the common boxes. Unit: `davinci-lang` 72 passed (11 new: 6 in `parser/stmt.rs`, 5 in `eval/stmt.rs`); `davinci` CLI 31 passed (`constructs_outside_the_slice_are_not_ported` now uses `define`, as `for` is ported). `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` clean. Live: `davinci-diff` `no differences` on `test-for-details`, `test-for-loop`, `test-break`, `test-while-details`, `test-while-loop`, `test-while-empty-body`. Sweep of 182 `test-*` scripts (not `test64-*`), base `2c05e15` against head: no script that ran with rc 0 on base fails now. 3 scripts go from rc 125 to rc 0 (`test-break`, `test-for-loop`, `test-for-details`). 15 still refuse, each at a later blocker, not the `for` (`function read_lines`, `function create`, `concatenating numbers`, and others). Perf: not measured; the named scripts are tiny, and a `for` pass costs one condition, one body and one step, the same shape as `while`.
- Proofs queued (not written here; for the orchestrator): `for` in `parser/stmt.rs` (`for_statement`, `expr_stmt`) and `eval/stmt.rs` (`run_for`, `for_passes`, `cond_holds`, the `Stmt::For` arm of `stmt_value`); C `ID_LIST`, `ID_WHILE`, `ID_FOR` cases of `evaluate` in `c/p.c`.
- PR: pending (branch `port-w13-for`).
- PR: [#63](https://github.com/ThisIsFineTM/davinci-fork/pull/63).

#### W14 — `break`

- [ ] Depends: W13. Files: as W12. Change: `break` exits the innermost loop.
- [ ] Acceptance: `basic/control-flow/test-break`.
- [ ] Unit / Live / Perf: the common boxes.

#### W15 — user functions (`define`) and calls to them

- [x] Depends: W11. Files: `ufunc.rs`, `scope.rs`, `parser/stmt.rs`, `eval/call.rs`, `eval/stmt.rs`. Branch `port-w15b`, head 6aaf24b; PR not opened (no push credentials in the sandbox).
- [x] Change: `define name(args) { ... }` saved and called, as C's `save_ufunc`; `return`; keyword and positional arguments.
- [x] Acceptance: `basic/test-user-def-func` and the 13 `basic/test-ufunc/test-define-*` pins report no differences.
- [x] Unit / Live / Perf: fmt, clippy, 83 unit tests; all 145 `basic/` scripts compared with C (no regressions).
- Deviations (see PR body): unset-name keyword in arithmetic message (W20 `ops.rs`); second body caret column; token-based identical check; recursion cap 1000.
- Not done: `$n`, `$argc` (W16b); define inside another statement, bare `define`, constructor bodies (W19) stay refused.
- C bugs reported, not fixed: recursion about 3000 deep segfaults; freed-name return (see PR body).

#### W16a — environment variables `$NAME`

- [ ] Depends: W2. Files: `parser/postfix.rs` (the `$` token), `eval/mod.rs`.
- [x] Change: `$NAME` is the environment variable's value as a string, as C reads it (branch `port-next2`, PR pending).
  Each run also makes its own `$TMPDIR/dv_PID` and sets `DV_OS` and `DV_EXEPATH`, as C does.
- [x] Acceptance: pin `basic/argv/test-env`. The io tests that use `$TMPDIR` still wait for IO0.
- [ ] Unit / Live / Perf: the common boxes.

#### W16b — ufunc arguments `$n`, `$argc`, `$ARGV`

- [ ] Depends: W15, B1 (`basic/test-cmd-line-args` runs a child `davinci`). Files: `eval/call.rs`, `scope.rs`.
- [x] Change: the arguments of a ufunc, and the command-line arguments (branch `port-next2`, PR pending). They live in the
  scope as `$1`, `$2` ..., so `scope.rs` did not change. Pins `basic/argv/test-args`, `basic/argv/test-script-args`.
- [ ] Acceptance: `basic/test-cmd-line-args`. It still needs `-e CMD` and text indexing.
- [ ] Unit / Live / Perf: the common boxes.

#### W19 — struct constructor `{ name=value, ... }`

- [x] Depends: W11 (done). Files: `parser/postfix.rs`, `parser/stmt.rs`, `ast.rs` (`Expr::Construct`), `eval/mod.rs` (`construct`), `print.rs` (struct printing). `davinci-core/src/structure.rs` is unchanged (its `set`, `push_unnamed` and `fields` already serve). Branch `port-w19`, PR: pending.
- [x] Change: `{ args }` is a `Var::Struct`, as C's `ID_CONSTRUCT` and `create_struct`. `{ }` is an empty struct. Named fields replace in place. Every value is evaluated first, and names are read after (`{a=u, b=(u=7)}` gives `a` 7). A positional value that failed is left out; an unset name fails the constructor with `Unable to find variable: NAME`. A constructor is an operand: `{a=1}+1` parses, then refuses. Struct printing: `struct, N elements`, fields one level down, `...` past depth 2 (C `DEPTH`).
- [x] Pin: `dv_tests/basic/struct/test-struct-constructor` (RED on `a4a2d6f`: C rc 0, Rust rc 125 `not ported: struct constructor`; GREEN: `davinci-diff` `no differences`).
- [x] Divergences A and B (`docs/porting/divergences.md`): every row that was refused now prints what C prints; checked on the Rust binary (see the PR).
- [ ] Still refused, named: struct arithmetic and comparison (C: `Can only add structs to structs`, `Structures both contain element named`), `-x` on a struct, `x//y` with a struct (C: `cat(), improper object specified`), indexing a struct (`x[1]`, W18), `printf` of a struct (B8). (`if (x)` and `while (x)` on a struct are done in PARSE1, see below.)
- [x] Acceptance: `basic/misc-func/test-fexists` reports `no differences` (vacuous: `good` and `bad` are not set in the script, so both sides pass). `basic/misc-func/test-length` still refuses at `concatenating numbers` (`results // (...)`, the W8 leftover: number `//` number). The io scripts need IO0.
- [ ] Unit / Live / Perf: the common boxes. Live: `davinci-diff` on the pin and the probe sets; the base-vs-head sweep of `basic/` and `sort/` (see the PR).
- Found, not fixed (C bugs, for `main`): a keyword argument whose value failed crashes the constructor: `{a=nosuch(1)}`, `{a=length()}`, `{a=create(0,0,0)}`, `{a=1//u}`, `{a=u+1}` (the last after `Variable not found: u`). Reproducers in the PR body.
- Decided, PARSE1 (match C): a leading comma in a constructor or a call is skipped, and the empty argument it stands for is dropped. `{,a=1}` is `{a=1}`, `length(,"abc")` is 3, `length(,1,2)` is too many arguments. A second comma in a row, or a comma with nothing after it, is a parse error at the token that cannot go on. Pinned by `basic/struct/test-struct-leading-comma`, `basic/misc-func/test-leading-comma-call` and `basic/parse-error/test-leading-comma-error`. `if (x)` and `while (x)` on a struct are true, as C's `is_zero` reads them (`basic/control-flow/test-if-struct`). Branch `port-parse1`, PR pending.

#### W17 — member access `x.name`

- [x] Depends: W19. Files: `parser/postfix.rs`, `parser/expr.rs`, `ast.rs`, `eval/member.rs` (new), `eval/mod.rs`. Branch `port-member1`, PR pending.
- [x] Change (read): `x.name` reads a struct element, nested and on a parenthesised base, with C's messages: `NAME: Not a struct`, `element is not a struct`, `structure does not contain member: NAME`, `dereference with null value`. A `.` after `{ args }` is a parse error, as in C. Not ported (refused by name): a call on a member `x.f(1)` (C prints `Function dereference allowed for module variables only.`), and `x.help`.
- [x] Pin: `basic/misc-func/test-struct-null-element` and `basic/test-ufunc/test-return-struct-element` (RED on the base: C rc 0, Rust rc 125 `not ported: .`; GREEN: both rc 0, same output as C), `basic/struct/test-member-access` (new, RED on the base rc 125, GREEN rc 0, same output as C). Unit: `eval::member` and `parser::postfix` tests.
- [x] Change (assign): `x.name = v`, `x.name OP= v`, `x.name++`, `x.name--` (C `ID_SET` and the compound ops of `ID_DEREF`, `c/p.c`; store is `pp_set_struct`, `c/pp.c`). Writes in place through a name or a member of one; a missing name is appended; a value is a copy; a missing element reads as NULL in a compound op (`pp_math`: `s.q--` stores -1). Base that is a call or an index: written to a copy, as C does. Index in a member: see the next line. Pins: `basic/struct/test-member-assign` and `basic/struct/test-member-compound` (RED on the base rc 125, GREEN rc 0, same output as C). Unit: `eval::member` tests. Branch `port-member2`, PR pending.
- [x] Change (index in a member): `s.m[r] = v` and `s.m[where(c)] = v`, nested members included, write the element in place (C `ID_SET` of `ID_ARRAY` of `ID_DEREF`); a range C reads as no range stores nothing. Pin `basic/struct/test-member-index-assign` (RED rc 125, GREEN rc 0). Refused by name: an index of an index, a member of a call result.
- [x] C bug: `s.z[1] = 3` with a missing member `z` (also `q.m[1] = 3`) segfaulted, and a second parameter bound inside a replaced structure dangled. Both fixed (`divergences.md`, branch `fix-c-callcrash`); Rust matches.
- [x] Acceptance: `basic/test-ufunc/test-call-by-ref`. Call by reference for keyword arguments (C `dispatch_ufunc`, `c/ufunc.c`): a keyword names the caller's own variable or element, so `x = v`, `x OP= v`, `x[r] = v`, `x[where(c)] = v` and `x.a = v` reach the caller (`scope.rs` `Slot::Ref`, `eval/place.rs`). A parameter keeps C's `V_NAME` in messages (the caller's name; none for an element or an expression), which also closes the known divergence below. Also needed: `if`/`while`/`for` on a numeric cube (true when no element is zero, C `is_zero`). Pin `basic/test-ufunc/test-call-by-ref-writes` (RED rc 125, GREEN rc 0). A parameter bound inside a structure that is then replaced keeps the value it had, as fixed C does (pin `basic/struct/test-keyword-member-replaced`). `basic/misc-func/test-mempack` also needs B15. Branch `port-callref`, PR pending.
- [ ] Unit / Live / Perf: the common boxes.

#### W18 — indexing `x[i]`, `x[,i]`, slices (R1 ruled: match C exactly)

- [x] Depends: W20 (merged, #65). Files: `parser/postfix.rs`, `parser/expr.rs`, `ast.rs`, `eval/index.rs` (new), `davinci-core/src/array.rs` (`extract`, `AxisRange`).
- [x] Change: reads only. `x[i]`, `x[,i]`, `x[a:b:c]`, `x[::c]`, `x[a:]`, up to three ranges, index 0 and unset indices as the whole axis (R1), the `Illegal range value.`, `Too many range values` and `(r1)`/`(r2)` messages, `i++` in an index evaluated twice, as C does. Assigning to an index is W18b (below). Strings, text and structures are refused at eval time.
- [x] Pin: `basic/array/index/test-index-read` (new; RED: C rc 0, Rust rc 125 `not ported: [`; GREEN: `davinci-diff` `no differences`, rc 0).
- [x] Unit: `davinci-core` `extract_tests` (expected values read from C output for 3x4x2 and 3x2x2 cubes in bsq, bil and bip).
- [ ] Acceptance: `basic/array/test-replace`, `basic/array/test64-replace`, `basic/array/test-where` need indexed assignment (W18b, done) and `create` (B7, done), and now `sum` and `avg` (B6) and relations on arrays (`where(a>2)`, not yet a unit). `basic/array/test64-access` needs B7.
- [x] W18b (assignment, `x[r] = v`, `x[where(c)] = v`): pin `basic/array/index/test-index-assign` (RED on the base: C rc 0, Rust rc 125 `not ported: assignment to an index`; GREEN: `davinci-diff` `no differences`, both rc 0). Ported as `pp_set_var` with a range and `pp_set_where` (`c/pp.c`): range saturates, where casts; sizes checked as C checks them. Not ported (refused): an index of an index, a NULL range (C replaces the whole variable, see the C bug candidates), text, strings, structures, reserved names. Compound assignment on an index (`x[r] OP= v`, `++`, `--`; pin `basic/array/index/test-index-compound`) and writes into an index of a string or text (C `set_string`, `set_text`; pins `test-index-assign-string`, `test-index-assign-text`) are done on branch `port-callgaps`. Structures read by position (C `varray_subset`) are done on branch `port-structidx` (pin `basic/struct/test-index-read`). Still refused, because C writes into the structure: `s[i] = v` and `s[i] OP= v` (C `set_varray`), `s[i].m = v`, and `f(k=s[i])` to a user function. Text and strings read by index, `OP=` and `++`/`--` on them, and `t[where(m)] = "x"` on a text (C `textarray_subset`, `string_subset`, `where_text`) are done on branch `port-textidx` (pins `basic/text/test-text-index`, `test-text-where`, `test-text-index-update`). An operator on a parameter bound to an unset name is refused as C does (pin `basic/test-ufunc/test-unset-argument-math`). Unit: `davinci-core` `stores_convert_as_c_does`, `replace_subset_writes_only_the_subset`, `replace_where_reads_the_mask_modulo_its_size`.
- [x] Unit / Live / Perf: the common boxes. Live: about 110 one-dimensional probe scripts (not in the tree) on C and Rust with `davinci-diff`: no differences, except the refusals for indexed assignment and string indexing. `dv_tests/basic/` tally on the head: 72 scripts with no differences, the new pin among them; the only paths this change touches are statements with a `[` outside strings and comments, which the base refused at parse. Perf: not measured (no hot loop; `extract` runs once per index).

#### W20 — array arithmetic on numeric cubes

- [ ] Depends: W3 to W6, W7. Files: `eval/ops.rs`, `davinci-core/src/array.rs` (orchestrator reviews).
- [ ] Change: element-wise `+ - * / % ^` for arrays, with C's type promotion (including the float-with-long rule of #8).
- [x] Pin: `basic/array/math-op/test-element-wise` (new). C: rc 0, 8 messages. Rust before the port: rc 125, `not ported: concatenating numbers`. Rust after: rc 0, the same 8 messages (`davinci-diff`: no differences).
- [x] Change: `ops.rs` `array_math` (C `pp_math`, `DO_MATH_LOOP`): broadcast by `broadcast_shape` (C `math_operable`), element-wise `+ - * / % ^` in the promoted format, result org from the larger operand (tie: `b`), zero divisors counted and reported once. `array.rs`: `broadcast_shape`, `element_coordinates`, `ArrayData::{int_at, value_at}`. Relations on arrays stay refused (`not ported: relations on arrays`).
- [x] Also (W8 leftover, `eval/concat.rs`): two one-element numbers of one format join to a 2x1x1 array, as C `do_cat` does. Needed to make arrays in a script at all; larger operands stay refused. This touches a file outside the W20 list: owner to confirm.
- [ ] Acceptance: `basic/array/math-op/test-add`, `test-sub`, `test-mul`, `test-div`, `test-mod`, `test-pow` (after W10 and B7). Still refused at `function create` (B7); `test-sum` uses B6. Printing arrays (W21) is still refused, so the pin uses `for (k=0;k<1;k++)` to keep statement values from echoing.
- [ ] Unit / Live / Perf: the common boxes. Perf: the 64-bit `test64-*` scripts are in R10's gate; time them separately.
- [x] Texts and strings in `ops.rs` (branch `port-next1`, PR pending): comparisons with a text (C `pp_math_strings`) and
  `+` of a string or text with a number, string or text (C `pp_add_strings`). Pins `basic/text/test-text-compare` and
  `basic/string-op/test-add-values`. Now passing: `basic/array/text/test-{eq,ne,lt,gt,le,ge}` and
  `basic/string-op/test-add`, `test-add-long-assign`, `test-add-long-binary`.

#### W21 — printing arrays

- [x] Depends: W20. Files: `rust/crates/davinci-lang/src/print.rs` (`lib.rs` unchanged). Change: C `pp_print_var` and `dump_var`: the summary line (`2x1x1 array of int, bsq format [8 bytes]`, byte count with commas), then the values when there are at most 100 elements; a newline per line, a blank line after each band.
- [x] Pin: `basic/array/test-print-arrays` (new; RED: C rc 0, Rust rc 125 `not ported: printing arrays`; GREEN: `davinci-diff` `no differences`, rc 0). It covers the 2-element int, float and double arrays a script can build before B7, since `//` joins only two numbers and `create` is not ported.
- [ ] Acceptance: `basic/array/test64-access` (after W18 and B7). Not reached.
- [x] Unit / Live / Perf: the common boxes. Unit: `davinci-lang` 91 passed (new: summary and values, byte/short/long, every organization, zero-size shapes, 100-element limit, comma grouping, inf, single element); `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (workspace) clean. Live: `basic/` `test-*` sweep (129 scripts), base `origin/davinci-rs` against head: the only change is `test-print-arrays` (`differs` to `no differences`); no script regressed. Perf: not measured (printing runs once per statement; no hot path).
- Proofs queued (not written here): `format_value`, `format_array`, `dump_values`, `grouped` in `print.rs`. The Kani harness `multi_element_arrays_are_not_printed` was removed, since its premise (multi-element arrays are refused) no longer holds.
- [x] W21b, text values (branch `port-w21b`, from `origin/davinci-rs` c1c9069): C `pp_print_var` and `dump_var` for `ID_TEXT` (`c/pp.c`). A `Text Buffer with N lines of text` line (N counts every row), then the first 10 rows, each as 4 spaces, its number, `: ` and the row. `print_text` in `c/pp.c` has no caller and is not ported. Files: `print.rs` (`format_text`), and `lib.rs` (a struct refusal now says `not ported: printing structs`). Pin: `basic/text/test-print-text` (RED: C rc 0, Rust rc 125 `not ported: printing arrays`; GREEN: `davinci-diff` `no differences`, rc 0). Unit: `davinci-lang` 4 new tests. Checks: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (workspace) clean. Sweep of `basic/` and `sort/` `test-*` (154 scripts), base c1c9069 against head: 37 scripts that refused with `printing arrays` no longer do; `basic/array/text/test-length` and `basic/text/test-print-text` newly pass; no regressions. Still refused, now at other blockers: `basic/array/text/test-cat` and `sort/test-sort-txt-asc|dsc` (text indexing, W18), `test-delim` (text indexing, `sprintf` B8), `test-atof` (atof of a 52-line text, B5), `basic/misc-func/test-length` (struct constructor), `basic/string-op/test-add` (string and number concatenation). Perf: 50 runs of the pin, C 0.42 s, Rust 0.02 s. Proofs queued (not written here): `format_text` in `print.rs`.

#### W22 — parse-error text and caret

- [ ] Depends: R8; C2, C3, C4 first (R15 = fix in C, ruled 2026-12-27). Files: `lib.rs`, `lexer.rs`.
- [ ] Change: line numbers and the caret as the fixed C prints them.
- [ ] Acceptance: `basic/parse-error/test-continuation-recovery`, `basic/parse-error/test-unclosed-brace`, plus the entry 2 to 4 scripts from C2 to C4.
- [ ] Unit / Live / Perf: the common boxes.

### Builtin lane (one module per family; orchestrator adds the registry lines)

Each builtin PR also adds its own pin script (pin first). Its unit tests call the family function directly.

#### B1 — process: `syscall`, `system`, `putenv`

- [x] Depends: W1 (done). W18 (indexing `result[,1]`, R1 ruled: match C) is not ported, so the acceptance scripts still refuse. Files: `davinci-funcs/src/system.rs`, `davinci-lang/src/eval/call.rs`, `eval/mod.rs` (the `Interp.env` field). No registry line: calls dispatch by name in `call.rs`.
- [x] Change: `system`, `syscall` (and its alias `shell`), `putenv` ported, with C's argument checks and error text. `putenv` keeps its variables in `Interp.env` (no `unsafe`) and passes them to each child process.
- [x] Pin: `dv_tests/basic/process/test-process-builtins` passes on C; on Rust it refused (exit 125) before the port and passes after.
- [ ] Acceptance: `basic/output/test-output-1`, `test-output-2`, `test-output-3`, `basic/control-flow/test-nested-if-at-eof`. Still refused, by two blockers: `[` (W18 indexing `results[,1]`) and `not ported: printing arrays` (a `syscall` result is `ID_TEXT`, and `print.rs` does not print it yet). `length` (B6) is also needed.
- [x] Unit / Live / Perf: unit tests in `system.rs`. Live: `davinci-diff` on probe scripts for each error path and status shows no differences. Perf: not measured, since no named script runs yet.

#### B2 — `source("file")`

- [ ] Depends: W15. Files: `davinci-funcs/src/system.rs` (or `modules.rs`), `davinci-lang/src/lib.rs`.
- [ ] Change: run another file in the same interpreter.
- [ ] Acceptance: `pca/test-pcs` (with B9 and B7).
- [ ] Unit / Live / Perf: the common boxes.

#### B3 — text files: `cat`, `delim`, `read_lines`, `read`

- [ ] Depends: W20, W18 (the text tests index with `[,i]`). Files: `davinci-funcs/src/strings.rs`, `davinci-io/src/ascii.rs`.
- [ ] Acceptance: `basic/array/text/test-cat`, `basic/array/text/test-delim` (after W18); `io/test-read-lines` (after IO0).
- [ ] Unit / Live / Perf: the common boxes.

- Status (port-b3, lane B3): ported `cat` of strings and texts (numeric cubes refused), `delim` (text, string, and
  numeric bytes; a missing `delim` refused, C segfaults), `read_lines` (`dv_getline` buffer and length, `maxlinecount`
  messages, `$NAME` and `~` in names; URL names refused). `read` not ported (C `read` is `ff_load`, IO0). Pin:
  `basic/text/test-text-builtins`: RED on 197017e (`not ported: function cat`), GREEN on C and Rust, `davinci-diff`
  no differences. Named: `basic/array/text/test-cat` still refuses (text indexing; text printing); `test-delim`
  (`sprintf` B8, text indexing, text printing); `io/test-read-lines` (IO0 write, text printing); `test-atof` (atof of a
  52-line text). Regression: 201 `test-*` scripts, 105 no differences before and after. C bug: `delim("a,b",count=1)`
  segfaults, reproducer in divergences.md.
- [ ] Acceptance: not met. See the status line above. Text printing is ported (W21b, `basic/text/test-print-text`), so the next blocker is text indexing (W18).

#### B4 — `equals`

- [ ] Depends: W20. Files: `davinci-funcs/src/stats.rs` (or a new `compare.rs`).
- [ ] Change: element-wise equality as C's `equals`.
- [ ] Acceptance: none alone. Named after IO0 with the io tests that use it.
- [ ] Unit / Live / Perf: the common boxes.

#### B5 — casts: `float long double int atof atoi`

- [x] Depends: W7 (done). W20 is not needed for one element; a longer array is refused. Files: `davinci-funcs/src/math.rs` (`convert`, C `ff_conv`), `strings.rs` (`strtod`), `davinci-lang/src/eval/call.rs`.
- [x] Change: `int long float double byte short` (and `char`) convert one element as C `ff_conv`; `atoi atol atof atod` read a string or a one-line text with `strtod` as `ff_atoi`/`ff_atof`. C's error text is kept. Arrays of more than one element, and texts of more than one line, are an explicit "not ported" refusal. Pin: `basic/casts/test-cast-builtins` (passes on C, refused on Rust before the port).
- [ ] Acceptance: `basic/array/text/test-atof` and `test-atoi` still refuse, at `read_lines` and `delim` (B3) and at the `for` statement (not ported).
- [x] Unit / Live / Perf: unit tests in `math.rs` and `strings.rs`. Live: `davinci-diff` on the pin reports no differences. Perf: not measured (the pin runs in milliseconds).

#### B6 — reductions: `length sum avg sort HasValue`

- [ ] Depends: W20. Files: `davinci-funcs/src/stats.rs`, `fill.rs`. `sort` ports `ff_sort.c` (tie order).
- [ ] Acceptance: `basic/misc-func/test-length`, `basic/array/text/test-length`, `basic/string-op/test-add`,
  `sort/test-sort-txt-asc`, `sort/test-sort-txt-dsc`.
- [ ] Unit / Live / Perf: the common boxes.

- Status (port-b6, lane B6): ported `length`, `HasValue`, `sum`, `avg` (axis, ignore) and `sort` (by, descend, ties).
  Pins: `basic/misc-func/test-hasvalue`, `basic/misc-func/test-length-types`, `basic/math-func/test-sum-axis`,
  `basic/math-func/test-avg-ignore`, `basic/math-func/test-sum-float-accum`, `sort/test-sort-by-ties`, `sort/test-sort-by-ties-dsc`.
  Live: `basic/math-func/test-sum` and `test-avg` report no differences. Still refused: `misc-func/test-length` (struct
  constructor), `array/text/test-length` and `sort/test-sort-txt-*` (`cat`, text indexing), `string-op/test-add` (string
  ops), `sort/test-sort-asc|dsc`, `sort/test-sort-by-asc|dsc` (`//` on numbers, `dim`). Not ported: `stddev`, `both=`,
  `sort` of `long` and of a cube longer than one on all three axes (C bugs, reproducers in the PR body).

#### B7 — `create`, `clone`, `random`

- [x] Depends: W10, W20, W21 (merged #65, #66, #67). Files: `davinci-funcs/src/generate.rs`; dispatch and argument kinds in `davinci-lang/src/eval/call.rs`; `Interp.rng` in `eval/mod.rs`; sizes as C ints in `davinci-lang/src/print.rs`. `random` ports glibc `random_r`, `drand48`, `mrand48` and `g_random`.
- [x] Pin: `dv_tests/basic/generate/test-generate-builtins` (aef7652 RED; d7522d3 trims it). RED: C rc 0, Rust rc 125 `not ported: function create`. GREEN: `davinci-diff` `no differences` (stdout and stderr), C rc 0, Rust rc 0. The pin seeds every random stream, since C seeds unseeded streams from the clock.
- [ ] Acceptance moved out of B7: `basic/math-func/test-sum`, `test-avg` need `sum` (B6). `pca/test-corr`, `pca/test-covar` need `source` (B2) and the pca kernels (B9). `basic/array/math-op/test-add` needs W10 and W20 and then gets past `create`. None is reached by this unit alone.
- [x] Unit / Live: fmt and clippy `-D warnings` clean; `cargo test -p davinci-funcs -p davinci-lang` passes (27 and 102). `davinci-diff` on the pin: `no differences`.
- Not in B7: printing a string clone of two or more lines (a Text Buffer). Rust refuses with `not ported: printing arrays`, so the pin drops those statements. One-line string clones (`clone("ab",3)`, `clone("abc",1,1)`) are pinned.
- Matched C where its behavior is odd: `create(-1,0,0)` prints `-1x0x0` (size as C int); `clone("abc",-1,1)` gives `"(null)"`; create and clone errors end with the newline C prints, so a blank line follows.
- [ ] Found, not fixed (C bug, for main): `clone("abc",-1,2);` segfaults in C (rc 139). Rust refuses it with `not ported: clone of text with a negative count`. Reproducer: a script holding the single line `clone("abc",-1,2);`, run by the C binary (rc 139).
- [ ] Proofs queued, not run: `Rng::srandom`, `next_word`, `srand48`, `next48`, `drand48`, `mrand48`, `g_random`, `create`, `clone` (`replicate_array`), `replicate_text`, `random`, `first_int`, `first_double`.

#### IO0 — load and write dispatch, format detection

- [ ] Depends: B7, B4. Files: `davinci-io/src/detect.rs`, `davinci-io/src/lib.rs`, registry (orchestrator).
- [ ] Change: `load`, `write`, `load_*` names dispatch to the format modules; detection as C's `ff_filetype`.
- [ ] Probe first: `io/hdf5/test-if-davinci-core-dumps` (C9).
- [ ] Acceptance: none alone. Each format PR names its own scripts.
- [ ] Unit / Live / Perf: the common boxes.

#### B8 — text: `printf sprintf strstr grep translate`

- [ ] Depends: W20, R5 (grep). Files: `davinci-funcs/src/strings.rs`, `davinci-lang/src/print.rs`.
- [x] `printf`, `sprintf`, `fprintf` and `echo` (branch `port-next2`, PR pending). Pins `basic/printf/test-formats`,
  `test-errors` and `test-fprintf`. `strstr`, `grep` and `translate` are left.
- [ ] Acceptance: `basic/printf/test-int` (done), `basic/array/text/test-strstr`, `basic/array/text/test-grep` (after R5).
- [ ] Unit / Live / Perf: the common boxes.

#### B9 — linear algebra: `minvert covar eigen`

- [ ] Depends: B7, R6. Files: `davinci-funcs/src/linalg.rs`. Crate per R6.
- [ ] Acceptance: `matrix/test-invert`, `pca/test-eigen`.
- [ ] Unit / Live / Perf: the common boxes.

#### B10 — plot: `plot xplot` (review-gated)

- [ ] Depends: R4, R13. Files: `davinci-funcs/src/plot.rs`. Crate: `plotters` with a window backend.
- [ ] Change: the gnuplot commands R4 lists; others return `not ported`. `xplot` launches a viewer (interaction).
- [ ] Acceptance: `plot/test-for-gnuplot` (flaky on the oracle; see Measured).
- [ ] Unit / Live / Perf: the common boxes. Review-gated: the owner reviews the interaction before merge.

#### B11 — modules: `load_module`, `unload_module`, `load_module` functions

- [ ] Depends: R7. Files: `davinci-funcs/src/modules.rs`. Crate: `libloading` (needs an `unsafe` exemption).
- [ ] Acceptance: none. `modules/test-load-module` fails on the oracle itself (environment).
- [ ] Unit / Live / Perf: the common boxes.

#### B12 — math functions (no test covers them today)

- [x] Depends: W7 (done); one element only, arrays of more than one element are refused until W20. Files: `davinci-funcs/src/math.rs`, `davinci-lang/src/eval/call.rs`. Pin first: `basic/math-func/test-math-builtins` (new; covers `exp log log10 ln pow ceil round atan2 isnan isinf` and the `ff_dfunc` trig list; passes on C, refused on Rust before the port). Ported: `sqrt sin cos tan atan asin acos sind cosd tand asind acosd atand exp log ln log10 ceil round atan2 isnan isinf pow`. PR: [#51](https://github.com/ThisIsFineTM/davinci-fork/pull/51).
- [x] Acceptance: `basic/math-func/test-math-builtins` and `basic/math-func/test-trig` report `no differences` (davinci-diff, this head).
- [x] Unit / Live / Perf: the common boxes. Live: `davinci-diff` over all 126 `basic/` test scripts, base vs this head: no script regressed; `test-trig` fixed. Perf: not measured.
- [ ] Not ported, named: `floor`, `abs`, `my_round` (`c/ff.h` rows, same shape, left out of the brief's list). `pow` copies the `^` arithmetic from `davinci-lang/src/eval/ops.rs` (private there; W9 owns that file): unify once `apply` is `pub(super)`.
- [x] Shared change: `parse_args` (`call.rs`) follows `c/newfunc.c`: a NULL-valued argument takes no parameter slot. Changes `putenv(syscall("true"),"x")` to C's `No value specified.`.

#### B13 — strings and files (no test covers them today)

- [ ] Depends: B3. Files: `davinci-funcs/src/strings.rs`, `system.rs`. Pin first: T1 pins `strlen strsub contains basename dirname fsize filetype`.
- [ ] Acceptance: the T1 pins.
- [ ] Unit / Live / Perf: the common boxes.

#### B15 — binary packing: `pack`, `unpack`

- [ ] Depends: W17, B13 (`fexists`, `fremove`). Files: `davinci-funcs/src/fill.rs` or a new `pack.rs`.
- [ ] Change: `pack(data, "u4*4", filename=..., col_names=...)` and `unpack(...)`, as C's formats.
- [ ] Acceptance: `basic/misc-func/test-pack`, `basic/misc-func/test-pack-long`, `basic/misc-func/test-mempack`. Tests write to `/tmp` (see What the tests miss).
- [ ] Unit / Live / Perf: the common boxes.

#### B14 — structs (no test covers them today)

- [ ] Depends: W19. Files: `davinci-funcs/src/fill.rs` or a new `structs.rs`. Pin first: T1 pins `get_struct insert_struct remove_struct struct`.
- [ ] Acceptance: the T1 pins.
- [ ] Unit / Live / Perf: the common boxes.

### Format lane (one format per PR; each after IO0; files `davinci-io/src/<format>.rs`)

Every format PR has the same boxes. Acceptance is the named scripts. The C bug list in libraries.md (for example
`io_gif.c` NULL dereference, `io_bmp.c` stride) is probed first, not assumed.

| PR | Format | Crate or port | Acceptance (dv_tests) | Depends on |
|---|---|---|---|---|
| IO1 | ASCII | port | `io/test-ascii` | IO0, B4 |
| IO2 | VICAR | port | `io/test-vicar`, `io/test64-vicar` | IO0, B4 |
| IO3 | ENVI | port | `io/test-envi` | IO0, B4 |
| IO4 | PNM | port (PBM gives 0/1) | `io/test-pnm`, `io/test64-pnm` | IO0, B4 |
| IO5 | PNG | `png` (EXPAND only) | `io/test-png`, `io/test64-png` | IO0, B4 |
| IO6 | GIF | `gif` read; write per libraries.md | `io/test-gif` | IO0, B4 |
| IO7 | TIFF | `tiff` | `io/test-tif` | IO0, B4 |
| IO8 | JPEG | R3 | `io/test-jpg` | IO0, B4, R3 |
| IO9 | FITS | `fitsio` | `io/test-fits`, `io/test-fits-bintable`, `io/test-empty-val-fits`, `io/fits/test-advanced_fits.dvrc` | IO0, B4, W19 |
| IO10 | CSV | `csv` (tokenizing), C type scan kept | `io/csv/test-csv`, `io/csv/test-write-csv` | IO0, B4, W16b |
| IO11 | PDS3 | port | `io/pds/test-pds`, `io/pds/test-pds-with-character-return-and-newline` | IO0, W17 |
| IO12 | ISIS2 | port; blocked by R2 | `io/test-basic-isis`, `io/test-basic-isis-with-planes`, `io/test64-basic-isis`, `io/test64-basic-isis-with-planes` | IO0, R2 |
| IO13 | HDF5 read | `hdf5-metno` | `io/hdf5/test-1..5` reads, `io/hdf5/test-compare-internal-external-img.dv`, `io/test-hdf` | IO0, W17, W19 |
| IO14 | HDF5 write | `hdf5-metno` | `io/hdf5/test-new-org-dump`, `io/hdf5/test-old-org-dump`, `io/hdf5/test-old-new-org` | IO13, W9 |
| IO15 | Remote read | `curl` (C options) | `io/test-remote-read` | IO0 |

Each row is one section with the common boxes, its files (`davinci-io/src/<format>.rs`, its unit tests, and the
registry line by the orchestrator), and its Live scripts. The `io/isis/test-write-isis-cub` script is skipped by
the oracle (`write_isis_cub` not found), so it is not an acceptance target.

### Tests lane (dv_tests only)

- [ ] **T1 — pin the untested builtins.** Scripts for the 183 uncalled builtins, grouped by family (math, strings,
  structs, FFT, filters, image, geometry). Each script passes on C and fails on Rust. This PR adds only scripts; the
  family PRs (B12 to B14) and later ports consume them. Acceptance: each new script passes on C (`davinci -q -f`
  exit 0 or 99) and reports a difference on Rust.
- [ ] **T2 — `xplat-io` scripts run by the driver.** `io/xplat-io-read` and `io/xplat-io-write` are not named
  `test-*`. Rename them, or add a driver entry (owner: R10). Acceptance: both pass on C.
- [ ] **T3 — formats with no script.** Scripts for AVIRIS, GOES, GRD, IMath, SpecPR, BMP, PBM, TDB and THEMIS, one per
  format, pinned before their port. Acceptance: each passes on C.
- [ ] **T4 — gate.** `test_driver_32` runs on the Rust binary as the last check; expected: the oracle's result
  (130 passed, 2 failed, 2 skipped) until the failures are fixed. Acceptance: no new failures.

### C-bug-independent proofs

- [ ] **K1 — Kani harnesses for array offsets and indexing.** After W20. Files: `davinci-core/src/array.rs`
  (`#[cfg(kani)]`). Install: done (R12, 2026-12-27). Acceptance: `cargo kani -p davinci-core` passes; a planted off-by-one fails.
- [ ] **K2 — no-panic lexer and parser.** After W21. Files: `davinci-lang/src/lexer.rs`, `parser/`. Acceptance: harnesses
  on bounded input pass; a planted panic fails.
- [ ] **K3 — Verus specs for array shape and offsets.** After K1. Verus installed (R12, 2026-12-27). Files: `rust/crates/davinci-verus` (new).
  Acceptance: the spec verifies; a planted bug fails.

## Final gate

When every PR above lands: `test_driver_32` and the `test64-*` scripts (R10) report `no differences` against the
oracle, except scripts the oracle itself fails or skips. The tally shows no refusal kinds left.

## Reply

- Plan: `plans/widen-by-tests.md`.
- PRs with dependencies: see the graph and the sections above. Review-gated: B10.
- Owner questions: R1 to R15, listed above. Ruled 2026-12-27: R1, R12 and R15.
- Unproven: the parse-level tally hides eval-level refusals (arrays, printing, builtins) until the parser families
  land. The acceptance lists are candidates. `plot/test-for-gnuplot` is flaky on the oracle. The C9 core-dump
  candidate is not probed. The `.`/`$`/`//` semantics need probes (W8, W16a, W17).
