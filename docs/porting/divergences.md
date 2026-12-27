# C bugs and divergences

C bugs found during the port, and deliberate differences from C behavior.

## Fixed in C

| Bug | Fix |
|-----|-----|
| `iom_NBYTESI` sized float as 5 bytes: ISIS float suffix planes read back wrong, and raw, ISIS, VICAR and ENVI writers wrote 5 bytes per float. Files written with float data before the fix may not read correctly (not checked). | [#2](https://github.com/ThisIsFineTM/davinci-fork/pull/2) |

## Found, awaiting a ruling

| Behavior | Notes |
|----------|-------|
| `write_isis` writes double suffix planes as 8-byte items under `SUFFIX_BYTES = 4` | Reject, narrow to float, or support 8 bytes? |
| `write_isis_planes` (`c/dvio_isis.c`) has no BIL branch | Suffix round trips in BIL gave no result |
