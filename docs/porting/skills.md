# Skill ratings for the C-to-Rust port

Assessed 2026-12-26 by Haiku subagents. The defaults in [AGENTS.md](../../AGENTS.md) override these rows where they differ:

- **Code review:** `mattpocock-skills:code-review` per unit (works before a PR exists); the built-in `code-review` for PRs.
- **TDD:** `mattpocock-skills:tdd`, not `tdd:tdd` (two groups each rated one of them core).
- **`rust-anything`:** self-contained numeric kernels only, not the primary port loop.

Ratings rest on skill text, not on trial runs. Some are judged from the description alone (marked in the last table).
Several `pstack` skills name Cursor-only agent types or models that this environment lacks.

## rust-anything

| name | verdict | porting moment | caveat |
|---|---|---|---|
| rust-anything (skill and MCP server) | SITUATIONAL | numeric leaf kernels | Unit is a `.c` file; `Var *`, variadics, allocated returns and printing functions stay in C. Globals are not detected: on a toy stateful function, a port that ignored the state passed `diff` 59/59. `analyze` on a copy of `c/` found 190 of 2,792 exports bridgeable (vendored code included). |

## Principles

| name | verdict | concrete porting moment | caveat or conflict |
|---|---|---|---|
| principle-prove-it-works | CORE | Every port unit: run the same dv_tests script through the C binary and the Rust binary, diff stdout/files, read the actual values. Script the diff as a rerunnable check. | Oracle is the C binary, not a hand-written expected value. Keep the script's output visible. |
| principle-sequence-verifiable-units | CORE | Port one builtin or module per unit. Each unit ends green on its dv_tests subset before the next starts. Commit order: failing test, then port. | Units must be sized by C function or file, so a reviewer can map each unit back to C. |
| principle-build-the-lever | CORE | Build the parity harness first (run both binaries, diff, report). Build a generator or codemod for repetitive builtin registration and the 350k-line mechanical parts. Subagents follow a recipe file they cannot edit. | Keep tools small: no framework. The harness reads c/ but never writes to it. |
| principle-foundational-thinking | CORE | Before any Rust logic: define the value model (scalar, array, shape, string, cell or struct types, reference semantics) against how C uses them. Scaffold the harness and shared types before features. | Concurrency question applies only if the port adds threads. Check whether the C interpreter is single-threaded before using it as a driver. |
| principle-guard-the-context-window | CORE | Reading c/ (about 350k lines). Route each C file or function to a subagent with a size cap. Keep only summaries in the main thread. | The SKILL.md body is thin: two bullets and no "Pattern" continuation. Lean on the other rules for procedure. |
| principle-fix-root-causes | CORE | Each Rust/C output divergence: trace to the first wrong decision in Rust, not the place it prints. Fix the pattern across all sites. | When the C reference is the one that is wrong, the port must record the divergence and keep parity unless the owner decides otherwise. Do not edit c/. "Guards are hiding bugs" should not strip faithful C checks that define error output. |
| principle-model-the-domain | CORE | C type-tag switches and union dispatch become Rust enums with exhaustive match. Replace per-type if/else chains with one data model. | Do not over-abstract. Where C dispatch is a flat switch, port it flat. |
| principle-boundary-discipline | SITUATIONAL | Parsing CLI args, script files, HDF input, and any FFI or external library call, at the edge of the port. Keep the interpreter core pure. | "No re-validation inside" must not remove checks that produce C-matching error messages. The error text is part of the contract. |
| principle-explain-the-number | SITUATIONAL | Any Rust-vs-C speed claim, and any dv_tests pass rate reported as progress. Record run count, spread, and limiter with the number. | Only needed if performance is a goal. The request does not say it is. |
| principle-test-behavior-not-implementation | SITUATIONAL | Rust unit tests for parsers and value ops. Assert on interpreter output, not private helpers. | dv_tests are already behavior tests. Do not delete or rewrite them as "implementation tests": they are shared with C. |
| principle-type-system-discipline | SITUATIONAL | Brand dimension, index, and count types so they cannot be mixed. Parse HDF and config data into typed models once. | Brand types should not change any language-visible result. |
| principle-minimize-reader-load | SITUATIONAL | Review Rust module layering. Keep wrappers that map one-to-one onto C functions, so each Rust fn stays traceable to its C source. | Collapsing one-caller wrappers can remove the very function a reviewer maps to C. Conflicts with traceability. |
| principle-separate-before-serializing-shared-state | SITUATIONAL | Parallel subagents porting different modules. Give each its own file or directory. Never let workers share a progress file. | Relevant only to orchestration and to any threading the port adds. |
| principle-encode-lessons-in-structure | SITUATIONAL | When AGENTS.md repeats a rule (for example "never edit c/", "keep dv_tests shared"), turn it into a CI check or lint. | Corollary says the instruction is the symptom. Some rules can only be prose: keep those prominent with an example. |
| principle-never-block-on-the-human | SITUATIONAL | Mechanical, reversible port work (adding a unit, fixing a harness, writing a test): proceed. | Semantic divergence from C and any owner decision (behavior change, deleting c/) must be surfaced, not decided silently. "A wrong decision costs less than blocking" is false for a parity port. |
| principle-attack-the-premise | SITUATIONAL | Two or more fixes for one dv_tests failure fail the same gate. Write the shared premise down and test it, for example "the Rust array indexing is 1-based like C". | Low frequency. Useful only in the debugging loop. |
| principle-exhaust-the-design-space | SITUATIONAL | A novel architecture choice with no C precedent: for example how C refcounting or GC maps to Rust ownership, or how iomedley or HDF bindings map. Build 2-3 throwaway prototypes, compare, then commit one. | Prototypes must live outside rust/ production code. Body is one sentence and looks truncated, so it gives little procedure. |
| principle-make-operations-idempotent | SITUATIONAL | Golden-output generation and any harness step that writes files: rerunnable, temp-then-rename writes, stale-lock recognition. | Does not apply to the interpreter's own semantics. |
| principle-laziness-protocol | SITUATIONAL | Keep Rust diffs small and deletion-biased in the skeleton and per-unit ports. | "Minimize the diff" and "consolidate" can fight mirroring C structure for side-by-side review. Shape should follow C for traceability. |
| principle-subtract-before-you-add | SITUATIONAL | Remove dead stubs and placeholder code in rust/ before adding a unit. | Must never remove C code or C dead code, because c/ is the reference. "Design for observed usage" must not mean covering only what dv_tests exercise: the port needs full builtin coverage. |
| principle-outcome-oriented-execution | SKIP | none | Its core rule is to accept intermediate breakage and drop compatibility code. That conflicts with keeping c/ runnable and dv_tests green per unit. |
| principle-experience-first | SKIP | none | Targets user delight and feature scope. The port scope is fixed by C behavior parity. "Ship fewer features" conflicts with full language coverage. |
| principle-migrate-callers-then-delete-legacy-apis | SKIP | none | Says delete old APIs and tests in the same wave. Wrong here: c/ is the reference and dv_tests are shared with C. Deleting either breaks the oracle. |
| principle-redesign-from-first-principles | SKIP | none | "Redesign as if from scratch" discards the C behavior that defines the port. Only a Rust-internal decision where C has no contract, such as memory ownership, could use it, and then only as a prototype. |

