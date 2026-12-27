# Value type and array storage

Lane PORT-VAR, `plans/port-to-rust.md` step 2. The design of `davinci-core`'s `Var`, `Array`,
`Structure` and `TextArray`, and the evidence it rests on. Probes ran on the C binary built from
`c/` with `c/build.sh`, in a scratch copy. Nothing here was taken from the Rust code.

## 1. C `Var` and its fields

`struct _var` is `c/parser.h:141-157`. One `type` tag selects which union member is live; reading
any other member is undefined behavior in C.

| C | Lines | What it holds | Who uses it | Rust |
|---|-------|---------------|-------------|------|
| `type` | 142 | `ID_*` tag (`c/parser.h:197-278`) | everywhere | enum discriminant of `Var` |
| `name` | 143 | symbol name (`V_NAME`, 26 assignments) | symbol table, errors | **not on the value**: bound by the symbol table in `davinci-lang` |
| `value.sym` (`Sym`) | 146, 104-114 | `format`, `dsize`, `size[3]`, `order`, `data`, `null`, `title` | `ID_VAL` | `Array { org, shape, data }` |
| &nbsp;&nbsp;`format` | 105 | element code, `BYTE`..`UINT` (287-296) | | `ArrayData` variant; `Format` |
| &nbsp;&nbsp;`dsize` | 106 | element count, stored separately from `size` | | **removed**: `Shape::element_count()` |
| &nbsp;&nbsp;`size[3]` | 107 | sizes in storage order (see 2) | | `Shape` in range order (samples, lines, bands) |
| &nbsp;&nbsp;`order` | 108 | `BSQ`/`BIL`/`BIP` (309-311) | | `Org` |
| &nbsp;&nbsp;`data` | 109 | `void *`, `NBYTES(format)` per element | | `ArrayData` (typed `Vec`) |
| &nbsp;&nbsp;`null` | 111 | null value | no reads or writes in `c/` | dropped |
| &nbsp;&nbsp;`title` | 113 | title (`V_TITLE`, 13 uses) | `write` | **deferred**: will be an `Array` field when IO is ported |
| `value.string` | 148 | `char *` for `ID_STRING` | | `Var::Str(Vec<u8>)` (bytes, not UTF-8) |
| `value.textarray` (`_text`) | 135-138, 152 | `Row` + `char **text` | `ID_TEXT` | `TextArray`; the count is the list length |
| `value.vstruct` (`Narray *`) | 150 | ordered named values (`Narray`, `darray.h:12-15`) | `ID_STRUCT` | `Structure` |
| `value.keyval` | 149 | `$Keyword` argument | parser | not a value: `davinci-lang` |
| `value.args` (`Narray *`) | 151 | call arguments | parser, `create_struct` | not a value: `davinci-lang` |
| `value.node` (`_tagnode`) | 117-127, 145 | parse tree node (`left`, `right`, `parent`, `type`, `token_number`) | parser | not a value: `davinci-lang` AST |
| `value.range` (`_range`) | 97-102, 147 | index spec, `dim`, `lo/hi/step[3]` (1-based, 0 = default) | `extract_array` (`c/array.c:71`) | not a value: index spec in `davinci-lang`; `fixup` ported with indexing |
| `value.mod` (`dvModule`) | 153 | loaded module | `ff_modules.c` | `davinci-funcs` |
| `value.function` (`vfuncptr`) | 154 | builtin function pointer | `ff.h` tables | `davinci-funcs` |

Dead code found while reading: `V_HISTORY` (`c/parser.h:180`) names a `history` field that `Sym` does
not have. `Vstruct` (129-133) is typedef'd and never used.

`ID_*` tags that are not values: `ID_NONE`, `ID_ERROR`, `ID_UNK` (sentinels); `ID_IVAL`, `ID_RVAL`
(literals from `c/parser.y:255`, freed in `c/symbol.c:288`); `ID_LIST`..`ID_DEREF`, `ID_ARG(S)`,
`ID_FUNCTION`, `ID_MODULE`, `ID_FPTR` (parse-time or runtime handles).

## 2. Layout: BSQ, BIL, BIP

### C's view

`c/parser.h:309-321` and `c/pp_math.c:444-476`:

