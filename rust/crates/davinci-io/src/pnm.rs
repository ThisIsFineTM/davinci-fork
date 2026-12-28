//! PNM and PBM: P1 to P6 (PBM, PGM and PPM).
//!
//! To port from: `c/dvio_pnm.c` (`dv_LoadPNM`, `dv_WritePGM`, `dv_WritePPM`) and
//! `c/iomedley/io_pnm.c` (`iom_isPNM`, `iom_GetPNMHeader`, `iom_ReadPNM`,
//! `iom_WritePNM`, `get_int`, `getbit`).
//!
//! The expected values come from the C binary. Probe files and their output are in
//! `docs/porting/` (IO4). The loader that tries each format (IO0) is not written yet,
//! so this module only reads bytes and writes files.

use std::path::Path;

use davinci_core::{Array, ArrayData, Format, Org, Shape};

/// A PNM condition. `Display` gives the text C prints, without the `error: ` prefix
/// that `parse_error` adds in the checks of `dv_WritePGM` and `dv_WritePPM`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PnmError {
    /// Not a PNM file, or a magic number outside P1 to P6. C prints nothing; the next
    /// loader runs.
    NotPnm,
    /// The buffer for the image cannot be allocated.
    Allocation { bytes: u64 },
    /// The file ends before the pixels do. `kind` is `pgm` or `ppm`, as C names it.
    Read {
        bytes: u64,
        kind: &'static str,
        name: String,
    },
    /// The maxval is not one the format reads.
    OddMaxval {
        maxval: i32,
        kind: &'static str,
        name: String,
    },
    /// The array cannot be written as this format. The text is C's.
    Check(&'static str),
    /// The file exists and `force` is off.
    Exists { path: String, kind: &'static str },
    /// The file cannot be created.
    Unable {
        path: String,
        kind: &'static str,
        reason: String,
    },
    /// A write to the file failed.
    WriteFailed {
        path: String,
        kind: &'static str,
        reason: String,
    },
}

impl std::fmt::Display for PnmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPnm => write!(f, "not a PNM file"),
            Self::Allocation { bytes } => write!(f, "Error allocating {bytes} bytes."),
            Self::Read { bytes, kind, name } => {
                write!(f, "Error reading {bytes} bytes from {kind} file {name}.")
            }
            Self::OddMaxval { maxval, kind, name } => {
                write!(f, "Unable to read {kind} file {name}. Odd maxval {maxval}.")
            }
            Self::Check(text) => write!(f, "{text}"),
            Self::Exists { path, kind } => write!(
                f,
                "File {path} already exists.\nWriting of {kind} file {path} failed."
            ),
            Self::Unable { path, kind, reason } => write!(
                f,
                "Unable to write file {path}. Reason: {reason}.\nWriting of {kind} file {path} failed."
            ),
            Self::WriteFailed { path, kind, reason } => write!(
                f,
                "Error writing to file {path}. Reason: {reason}.\nWriting of {kind} file {path} failed."
            ),
        }
    }
}

impl std::error::Error for PnmError {}

/// C `iom_isPNM`: the first byte is `P` and the second is `1` to `6`.
///
/// C's `strchr` also matches a NUL second byte. That is not a PNM, and `read_pnm`
/// rejects it too, so it is left out here.
pub fn is_pnm(bytes: &[u8]) -> bool {
    matches!(bytes, [b'P', b'1'..=b'6', ..])
}

