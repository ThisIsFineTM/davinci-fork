# Port davinci to Rust

Status: active
Mode: poteto-mode
Issues: none yet
PRs: [#1 Fix the build with GCC 16](https://github.com/ThisIsFineTM/davinci-fork/pull/1) (merged, `main`), [#2 Size internal float as 4 bytes](https://github.com/ThisIsFineTM/davinci-fork/pull/2) (merged, `main`), [#3 Agent guidance and plans](https://github.com/ThisIsFineTM/davinci-fork/pull/3) (merged, `davinci-rs`), [#4 Mark #2 and #3 merged](https://github.com/ThisIsFineTM/davinci-fork/pull/4) (merged, `davinci-rs`), [#5 Library survey, verification and idempotency](https://github.com/ThisIsFineTM/davinci-fork/pull/5) (merged, `davinci-rs`), [#6 Differential runner](https://github.com/ThisIsFineTM/davinci-fork/pull/6) (merged, `davinci-rs`), [#7 Value type and array indexing](https://github.com/ThisIsFineTM/davinci-fork/pull/7) (merged, `davinci-rs`), [#8 Compute float with long in double](https://github.com/ThisIsFineTM/davinci-fork/pull/8) (merged, `main`), [#9 Float with long C fix on davinci-rs](https://github.com/ThisIsFineTM/davinci-fork/pull/9) (merged, `davinci-rs`), [#10 Thin slice running test-assign](https://github.com/ThisIsFineTM/davinci-fork/pull/10) (merged, `davinci-rs`), [#11 Experimental lrlex/lrpar parser](https://github.com/ThisIsFineTM/davinci-fork/pull/11) (merged, `davinci-rs`), [#12 Document C parser bugs](https://github.com/ThisIsFineTM/davinci-fork/pull/12) (merged, `davinci-rs`), [#13 Widen-by-tests plan and tallies](https://github.com/ThisIsFineTM/davinci-fork/pull/13) (merged, `davinci-rs`), [#14 Record owner rulings R1, R12, R15](https://github.com/ThisIsFineTM/davinci-fork/pull/14) (open, `davinci-rs`)

The goal and rules are in [AGENTS.md](../AGENTS.md).

## Steps

| # | Step | Playbook | Status | Issue / PR |
|---|------|----------|--------|------------|
| 1 | A differential runner: same script, both binaries, report the differences under the parity rules | Feature | merged | [#6](https://github.com/ThisIsFineTM/davinci-fork/pull/6) |
| 2 | The value type (`Var`, `c/parser.h`) and array storage. Hard to reverse: design it before porting on it | Feature | merged | [#7](https://github.com/ThisIsFineTM/davinci-fork/pull/7) |
| 3 | A thin end-to-end slice: lexer, parser and evaluator running `dv_tests/basic/test-assign` | Feature | merged | [#10](https://github.com/ThisIsFineTM/davinci-fork/pull/10), [#11](https://github.com/ThisIsFineTM/davinci-fork/pull/11) (merged, experimental lrlex/lrpar parser, not used by the binary), [#12](https://github.com/ThisIsFineTM/davinci-fork/pull/12) (C parser bugs) |
| 4 | Widen by `dv_tests` directory, then cover what the tests miss. Plan: [widen-by-tests.md](widen-by-tests.md) (draft; execution starts on the owner's go) | Multi-phase plan | planned | [#13](https://github.com/ThisIsFineTM/davinci-fork/pull/13) |
| 5 | Set up [Kani and Verus](#formal-verification) on the first units that fit, before widening | Feature | not started | none yet |

## Formal verification

Formal verification and tests have two goals: validate the translation from C, and uncover bugs in the C.

**Proofs run on the code that ships.** A harness calls the real function, and a Verus specification is attached to
the real function. A proof about a model or a copy of the code does not count. A proof is done when a deliberate
bug planted in that function makes it fail.

Kani and Verus prove properties of the Rust code. The C oracle still decides what correct behavior is: a proof
shows that the code meets its stated property, and probes show that the property matches C.

| Tool | Use for | Limits |
|------|---------|--------|
| [Kani](https://github.com/model-checking/kani) (0.69.0): bounded model checker, `#[kani::proof]` harnesses run by `cargo kani` | No panic, out-of-bounds access or unintended overflow on any input, up to a bound: header and label parsing, BSQ/BIL/BIP indexing, subsetting, byte order, type promotion | Loops and sizes are bounded; no concurrency; some float operations are over-approximated |
| [Verus](https://github.com/verus-lang/verus) (rolling release 2026-12-23): deductive verifier, specifications written with the code | Unbounded proofs of the core invariants: array shape and offset arithmetic, `Var` storage, the quicksort's ordering, the `rice` round trip | Supports a subset of Rust; code under proof is written in `verus!` blocks with its own toolchain |

- When a proof fails on a faithful translation, reproduce the counterexample on the C binary. If C does the same,
  it is a C bug candidate: follow [C bugs](../AGENTS.md#c-bugs).
- Run probes against a C build with AddressSanitizer and UndefinedBehaviorSanitizer too, to catch C bugs that
  leave the output looking right.
- For an idempotent operation ([guidance](../AGENTS.md#idempotent-operations)), prove that applying it twice
  gives the same state as once.
- Start with Kani: harnesses sit beside ordinary code. Move to Verus where a bound is too weak to trust.
- Leave to differential tests: floating-point results, code inside external crates and C libraries.
- A unit with a harness or proof runs it as part of its check.
- Both tools are installed (ruled 2026-12-27): Kani 0.69.0 at `~/.kani`, and Verus at `~/verus/verus` (not the
  crates.io placeholder `verus` in `~/.cargo/bin`). First confirm that each builds this workspace (edition 2024).

## Known C failures

| Test | Cause (investigate with the Bug fix playbook) | Issue / PR |
|------|-------|------------|
| `dv_tests/io/test-basic-isis-with-planes` | Fixed: float was sized as 5 bytes; cherry-picked here | [#2](https://github.com/ThisIsFineTM/davinci-fork/pull/2) |
| `dv_tests/modules/test-load-module` | Needs installed modules; environmental | none needed |

## Open questions

- Are the GUI and display code in scope?
- Are loadable C modules in scope?
- The two unruled ISIS writer behaviors in [divergences](../docs/porting/divergences.md).
