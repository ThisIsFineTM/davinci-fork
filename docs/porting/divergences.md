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

## Found, awaiting a ruling

| Behavior | Notes |
|----------|-------|
| `write_isis` writes double suffix planes as 8-byte items under `SUFFIX_BYTES = 4` | Reject, narrow to float, or support 8 bytes? |
| `write_isis_planes` (`c/dvio_isis.c`) has no BIL branch | Suffix round trips in BIL gave no result |