/// C `dv_LoadPNM` with `iom_ReadPNM`: reads a PNM image from its bytes.
///
/// `name` is the file name, used in error text. The result is `Byte` for P1, P2 (maxval
/// 255), P4 and P5 (maxval up to 255), and `Short` for 16-bit P2 and P5. PBM values are
/// 0 or 1. P3 and P6 are `Bip` with three bands; the rest are `Bsq` with one band.
pub fn read_pnm(name: &str, bytes: &[u8]) -> Result<Array, PnmError> {
    if !is_pnm(bytes) {
        return Err(PnmError::NotPnm);
    }
    let mut s = Scanner::new(bytes);
    s.getc(); // 'P'
    let format = s.getc() as u8;
    let x = size_of(s.get_int());
    let y = size_of(s.get_int());
    let samples = usize::try_from(x).map_err(|_| PnmError::Allocation { bytes: x })?;
    let lines = usize::try_from(y).map_err(|_| PnmError::Allocation { bytes: y })?;
    let read = |n: u64, kind: &'static str| PnmError::Read {
        bytes: n,
        kind,
        name: name.to_owned(),
    };

    let (org, shape, data) = match format {
        b'1' => {
            let n = alloc(x.wrapping_mul(y))?;
            let mut data = Vec::with_capacity(n);
            for _ in 0..n {
                // C: getbit returns -1 at end of file, stored in an unsigned char.
                data.push(s.get_bit() as u8);
            }
            (
                Org::Bsq,
                Shape::new(samples, lines, 1),
                ArrayData::Byte(data),
            )
        }
        b'2' => {
            let maxval = s.get_int();
            match maxval {
                255 => {
                    let n = alloc(x.wrapping_mul(y))?;
                    let data = (0..n).map(|_| s.get_int() as u8).collect();
                    (
                        Org::Bsq,
                        Shape::new(samples, lines, 1),
                        ArrayData::Byte(data),
                    )
                }
                65535 => {
                    alloc(x.wrapping_mul(y).wrapping_mul(2))?;
                    let n = x.wrapping_mul(y) as usize;
                    // C stores each value as an unsigned short; the Var is a short.
                    let data = (0..n).map(|_| s.get_int() as u16 as i16).collect();
                    (
                        Org::Bsq,
                        Shape::new(samples, lines, 1),
                        ArrayData::Short(data),
                    )
                }
                _ => return Err(odd_maxval(maxval, "pgm", name)),
            }
        }
        b'3' => {
            let _maxval = s.get_int(); // C reads it and never checks it.
            let n = alloc(x.wrapping_mul(y).wrapping_mul(3))?;
            let data = (0..n).map(|_| s.get_int() as u8).collect();
            (
                Org::Bip,
                Shape::new(samples, lines, 3),
                ArrayData::Byte(data),
            )
        }
        b'4' => {
            let n = alloc(x.wrapping_mul(y))?;
            let mut data = Vec::with_capacity(n);
            for _ in 0..lines {
                // Each row starts a new byte: a bit is taken MSB first, and a byte
                // past the end reads as -1, so its bits are all 1.
                let mut d = 0_i32;
                let mut shift = -1_i32;
                for _ in 0..samples {
                    if shift == -1 {
                        d = s.getc();
                        shift = 7;
                    }
                    data.push(((d >> shift) & 1) as u8);
                    shift -= 1;
                }
            }
            (
                Org::Bsq,
                Shape::new(samples, lines, 1),
                ArrayData::Byte(data),
            )
        }
        b'5' => {
            let maxval = s.get_int();
            if maxval <= 255 {
                let n = alloc(x.wrapping_mul(y))?;
                let raw = s.take(n).ok_or_else(|| read(n as u64, "pgm"))?;
                (
                    Org::Bsq,
                    Shape::new(samples, lines, 1),
                    ArrayData::Byte(raw.to_vec()),
                )
            } else if maxval == 65535 {
                let bytes = alloc(x.wrapping_mul(y).wrapping_mul(2))?;
                let raw = s.take(bytes).ok_or_else(|| read(bytes as u64, "pgm"))?;
                // The file is big-endian; C swaps it to the host order, which gives
                // the same value as reading the pair big-endian.
                let (pairs, _) = raw.as_chunks::<2>();
                let data = pairs
                    .iter()
                    .map(|p| u16::from_be_bytes(*p) as i16)
                    .collect();
                (
                    Org::Bsq,
                    Shape::new(samples, lines, 1),
                    ArrayData::Short(data),
                )
            } else {
                return Err(odd_maxval(maxval, "pgm", name));
            }
        }
        b'6' => {
            let maxval = s.get_int();
            if maxval > 255 {
                return Err(odd_maxval(maxval, "ppm", name));
            }
            let n = alloc(x.wrapping_mul(y).wrapping_mul(3))?;
            let raw = s.take(n).ok_or_else(|| read(n as u64, "ppm"))?;
            (
                Org::Bip,
                Shape::new(samples, lines, 3),
                ArrayData::Byte(raw.to_vec()),
            )
        }
        _ => return Err(PnmError::NotPnm),
    };
    Array::new(org, shape, data).map_err(|_| PnmError::Allocation {
        bytes: x.wrapping_mul(y),
    })
}

