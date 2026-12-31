# C bugs and divergences

C bugs found during the port, and deliberate differences from C behavior.

## Fixed in C

| Bug | Fix |
|-----|-----|
| `iom_NBYTESI` sized float as 5 bytes: ISIS float suffix planes read back wrong, and raw, ISIS, VICAR and ENVI writers wrote 5 bytes per float. Old files: see below. | [#2](https://github.com/ThisIsFineTM/davinci-fork/pull/2) |
| `pp_math`, `pp_compare` and `compare_vars` took the larger format, so float with long computed in long: `float(1.7)+long(2)` gave 3, and `float(2.7)==long(2)` gave 1. Now float with long, in either order, computes in double. Other promotions are unchanged. | [#8](https://github.com/ThisIsFineTM/davinci-fork/pull/8) |
| Integer `/` of the most negative `int` or `long` by `-1` trapped (SIGFPE, core dump). Now the quotient wraps, as `*` and `-` do. Test `basic/math-op/test-div-overflow`. | [#39](https://github.com/ThisIsFineTM/davinci-fork/pull/39) (`main`), and `c/pp_math.c` in [#40](https://github.com/ThisIsFineTM/davinci-fork/pull/40) (`davinci-rs`). |
| `-f` parse errors gave a line one less than the physical line (`a=1` / `b=2` / `)` gave line 2), and a line after `source()` gave the wrong line. `process_streams` counted each line after parsing it. Now counted before, as the prompt loop does. | [#18](https://github.com/ThisIsFineTM/davinci-fork/pull/18) (`main`), [#19](https://github.com/ThisIsFineTM/davinci-fork/pull/19) (`davinci-rs`). Entry 2 below. |
| `create(1073741824, 1073741824, 16, format=byte)` aborted C with `malloc(): corrupted top size`. `ff_create` computed `x*y*z` in `size_t` with no overflow check: 2^64 wrapped to 0, `calloc(0)` succeeded, and the fill wrote past it. Now the product is checked before allocating, and `create()` reports `create(): dimensions too large: 1073741824x1073741824x16` and returns NULL. A zero dimension still gives an empty array. Tests `basic/array/test-create-size-overflow` and `test-create-zero-dim-large`. The Rust `Shape::element_count` already returns `Overflow` for this triple; whether that is the parity target is still open (`create` is not ported, unit B7). | [#45](https://github.com/ThisIsFineTM/davinci-fork/pull/45) (`main`), [#46](https://github.com/ThisIsFineTM/davinci-fork/pull/46) (`davinci-rs`). |
| `c = long(7); c += "x"` (and `long(7) + "x"`, `"x" + long(7)`) printed a garbage string in place of `7x`. `do_add_strings()` had no `LONG` case, so the buffer it converted from was never written. Now the long is formatted with `%ld`, as `int` is. Tests `basic/string-op/test-add-long-assign` and `test-add-long-binary`. | [#52](https://github.com/ThisIsFineTM/davinci-fork/pull/52) (`main`), `c/string.c` in [#53](https://github.com/ThisIsFineTM/davinci-fork/pull/53) (`davinci-rs`). |
| `a = read_text("no_such_file")` then `string(a)` exited 139. `ff_string()` passed no argument for `%s` in its BYTE-format error, so verbose output read a garbage pointer. Now the error names the function and `string()` returns NULL. Test `basic/misc-func/test-string-read-text-missing`. Open: a failed `read_text()` leaves its variable undefined, not NULL. | [#56](https://github.com/ThisIsFineTM/davinci-fork/pull/56) (`main`), `c/ff.c` in [#57](https://github.com/ThisIsFineTM/davinci-fork/pull/57) (`davinci-rs`). |
| `i=0` / `while(i<3);` segfaulted (exit 139) with no output. `ID_WHILE` tested `V_TYPE(right)` for the FOR special case before checking `right`, so an empty body dereferenced NULL. Now the empty body is an empty statement and the condition is tested each pass, so `while((i+=1)<3);` ends with `i=3`. Test `basic/control-flow/test-while-empty-body`. `if`, `else` and `for` with an empty body never crashed. Rust now runs it the same way. | [#61](https://github.com/ThisIsFineTM/davinci-fork/pull/61) (`main`), `c/p.c` in [#62](https://github.com/ThisIsFineTM/davinci-fork/pull/62) (`davinci-rs`). |
| `fprintf()` with no arguments, or with a file name that is not a string, printed a garbage name in place of `fprintf:` in its error (verbose output only). `printf.c` passed no argument for the `%s`. Now the error names the function. Tests `basic/misc-func/test-fprintf-no-format-string` and `test-fprintf-filename-not-string`. | [#59](https://github.com/ThisIsFineTM/davinci-fork/pull/59) (`main`), `c/` in [#60](https://github.com/ThisIsFineTM/davinci-fork/pull/60) (`davinci-rs`). |
| Printf-style calls with a missing or wrong-typed argument (68 sites, `gcc -Wformat`): `dvio_isis.c` passed no argument for a `%d`; `ff_fncc.c` passed size_t to a `%s` in calloc errors; `ff_unpack.c` `print_data()` (debug only) copied 8 bytes into an `int`. Other sites printed the wrong width for values past `INT_MAX`. Now each argument matches its conversion; the output is unchanged for in-range values. Only the two `printf.c` sites above have tests. The others have none; the PR body gives the reason for each. | [#59](https://github.com/ThisIsFineTM/davinci-fork/pull/59) (`main`), `c/` in [#60](https://github.com/ThisIsFineTM/davinci-fork/pull/60) (`davinci-rs`). |
| A `define` recursing about 2800 deep segfaulted. Now `f(): recursion too deep` once the C stack is nearly used up (check off on Windows and with an unlimited stack). Test `basic/test-ufunc/test-recursion-depth`. | [#80](https://github.com/ThisIsFineTM/davinci-fork/pull/80) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `return(s.b)` of a structure local to a `define` used freed memory (exit 139). Now the element is copied out. Test `basic/test-ufunc/test-return-struct-element`. | [#81](https://github.com/ThisIsFineTM/davinci-fork/pull/81) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `clone("abc",-1,2)` segfaulted. Now `Bad dimension value` for a negative x or y <= 0 on strings and text. Test `basic/string-op/test-clone-negative-count`. | [#82](https://github.com/ThisIsFineTM/davinci-fork/pull/82) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `sum(x, both=1)` aborted on a double free. Now `sum()` ignores `both=`. Test `basic/math-func/test-sum-both`. | [#83](https://github.com/ThisIsFineTM/davinci-fork/pull/83) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `sort()` of a long array segfaulted (no comparator). Test `sort/test-sort-long-asc`. | [#84](https://github.com/ThisIsFineTM/davinci-fork/pull/84) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `sort()` of an object deeper than 1 on all three axes returned zeros. Test `sort/test-sort-3d`. | [#85](https://github.com/ThisIsFineTM/davinci-fork/pull/85) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `delim("a,b",count=1)` with no `delim=` segfaulted. Now `delim(), no delimiter specified`. Test `basic/string-op/test-delim-no-delimiter`. | [#86](https://github.com/ThisIsFineTM/davinci-fork/pull/86) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| A struct literal such as `{b=create(0,0,0), c=1}` segfaulted on the failed element. Test `basic/misc-func/test-struct-null-element`. | [#87](https://github.com/ThisIsFineTM/davinci-fork/pull/87) (`main`), `c/` in the `davinci-rs` cherry-pick. |
| `s.z[1] = 3` with no member `z` (also `q.m[1] = 3` with `q` unset) reported the member and then segfaulted. Now it reports and carries on; nothing is stored. Test `basic/struct/test-index-missing-member`. | `main` https://github.com/ThisIsFineTM/davinci-fork/pull/98 (branch `fix-c-callcrash`), `c/` in the `davinci-rs` cherry-pick. |
| A keyword argument bound to a struct member was left dangling when the function replaced that member or the struct holding it (`malloc(): unaligned tcache chunk detected`). Now a rewritten member keeps its `Var`, so the argument reads the new value; a member that goes away is held by the outermost binding scope, so the argument keeps the value it had. Tests `basic/struct/test-keyword-member-rewrite`, `test-keyword-member-removed`, `test-keyword-member-replaced`. Rust matches the first and last; `removed` needs `$1`, `remove_struct` and struct index assignment, which are not ported. | `main` https://github.com/ThisIsFineTM/davinci-fork/pull/98 (branch `fix-c-callcrash`), `c/` in the `davinci-rs` cherry-pick. |
| `x[2:2]=x` and `t[1]=t` read the source after freeing or overwriting it (`x="abc"`, `x[2:2]=x` left `aa`; `t[1]=t` blanked every row). `set_string` and `set_text` now read a copy. Test `basic/string-op/test-assign-self`. | branch `fix-c-misc` (`main`, https://github.com/ThisIsFineTM/davinci-fork/pull/100), `c/` in the `davinci-rs` cherry-pick. |
| `t[r]=` with a number read garbage, and with a text of fewer rows than the range read past it (`t[1]=text(1)`, `t[1]=text(0)` segfaulted). A number gets `set_string`'s error, a text with no rows gets the row-count error, and a one-row text is used for every row. Test `basic/string-op/test-assign-text-source`. | branch `fix-c-misc` (`main`, https://github.com/ThisIsFineTM/davinci-fork/pull/100), `c/` in the `davinci-rs` cherry-pick. |
| `sprintf()`: a format ending inside a conversion (`%`, `%5`) ran past its end; the format variable was rewritten (`%%` truncated it, escapes were replaced); `%f` with no argument segfaulted; a `*` width or precision of 0 passed no argument. Now `missing format character`, the variable is left alone, a missing value fails quietly as `%d` does, and 0 is passed. Tests `basic/printf/test-percent-end`, `test-format-unchanged`, `test-missing-float`, `test-star-zero`. | branch `fix-c-misc` (`main`, https://github.com/ThisIsFineTM/davinci-fork/pull/100), `c/` in the `davinci-rs` cherry-pick. |
| `%f` of a large double and a `%d` after more than 1024 characters of literal text overflowed `sprintf()`'s buffers (segfault). Now sized from the output. Test `basic/printf/test-long-output`. | branch `fix-c-misc` (`main`, https://github.com/ThisIsFineTM/davinci-fork/pull/100), `c/` in the `davinci-rs` cherry-pick. |
| `$argv[-1]`, `$argv["a"]`, `$argv[unset]` and `$1[2]` segfaulted. Now an error is reported; the index is read as a number of any type. Test `basic/test-ufunc/test-argv-bad-index`. | branch `fix-c-misc` (`main`, https://github.com/ThisIsFineTM/davinci-fork/pull/100), `c/` in the `davinci-rs` cherry-pick. |
| `cat()` of a text and a string along x allocated one byte too few per row (`free(): invalid size`). Test `basic/string-op/test-cat-mixed-text`. | branch `fix-c-misc` (`main`, https://github.com/ThisIsFineTM/davinci-fork/pull/100), `c/` in the `davinci-rs` cherry-pick. |
| `x=text(-1)` reported the error and then made a text of -1 rows (`ff_create_text`). It now gives nothing, so the name keeps its value. Test `basic/string-op/test-text-negative-count` (calls `format()`, not ported, so it stops on Rust; the behavior was compared without it). | [#104](https://github.com/ThisIsFineTM/davinci-fork/pull/104) (`main`), `c/` in the `davinci-rs` cherry-pick. |

## Found, not fixed in C

- A string read with a negative step (`s="abcdef"`, `s[1:3:-1]`) walks off the front of the string (`string_subset`, `c/string.c`) and aborts. Rust refuses.
- `where_text` (`c/ff_text.c`) takes a source that is a text or a number as a string: `t[where(m)]=t` segfaults, `t[where(m)]=5` dies on a division by zero. Rust refuses both.
- `grep` (`c/ff_text.c`) does not check `regcomp`: a pattern it refuses (`"("`, `"[a"`, `"*a"`, `"a{"`, `"^*"`, `"[z-a]"`, `"a{40000}"`) segfaults when the text has a row. Rust prints `grep: invalid regular expression` and goes on.
- `grep` with a back-reference and a repeated group: glibc can miss rows that match (`(){2}\\w\\1` finds nothing). Rust refuses these patterns as not ported, since `fancy-regex` captures differently there.

Rust matches C on the tests of #80, #81, #82, #83, #84, #85, #86 and #87. Rust stops `define` recursion at 2800 calls (`MAX_CALL_DEPTH`). C stops by stack bytes: on the build measured for #80 it fails between 2600 and 2625 calls, so the depth band between them differs.

Rust matches C on the tests of `fix-c-misc` (#100).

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

## Found, awaiting a ruling

| Behavior | Notes |
|----------|-------|
| `write_isis` writes double suffix planes as 8-byte items under `SUFFIX_BYTES = 4` | Reject, narrow to float, or support 8 bytes? |
| `write_isis_planes` (`c/dvio_isis.c`) has no BIL branch | Suffix round trips in BIL gave no result |
| A PGM/PPM file whose plain-text header comment runs to end of file hangs C: `P2\n2 1\n255\n# unterminated` never returns (`get_int` in `c/iomedley/io_pnm.c` loops on EOF). The Rust reader (`pnm.rs`, IO4) ends the comment at EOF and reads the pixels as missing, so both are 255. | Is 255, 255 the fix? A C fix needs a test that fails by timing out. Same loop in `getbit`. |
| A user function with its statements on the `define` line: `define f(x){ y=3; z=4; return(y+z); }` gives `Variable not found` and a parse error. **Fixed in entry 9** (`main` [#28](https://github.com/ThisIsFineTM/davinci-fork/pull/28), `davinci-rs` [#29](https://github.com/ThisIsFineTM/davinci-fork/pull/29)). The block inside a statement on one line, `if (x) { y=3; }`, is ruled: match C (see "Ambiguous behaviors", A). | See entry 9. |

## C parser bugs (fixed entries are marked)

Each entry was reproduced on the C binary, built from a copy of `c/` with `c/build.sh`. Run each script with
`davinci -q -f script.dv`. "Rust" is `davinci-lang` as built from `port-thin-slice` after the review fixes (`a1ce7ef`); the
`davinci` binary on `davinci-rs` still prints "the Rust rewrite is not implemented yet", so it cannot be compared.
Nothing here is fixed. Line numbers are the C file and line on `davinci-rs`.

### 1. A token after `if` without `else` is lost

Fixed in [#15](https://github.com/ThisIsFineTM/davinci-fork/pull/15) (`main`), [#16](https://github.com/ThisIsFineTM/davinci-fork/pull/16) (`davinci-rs`). The same PRs cover an `if` whose action calls `eval()`. An `if` that ends the input is fixed in [#21](https://github.com/ThisIsFineTM/davinci-fork/pull/21) (`main`), [#22](https://github.com/ThisIsFineTM/davinci-fork/pull/22) (`davinci-rs`); see the last bullet below. `eval()` is fixed in [#26](https://github.com/ThisIsFineTM/davinci-fork/pull/26) (`main`) and [#27](https://github.com/ThisIsFineTM/davinci-fork/pull/27) (`davinci-rs`). `eval_buffer` (`c/globals.c`) had its own copy of the token loop, and lost the token as the script below does: `eval("if (1) a=1;b=7")` and `eval("if (1) a=1\nb=7")` each lost `b=7` and gave a parse error. It now runs the loop of `parse_buffer` (`parse_tokens` in `c/main.c`). `eval("if (1) a=1")` runs in C both before and after the fix. The user-function loader (`c/ufunc.c`) keeps its own loop, and is not changed: see "Found, awaiting a ruling". What follows describes the C before the fix.

The `if` cannot run until the parser sees the next token, and that token is consumed, not kept. The script
below loses the `)`:

```
if (1) a=1
)
q=2
```

- C prints `1`, `2`. No parse error.
- Expected: the `)` is a parse error, as in the control `a=1` / `)` / `q=2`, which prints `1`, a parse error (C
  says line 1 before the entry 2 fix and line 2 after it; see entry 2), then `2`.
- Other lost tokens, same cause (C output):
  - `if (1) a=1` / `q=2`: `1`, then a parse error with the caret at column 2; `q` is lost. Expected `1`, `2`.
  - `if (1) a=1` / `5` / `q=2`: `1`, `2`. `5` is lost. Expected `1`, `5`, `2`.
  - `if (1) a=1` / `+ 2` / `q=2`: `1`, `2`, `2`. `+` is lost. Expected as the control (`1`, parse error, `2`).
  - `if (1) a=1` as the last line of the file: prints nothing. Expected `1`. Adding one empty line prints `1`. Fixed
    in [#21](https://github.com/ThisIsFineTM/davinci-fork/pull/21) (`main`) and [#22](https://github.com/ThisIsFineTM/davinci-fork/pull/22) (`davinci-rs`): the input's end
    is read as a newline and then a blank line, for an `if` only. A sourced file that ends in an `if` no longer
    takes the `else` after its `source()` line.
  - Any last line with no newline, not only an `if`, was dropped: `q` printed nothing, `exit(4)` exited 0, and
    `x=1 +` gave no parse error. The same lines with a newline print `Unable to find variable: q`, exit 4, and the
    parse error. Fixed in PR [#24](https://github.com/ThisIsFineTM/davinci-fork/pull/24) (`main`) and PR [#25](https://github.com/ThisIsFineTM/davinci-fork/pull/25) (`davinci-rs`, Rust too): a final line with no newline gets
    one before it is lexed. A line that fills the 1023-byte read buffer is ended by `end_input()`. Rust's `run()`
    does the same. Before the fix, a bare CR at the end was a parse error with no newline, and `Unable to find
    variable: q` with one; now both give the second.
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

### 2. File-mode error line numbers were one less than the physical line

Fixed in C on `main` ([#18](https://github.com/ThisIsFineTM/davinci-fork/pull/18)). Rust ([#19](https://github.com/ThisIsFineTM/davinci-fork/pull/19)) prints the same line
numbers as the fixed C. After the fix, a line after `source()` is numbered from the parent's own line, and a
sourced file from its line 1. What follows describes the C before the fix.

```
a=1
b=2
)
```

- C with `-f`, before the fix: `*** ^ parse error, line 2`. The `)` is on line 3. After the fix: `line 3`.
- The same lines typed at the prompt give `line 3`, before and after the fix.
- Expected: line 3.
- Cause, confirmed by reading and by both outputs: `-f` goes through `push_input_file` (`c/main.c:267-269`) and
  `process_streams` (`c/main.c:573`). `process_streams` increments `pp_line` after `parse_buffer`
  (`c/main.c:610-612`). The prompt loop increments it before (`c/main.c:563`).
- Rust (`a1ce7ef`, before this change): `line 2`, the same as the C before the fix. Rust now prints `line 3`, the same
  as the fixed C.

### 3. A continuation line adds to the line number twice

```
c=1 \
  \
  + )
```

- C before the entry 2 fix: `parse error, line 4`. After it: `parse error, line 5`. The `)` is on physical line 3.
  Expected: line 3. Entry 3 is not fixed, so the fixed C still reports the wrong line.
- Cause, confirmed by reading: `c/lexer.l:121-122` does `pp_line++` on `"\\\n"`, and `c/main.c:612` does it again
  for each line read by `process_streams`. Each continuation line therefore adds 2. Before the entry 2 fix, that
  gives 3 - 1 + 2 = 4. After it, the count is 3 + 2 = 5: each continuation adds one. The prompt loop gives 5 for this
  script, before and after.
- Rust (`a1ce7ef`, before this change): `line 4`. Rust now prints `line 5`, the same as the fixed C.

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

### 6. A long chain of `if` loses statements

```
if (1) if (1) ... if (1) exit(6);
exit(7);
```

The `if (1)` is repeated n times, then `exit(6);` and `exit(7);` follow.

- C: exit 6 for n up to 45; exit 7 for n from 49 to 70, so `exit(6);` is lost; no exit (status 0) from n = 80,
  so both are lost.
- Rust: exit 6 for every n tested: 10 to 100, and 400.
- Expected: exit 6 for every n, as Rust gives.
- Related to entry 1 (the token after `if` without `else`), but the chain length matters here.
- Cause not traced.

### 7. Long sums crash

```
x=1+1+ ... (N terms)
```

- C: with 15000 or 20000 terms, segmentation fault, exit status 139. 10000 terms runs.
- Rust: runs up to 10000 operators per statement (`MAX_OPERATORS`); refused beyond, as not ported.
- Expected: an error message, not a crash.
- Cause not traced.

### 8. Deep nested function calls abort

300 nested `f(` ... `)` calls.

- C: aborts, exit status 134.
- Rust: refused as not ported (exit 125) past the nesting limit.
- Expected: an error message, not an abort.
- Cause not traced.

### 9. A function body that opens on the `define` line fails

```
define w2(x){ y=3; z=4; return(y+z); }
a=w2(x=1)
printf("%d\n", a)
```

- C before the fix: `Variable not found`, then a parse error on line 2; `a` is 0.
- Expected: the same as the body with one statement per line (`{` alone, `y=3`, `z=4`, `return(y+z)`, `}`), which
  prints 7.
- Cause: the parser reads `{ y=3` as the start of a constructor `{ args }` and errors at the `;`. The body loop in
  `c/ufunc.c` (`load_function`) then drops the rest of that line. A body that spans lines works, because the `{`
  is followed by a newline.
- Fix: `split_define_line_body` gives the body the line breaks it would have had, after the opening `{` and before
  the closing `}`, where text shares their line. `{}` keeps its constructor meaning and gets no breaks.
- Fixed in [#28](https://github.com/ThisIsFineTM/davinci-fork/pull/28) (`main`), [#29](https://github.com/ThisIsFineTM/davinci-fork/pull/29) (`davinci-rs`). Tests:
  `basic/test-ufunc/test-define-line-body`, `test-define-line-body-no-separator`, `test-define-line-body-two-lines`,
  `test-define-line-body-space-before-brace`.
- A block inside a statement on one line, `if (x) { y=3; }`, fails at top level and in a body. Over lines
  (`if (x) {` / `y=3;` / `}`) it works. Ruled 2026-12-27: match C, so the one-line form stays a parse error. See
  "Ambiguous behaviors", A.
- `{}` is not split. Ruled 2026-12-27: match C. See "Ambiguous behaviors", B.

Where C fails, or gives a result that differs from run to run, the port has no C output to match. It refuses
the input (exit 125, "not ported") or computes the value, as entries 6 to 8 and the questions below say.
`rust/crates/davinci/tests/cli.rs` pins the refusals.

### 10. A `}` in a string or comment ends a function body early

```
define s1(x){
 s=";}"
 return(s)
}
```

- C before the fix: the saved body is `define s1(x){ s=";` and the call fails to parse. The same is true for `#`
  comments that hold a brace, `y=3 # } ends nothing`.
- Cause: the define lexer read a body with `<ufunc>[^{}]*`, which runs to the next brace whatever it is inside.
- Fix: the lexer matches quotes, `#` and `/` on their own, so the string, comment and block-comment rules see the
  whole token. `c/lexer.c` is regenerated from `c/lexer.l` with flex 2.6.4.
- Fixed in [#30](https://github.com/ThisIsFineTM/davinci-fork/pull/30) (`main`), [#31](https://github.com/ThisIsFineTM/davinci-fork/pull/31) (`davinci-rs`). Tests:
  `basic/test-ufunc/test-define-body-string-brace`, `test-define-body-comment-brace`.

## Ambiguous behaviors (ruled: match C)

Owner ruling, 2026-12-27: where C's behavior is ambiguous, Rust matches C, and the ambiguity is written down here.
C is not changed for these. Each script was run as `davinci -q -f script`, on the C oracle built from
`origin/davinci-rs` (`89c6dc7`) with `c/build.sh`, and on the Rust `davinci` built from the same commit.
"Refused" means Rust exits 125 with `not ported: ...`, so Rust gives no answer to match yet.

### A. A block on one line: `if (x) { y=3; }`

Each script ends with `y`, which shows whether `y` was set.

| Script | C (observed) | Rust (observed) |
|--------|--------------|-----------------|
| `if (1) { y=3; }` | Parse error, printed twice. `Unable to find variable: y`. Exit 0. | Same. Matches. |
| `if (1) { y=3 }` (no `;`) | No parse error. Prints `struct, 1 elements` and `y: 3`. `y` stays unset. Exit 0. | Same (W19). |
| `if (1) {` / ` y=3; }` (split after `{`) | Runs. Prints `3`. Exit 0. | Same (W11). |
| `if (1) { y=3; } else { y=4; }` | Parse error, printed three times. Exit 0. | Same. Matches. |
| `for (i=0;i<1;i++) { y=3; }` | Parse error, printed twice. | Same as C for the parse errors (W13). |
| In a body, one line: `define g(x){ if (x) { y=3; } return(y) }` | Parse errors on the body's line, then the call returns a 4x3x2 float array, not 3. | Refused: `not ported: define statement`. |
| In a body, split after `{`: `if (x) {` / ` y=3; }` | Runs. Prints `3`. | Refused: `not ported: define statement`. |

Why it is ambiguous: `{ y=3` on one line starts a struct constructor `'{' args '}'` (`c/parser.y`), which then fails at
the `;`. A `{` that ends its line is read as a compound statement instead. Which reading wins depends on the line
break. The cause is not traced further. Ruled: C's result stands.
Rust matches the two parse-error rows. The other rows are refused, so Rust does not print C's result for them yet.

### B. The empty `{}`

| Script | C (observed) | Rust (observed) |
|--------|--------------|-----------------|
| `{}` / `q=2` / `q` | Prints `struct, 0 elements`, then `2` and `2`. Exit 0. | Same (W19). |
| `x={}` / `x` | Prints `struct, 0 elements` twice. | Same (W19). |
| `if (1) {}` | Prints `struct, 0 elements`. | Same (W19). |
| `if (1) {` / `}` | Prints nothing: an empty compound statement. | Same (W11). |
| `define e(x){}`, or `define e(x){` / `}`, or `define e(x){ }`, then `a=e(x=1)` / `a` | Loads `e`. Prints two 4x3x2 float arrays (from `a=e(x=1)` and from `a`), not a struct and not 0. Five runs of `define e(x){}` and of the split layout gave the same stdout. | Refused: `not ported: define statement`. |

Why it is ambiguous: `{}` can be an empty struct constructor (C reads `{}` on one line as one, as `x={}` shows) or an
empty compound statement (C reads `{` then a line break then `}` that way). An empty function body is neither: it
returns an array. Where that array comes from is not traced. Ruled: C's result stands. Rust refuses every form.

### C. `-f` on a missing file

| Script | C (observed) | Rust (observed) |
|--------|--------------|-----------------|
| `davinci -q -f missing.dv` | stdout empty. stderr `error: Could not source file: missing.dv`. Exit 0. Standard input is not read. | Same. |
| `davinci -f missing.dv` (no `-q`) | Same as above. | Same as above. |

Why it is ambiguous: C reports the error on stderr but exits 0, so a caller that checks the status cannot see the
failure. Ruled: match C. Not ported: C's `DV_SCRIPT_FILES` search for the name, and running several `-f` files (Rust
takes the last one).

Pinned in `rust/crates/davinci/tests/cli.rs`: row 1 of A (`a_block_on_one_line_at_top_level_is_a_parse_error`) and C
(`a_missing_script_file_is_reported_and_exits_zero`). Rows A 2 to 7 and all of B are not pinned: Rust does not match C
there.

### D. `-`, `*` and `/` on strings

| Script | C (observed) | Rust (observed) |
|--------|--------------|-----------------|
| `a = "ab"*"cd"` / `a` | `0`, type `int`. No message. | Same. |
| `a = "ab"-"cd"`, `a = "ab"/"cd"` | `0`, type `int`. No message. | Same. Before W4, Rust refused `-` and `*` on two strings. |
| `a = "ab"*3`, `a = 3*"ab"`, `a = "ab"/3`, `a = 3/"ab"`, `a = "ab"/0` | Prints `unable to compare strings and non-strings`. The statement is dropped. | Same. |

Why it is ambiguous: C's `pp_math_strings` sends two strings to `compare_strings`, which returns 0 for any operator
that is not a comparison. A string with a non-string falls through to the "unable to compare" message, whatever the
operator. Ruled: match C. The `0` for `"ab"*"cd"` looks like a bug, but it is not a crash or a lost value, so it is
kept. Pinned in `rust/crates/davinci-lang/src/eval/ops.rs` (`strings_under_other_operators_give_zero_or_refuse_mixed_operands`).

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
   - C prints nothing for N = 200, 250, 300, on every run. The `y=2` line is lost too, with no message.
   - C reports a parse error for N = 520, 600, 800, 1000, 1200, and for N from 600 to 4000 (the values tested).
     The message after the error changes from run to run. So the parse error starts between 500 and 520
     pairs, not near 1000.
   - Whether `2` prints after that error changes between runs: at 600 it printed in 5 of 5 runs; at 1200 in 1 of 5.
     That suggests reads of uninitialized state (hypothesis, not checked).
   - Rust (`a1ce7ef`): `1`, `2` for N = 100, 150, 180, 190, 200, 250, 300, 400 and 500. At 200, 250 and 300 C
     prints nothing, and Rust prints `1`, `2`. Rust computes up to 500 pairs (`MAX_NESTING`). For N = 520 and
     above Rust refuses the statement (`not ported`, exit status 125) and prints only `2`.
   - Cause not traced.
5. **Long chained assignment.** `v0=v1=...=vN=1` then `v0`, where N is the number of `=` signs. C prints `1`, `1`
   for N up to 98. At 99 it prints `Unable to find variable: v0` and `1`. At 200 it reports a parse error at line 0.
   Rust (`a1ce7ef`) prints `1`, `1` at 200.
   - The single-name form, `x=a=a=...=1` with 300 `a=`: C reports a parse error with a long caret. Rust
     computes `1`.
   - Cause not traced.

## B3 (port-b3): C bug found, since fixed in [#86](https://github.com/ThisIsFineTM/davinci-fork/pull/86)

- `delim("a,b",count=1)` (no `delim=`) segfaults in C (`c/ff_text.c` `ff_delim`: `strtok` on a NULL delimiter, rc 139).
  Rust printed `not ported: delim without a delimiter (C crashes)` until port-parity8, and now prints the C message `delim(), no delimiter specified`.
  Reproducer: `A=delim("a,b",count=1);` run with `davinci -q -f FILE`.
