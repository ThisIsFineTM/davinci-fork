# Port davinci to Rust

Status: active
Mode: poteto-mode
Issues: none yet
PRs: [#1 Fix the build with GCC 16](https://github.com/ThisIsFineTM/davinci-fork/pull/1) (merged, `main`), [#2 Size internal float as 4 bytes](https://github.com/ThisIsFineTM/davinci-fork/pull/2) (merged, `main`), [#3 Agent guidance and plans](https://github.com/ThisIsFineTM/davinci-fork/pull/3) (merged, `davinci-rs`)

The goal and rules are in [AGENTS.md](../AGENTS.md).

## Steps

| # | Step | Playbook | Status | Issue / PR |
|---|------|----------|--------|------------|
| 1 | A differential runner: same script, both binaries, report the differences under the parity rules | Feature | not started | none yet |
| 2 | The value type (`Var`, `c/parser.h`) and array storage. Hard to reverse: design it before porting on it | Feature | not started | none yet |
| 3 | A thin end-to-end slice: lexer, parser and evaluator running `dv_tests/basic/test-assign` | Feature | not started | none yet |
| 4 | Widen by `dv_tests` directory, then cover what the tests miss | Multi-phase plan | not started | none yet |

## Known C failures

| Test | Cause (investigate with the Bug fix playbook) | Issue / PR |
|------|-------|------------|
| `dv_tests/io/test-basic-isis-with-planes` | Fixed: float was sized as 5 bytes; cherry-picked here | [#2](https://github.com/ThisIsFineTM/davinci-fork/pull/2) |
| `dv_tests/modules/test-load-module` | Needs installed modules; environmental | none needed |

## Open questions

- Are the GUI and display code in scope?
- Are loadable C modules in scope?
- The two unruled ISIS writer behaviors in [divergences](../docs/porting/divergences.md).
