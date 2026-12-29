//! String formatting and manipulation.
//!
//! To port from: `c/misc.c`, and `c/string.c` (`ff_atoi`, `ff_atof`), which read a
//! number with `strtod`. [`strtod`] is that library call. Also `c/ff.c` (`ff_cat`, `do_cat`,
//! `cat_string_text`, `cat_mixed_text`) and `c/ff_text.c` (`ff_delim`, `ff_delim_textarray`) for the
//! joins and the fields of strings and texts.

use davinci_core::{Array, ArrayData, Org, Shape, TextArray, Var};
use davinci_io::ascii;
pub use davinci_io::ascii::ExpandError;

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::system::Environment;

/// C `strtod(s, NULL)`: the value of the longest prefix of `s` that is a number, after leading white
/// space, and 0 when there is none. The text is read up to its first NUL byte, as a C string is.
///
/// It reads what glibc reads: a hexadecimal float (`0x1A`, `0x1p3`), `inf` or `infinity`, and `nan`
/// with an optional `(chars)`, besides decimal. The value of a decimal is correctly rounded, as
/// glibc's is. A hexadecimal value is accumulated in a double, so its last bit can differ; the
/// parity rules allow that.
pub fn strtod(bytes: &[u8]) -> f64 {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let s = &bytes[..end];
    let start = s
        .iter()
        .position(|&b| !matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r'))
        .unwrap_or(s.len());
    let (negative, body) = match s.get(start) {
        Some(b'-') => (true, &s[start + 1..]),
        Some(b'+') => (false, &s[start + 1..]),
        _ => (false, &s[start..]),
    };
    let value = hex_float(body)
        .or_else(|| decimal(body))
        .or_else(|| special(body))
        .unwrap_or(0.0);
    if negative { -value } else { value }
}

/// `0x` then hex digits, with an optional fraction and an optional binary exponent (`p`). `None`
/// when the text does not start with a hex digit after `0x` (or `0x.`), so `0x` alone is read as `0`.
fn hex_float(s: &[u8]) -> Option<f64> {
    let (&b'0', &b'x' | &b'X') = (s.first()?, s.get(1)?) else {
        return None;
    };
    let digit_at = |i: usize| s.get(i).is_some_and(u8::is_ascii_hexdigit);
    let starts = digit_at(2) || (s.get(2) == Some(&b'.') && digit_at(3));
    if !starts {
        return None;
    }
    let mut i = 2;
    let mut mantissa = 0.0_f64;
    let mut scale: i64 = 0;
    while digit_at(i) {
        mantissa = mantissa * 16.0 + hex_value(s[i]);
        i += 1;
    }
    if s.get(i) == Some(&b'.') {
        i += 1;
        while digit_at(i) {
            mantissa = mantissa * 16.0 + hex_value(s[i]);
            scale -= 4;
            i += 1;
        }
    }
    if let Some((exponent, _)) = exponent(s, i, b'p') {
        scale = scale.saturating_add(exponent);
    }
    Some(scale_by_power_of_two(mantissa, scale))
}

fn hex_value(b: u8) -> f64 {
    f64::from(char::from(b).to_digit(16).unwrap_or(0))
}

/// `m * 2^e`, in steps so that an intermediate power of two does not overflow or underflow on its
/// own.
fn scale_by_power_of_two(mut m: f64, mut e: i64) -> f64 {
    if m == 0.0 {
        return 0.0;
    }
    while e > 1000 && m.is_finite() {
        m *= 2f64.powi(1000);
        e -= 1000;
    }
    while e < -1000 && m != 0.0 {
        m *= 2f64.powi(-1000);
        e += 1000;
    }
    m * 2f64.powi(e as i32)
}

/// A decimal number: digits, an optional `.` and fraction, an optional exponent. `None` when there
/// is no digit at all.
fn decimal(s: &[u8]) -> Option<f64> {
    let digits = |from: usize| {
        let mut to = from;
        while s.get(to).is_some_and(u8::is_ascii_digit) {
            to += 1;
        }
        to
    };
    let int_end = digits(0);
    let (frac_start, frac_end) = if s.get(int_end) == Some(&b'.') {
        let end = digits(int_end + 1);
        (int_end + 1, end)
    } else {
        (int_end, int_end)
    };
    let int_part = &s[..int_end];
    let frac_part = &s[frac_start..frac_end];
    if int_part.is_empty() && frac_part.is_empty() {
        return None;
    }
    let mut text = String::new();
    text.push_str(if int_part.is_empty() {
        "0"
    } else {
        std::str::from_utf8(int_part).ok()?
    });
    text.push('.');
    text.push_str(if frac_part.is_empty() {
        "0"
    } else {
        std::str::from_utf8(frac_part).ok()?
    });
    // Without a `.`, `frac_end` is `int_end`, so the exponent follows the mantissa either way.
    if let Some((exponent, _)) = exponent(s, frac_end, b'e') {
        text.push('e');
        text.push_str(&exponent.to_string());
    }
    text.parse::<f64>().ok()
}

/// An exponent marker `marker` (either case) at `i`, then an optional sign and digits. Returns the
/// value and the index after it. `None` when no digit follows, so the marker is not read. The value
/// saturates, which is enough: any larger exponent already overflows or underflows.
fn exponent(s: &[u8], i: usize, marker: u8) -> Option<(i64, usize)> {
    if !s.get(i).is_some_and(|b| b.to_ascii_lowercase() == marker) {
        return None;
    }
    let mut j = i + 1;
    let negative = match s.get(j) {
        Some(b'-') => {
            j += 1;
            true
        }
        Some(b'+') => {
            j += 1;
            false
        }
        _ => false,
    };
    if !s.get(j).is_some_and(u8::is_ascii_digit) {
        return None;
    }
    let mut value: i64 = 0;
    while let Some(d) = s.get(j).filter(|b| b.is_ascii_digit()) {
        value = value
            .saturating_mul(10)
            .saturating_add(i64::from(d - b'0'))
            .min(1_000_000_000);
        j += 1;
    }
    Some((if negative { -value } else { value }, j))
}

/// `inf` (or `infinity`, of which `inf` is the prefix, so the value is the same), and `nan`, in any
/// case. The `(chars)` after `nan` do not change the value, so they are not read.
fn special(s: &[u8]) -> Option<f64> {
    let word = |w: &[u8]| s.len() >= w.len() && s[..w.len()].eq_ignore_ascii_case(w);
    if word(b"inf") {
        Some(f64::INFINITY)
    } else if word(b"nan") {
        Some(f64::NAN)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decimal_reads_the_longest_prefix() {
        assert_eq!(strtod(b"12"), 12.0);
        assert_eq!(strtod(b"  -3.9xyz"), -3.9);
        assert_eq!(strtod(b"1e3"), 1000.0);
        assert_eq!(strtod(b"1e"), 1.0);
        assert_eq!(strtod(b"1e+"), 1.0);
        assert_eq!(strtod(b"1."), 1.0);
        assert_eq!(strtod(b".5"), 0.5);
        assert_eq!(strtod(b"+7"), 7.0);
        assert_eq!(strtod(b" \t 42"), 42.0);
        assert_eq!(strtod(b"3e9"), 3e9);
        assert_eq!(strtod(b"1e400"), f64::INFINITY);
        assert_eq!(strtod(b"1e-400"), 0.0);
    }

    #[test]
    fn no_number_is_zero() {
        assert_eq!(strtod(b""), 0.0);
        assert_eq!(strtod(b"abc"), 0.0);
        assert_eq!(strtod(b"-"), 0.0);
        assert_eq!(strtod(b"."), 0.0);
        assert_eq!(strtod(b"e5"), 0.0);
    }

    #[test]
    fn hexadecimal_and_special_words_are_read_as_glibc_reads_them() {
        assert_eq!(strtod(b"0x1A"), 26.0);
        assert_eq!(strtod(b"0x1p3"), 8.0);
        assert_eq!(strtod(b"0x1.8p1"), 3.0);
        assert_eq!(strtod(b"0x"), 0.0);
        assert_eq!(strtod(b"0x1p"), 1.0);
        assert_eq!(strtod(b"inf"), f64::INFINITY);
        assert_eq!(strtod(b"-Infinity"), f64::NEG_INFINITY);
        assert!(strtod(b"nan").is_nan());
        assert!(strtod(b"nan(12)").is_nan());
    }

    #[test]
    fn the_text_ends_at_a_nul_byte() {
        assert_eq!(strtod(b"7\x003"), 7.0);
    }
}

/// The bytes of a C string: up to the first NUL.
fn c_str(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

/// C `ff_cat`'s axis name, compared without case: `x` is 0, `y` is 1, `z` is 2.
pub fn cat_axis(name: &[u8]) -> Option<usize> {
    match c_str(name).to_ascii_lowercase().as_slice() {
        b"x" => Some(0),
        b"y" => Some(1),
        b"z" => Some(2),
        _ => None,
    }
}

/// C `do_cat` for two objects along `axis` (0 x, 1 y, 2 z): the checks C makes, then the join of two
/// numeric cubes, or of two strings or texts. The error is C's `parse_error` text.
pub fn cat_pair(ob1: &Var, ob2: &Var, axis: usize) -> Result<Var, &'static str> {
    let improper = |v: &Var| !matches!(v, Var::Array(_) | Var::Str(_) | Var::Text(_));
    if improper(ob1) || improper(ob2) {
        return Err("cat(), improper object specified");
    }
    let numeric = |v: &Var| matches!(v, Var::Array(_));
    if numeric(ob1) != numeric(ob2) {
        return Err("cat(), Can't mix numbers with non-numbers!");
    }
    match (ob1, ob2) {
        (Var::Array(a), Var::Array(b)) => cat_arrays(a, b, axis).map(Var::Array),
        _ => cat_string_text(ob1, ob2, axis),
    }
}

/// C `do_cat` on two numeric cubes: one format, one organization, and equal sizes on the other two
/// axes, checked in that order. The elements go in storage order, so along the stored axis that
/// `axis` is, a run of `a` alternates with a run of `b`.
fn cat_arrays(a: &Array, b: &Array, axis: usize) -> Result<Array, &'static str> {
    if a.format() != b.format() {
        return Err("cat(), Data formats must match.");
    }
    if a.org() != b.org() {
        return Err("cat(), Data organization must match.");
    }
    let sizes = |array: &Array| {
        let shape = array.shape();
        [shape.samples(), shape.lines(), shape.bands()]
    };
    let (mut size, other) = (sizes(a), sizes(b));
    if (0..3).any(|i| i != axis && size[i] != other[i]) {
        return Err("Axis must match");
    }
    // The axes from the fastest to the slowest in storage (C `orders`).
    let stored = match a.org() {
        Org::Bsq => [0, 1, 2],
        Org::Bil => [0, 2, 1],
        Org::Bip => [2, 0, 1],
    };
    let at = stored.iter().position(|&i| i == axis).unwrap_or(0);
    let faster: usize = stored[..at].iter().map(|&i| size[i]).product();
    let slower: usize = stored[at + 1..].iter().map(|&i| size[i]).product();
    let runs = [faster * size[axis], faster * other[axis]];
    let data = match (a.data(), b.data()) {
        (ArrayData::Byte(x), ArrayData::Byte(y)) => ArrayData::Byte(alternate(x, y, runs, slower)),
        (ArrayData::Short(x), ArrayData::Short(y)) => {
            ArrayData::Short(alternate(x, y, runs, slower))
        }
        (ArrayData::Int(x), ArrayData::Int(y)) => ArrayData::Int(alternate(x, y, runs, slower)),
        (ArrayData::Long(x), ArrayData::Long(y)) => ArrayData::Long(alternate(x, y, runs, slower)),
        (ArrayData::Float(x), ArrayData::Float(y)) => {
            ArrayData::Float(alternate(x, y, runs, slower))
        }
        (ArrayData::Double(x), ArrayData::Double(y)) => {
            ArrayData::Double(alternate(x, y, runs, slower))
        }
        // The formats are equal, checked above.
        _ => return Err("cat(), Data formats must match."),
    };
    size[axis] += other[axis];
    Array::new(a.org(), Shape::new(size[0], size[1], size[2]), data).map_err(|_| "Axis must match")
}

/// `count` times: the next `runs[0]` elements of `a`, then the next `runs[1]` of `b`.
fn alternate<T: Copy>(a: &[T], b: &[T], runs: [usize; 2], count: usize) -> Vec<T> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    for i in 0..count {
        out.extend_from_slice(&a[i * runs[0]..(i + 1) * runs[0]]);
        out.extend_from_slice(&b[i * runs[1]..(i + 1) * runs[1]]);
    }
    out
}