## Workflow

| name | verdict | porting moment it applies | caveat |
|---|---|---|---|
| why | CORE | Before porting a C routine whose behavior looks odd or buggy (for example the HDF single-line string SEGV fix, commit 829bc6e). Read the record to learn whether a quirk is intended before the Rust port copies or drops it. | Answers from commit and PR history only. Needs `gh` for PR discussion. Thin history gets said outright. Read-only, cheap. |
| how | CORE | Before each unit is ported: explain the C subsystem (parser, evaluator, array storage, I/O) and answer placement questions such as which Rust module owns a function. | Its explain step spawns one readonly subagent with Cursor-only parameters (`generalPurpose`, `readonly`). Map to `general-purpose` or `Explore`. One agent, cheap. |
| architect | CORE | Before the Rust value and array types, heap and ownership of interpreter state, and module boundaries. The C-to-Rust ownership mapping is the one-way door. | Sketching alone is enough for one unit. A contested design routes to `arena`, which costs N candidates plus a judge. |
| tdd | CORE | Each time the Rust build diverges from c/ on a dv_tests script. The script and its expected output are the cheap executable target, so the failing case comes first. | Applies per divergence only, not as a blanket rule for the whole port. |
| correct | CORE | When one porting mistake repeats (1-based vs 0-based indexing, missing-value or NaN handling, C integer-overflow semantics dropped). Encode it as a type, lint, or test, and keep the rule table in AGENTS.md. | A lint that scans the whole repo needs a per-class exception list with expiry dates. Run it per class, not as one sweep. |
| blast-radius | CORE | Before merging a change to a shared Rust type or helper that many ported builtins call. Prove the one fact that makes it safe by running the real code. | The writeup alone fails its own rules. Each proven fact costs one script. Wide changes route to `arena`. |
| reflect | SITUATIONAL | At the end of a session where agents repeated mistakes, to route the lessons to skill text. | Overlaps `correct`: use `correct` for repo rules and checks, `reflect` only for skill files. Writes to `~/.cursor/skills`, and waits for approval before any edit. |
| figure-it-out | SITUATIONAL | Port parts with no narrower playbook: the dv_tests parity harness, the cutover plan. | Overlaps `rust-anything` for the port itself. Phase D needs `show-me-your-work`. Leans on `poteto-mode`, which the model cannot invoke itself. |
| arena | SITUATIONAL | One-way-door choices: array storage layout, interpreter dispatch (tree-walk vs bytecode), value representation. | Three candidate subagents plus a cross-vendor judge. Pins a Gemini seat that this environment does not list. Costly. |
| swarm | SITUATIONAL | Parallel dv_tests coverage across C subsystems, or racing two Rust versions of one builtin. | Fan-out. Pins cloud environment and Cursor-only subagent types. Each worker needs its own worktree. |
| interrogate | SITUATIONAL | At each milestone: adversaries try to break the Rust port against c/ with runs. Only divergences proven by a run survive. | Multi-model fan-out, expensive. Pins a Gemini reviewer. Reports only, applies no fixes. |
| benchmark-checklist | SITUATIONAL | Any Rust-vs-C speed claim on a hot path such as the interpreter loop or array kernels. | Both sides must be release-built and tuned, with alternating runs. Each run is cheap, but a large dataset makes the set slow. |
| no-prose | SITUATIONAL | Writing AGENTS.md now: run steps 1 and 2 only (delete prose that restates code, convert enforceable rules to checks). | Skip step 3, the blinded ablation: three conditions by three replicates plus a cross-vendor judge. Its referenced eval playbook is missing from the synced copy. |
| unslop | SITUATIONAL | Final prose pass over AGENTS.md and porting docs. | Rule 13 bans dashes and parentheses. Check the repo's existing docs before applying it to docs the repo already writes. |
| technical-writing | SITUATIONAL | Porting notes, README, PR bodies. | Diataxis: one mode per document. Cites `unslop`. |
| create-verification-skill | SITUATIONAL | Only where dv_tests cannot cover the REPL or plot output, which needs a PTY driver. | `disable-model-invocation: true`: the user has to type it. dv_tests already serves as the harness for most cases. |
| create-formal-verification-skill | SITUATIONAL | Unsafe Rust in the port: raw-pointer array storage, reference counting, manual memory. | Needs a verifier that runs on Rust, such as Miri or Kani. The skill chooses the tool per language. Generates a skill that must then be run once. |
| maintain-formal-verification-skill | SKIP | Nothing to maintain until `create-formal-verification-skill` has run. Revisit then. | Requires a generated formal skill. |
| maintain-verification-skill | SKIP | Its live pass assumes a user-facing app with a feature map. | davinci is a CLI, so the value is low. Needs a generated verify skill first. |
| recall | SITUATIONAL | Resuming the port across sessions after context loss. | Reads `~/.cursor/projects` transcripts. Claude Code transcripts live elsewhere, so it can miss prior work. |
| ketchup | SITUATIONAL | Catching the user up after a long unattended port run. | Read-only. Calls `/visualize`, which may not exist here. |
| ketchup-video | SKIP | No gain over `ketchup` for this work. | Renders a video outside the repo. Costly. |
| teach | SITUATIONAL | Onboarding a new contributor to one C subsystem before they port it. | Runs `how` and `why`. Its image-generation step may be unavailable here. |
| show-me-your-work | SITUATIONAL | Audit trail for multi-day unattended port runs: one row per decision in `decisions.tsv`, kept out of git by default. | `disable-model-invocation: true`: the user has to type it. Its script and template are present. |
| sharpen | SKIP | Rewriting briefs for workers. | The agent writes the briefs itself. Marginal. |
| in-your-own-words | SKIP | Restating the goal at unit start. | Trivial. `interrogate` already calls it. |
| bro | SKIP | No porting moment. | Restates the last message. |
| reframe | SKIP | Vocabulary lessons with web citations. | The C source and history already answer the port's naming questions. |
| no-comments | SKIP | Review of a finished Rust diff, later. | Spawns `comment-sicko`, which is not an agent type here. Revisit at review time. |
| automate-me | SKIP | Not repo guidance. | Builds a personal `-mode` skill from Cursor transcripts. |
| setup-pstack | SKIP | Not used in Claude Code. | Writes `~/.cursor/rules/pstack-models.mdc`, a Cursor config. Changes persistent configuration. |
| poteto-mode | SKIP | Personal Cursor style, not repo policy. | `disable-model-invocation: true`. Playbooks and `worker.md` are missing from the synced copy. Other skills cite its principles. |
| poteto-help | SKIP | Routing help for the pstack plugin. | `disable-model-invocation: true`. Cursor install guidance. |

