# C bugs and divergences

C bugs found during the port, and deliberate differences from C behavior.

## Fixed in C

| Bug | Fix |
|-----|-----|
| `iom_NBYTESI` sized float as 5 bytes: ISIS float suffix planes read back wrong, and raw, ISIS, VICAR and ENVI writers wrote 5 bytes per float. Old files: see below. | [#2](https://github.com/ThisIsFineTM/davinci-fork/pull/2) |
| `pp_math`, `pp_compare` and `compare_vars` took the larger format, so float with long computed in long: `float(1.7)+long(2)` gave 3, and `float(2.7)==long(2)` gave 1. Now float with long, in either order, computes in double. Other promotions are unchanged. | [#8](https://github.com/ThisIsFineTM/davinci-fork/pull/8) |

## Float files written before the fix

The values are correct 4-byte floats, followed by junk read past the end of the writer's buffer, which may include
leftover program memory. Tested with 3x4x5 float images written by the old build:

| File | With the fixed build |
|------|----------------------|
| VICAR, ENVI | Read correctly. The VICAR `RECSIZE` is still wrong, so other tools may misread it (not tested). |
| Raw | Data intact at the start, with extra trailing bytes. |
| ISIS suffix planes | Read correctly; only the old reader was wrong. |
| ISIS core | Unreadable until the label's `CORE_ITEM_BYTES = 5` is changed to `4`. |

No data file in this repo, LFS files included, was found with 5-byte floats.

## C parser: limits and crashes

Found while porting the thin slice (`rust/crates/davinci-lang`). Each row was run on the C binary built from
`c/` with `c/build.sh`. Not fixed in C yet; no C fix PR is filed.

| Input | C | Rust (this port) |
|-------|---|------------------|
| `x=` then 200 or 300 nested `(` `)` around `1` | Prints nothing, and the statement is lost, on every run | Computes `1` up to 500 levels (`MAX_NESTING`) |
| `x=` then 600 to 4000 nested `(` `)` | Parse error; the message after it changes from run to run | Refused as not ported (exit 125) past 500 levels |
| `x=a=a=` ... `1` with 300 `a=` | Parse error (long caret) | Computes `1` |
| `if (1)` repeated n times, then `exit(6);` and `exit(7);` | Exit 6 for n up to 45; exit 7 for n from 49 to 70; no exit (status 0) from n = 80 | Exit 6 for every n tested: 10 to 100, and 400 |
| `x=1+1+` ... with 15000 or 20000 terms | Segmentation fault (exit 139). 10000 terms runs | Runs up to 10000 operators per statement (`MAX_OPERATORS`); refused beyond |
| 300 nested `f(` ... `)` calls | Aborts (exit 134) | Refused as not ported (exit 125) past the nesting limit |

Where C fails or gives a result that differs run to run, the port has no C output to match. It refuses
the input (exit 125, "not ported") or computes the value, as above. `rust/crates/davinci/tests/cli.rs`
pins the refusals.

## Found, awaiting a ruling

| Behavior | Notes |
|----------|-------|
| `write_isis` writes double suffix planes as 8-byte items under `SUFFIX_BYTES = 4` | Reject, narrow to float, or support 8 bytes? |
| `write_isis_planes` (`c/dvio_isis.c`) has no BIL branch | Suffix round trips in BIL gave no result |

## C parser bugs (documented, not fixed)

Each entry was reproduced on the C binary, built from a copy of `c/` with `c/build.sh`. Run each script with
`davinci -q -f script.dv`. "Rust" is `davinci-lang` as built from `port-thin-slice` after the review fixes (`a1ce7ef`); the
`davinci` binary on `davinci-rs` still prints "the Rust rewrite is not implemented yet", so it cannot be compared.
Nothing here is fixed. Line numbers are the C file and line on `davinci-rs`.

### 1. A token after `if` without `else` is lost

The `if` cannot run until the parser sees the next token, and that token is consumed, not kept. The script
below loses the `)`:

```
if (1) a=1
)
q=2
```

- C prints `1`, `2`. No parse error.
- Expected: the `)` is a parse error, as in the control `a=1` / `)` / `q=2`, which prints `1`, a parse error (C
  says line 1 here; see entry 2), then `2`.
- Other lost tokens, same cause (C output):
  - `if (1) a=1` / `q=2`: `1`, then a parse error with the caret at column 2; `q` is lost. Expected `1`, `2`.
  - `if (1) a=1` / `5` / `q=2`: `1`, `2`. `5` is lost. Expected `1`, `5`, `2`.
  - `if (1) a=1` / `+ 2` / `q=2`: `1`, `2`, `2`. `+` is lost. Expected as the control (`1`, parse error, `2`).
  - `if (1) a=1` as the last line of the file: prints nothing. Expected `1`. Adding one empty line prints `1`.
- Not affected: `if (1) a=1;` then `q=2` prints `1`, `2`. The lost token is the newline. `if (0) a=1` / `else q=2`
  prints `2`.
- Rust (`a1ce7ef`): same output for every case above.
- Cause, confirmed by reading and by the outputs:
  - `c/parser.y:94-97`: the `if` rule needs a lookahead to choose `ELSE`.
  - `c/main.c:637-646`: each line is its own lex buffer. `yylex()` returns 0 at the end of the line, and that 0
    is not passed to `yyparse`, so the `if` waits for the next token.
  - `c/parser.c:694`: `yyparse` takes the token as a parameter. The accept action (`c/parser.y:41`,
    `c/parser.c:964`) returns 1 (`c/parser.c:1640-1641`) with that token unused, so it is lost. `c/main.c:646-651`
    evaluates the `if` on that return.
  - The bison state table was not inspected.

### 2. File-mode error line numbers are one less than the physical line

```
a=1
b=2
)
```

- C with `-f`: `*** ^ parse error, line 2`. The `)` is on line 3.
- The same lines typed at the prompt give `line 3`.
- Expected: line 3.
- Cause, confirmed by reading and by both outputs: `-f` goes through `push_input_file` (`c/main.c:267-269`) and
  `process_streams` (`c/main.c:573`). `process_streams` increments `pp_line` after `parse_buffer`
  (`c/main.c:610-612`). The prompt loop increments it before (`c/main.c:563`).
- Rust (`a1ce7ef`): `line 2`, the same as C.

### 3. A continuation line adds to the line number twice

```
c=1 \
  \
  + )
```

- C: `parse error, line 4`. The `)` is on physical line 3. Expected: line 3.
- Cause, confirmed by reading: `c/lexer.l:121-122` does `pp_line++` on `"\\\n"`, and `c/main.c:612` does it again
  for each line read by `process_streams`. Each continuation line therefore adds 2. With entry 2, 3 - 1 + 2 = 4.
- Rust (`a1ce7ef`): `line 4`.

### 4. The caret counts from the start of the statement, not from the line

```
a = 3 /* x
y */ )
q=1
```

- C: `***` then 17 spaces, then `^`. The `)` is the sixth character of line 2.
- Control: `a=1` / `   )` puts the caret by column of its own line (4).
- Expected: the caret placed by column in the line that holds the error (6 here).
- The continuation script in entry 3 gives caret 15; its `)` is the fifth character of line 3.
- Cause, confirmed by reading: `c/lexer.l:17` (`YY_USER_ACTION`) adds every match to `pp_count`, including comment
  text and continuations. `pp_count` is reset only on a `'\n'` separator (`c/parser.y:110`) and in the prompt loop
  (`c/main.c:564`). The `-f` path never resets it (`c/main.c:599-616`).
- Rust (`a1ce7ef`): caret 17 for the comment script, and 15 for the continuation script. Same as C.

### 5. `x=exit(1)(2)` crashes

```
x=exit(1)(2)
```

- C: segmentation fault, exit status 139. `x=sin(1)(2)` crashes the same way. `x=exit(1)` alone exits with
  status 1, so the call itself works.
- Expected: an error message, not a crash.
- Cause, confirmed by gdb: the backtrace runs `pp.c:725` (`V_NAME(function)[0]`), `p.c:336`
  (`pp_func(left, p1)`), `p.c:458`, `p.c:172`, `main.c:651`. The callee is the unevaluated call node `exit(1)`,
  and its `name` is NULL. The grammar allows it: `c/parser.y:270` takes any `postfix_expr` on the left of `(`.
- Rust (`a1ce7ef`): `parse error, line 0`, exit status 0. No crash.

## C parser questions (not decided)

These may be intended. Each is listed for the owner to rule on; none is a bug entry above.

1. **Names read when the operation runs.** `a=1` / `b=a-(a=5)` / `b`. C prints `1`, `0`, `0`: the left `a` is
   read after the right side has set `a=5`. Rust (`a1ce7ef`) prints `1`, `0`, `0`, the same as C.
2. **Unset name in `if` takes the then-branch.** `if (u) q=7; else q=8;` / `q`. C prints `7`, `7`. Rust (`a1ce7ef`)
   prints `7`, `7`, the same as C.
3. **Endless loop.** `while (1) 1` prints nothing and never ends (C killed by a 5-second timeout, exit status 124).
   `i=0` / `while (i<3) i++` / `i` works in C and prints `0`, `3`. Rust (`a1ce7ef`): `not ported: while statement`,
   exit status 125.
4. **Deep nesting.** The script is `x=` then N `(`, then `1`, then N `)`, then a newline and `y=2`.
   - C prints `1`, `2` for N = 100, 150, 180, 190, 400, 500.
   - C prints nothing for N = 200, 250, 300. The `y=2` line is lost too, with no message.
   - C reports a parse error for N = 520, 600, 800, 1000, 1200. So the parse error starts between 500 and 520
     pairs, not near 1000.
   - Whether `2` prints after that error changes between runs: at 600 it printed in 5 of 5 runs; at 1200 in 1 of 5.
     That suggests reads of uninitialized state (hypothesis, not checked).
   - Rust (`a1ce7ef`): `1`, `2` for N = 100, 150, 180, 190, 200, 250, 300, 400 and 500. At 200, 250 and 300 C
     prints nothing, and Rust prints `1`, `2`. For N = 520 and above Rust refuses the statement (`not ported`,
     exit status 125) and prints only `2`.
   - Cause not traced.
5. **Long chained assignment.** `v0=v1=...=vN=1` then `v0`, where N is the number of `=` signs. C prints `1`, `1`
   for N up to 98. At 99 it prints `Unable to find variable: v0` and `1`. At 200 it reports a parse error at line 0.
   Rust (`a1ce7ef`) prints `1`, `1` at 200.
   - Cause not traced.