- `V_SIZE(v)[0..2]` is stored in **storage order**, not script order. `GetSamples`, `GetLines` and
  `GetBands` (`c/parser.h:316-318`) map it back.
- `cpos(x, y, z, v)` (`c/pp_math.c:444`) gives the buffer index of script coordinates `x`
  (sample), `y` (line), `z` (band), 0-based:

| Org | C `cpos` | Rust `element_index` |
|-----|----------|----------------------|
| BSQ | `x + S * (y + L * z)` | `x + s * (y + l * z)` |
| BIL | `x + S * (z + B * y)` | `x + s * (z + b * y)` |
| BIP | `z + B * (x + S * y)` | `z + b * (x + s * y)` |

`S`, `L`, `B` are samples, lines, bands. `xpos` (`c/pp_math.c:461`) is the inverse.

- Script ranges are always `(x, y, z)` = (samples, lines, bands) in every organization.
  `fixup_ranges` (`c/array.c:33`) maps range slot `i` to storage slot `orders[org][i]`
  (`c/array.c:63`).
- `create()` (`c/ff.c:806`) uses `V_SIZE(s)[orders[org][k]] = x, y, z`. `newVal()` (`c/ff.c:1532`) takes
  its `x, y, z` **as storage order**. The two conventions are different, so callers must check which
  one they use.

### Probe: the same logical array in three layouts

Script (`create` fills by logical position, then each organization is written raw):

```
a=create(3,2,4,org=bil,format=byte)
for (k=1;k<=4;k++) for (j=1;j<=2;j++) for (i=1;i<=3;i++) a[i,j,k]=(k-1)*6+(j-1)*3+(i-1)
write(a, filename=..., type="raw", force=1)
```

Raw bytes from `od -An -tu1` (memory order):

| Org written | Memory bytes |
|---|---|
| BSQ | `0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23` |
| BIL | `0 1 2 6 7 8 12 13 14 18 19 20 3 4 5 9 10 11 15 16 17 21 22 23` |
| BIP | `0 6 12 18 1 7 13 19 2 8 14 20 3 9 15 21 4 10 16 22 5 11 17 23` |

Each matches the table above. Reading each file back with `load_raw(file, x=3, y=2, z=4, org=…, format=byte)`
under all three organizations (9 cases) gives these values in `a[i,j,k]` order:

| File \ read as | BSQ | BIL | BIP |
|---|---|---|---|
| BSQ | 0..23 in order | `0 1 2 12 13 14 3 4 5 15 16 17 6 7 8 18 19 20 9 10 11 21 22 23` | `0 4 8 12 16 20 1 5 9 13 17 21 2 6 10 14 18 22 3 7 11 15 19 23` |
| BIL | `0 1 2 6 7 8 12 13 14 18 19 20 3 4 5 9 10 11 15 16 17 21 22 23` | 0..23 in order | `0 7 14 3 10 17 1 8 18 4 11 21 2 12 19 5 15 22 6 13 20 9 16 23` |
| BIP | `0 6 12 18 1 7 13 19 2 8 14 20 3 9 15 21 4 10 16 22 5 11 17 23` | `0 6 12 3 9 15 18 1 7 21 4 10 13 19 2 16 22 5 8 14 20 11 17 23` | 0..23 in order |

The diagonal is the matched case; the other six cells pin C's behavior when the organization is
wrong. All nine are fixtures in `array.rs` (`C_READ_*_AS_*`). Script coordinates are always logical,
whatever the organization.

Note: `create(…, org=…)` fills by logical position in every organization, so `create` alone cannot
show layout. The raw dump and `load_raw` are what show it.

## 3. Type promotion

`pp_math` (`c/pp_math.c:111`) takes the result format as
`max(V_FORMAT(a), V_FORMAT(b))` on the **C codes** (`c/pp_math.c:172`). Codes are
`BYTE=1 SHORT=2 INT=3 FLOAT=4 VAX_FLOAT=5 VAX_INTEGER=6 LONG=7 DOUBLE=8 USHORT=9 UINT=10`.
The function's return type is `Var *` (`c/pp_math.c:111`). The result format is the `V_FORMAT` of
the `val` it builds (`c/pp_math.c:201`).