/// The line C prints under `VERBOSE > 1` for a loaded image:
/// `NAME: PNM bsq image: 2x2x1, 8 bits`.
pub fn report_line(name: &str, array: &Array) -> String {
    let s = array.shape();
    format!(
        "{name}: PNM {} image: {}x{}x{}, {} bits",
        array.org().name(),
        s.samples(),
        s.lines(),
        s.bands(),
        array.format().storage_bytes() * 8
    )
}

/// The line `dv_WritePGM` prints under `VERBOSE > 1`: `Writing NAME: 2x2 PGM file.`
pub fn pgm_banner(name: &str, array: &Array) -> String {
    let s = array.shape();
    format!("Writing {name}: {}x{} PGM file.", s.samples(), s.lines())
}

/// The line `dv_WritePPM` prints under `VERBOSE > 1`: `Writing NAME: 2x2x3 PPM file.`
pub fn ppm_banner(name: &str, array: &Array) -> String {
    let s = array.shape();
    format!(
        "Writing {name}: {}x{}x{} PPM file.",
        s.samples(),
        s.lines(),
        s.bands()
    )
}

/// The bytes `dv_WritePGM` writes for `array`, with the checks in C's order.
pub fn pgm_bytes(array: &Array) -> Result<Vec<u8>, PnmError> {
    if array.format() != Format::Byte {
        return Err(PnmError::Check("Data for PGM file must be byte()"));
    }
    if array.shape().bands() != 1 {
        return Err(PnmError::Check("Data for PGM file must have depth=1"));
    }
    encode(b'5', array)
}

/// The bytes `dv_WritePPM` writes for `array`, with the checks in C's order.
pub fn ppm_bytes(array: &Array) -> Result<Vec<u8>, PnmError> {
    if array.format() != Format::Byte {
        return Err(PnmError::Check("Data for PPM output must be byte()"));
    }
    if array.shape().bands() != 3 {
        return Err(PnmError::Check("Data for PPM output must have depth=3"));
    }
    if array.org() != Org::Bip {
        return Err(PnmError::Check("Data for PPM output must be in BIP format"));
    }
    encode(b'6', array)
}

/// C `dv_WritePGM`: writes `array` to `path`. Refuses an existing file unless `force`.
pub fn write_pgm(array: &Array, path: &Path, force: bool) -> Result<(), PnmError> {
    let bytes = pgm_bytes(array)?;
    write_file(path, &bytes, force, "PGM")
}

/// C `dv_WritePPM`: writes `array` to `path`. Refuses an existing file unless `force`.
pub fn write_ppm(array: &Array, path: &Path, force: bool) -> Result<(), PnmError> {
    let bytes = ppm_bytes(array)?;
    write_file(path, &bytes, force, "PPM")
}