/// C `cat_string_text`: strings and texts joined along `axis`. Rows and strings are C strings.
fn cat_string_text(ob1: &Var, ob2: &Var, axis: usize) -> Result<Var, &'static str> {
    if axis == 2 {
        return Err("Invalid axis specified");
    }
    match (ob1, ob2) {
        (Var::Str(a), Var::Str(b)) if axis == 1 => Ok(Var::Text(TextArray::new(vec![
            c_str(a).to_vec(),
            c_str(b).to_vec(),
        ]))),
        (Var::Str(a), Var::Str(b)) => Ok(Var::Str(concat(a, b))),
        (Var::Text(a), Var::Text(b)) if axis == 1 => {
            let rows = a
                .rows()
                .iter()
                .chain(b.rows())
                .map(|row| c_str(row).to_vec())
                .collect();
            Ok(Var::Text(TextArray::new(rows)))
        }
        (Var::Text(a), Var::Text(b)) => {
            if a.len() != b.len() {
                return Err("Objects must have equal number of rows");
            }
            let rows = a
                .rows()
                .iter()
                .zip(b.rows())
                .map(|(x, y)| concat(x, y))
                .collect();
            Ok(Var::Text(TextArray::new(rows)))
        }
        (Var::Text(text), Var::Str(string)) => Ok(Var::Text(mixed(text, string, true, axis))),
        (Var::Str(string), Var::Text(text)) => Ok(Var::Text(mixed(text, string, false, axis))),
        // `cat_pair` passes only strings and texts here.
        _ => Err("cat(), improper object specified"),
    }
}