Probe of all 36 pairs of the six creatable formats, `format(a+b)` with `create(1,1,1,format=…)`,
on the **old** C binary:

| a \ b | byte | short | int | long | float | double |
|---|---|---|---|---|---|---|
| byte | byte | short | int | long | float | double |
| short | short | short | int | long | float | double |
| int | int | int | int | long | float | double |
| long | long | long | long | long | **long** | double |
| float | float | float | float | **long** | float | double |
| double | double | double | double | double | double | double |

**Owner ruling: float with long, in either order, promotes to double.** Every other pair keeps the
larger-code rule. The bold cells are the ruled change: old C gave `long`, which dropped the fraction.
Observed on the old binary: `a=create(1,1,1,format=long,start=1.7,step=0); b=create(1,1,1,format=float,start=2.6,step=0); c=a+b`
gave `format(c)` = `long` and `c[1]` = `3`, where the ruled result is `double` with `3.6`.
Relational operators give `byte` (`a < b` → `byte`), unchanged.

Ruled table (what `Format::promote` implements):

| a \ b | byte | short | int | long | float | double |
|---|---|---|---|---|---|---|
| byte | byte | short | int | long | float | double |
| short | short | short | int | long | float | double |
| int | int | int | int | long | float | double |
| long | long | long | long | long | **double** | double |
| float | float | float | float | **double** | float | double |
| double | double | double | double | double | double | double |

The ruled table matches the **fixed C**, which is being changed in a separate PR. The old binary
still gives `long` in the bold cells, so `c/` and the Rust port disagree there until that PR lands.
The rule is in `Format::promote` (tested for all 36 pairs and for the other-pair cases).

Not probed: `USHORT` (9) and `UINT` (10) have codes above `DOUBLE` (8), so `max()` would pick them
over any other format. `VAX_FLOAT` (5) beats `FLOAT` (4) the same way. Read from `c/pp_math.c:252-277`:
the output switch has no case for these codes, so the result buffer stays zero. Their arrays come from
file readers, not from `create`.

Also read from code: `FORMAT2STR` (`c/init.c:2-13`) has ten entries, so `format()` on a `UINT`
array (code 10) reads past the table.

## 4. Ownership and lifetime in C

- `newVar()` = `mem_malloc` (`c/parser.h:190`). The active version (`c/scope.c:390`) callocs a `Var`
  and puts it on the current scope's `tmp` `Darray`. Vars are freed when the scope ends
  (`clean_tmp`, `cleanup`, `c/scope.c:301-318`), unless `mem_claim` (`c/scope.c:438`) takes them out.
- A `Var` also owns its data. `free_var` (`c/symbol.c:280-323`) frees `V_DATA` for `ID_VAL`, the
  string for `ID_STRING`, each row and the array for `ID_TEXT`, and `free_struct` for `ID_STRUCT`.
  `free_struct` is `Narray_free(..., free_var)` (`c/ff_struct.c:451`).
- Creators hand over `calloc`ed buffers: `newVal` (`c/ff.c:1532`) takes `data` by pointer, and
  `ff_create` (`c/ff.c:733`) callocs `dsize * NBYTES(format)`.
- Aliasing is common: `add_struct` stores the pointer it is given (`c/ff_struct.c:117`). `V_DUP`
  (`c/pp.c:43`) copies when needed. Correctness depends on every creator using `mem_claim` correctly.
- `V_DSIZE` is stored beside `V_SIZE`. Nothing enforces `dsize == product(size)`. Creators
  (`newVal`, `ff_create`, `extract_array`) keep them in step by hand.

Rust: owned values with `Drop`. No `Var` outlives the scope that holds it unless moved. The scope
arena is `davinci-lang`'s job.

## 5. What a script can observe

From probes unless marked "read":

- `create(x,y,z,org=,format=,start=,step=)`: a zero size is allowed, e.g. `create(0,2,2)` gives an
  empty `0x2x2` array (`[0 bytes]`). `create(0,0,0)` is rejected (`c/ff.c:789`). Negative sizes never return
  (see 7).