/// Position in the file. C's `get_int` and `getbit` read through `fgetc`, so they stop at
/// end of file: `getc` returns -1 there, as C's EOF does.
struct Scanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Scanner<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    /// The next byte as an `int`, or -1 at end of file.
    fn getc(&mut self) -> i32 {
        match self.bytes.get(self.pos) {
            Some(&b) => {
                self.pos += 1;
                i32::from(b)
            }
            None => -1,
        }
    }

    /// C `get_int`: skips to the next digit (a `#` comment runs to the end of its line),
    /// then reads the digits. The byte after the last digit is consumed. -1 at end of file.
    ///
    /// C hangs when a comment reaches end of file. Here the comment ends there, so the
    /// value is -1. See `docs/porting/divergences.md`.
    fn get_int(&mut self) -> i32 {
        loop {
            let mut c = self.getc();
            if c == -1 {
                return -1;
            }
            if c == i32::from(b'#') {
                while c != i32::from(b'\n') && c != -1 {
                    c = self.getc();
                }
                if c == -1 {
                    return -1;
                }
            }
            if (i32::from(b'0')..=i32::from(b'9')).contains(&c) {
                let mut i = 0_i32;
                while (i32::from(b'0')..=i32::from(b'9')).contains(&c) {
                    i = i.wrapping_mul(10).wrapping_add(c - i32::from(b'0'));
                    c = self.getc();
                }
                return i;
            }
        }
    }

    /// C `getbit`: skips to the next `0` or `1` (comments as in `get_int`). -1 at end of file.
    fn get_bit(&mut self) -> i32 {
        loop {
            let mut c = self.getc();
            if c == -1 {
                return -1;
            }
            if c == i32::from(b'#') {
                while c != i32::from(b'\n') && c != -1 {
                    c = self.getc();
                }
                if c == -1 {
                    return -1;
                }
            }
            if c == i32::from(b'0') || c == i32::from(b'1') {
                return c - i32::from(b'0');
            }
        }
    }

    /// The next `n` bytes, or `None` if the file has fewer left.
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let out = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(out)
    }
}

/// C `int` to `size_t`: a negative value (end of file) becomes a huge count.
fn size_of(v: i32) -> u64 {
    i64::from(v) as u64
}

/// Checks that `bytes` is a size C's `calloc` could return. Allocation fails above
/// `isize::MAX` (glibc refuses about the same range).
fn alloc(bytes: u64) -> Result<usize, PnmError> {
    usize::try_from(bytes)
        .ok()
        .filter(|&n| n <= isize::MAX as usize)
        .ok_or(PnmError::Allocation { bytes })
}

fn odd_maxval(maxval: i32, kind: &'static str, name: &str) -> PnmError {
    PnmError::OddMaxval {
        maxval,
        kind,
        name: name.to_owned(),
    }
}

/// C `iom_WritePNM`: the header `P5` or `P6`, `samples lines`, `255`, then the data.
fn encode(magic: u8, array: &Array) -> Result<Vec<u8>, PnmError> {
    let ArrayData::Byte(data) = array.data() else {
        return Err(PnmError::Check(match magic {
            b'5' => "Data for PGM file must be byte()",
            _ => "Data for PPM output must be byte()",
        }));
    };
    let s = array.shape();
    let mut out = format!("P{}\n{} {}\n255\n", magic as char, s.samples(), s.lines()).into_bytes();
    out.extend_from_slice(data);
    Ok(out)
}

/// C `iom_WritePNM` file handling: refuse an existing file unless `force`, write, and
/// on failure leave no partial file. The bytes go to a temporary name first, then are
/// renamed into place, so an interrupted write never leaves the old file half written.
fn write_file(path: &Path, bytes: &[u8], force: bool, kind: &'static str) -> Result<(), PnmError> {
    let shown = path.display().to_string();
    if !force && path.exists() {
        return Err(PnmError::Exists { path: shown, kind });
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".{}.partial", std::process::id()));
    let tmp = std::path::PathBuf::from(tmp);
    let unable = |reason: &std::io::Error| PnmError::Unable {
        path: shown.clone(),
        kind,
        reason: os_reason(reason),
    };
    let mut file = std::fs::File::create(&tmp).map_err(|e| unable(&e))?;
    let written = std::io::Write::write_all(&mut file, bytes);
    drop(file);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(PnmError::WriteFailed {
            path: shown.clone(),
            kind,
            reason: os_reason(&e),
        });
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(unable(&e));
    }
    Ok(())
}