/// C `cat_mixed_text`: a text and a string. Along x the string joins every row, before it when
/// `text_first` is false. Along y it is an extra row, at the bottom when `text_first` is true.
fn mixed(text: &TextArray, string: &[u8], text_first: bool, axis: usize) -> TextArray {
    let string = c_str(string);
    let rows: Vec<Vec<u8>> = if axis == 0 {
        text.rows()
            .iter()
            .map(|row| {
                if text_first {
                    concat(row, string)
                } else {
                    concat(string, row)
                }
            })
            .collect()
    } else {
        let rows = text.rows().iter().map(|row| c_str(row).to_vec());
        if text_first {
            rows.chain([string.to_vec()]).collect()
        } else {
            [string.to_vec()].into_iter().chain(rows).collect()
        }
    };
    TextArray::new(rows)
}

/// `a` then `b`, each up to its NUL (C `strcpy` then `strcat`).
fn concat(a: &[u8], b: &[u8]) -> Vec<u8> {
    [c_str(a), c_str(b)].concat()
}

/// C `strtok(s, delim)`, counted: the `item`-th token of `s` (1-based), where a token is a run of
/// bytes with none of `delim`'s bytes, and empty runs are skipped. Both are C strings.
pub fn nth_token(s: &[u8], delim: &[u8], item: i64) -> Option<Vec<u8>> {
    let delim = c_str(delim);
    let mut count = 0;
    for token in c_str(s)
        .split(|b| delim.contains(b))
        .filter(|token| !token.is_empty())
    {
        count += 1;
        if count == item {
            return Some(token.to_vec());
        }
    }
    None
}

