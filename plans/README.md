# Plans

Working plan documents, one file per plan. Issues and pull requests live on
[ThisIsFineTM/davinci-fork](https://github.com/ThisIsFineTM/davinci-fork).

| Plan | Status | Issues | PRs |
|------|--------|--------|-----|
| [Port davinci to Rust](port-to-rust.md) | active | none yet | [#1](https://github.com/ThisIsFineTM/davinci-fork/pull/1), [#2](https://github.com/ThisIsFineTM/davinci-fork/pull/2), [#3](https://github.com/ThisIsFineTM/davinci-fork/pull/3), [#4](https://github.com/ThisIsFineTM/davinci-fork/pull/4), [#5](https://github.com/ThisIsFineTM/davinci-fork/pull/5), [#6](https://github.com/ThisIsFineTM/davinci-fork/pull/6), [#7](https://github.com/ThisIsFineTM/davinci-fork/pull/7), [#8](https://github.com/ThisIsFineTM/davinci-fork/pull/8), [#9](https://github.com/ThisIsFineTM/davinci-fork/pull/9), [#10](https://github.com/ThisIsFineTM/davinci-fork/pull/10), [#11](https://github.com/ThisIsFineTM/davinci-fork/pull/11), [#12](https://github.com/ThisIsFineTM/davinci-fork/pull/12), [#13](https://github.com/ThisIsFineTM/davinci-fork/pull/13), [#14](https://github.com/ThisIsFineTM/davinci-fork/pull/14) |
| [Widen by dv_tests, then cover what the tests miss](widen-by-tests.md) | draft | none yet | [#13](https://github.com/ThisIsFineTM/davinci-fork/pull/13) (merged), [#14](https://github.com/ThisIsFineTM/davinci-fork/pull/14) (rulings R1, R12, R15) |

## Conventions

- Name a plan for its outcome, in lowercase with hyphens: `value-type.md`.
- Every plan is written and run in poteto-mode, as required by [AGENTS.md](../AGENTS.md).
- Start each plan with `Status:` (draft, active, done or dropped), `Mode: poteto-mode`, `Issues:` and `PRs:`.
- Name the poteto-mode playbook for each step. A plan spanning several PRs follows its Multi-phase plan playbook,
  and execution starts on the owner's go.
- Link issues and PRs by full URL, as `[#12](...)`. Write `none yet` where there is none.
- When an issue or PR is opened or closed, update the plan and the table above in the same change.
- A finished plan stays here, marked `done`.