- `dim(a)`, `org(a)`, `format(a)` (`c/ff.c:623,438,652`). `format` of a struct, text or string gives
  `STRUCT`, `TEXT`, `STRING`.
- Element access `a[i,j,k]` (1-based, logical). `a[i,j,k]=v` writes logical elements. `a[,,k]`-style
  slices use `extract_array` (`c/array.c:71`, read).
- `write(…, type="raw")` and `load_raw(…, org=, format=)`: the raw layout, observed as above.
- Binary operations: promotion (section 3); shapes must match or be 1 on each axis, else "sizes
  differ on more than 1 axis or an axis is zero" (`c/pp_math.c:562`, observed on `create(0,2,2)+…`).
- Structures: `{a=1, b=2, a=3}` gives two fields, with `a` at position 1 and value 3. `s.a = v`
  keeps `a`'s position. Probed.

## 6. Designs compared

| | A. Mirror C: tag + union + raw data pointer | B. Typed enums, cube with private fields (**chosen**) | C. Byte buffer + format tag |
|---|---|---|---|
| Layout / shape / data length can disagree | yes, as in C | no: `Array::new` checks the length, fields are private | only if the constructor checks |
| Needs `unsafe` | yes | no | no |
| Element access | cast per format | `match` per variant, no unsafe | decode each element |
| Raw bytes for file IO | direct | `to_ne_bytes` copy at the IO boundary | direct |
| Pure index/shape functions for Kani | yes, but over raw pointers | yes: `element_index`, `Shape::element_count` take plain `usize` | yes |
| Parity risk | low | low: values match C, layout matches (tested) | low |

Choice: **B**. Its invariant (length = element count) is one check at one constructor, and it
keeps `unsafe` out. The Kani/Verus targets (index and shape arithmetic) are pure `usize`
functions. The cost is a copy when raw bytes cross the IO boundary. If profiling shows that copy
matters, C can become an alternative `ArrayData` backing without changing callers. This follows
`principle-model-the-domain` and `principle-type-system-discipline`.

## 7. What was built, and C bugs found

Built: `rust/crates/davinci-core/src/{error,array,var,structure,text}.rs` (`lib.rs` re-exports).
Not built here: `fixup`/range extraction, `title`, VAX and unsigned storage (`ArrayData::zeroed`
returns `NotPorted`), promotion of VAX/unsigned codes.

C bugs found (**reported, not fixed**: the brief keeps `c/` as the oracle):

1. **`create(-1,2,2)` never returns.** `dsize = (size_t)x*(size_t)y*(size_t)z` (`c/ff.c:770`) runs
   before the sign check (`c/ff.c:789`). Observed: `timeout 20` killed it, exit 124. Not a crash in
   the probe, but a hang. Obvious bug, to be fixed on `main` with a test (AGENTS.md "C bugs").
2. **`float + long` truncates to long** (old binary). `max()` on codes (`c/pp_math.c:172`). Shown in
   section 3. **Ruled**: float with long promotes to double (section 8); the C fix is a separate PR.
3. **`FORMAT2STR` out of range for `UINT`** (`c/init.c:2`, code 10, ten entries). Read only.

## 8. Open questions for the owner

1. **Promotion.** Ruled (section 3): float with long gives double; other promotions unchanged.
   The C fix lands in a separate PR.
2. **C bug 1.** File the `create` fix against `main` now? The brief says report only.
3. **Unnamed struct fields.** `create_struct` can leave a field unnamed (`c/ff_struct.c:402`). Kept as
   `Option<name>`.
4. **Strings as bytes.** `Var::Str` holds bytes, because files can hold non-UTF-8 text. Confirm.

## 9. Verification

Commands run in `rust/` on branch `port-value-type` (from `origin/davinci-rs` 87fd19d):

```
cargo test -p davinci-core          # 32 passed, 0 failed
cargo test                          # whole workspace: all crates pass (32 + 0 each)
cargo fmt --check                   # exit 0 (after cargo fmt)
cargo clippy --all-targets -- -D warnings   # exit 0
```

Clippy prints `unused dependency` warnings for the other crates' manifests. They are not denied, and
those manifests are unchanged here.