/// The text `strerror` gives: the OS message without Rust's ` (os error N)` suffix.
fn os_reason(e: &std::io::Error) -> String {
    let text = e.to_string();
    match text.find(" (os error") {
        Some(i) => text[..i].to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected: the array's org, shape (samples, lines, bands), format and elements.
    fn expect_bytes(array: &Array, org: Org, dims: (usize, usize, usize), data: &[u8]) {
        assert_eq!(array.org(), org, "org");
        let s = array.shape();
        assert_eq!((s.samples(), s.lines(), s.bands()), dims, "shape");
        assert_eq!(array.format(), Format::Byte, "format");
        assert_eq!(array.data(), &ArrayData::Byte(data.to_vec()), "data");
    }

    fn expect_shorts(array: &Array, org: Org, dims: (usize, usize, usize), data: &[i16]) {
        assert_eq!(array.org(), org, "org");
        let s = array.shape();
        assert_eq!((s.samples(), s.lines(), s.bands()), dims, "shape");
        assert_eq!(array.format(), Format::Short, "format");
        assert_eq!(array.data(), &ArrayData::Short(data.to_vec()), "data");
    }

    fn read(bytes: &[u8]) -> Result<Array, PnmError> {
        read_pnm("f.pnm", bytes)
    }

    fn read_err(bytes: &[u8]) -> String {
        match read(bytes) {
            Ok(a) => panic!("expected an error, got {a:?}"),
            Err(e) => e.to_string(),
        }
    }

    // ---- magic ----

    #[test]
    fn magic_accepts_p1_to_p6_only() {
        for m in [b"P1", b"P2", b"P3", b"P4", b"P5", b"P6"] {
            assert!(is_pnm(m), "{:?}", String::from_utf8_lossy(m));
        }
        // C-observed: each of these gives "Unable to determine file type".
        for m in [&b"P7\n"[..], b"P0\n", b"Q5\n", b"P9", b"P", b""] {
            assert!(!is_pnm(m), "{:?}", String::from_utf8_lossy(m));
        }
    }

    #[test]
    fn unsupported_magic_is_silent_not_pnm() {
        assert_eq!(read(b"P7\n2 1\n255\n\x01\x02"), Err(PnmError::NotPnm));
        assert_eq!(read(b"Q5\n2 1\n255\n\x01\x02"), Err(PnmError::NotPnm));
        assert_eq!(read(b"P"), Err(PnmError::NotPnm));
        assert_eq!(read(b""), Err(PnmError::NotPnm));
    }

    // ---- 8-bit reads ----

    #[test]
    fn p5_reads_bytes_bsq() {
        let a = read(b"P5\n2 2\n255\n\x01\x02\x03\x04").unwrap();
        expect_bytes(&a, Org::Bsq, (2, 2, 1), &[1, 2, 3, 4]);
    }

    #[test]
    fn p2_reads_decimal_values_across_comments() {
        // C-observed: `# ...` runs to the end of the line, wherever it sits.
        let a = read(b"P2\n# a comment\n2 2 # trailing\n255\n# c2\n1 2\n3 4\n").unwrap();
        expect_bytes(&a, Org::Bsq, (2, 2, 1), &[1, 2, 3, 4]);
    }

    #[test]
    fn p1_reads_bits_as_zero_or_one() {
        let a = read(b"P1\n3 2\n1 0 1\n0 1 0\n").unwrap();
        expect_bytes(&a, Org::Bsq, (3, 2, 1), &[1, 0, 1, 0, 1, 0]);
    }

    #[test]
    fn p1_comment_between_header_and_data() {
        let a = read(b"P1\n# c\n2 1\n# x 1\n1 0\n").unwrap();
        expect_bytes(&a, Org::Bsq, (2, 1, 1), &[1, 0]);
    }

    #[test]
    fn p1_missing_bits_read_as_255() {
        // C: getbit returns -1 at end of file, stored in an unsigned char.
        let a = read(b"P1\n3 2\n1 0\n").unwrap();
        expect_bytes(&a, Org::Bsq, (3, 2, 1), &[1, 0, 255, 255, 255, 255]);
    }

    #[test]
    fn p4_unpacks_rows_msb_first_with_row_padding() {
        // 3 bits per row, each row starts a new byte: 1010_0000 and 0100_0000.
        let a = read(b"P4\n3 2\n\xa0\x40").unwrap();
        expect_bytes(&a, Org::Bsq, (3, 2, 1), &[1, 0, 1, 0, 1, 0]);
    }

    #[test]
    fn p4_missing_bytes_read_as_one() {
        // C: fgetc returns -1 and (-1 >> bit) & 1 is 1.
        let a = read(b"P4\n9 2\n\xff").unwrap();
        expect_bytes(&a, Org::Bsq, (9, 2, 1), &[1; 18]);
    }

    #[test]
    fn p2_values_truncate_to_a_byte() {
        // 300 & 255 = 44; the minus sign is skipped, so -5 reads as 5.
        let a = read(b"P2\n3 1\n255\n300 -5 65\n").unwrap();
        expect_bytes(&a, Org::Bsq, (3, 1, 1), &[44, 5, 65]);
    }

    #[test]
    fn p2_missing_values_read_as_255() {
        let a = read(b"P2\n3 1\n255\n7\n").unwrap();
        expect_bytes(&a, Org::Bsq, (3, 1, 1), &[7, 255, 255]);
    }

    #[test]
    fn maxval_zero_is_fine_for_p5_but_not_p2() {
        // C: the raw reader accepts any maxval up to 255; the plain reader accepts 255 only.
        let a = read(b"P5\n2 1\n0\n\x01\x02").unwrap();
        expect_bytes(&a, Org::Bsq, (2, 1, 1), &[1, 2]);
        assert_eq!(
            read_err(b"P2\n2 1\n0\n1 2\n"),
            "Unable to read pgm file f.pnm. Odd maxval 0."
        );
    }

    #[test]
    fn header_whitespace_is_one_char_and_crlf_works() {
        // C: each get_int consumes exactly one delimiter. The data starts after the
        // one byte that follows maxval, here the second \n, so the pixels are 10 and 5.
        let a = read(b"P5\r\n2\t1\r\n255\r\n\x05\x06").unwrap();
        expect_bytes(&a, Org::Bsq, (2, 1, 1), &[10, 5]);
    }

    #[test]
    fn tiny_header_without_newlines() {
        let a = read(b"P5 1 1 255 \x09").unwrap();
        expect_bytes(&a, Org::Bsq, (1, 1, 1), &[9]);
    }

    // ---- 16-bit reads ----

    #[test]
    fn p5_maxval_65535_is_big_endian_short() {
        // 0x1234 = 4660, 0xfedc = 65244, which as a short is -292.
        let a = read(b"P5\n2 1\n65535\n\x12\x34\xfe\xdc").unwrap();
        expect_shorts(&a, Org::Bsq, (2, 1, 1), &[4660, -292]);
        let b = read(b"P5\n2 1\n65535\n\xff\xff\x00\x01").unwrap();
        expect_shorts(&b, Org::Bsq, (2, 1, 1), &[-1, 1]);
    }

    #[test]
    fn p2_maxval_65535_truncates_to_16_bits() {
        // 65000 - 65536 = -536; 70000 & 0xffff = 4464.
        let a = read(b"P2\n2 1\n65535\n4660 65000\n").unwrap();
        expect_shorts(&a, Org::Bsq, (2, 1, 1), &[4660, -536]);
        let b = read(b"P2\n2 1\n65535\n70000 4\n").unwrap();
        expect_shorts(&b, Org::Bsq, (2, 1, 1), &[4464, 4]);
    }

    #[test]
    fn p5_maxval_between_255_and_65535_is_odd() {
        assert_eq!(
            read_err(b"P5\n2 1\n256\n\x01\x02"),
            "Unable to read pgm file f.pnm. Odd maxval 256."
        );
        assert_eq!(
            read_err(b"P2\n2 1\n1000\n1 2\n"),
            "Unable to read pgm file f.pnm. Odd maxval 1000."
        );
    }

    // ---- colour ----

    #[test]
    fn p6_reads_interleaved_bands_bip() {
        let a = read(b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06").unwrap();
        expect_bytes(&a, Org::Bip, (2, 1, 3), &[1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn p3_ignores_maxval_and_truncates_values() {
        // C-observed: P3 reads any maxval; 300 becomes 44.
        let a = read(b"P3\n1 1\n1000\n300 2 3\n").unwrap();
        expect_bytes(&a, Org::Bip, (1, 1, 3), &[44, 2, 3]);
    }

    #[test]
    fn p6_rejects_maxval_above_255() {
        assert_eq!(
            read_err(b"P6\n1 1\n1000\n\x01\x02\x03"),
            "Unable to read ppm file f.pnm. Odd maxval 1000."
        );
    }

    // ---- short files ----

    #[test]
    fn short_pixel_data_is_an_error_with_the_byte_count() {
        assert_eq!(
            read_err(b"P5\n4 1\n255\n\x01\x02"),
            "Error reading 4 bytes from pgm file f.pnm."
        );
        assert_eq!(
            read_err(b"P6\n2 1\n255\n\x01\x02\x03"),
            "Error reading 6 bytes from ppm file f.pnm."
        );
        assert_eq!(
            read_err(b"P5\n2 1\n65535\n\xff\xff\x00"),
            "Error reading 4 bytes from pgm file f.pnm."
        );
    }

    #[test]
    fn header_cut_off_before_maxval_is_a_short_read() {
        // C: the missing maxval reads as -1, which takes the raw path with 2 bytes.
        assert_eq!(
            read_err(b"P5\n2 1\n"),
            "Error reading 2 bytes from pgm file f.pnm."
        );
    }

    #[test]
    fn plain_comment_running_to_end_of_file_reads_as_missing() {
        // C hangs here (get_int loops on EOF inside a comment). This is the fixed
        // behaviour: the comment ends at EOF, so both values are missing.
        let a = read(b"P2\n2 1\n255\n# unterminated").unwrap();
        expect_bytes(&a, Org::Bsq, (2, 1, 1), &[255, 255]);
    }

    // ---- report line ----

    #[test]
    fn report_line_matches_c_verbose_text() {
        let a = read(b"P5\n2 2\n255\n\x01\x02\x03\x04").unwrap();
        assert_eq!(
            report_line("/x/a.pgm", &a),
            "/x/a.pgm: PNM bsq image: 2x2x1, 8 bits"
        );
        let s = read(b"P5\n2 1\n65535\n\x00\x01\x00\x02").unwrap();
        assert_eq!(
            report_line("s.pgm", &s),
            "s.pgm: PNM bsq image: 2x1x1, 16 bits"
        );
        let c = read(b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06").unwrap();
        assert_eq!(
            report_line("c.ppm", &c),
            "c.ppm: PNM bip image: 2x1x3, 8 bits"
        );
    }

    // ---- writers ----

    fn bytes_array(org: Org, dims: (usize, usize, usize), data: Vec<u8>) -> Array {
        let shape = Shape::new(dims.0, dims.1, dims.2);
        Array::new(org, shape, ArrayData::Byte(data)).unwrap()
    }

    #[test]
    fn pgm_bytes_header_then_data() {
        // C-observed: `write` of 2x2x1 bsq byte gives P5 header then 4 bytes.
        let a = bytes_array(Org::Bsq, (2, 2, 1), vec![1, 2, 3, 4]);
        assert_eq!(pgm_bytes(&a).unwrap(), b"P5\n2 2\n255\n\x01\x02\x03\x04");
    }

    #[test]
    fn pgm_bil_and_bip_with_one_band_write_the_same_bytes() {
        let bil = bytes_array(Org::Bil, (2, 2, 1), vec![1, 2, 3, 4]);
        let bip = bytes_array(Org::Bip, (2, 2, 1), vec![1, 2, 3, 4]);
        assert_eq!(pgm_bytes(&bil).unwrap(), b"P5\n2 2\n255\n\x01\x02\x03\x04");
        assert_eq!(pgm_bytes(&bip).unwrap(), b"P5\n2 2\n255\n\x01\x02\x03\x04");
    }

    #[test]
    fn ppm_bytes_bip_three_bands() {
        // C-observed: a 2x1x3 bip byte array writes P6 and its 6 bytes.
        let a = bytes_array(Org::Bip, (2, 1, 3), vec![1, 2, 3, 4, 5, 6]);
        assert_eq!(
            ppm_bytes(&a).unwrap(),
            b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06"
        );
    }

    #[test]
    fn pgm_checks_in_c_order() {
        let int = Array::zeroed(Org::Bsq, Shape::new(2, 2, 1), Format::Int).unwrap();
        assert_eq!(
            pgm_bytes(&int),
            Err(PnmError::Check("Data for PGM file must be byte()"))
        );
        let three = bytes_array(Org::Bip, (2, 2, 3), vec![0; 12]);
        assert_eq!(
            pgm_bytes(&three),
            Err(PnmError::Check("Data for PGM file must have depth=1"))
        );
    }

    #[test]
    fn ppm_checks_in_c_order() {
        let one = bytes_array(Org::Bsq, (2, 2, 1), vec![0; 4]);
        assert_eq!(
            ppm_bytes(&one),
            Err(PnmError::Check("Data for PPM output must have depth=3"))
        );
        let bil = bytes_array(Org::Bil, (2, 2, 3), vec![0; 12]);
        assert_eq!(
            ppm_bytes(&bil),
            Err(PnmError::Check("Data for PPM output must be in BIP format"))
        );
        let bsq = bytes_array(Org::Bsq, (2, 2, 3), vec![0; 12]);
        assert_eq!(
            ppm_bytes(&bsq),
            Err(PnmError::Check("Data for PPM output must be in BIP format"))
        );
    }

    #[test]
    fn write_refuses_existing_file_without_force() {
        let dir = scratch_dir("refuse");
        let path = dir.join("w.pgm");
        std::fs::write(&path, b"old").unwrap();
        let a = bytes_array(Org::Bsq, (2, 2, 1), vec![1, 2, 3, 4]);
        let err = write_pgm(&a, &path, false).unwrap_err();
        assert_eq!(
            err.to_string(),
            format!(
                "File {p} already exists.\nWriting of PGM file {p} failed.",
                p = path.display()
            )
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"old", "existing file kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_with_force_replaces_the_file() {
        let dir = scratch_dir("force");
        let path = dir.join("w.pgm");
        std::fs::write(&path, b"old old old old old old").unwrap();
        let a = bytes_array(Org::Bsq, (2, 2, 1), vec![1, 2, 3, 4]);
        write_pgm(&a, &path, true).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            b"P5\n2 2\n255\n\x01\x02\x03\x04"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_to_missing_directory_reports_the_reason() {
        let dir = scratch_dir("missing");
        let path = dir.join("no-such-dir").join("w.ppm");
        let a = bytes_array(Org::Bip, (2, 2, 3), vec![0; 12]);
        let err = write_ppm(&a, &path, true).unwrap_err();
        let text = err.to_string();
        assert!(
            text.starts_with(&format!(
                "Unable to write file {}. Reason: No such file or directory.",
                path.display()
            )),
            "{text}"
        );
        assert!(
            text.ends_with(&format!("Writing of PPM file {} failed.", path.display())),
            "{text}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn scratch_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("davinci-io-pnm-{}-{tag}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
