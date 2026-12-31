# Library candidates

Which Rust crates can replace hand-written or vendored C. Surveyed 2026-12-26 by reading the C sources and
crates.io. **No crate was built and no C probe was run**, so every "use" below is a candidate until it meets the
parity rules on probes. Versions are from crates.io on that date.

`unsafe_code = "deny"` covers this workspace's code only. A crate with a safe API over a C library (`fitsio`,
`hdf5-metno`, `curl`, `turbojpeg`) is allowed; raw `*-sys` calls and `libloading` need `unsafe` and an exemption.
Safe wrappers still need the C library at build time. The owner allows these wrappers (2026-12-26).

## Owner's candidates

| Candidate | Verdict |
|---|---|
| `russell` (published as `russell_lab` 6.2.1) | Possible for matrix inverse and PCA eigenvectors |
| `plotters` 0.3.7 | Allowed: the owner accepts another plotting library if the data renders correctly. See plotting below for the catch |
| `peroxide` 0.43.1 | No: its algorithms are not the C ones |
| `polars` 0.55.2 | No: different type inference, null and sort behavior from the C CSV code |

## Image formats (`c/iomedley/`)

| Format | Candidate | Catch |
|---|---|---|
| GIF read | `gif` 0.14.2 | Gray-palette and no-palette rules stay ours |
| GIF 3-band write | `giflib-rs` 6.1.3 (unverified) | Other quantizers write different colors |
| TIFF | `tiff` 0.11.3 | 2-band and other counts need a custom color type |
| PNG | `png` 0.18.1 | Use `EXPAND` only; `normalize_to_color8` drops 16-bit |
| JPEG | `turbojpeg` 1.6.0 or `mozjpeg` 0.10.13 (C wrappers) | Exactness against the oracle's libjpeg needs probes. `zune-jpeg` states it is not bit-identical |
| BMP | `image` 0.25.10, or port | Band rules differ |
| PNM, PBM | Port | C yields 0/1 for PBM, `image` yields 0/255 |
| gzip input | `flate2` 1.1.11 | Unix `.Z`, LZH and pack: no crate found |

## Science data formats

| Format | Candidate | Catch |
|---|---|---|
| FITS | `fitsio` 0.21.10 (wraps cfitsio, as C does) | Pure-Rust `fitsrs` 0.4.1: writing and tables unchecked |
| HDF5 | `hdf5-metno` 0.15.5 | C has no HDF4 code |
| PDS4 XML | `quick-xml` 0.43.0 or `roxmltree` 0.21.3 | DTD and whitespace behavior needs probes |
| CSV | `csv` 1.4.0 for tokenizing | Keep the C two-pass type scan |
| Rice | Port | `rice.c` is not the CFITSIO codec that `ricecomp` ports |
| PDS3, ISIS, VICAR, ENVI, ERS, GRD, GOES, AVIRIS, IMath, THEMIS, SpecPR, TDB | Port | No fitting crate found |

## Numerics

| C | Candidate |
|---|---|
| `fft.c`, `fft2f.c`, `fft_mayer.c` FFTs | `rustfft` 6.4.1 and `realfft` 3.5.1; match sign and scale. `mayer_fht` is a port |
| `matrix.c` inverse, `ff_pca.c` eigen | `nalgebra` 0.35.0, `faer` 0.24.4 or `russell_lab`; eigenvector signs need an adapter. `ff_pca.c` is f32, so porting `tred2`/`tqli` may be simpler |
| `fit.c`, DCT, binDCT, convolution, Gaussian IIR, interpolation, resample, moments, filters, clustering | Port: each has its own iteration, normalisation or end conditions |
| `ff_sort.c` | Port: tie order comes from its unstable quicksort |
| Random numbers | Port glibc `drand48` and `rand`: `rand` crate streams differ |

`numra-interp` is excluded by its non-commercial license.

## Plotting and infrastructure

`motif_tools.c`, `x.c`, `xrt_print_3d.c`, `ff_plplot.c` and `gplot.c` compile to nothing in the oracle build
(their guard macros are never defined, and `gplot.c` is not a source file). There is no behavior to match.

Scripts can also drive gnuplot directly: `plot(string)` sends the string as a gnuplot command, and
`c/library.dvrc:32` does so for `set term`. The owner's ruling (2026-12-26): replace them with equivalent calls
to the Rust plotting library. So the port maps gnuplot commands to library calls, and a command with no mapping
returns "not ported". `plotters` 0.3.7 also opens no
window of its own, so interactive display needs a window backend.

| C | Candidate |
|---|---|
| `plot`, `splot`, `xplot` (gnuplot pipes) | `plotters` for drawing data; see below |
| Viewer launch, pager | `std::process` |
| `lexer.l`, `parser.y` | `lrlex` and `lrpar` 0.15.0 (keeps the yacc grammar); error text needs probes |
| `avl.c` | `BTreeMap`; keep the existing entry on a duplicate insert |
| `printf.c` | Port. `printf-compat` takes a C `va_list`, not davinci values |
| readline | `rustyline` 19.0.0; key bindings differ from GNU readline |
| URL fetch | `curl` 0.4.51 (same options as C) or `ureq` 3.6.1 |
| Module loading | `libloading` 0.9.1; needs an `unsafe` exemption |
| Regex in `ff_text.c` | `regex`, fed by a reader of glibc's extended syntax (`davinci-funcs/src/search.rs`); patterns with back-references run on `fancy-regex`, except with a repeated group (not ported) |

## Open questions for the owner

1. Which gnuplot commands do users' scripts send? That sets what the `plot(string)` mapping must cover.
2. JPEG: probe the wrappers and pure-Rust decoders and pick the closest, or accept differences?
3. Are module loading and `ImageMagick` (`dvio_magic.c`, not built in the oracle) in scope?
4. Parity for near-zero FFT bins: 12 digits per element, or relative to the largest value?
5. Drop the DCT/DST functions in `fft2f.c`, which nothing calls?

## Possible C bugs (seen in source, not probed)

- `io_gif.c`: NULL dereference for a GIF with no global palette; off-by-one in the palette bound.
- `io_bmp.c`: 32-bit rows read with a 3-byte stride; loader failures ignored.
- `io_tiff.c`: 64-bit samples converted through 4 bytes.
- `io_pnm.c`: 16-bit P5 read in host byte order but tagged big-endian.
- `iomedley.c`: filename passed unquoted to a `popen` shell command.
- `ff_resample.c:268`: reads past `y` when every sample is zero.
