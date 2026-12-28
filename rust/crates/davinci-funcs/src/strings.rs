//! String formatting and manipulation.
//!
//! To port from: `c/printf.c`, `c/misc.c`, and `c/string.c` (`ff_atoi`, `ff_atof`), which read a
//! number with `strtod`. [`strtod`] is that library call.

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