/// C `ff_delim_textarray`: field `item` (1-based) of each row, where a run of the one-byte `delim`
/// separates fields. A `delim` longer than one byte is refused, as C refuses it.
pub fn delim_text(text: &TextArray, delim: &[u8], item: i64) -> Result<TextArray, &'static str> {
    let delim = c_str(delim);
    if delim.len() > 1 {
        return Err("Single character delimiters only");
    }
    // An empty `delim` is C's NUL byte, which no row holds.
    let d = delim.first().copied();
    let rows = text
        .rows()
        .iter()
        .map(|row| field(c_str(row), d, item))
        .collect();
    Ok(TextArray::new(rows))
}

/// One row of `delim_text`: the bytes of field `item`, read as C does.
fn field(row: &[u8], d: Option<u8>, item: i64) -> Vec<u8> {
    let mut out = Vec::new();
    let mut hit: i64 = 0;
    let mut j = 0;
    let mut end = false;
    while j < row.len() && !end {
        if Some(row[j]) == d {
            while j < row.len() && Some(row[j]) == d {
                j += 1;
            }
            // C backs off one byte before the loop's step; the run has at least one byte.
            j -= 1;
            hit += 1;
        } else if hit + 1 == item {
            out.push(row[j]);
        } else if hit == item {
            end = true;
        }
        j += 1;
    }
    out
}

