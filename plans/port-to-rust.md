# Port davinci to Rust

Status: active
Issues: none yet
PRs: [#1 Fix the build with GCC 16](https://github.com/ThisIsFineTM/davinci-fork/pull/1) (merged, `main`)

The goal and rules are in [AGENTS.md](../AGENTS.md).

## Steps

| # | Step | Status | Issue / PR |
|---|------|--------|------------|
| 1 | A differential runner: same script, both binaries, report the differences under the parity rules | not started | none yet |
| 2 | The value type (`Var`, `c/parser.h`) and array storage. Hard to reverse: design it before porting on it | not started | none yet |
| 3 | A thin end-to-end slice: lexer, parser and evaluator running `dv_tests/basic/test-assign` | not started | none yet |
| 4 | Widen by `dv_tests` directory, then cover what the tests miss | not started | none yet |

## Known C failures

| Test | Cause | Issue / PR |
|------|-------|------------|
| `dv_tests/io/test-basic-isis-with-planes` | Float planes mismatch after a round trip. Not yet investigated; may be a C bug | none yet |
| `dv_tests/modules/test-load-module` | Needs installed modules; environmental | none needed |

## Open questions

- Are the GUI and display code in scope?
- Are loadable C modules in scope?
