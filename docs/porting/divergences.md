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