/// The bytes of a numeric cube as C holds them: each element in native byte order, in storage order.
pub fn raw_bytes(array: &Array) -> Vec<u8> {
    match array.data() {
        ArrayData::Byte(v) => v.clone(),
        ArrayData::Short(v) => v.iter().flat_map(|x| x.to_ne_bytes()).collect(),
        ArrayData::Int(v) => v.iter().flat_map(|x| x.to_ne_bytes()).collect(),
        ArrayData::Long(v) => v.iter().flat_map(|x| x.to_ne_bytes()).collect(),
        ArrayData::Float(v) => v.iter().flat_map(|x| x.to_ne_bytes()).collect(),
        ArrayData::Double(v) => v.iter().flat_map(|x| x.to_ne_bytes()).collect(),
    }
}

/// Why `read_lines` gave no text. `Expand` is the name that did not locate (C prints its message
/// and then "Cannot find file"). `Open` is the located name that did not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadLinesError {
    Expand(ExpandError),
    Open(Vec<u8>),
}

/// C `dv_locate_file` (`c/dvio.c`): a file name with its `$NAME` and `~` expanded. Names with a URL
/// scheme download in C, and are not ported.
pub fn locate_file(filename: &[u8], env: &Environment) -> Result<Vec<u8>, ExpandError> {
    let filename = c_str(filename);
    let lower = filename.to_ascii_lowercase();
    if [&b"file:"[..], b"http:", b"https:", b"ftp:", b"sftp:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
    {
        return Err(ExpandError::NotPorted("a remote file name"));
    }
    ascii::expand_filename(filename, |name| env.get(name))
}

/// C `ff_read_lines` after its arguments: `filename` is located by [`locate_file`], then read a line
/// at a time with `max_line` (C's `maxlinecount`, 0 for the default). Messages go to `messages`, in
/// order.
pub fn read_lines(
    filename: &[u8],
    max_line: i64,
    env: &Environment,
    messages: &mut Vec<String>,
) -> Result<TextArray, ReadLinesError> {
    let path = locate_file(filename, env).map_err(ReadLinesError::Expand)?;
    let max_line = if max_line == 0 { 1_000_000 } else { max_line };
    ascii::read_lines(Path::new(OsStr::from_bytes(&path)), max_line, messages)
        .map_err(|_| ReadLinesError::Open(path))
}

#[cfg(test)]
mod join_and_split_tests {
    use super::*;

    fn text(rows: &[&str]) -> TextArray {
        TextArray::new(rows.iter().map(|r| r.as_bytes().to_vec()).collect())
    }

    #[test]
    fn strings_join_along_x_and_split_into_a_text_along_y() {
        let s = |t: &str| Var::Str(t.as_bytes().to_vec());
        assert_eq!(cat_pair(&s("abc"), &s("def"), 0), Ok(s("abcdef")));
        assert_eq!(
            cat_pair(&s("abc"), &s("def"), 1),
            Ok(Var::Text(text(&["abc", "def"])))
        );
    }

    #[test]
    fn a_string_joins_each_row_or_becomes_a_row() {
        let t = Var::Text(text(&["a", "b"]));
        let s = Var::Str(b"x".to_vec());
        assert_eq!(cat_pair(&t, &s, 0), Ok(Var::Text(text(&["ax", "bx"]))));
        assert_eq!(cat_pair(&s, &t, 0), Ok(Var::Text(text(&["xa", "xb"]))));
        assert_eq!(cat_pair(&t, &s, 1), Ok(Var::Text(text(&["a", "b", "x"]))));
        assert_eq!(cat_pair(&s, &t, 1), Ok(Var::Text(text(&["x", "a", "b"]))));
    }

    #[test]
    fn texts_need_equal_rows_along_x() {
        let a = Var::Text(text(&["a"]));
        let b = Var::Text(text(&["b", "c"]));
        assert_eq!(
            cat_pair(&a, &b, 0),
            Err("Objects must have equal number of rows")
        );
        assert_eq!(cat_pair(&a, &b, 1), Ok(Var::Text(text(&["a", "b", "c"]))));
        assert_eq!(cat_pair(&a, &b, 2), Err("Invalid axis specified"));
    }

    #[test]
    fn a_number_and_a_string_do_not_mix() {
        let s = Var::Str(b"x".to_vec());
        let n = Var::Array(
            davinci_core::Array::zeroed(
                davinci_core::Org::Bsq,
                davinci_core::Shape::new(1, 1, 1),
                davinci_core::Format::Int,
            )
            .unwrap(),
        );
        assert_eq!(
            cat_pair(&s, &n, 0),
            Err("cat(), Can't mix numbers with non-numbers!")
        );
    }

    /// Expected order observed on the C binary (`basic/array/test-cat-numbers`).
    #[test]
    fn cubes_join_along_the_stored_axis() {
        let cube = |org, first: i32| {
            let data = (first..first + 4).collect();
            let shape = Shape::new(2, 1, 2);
            Var::Array(Array::new(org, shape, ArrayData::Int(data)).unwrap())
        };
        let joined = |org, axis| match cat_pair(&cube(org, 0), &cube(org, 10), axis) {
            Ok(Var::Array(array)) => (array.shape(), array.data().clone()),
            other => panic!("not an array: {other:?}"),
        };
        assert_eq!(
            joined(Org::Bsq, 0),
            (
                Shape::new(4, 1, 2),
                ArrayData::Int(vec![0, 1, 10, 11, 2, 3, 12, 13])
            )
        );
        assert_eq!(
            joined(Org::Bip, 2),
            (
                Shape::new(2, 1, 4),
                ArrayData::Int(vec![0, 1, 10, 11, 2, 3, 12, 13])
            )
        );
        assert_eq!(
            joined(Org::Bil, 1),
            (
                Shape::new(2, 2, 2),
                ArrayData::Int(vec![0, 1, 2, 3, 10, 11, 12, 13])
            )
        );
    }

    #[test]
    fn strtok_splits_on_any_delimiter_byte_and_skips_empty_fields() {
        assert_eq!(nth_token(b"a,b,,c", b",", 2), Some(b"b".to_vec()));
        assert_eq!(nth_token(b"a,b,,c", b",", 3), Some(b"c".to_vec()));
        assert_eq!(nth_token(b",,,", b",", 1), None);
        assert_eq!(nth_token(b"abc", b"", 1), Some(b"abc".to_vec()));
        assert_eq!(nth_token(b"abc", b"", 2), None);
    }

    #[test]
    fn a_text_field_follows_c_for_leading_and_trailing_delimiters() {
        let t = text(&["a\tb\tc", "\ta", "a\t"]);
        let f = |item| delim_text(&t, b"\t", item).unwrap();
        assert_eq!(f(2), text(&["b", "a", ""]));
        assert_eq!(f(1), text(&["a", "", "a"]));
        assert_eq!(f(3), text(&["c", "", ""]));
        assert_eq!(
            delim_text(&t, b"ab", 1),
            Err("Single character delimiters only")
        );
        assert_eq!(delim_text(&t, b"", 1).unwrap(), t);
    }

    #[test]
    fn raw_bytes_of_an_int_are_its_native_bytes() {
        let a = davinci_core::Array::new(
            davinci_core::Org::Bsq,
            davinci_core::Shape::new(1, 1, 1),
            davinci_core::ArrayData::Int(vec![5]),
        )
        .unwrap();
        assert_eq!(raw_bytes(&a), 5i32.to_ne_bytes().to_vec());
    }
}