## Engineering, mattpocock and atlas

| name | verdict | porting moment it applies | caveat |
|---|---|---|---|
| mattpocock:diagnosing-bugs | CORE | Any C-vs-Rust output mismatch on a dv_tests script. Use its differential loop (#9): run the same script through c/ and rust/, diff stdout. Phase 1 needs one red-capable command shown before any hypothesis. | Loop must be run and shown. Redact env-only creds. Points at scripts/hitl-loop.template.sh, which is not in the repo. |
| mattpocock:tdd | CORE | Porting each builtin or operator slice: add a dv_tests script (the seam) that is red against the Rust stub, then implement to green. | Expected values come from c/ output or a worked example, never recomputed by Rust code (its "tautological" anti-pattern). Seams are confirmed with the user first. Vertical slices, not all tests first. |
| mattpocock:code-review | CORE (default review) | Every port slice before merge: review `<base>...HEAD`. Spec axis = the c/ function being ported plus its dv_tests; Standards axis = AGENTS.md. Works on unpushed local branches. | Give fixed point and spec path explicitly, or it asks for an issue tracker (/setup-matt-pocock-skills). Smell baseline is judgement-only. |
| mattpocock:writing-for-agents | CORE | Writing AGENTS.md now. Each rule stated once; cut anything the environment already says (build commands, dir layout); state rules positively. | Its SKILL-MECHANICS pointer covers skills only. |
| mattpocock:codebase-design | SITUATIONAL | Deciding rust/ crate and module boundaries (array core vs HDF I/O vs interpreter) and where a trait seam goes. | "One adapter = hypothetical seam": no trait until two real implementations exist. Design-time only. |
| mattpocock:domain-modeling | SITUATIONAL | A davinci term is overloaded or contested (array, axis, dimension, missing value), or a decision must be recorded. | GLOSSARY.md is domain terms only: do not put the C-name to Rust-name map there. ADR only when all three hold: hard to reverse, surprising, real trade-off. |
| mattpocock:grilling | SITUATIONAL | Port kickoff: scope and order decisions (which C modules first, what counts as parity). | Round-based Q&A needs the user present; subagents cannot run it. |
| mattpocock:pr | SITUATIONAL | Writing a PR body once a GitHub PR exists. Evidence = before/after dv_tests output. | Needs a GitHub PR. |
| mattpocock:research | SITUATIONAL | Background sourcing of primary-source facts (HDF5 crate behaviour, davinci semantics from c/ docs) into a markdown file. | Writes a repo file; match a notes convention if one appears. |
| mattpocock:prototype | SKIP | Branches are a single HTML logic demo or throwaway UI routes. Neither fits an interpreter port; dv_tests and c/ answer these questions. | n/a |
| mattpocock:wizard | SKIP | Bash walkthroughs for human-only setup (credentials, CI secrets). No such step exists yet. | Revisit if Rust CI needs secrets. |
| atlas:atlas | SITUATIONAL | Orchestrator session for the whole port: recall rulings, journal decisions, queue lanes. | Needs the atlas MCP. atlas injects no rules of its own, so keep its habits out of the repo AGENTS.md. |
| atlas:atlas-agent | SITUATIONAL | Only inside a subagent working one lane: recall lane, journal, handoff. | Subagents load this, not atlas. |
| atlas:orchestrate | SITUATIONAL | Splitting the port into lanes by C module (builder / reviewer / research kinds, caps, handoffs). Fits a 350k-line port. | Needs atlas; merge gate uses gh. Verify subagent claims yourself; never resume past a handoff. |
| code-review:code-review | SITUATIONAL | Only for an open GitHub PR, for its high-signal bug filter. | Needs gh and the GitHub inline-comment MCP; posts comments; skips pre-existing issues. |
| engineering:testing-strategy | SITUATIONAL | Once, for the whole-port test plan (coverage beyond dv_tests). | Generic web test pyramid; the golden-output corpus is the main layer. Per-slice work stays on tdd. |
| engineering:code-review | SKIP | Superseded by mattpocock:code-review. | No fixed point, no spec axis; generic checklist. |
| engineering:debug | SKIP | Superseded by mattpocock:diagnosing-bugs. | No red-capable loop requirement. |
| engineering:architecture | SKIP | Its ADR template has no gate, so it invites an ADR per choice. | Use the domain-modeling gate. |
| engineering:system-design | SKIP | Load estimates, queues, failover: service concerns. | Single-process interpreter; codebase-design covers the module questions. |
| engineering:documentation | SKIP | Generic README and runbook templates. | Revisit for a rust/ README at the end. |
| engineering:deploy-checklist | SKIP | No deploy target. | Revisit at first release. |
| engineering:incident-response | SKIP | No production service. | n/a |
| engineering:standup | SKIP | Needs chat and tracker connectors. | n/a |
| engineering:tech-debt | SKIP | Generic scoring. Port order should follow the C module dependency graph. | n/a |

## Everything else

| name | verdict | porting moment or reason to skip | caveat | basis |
|---|---|---|---|---|
| 100x | SKIP | Router for a fresh brief. The port is an existing ~350k-line codebase with a fixed C reference, not a new app. Its "Finish what was asked", "No rework" and fill rules do not fit a fidelity port. | Needs the external 100x CLI (Node 22, pinned install; the agent must not install it). Creates `.100x/` and branch `100x/<slug>` in the repo. | read |
| 100x-cook | SKIP | Turns one sentence into a product list and builds 10 to 25 asks. The scope here is `c/`, not a product list. | Hours of unattended building. Needs the 100x CLI. | read |
| 100x-wrapup | SKIP | Deadline mode that hides or removes unfinished parts and allows "labelled stubs". A port must fail loudly. A stub silently changes behaviour against `c/`. | Writes `WRAPUP.md` and tags `100x/wrapup`. | read |
| 100x-bakeoff | SKIP | Tests whether 100x helps. Builds nothing. Needs the Cursor SDK. | Many helper runs. | read |
| 100x-solo | SKIP | Same pipeline as 100x with self-challenge in place of a second model. Only matters if no second model is allowed. | Self-review is weaker. Needs the 100x CLI. | read |
| 100x-mockup | SKIP | "Code quality does not count", no judges, ends UNREVIEWED. Directly opposed to a fidelity port. | Spaghetti allowed; nothing is reused. | read |
| 100x-adhd | SITUATIONAL | Shaping one port slice (next C module, what must not break) one question at a time, before any code. Nothing builds until "go". | Writes log rows only if a 100x run exists. | read |
| 100x-continue | SKIP | Resumes only 100x runs from `.100x/STATE.md`. AGENTS.md and atlas handoffs cover multi-session state. | Needs an existing 100x run. | read |
| 100x-report | SKIP | Ranks finished prototype runs and builds a gallery. Nothing to rank in a port. | Needs 100x runs. | read |
| 100x-grind | SKIP | Judge, fix, judge again up to 15 rounds, using 100x run state. `code-review` covers the per-slice loop without it. | Expensive. The "never ask a judge for yes" rule is 100x-specific. | read |
| 100x-setup | SKIP | Chooses model roles for 100x jobs only. | Writes `~/.100x/config.json`. | read |
| 100x-overnight | SKIP | Unattended children each build a brief. A port does not split into independent briefs safely overnight. | Spawns many children; cost; children are other models. | read |
| 100x-judge | SITUATIONAL | Second-model review of a finished Rust slice against `c/`, asking "is it ready, be brutal". Useful for semantic parity before merge. | Needs a 100x run's `.100x/review` folder. Starts another model (cost). `code-review` covers most of it without 100x. | read |
| 100x-status | SKIP | Six-line status of a 100x run. No run here. | Needs a 100x run. | read |
| android-widget-builder | SKIP | Android home-screen widgets for the Claude app. | Loads first for any "widget" request. | read (head) |
| iphone-widget-builder | SKIP | iOS home and lock-screen widgets. | Same as above. | read (head) |
| built-in-browser | SKIP | Browser pane in the desktop app. davinci is a CLI and library with no web UI. | None. | read |
| chrome-browser | SKIP | Browser extension for web tasks. No porting step uses a browser. | None. | read |
| computer-use | SKIP | Desktop control. No porting step needs it. | None. | read |
| consolidate-memory | SKIP | Prunes memory files. Atlas is the project memory here. | Would touch memory files. | description |
| deep-research | SITUATIONAL | Surveying Rust options across many sources, for example HDF5 bindings, arbitrary-precision or FFI tooling, before committing to a crate. | Spawns parallel subagents. Writes `research_notes/` and `reports/` into the working directory, so point it outside the repo. Costly. | read |
| docs | SKIP | Shared editable docs connector. Porting docs live in the repo as markdown. | Not for in-repo docs. | read |
| docx | SKIP | Word files. Porting deliverables are markdown. | Only if a .docx is required. | read |
| explain-usage | SKIP | One-off explanation of token spend. Use `/cost`. | None. | description |
| google-workspace | SKIP | Google Docs, Sheets and Slides. No porting need. | None. | read (head) |
| import-memory | SKIP | Imports memories from another assistant. | None. | read (head) |
| morning | SKIP | Morning-brief HTML page. | None. | read (head) |
| pdf | SKIP | PDF processing. No PDF deliverable. | None. | read |
| pptx | SKIP | Slide decks. No deck deliverable. | None. | read (head) |
| setup-claude | SKIP | One-time guided plugin setup. | None. | description |
| skill-creator | SITUATIONAL | Writing a repo-local skill for the per-slice loop (port unit, differential test, gate) once AGENTS.md has settled. | Creating persistent skill files needs permission. Evals take time. | read (head) |
| xlsx | SKIP | Spreadsheets. A parity matrix in markdown or CSV is enough. | Only if a spreadsheet is required. | read |
| dataviz | SKIP | Charts. Only if a benchmark chart is wanted; text tables suffice for now. | None. | description |
| update-config | SKIP | Edits `settings.json`. Only needed if a hook is wanted (for example `cargo fmt` or `clippy` after edits). | Changing settings needs permission. | description |
| keybindings-help | SKIP | Keyboard shortcuts. | None. | description |
| code-review | CORE | Review each PR diff for correctness per slice. Add the C-reference instruction to AGENTS.md. Use medium or high. | max and ultra start many reviewer subagents. `--comment` posts to the PR. `--fix` edits the tree. | description |
| simplify | SKIP | "Altitude" cleanups restructure code and can erase C-behaviour edges. Revisit only after parity is locked. | Edits code. | description |
| ship | SITUATIONAL | Commit, push, open a PR, then watch it until merged or closed. For landing finished slices. | User must type `/ship`. Pushes. Watches up to 7 days. Claude never merges. | description |
| steward | SITUATIONAL | Watches a PR for conflicts, CI failures and review comments for up to 7 days. | User must type `/steward`. Pushes fixes. | description |
| fewer-permission-prompts | SITUATIONAL | Once: allowlist `cargo`, test and diff commands in `.claude/settings.json` to cut prompts. | Edits project settings. Review the allowlist first. | description |
| claude-approvals | SKIP | `.claude/approvals.yml` GitHub policy. Not in use here. | None. | description |
| loop | SITUATIONAL | Poll CI or a long differential run at an interval. | Recurring; costs turns. | description |
| schedule | SITUATIONAL | A nightly full differential run (Rust against C) as a cloud task. | Creates recurring cloud tasks; needs permission. Cloud agent needs repo access. | description |
| eval-builder | SKIP | Tunes code-review or approvals classifiers on repo history. Only if code-review becomes a gate. | None. | description |
| claude-api | SKIP | Claude API reference. The port contains no LLM calls. | None. | description |
| run | SITUATIONAL | Ad hoc runs of the Rust binary on davinci scripts. The real check is running both binaries on the same input. | Overlaps with the differential harness AGENTS.md should define. | description |
| plugin-authoring | SKIP | Claude UI mods. | None. | description |
| init | SKIP | Writes `CLAUDE.md`. AGENTS.md is being written by hand. | Would conflict with the intended file. | description |
| security-review | SITUATIONAL | Review pending branch changes for memory-safety problems in FFI and `unsafe` blocks. | Branch-level, not per line. Run on unsafe-heavy PRs. | description |