Oracle: `cp -a c dv_tests "$SCRATCH/" && ./c/build.sh` builds `davinci`; the binary is run with
`PATH=$SCRATCH/c:$PATH davinci -q -f <script>`.

Scenario tests:

- **Indexing:** the three matched cases (`bsq_file_read_as_bsq_matches_c` and its BIL and BIP
  siblings) and the six cross-organization cases in `array.rs::tests`. Expected values are C's output, transcribed by script from the probe files.
- **Invalid states:** `data_shorter_than_shape_is_rejected`, `data_longer_than_shape_is_rejected`,
  `element_count_overflow_is_rejected`, `signed_dimensions_reject_negatives`.
- **Allocation:** `zeroed_allocation_failure_is_an_error_not_a_panic` (2^60 doubles → `Allocation`).
  Written first; it failed with a capacity-overflow panic before `zeros()` used `try_reserve_exact`.
- **Bounds check:** `element_index_rejects_coordinates_outside_the_shape`. Script-level indexing is
  not ported (section 10).

Mutation check: changing the BIL formula to `linear(y, l, z)` makes the three tests that read as BIL
fail (`bsq_file_read_as_bil_matches_c`, `bip_file_read_as_bil_matches_c`, `bil_file_read_as_bil_matches_c`).
Restoring the formula passes again. The tests can fail.

Order of work: the probes were recorded before the Rust code; the tests and the code were written
together, not test-first.

Not verified: no `dv_tests` run on the Rust binary (no Rust binary yet). No Kani or Verus run, as the
brief forbids installing them here.

## 10. Follow-ups

Each C item was reproduced on the oracle binary unless marked otherwise.

**C bugs (report; `c/` is not changed here):**

- **`create()` size wraps.** `dsize` is computed before the sign check (`c/ff.c:770`, check at `:789`).
  `create(2147483647,2147483647,2147483647,format=byte)` prints
  `Unable to allocate 4611686024869838847 bytes`, which is (2^31−1)³ mod 2^64, then the script
  continues with a broken result (`dim()` of it prints `4 3 2`). `create(-1,2,2)` wraps the same way
  and hangs (killed after 20 s). Obvious bug: fix on `main` with a test.
- **Struct `s.a` SIGSEGV: not reproduced.** 25 variants gave no crash: text, struct and string fields,
  missing and nested members, self-reference (`s.a=s`, cycles), copies, a field overwritten with a
  different type, and `create_struct`. The reporter's exact script is needed before this is listed.

**Behavior the port must reproduce (not bugs):**

- **Fills saturate.** `create(2,1,1,format=byte,start=300,step=0)` gives `255 255`. Fills clamp to the
  format's range (`saturate_*`, `c/parser.h:324-330`). `Array::zeroed` does not fill yet; the fill path must clamp.
- **Dimension limit.** `create` takes `INT` sizes: `create(2147483648,1,1)` is refused with
  `Illegal argument … expected INT`, and `2147483647` is accepted. `Shape` is `usize`, so the script
  boundary must reject values above `i32::MAX`. The products then wrap (first bug above).
- **Script indexing is not ported.** `a[0]` on a 3×2×4 cube returns the whole cube; `a[2]` returns the
  x=2 plane (`1x2x4`). Only `element_index` (a bounds check) exists here. The rules await an owner ruling.
- **Positional struct access.** `s={a=1,b=2}`: `s[1]` is `1`, `s[2]` is `2`, `s[0]` is the whole struct
  (1-based, per field order). `Structure::fields()` gives the order; a positional accessor is not built.

**Not yet decided or built:**

- **mmap-backed inputs.** Five readers map input files: `c/dvio_csv.c:1091`, `c/ff_bin5.c:326`
  (`PROT_READ`), `c/ff_loadvan.c:1058`, `c/dvio_themis.c:1294`, `c/io_themis.c:1248` (`PROT_READ|PROT_WRITE`,
  `MAP_PRIVATE`). Whether C writes into the two writable mappings is not checked. The Rust readers copy
  into `ArrayData`, so the copy is the boundary; a zero-copy reader would need its own type.
- **No mutation API.** `Array` has `new`, `zeroed` and read access only. Element writes
  (`a[i,j,k]=v`) and whole-cube assignment need a method that keeps the length invariant.
