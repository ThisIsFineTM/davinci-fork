//! Printing a statement's value.
//!
//! To port from: `c/pp.c` (`pp_print`, `pp_print_var`, `dump_var`). Only the scalar forms the
//! slice produces are here: integers print as `%d`, floats and doubles as `%#.7g` (the `SCALE`
//! default), each then a tab and a newline. Strings print in double quotes and a newline.

use davinci_core::{ArrayData, Var};

/// C's `%#.7g`: seven significant digits, with trailing zeros kept. The exponent is taken after
/// rounding, and a fixed form is used when `-4 <= exponent < 7`. NaN and infinity print as C does,
/// with a sign only when the sign bit is set.
pub fn format_g7(value: f64) -> String {
    const PRECISION: i32 = 7;
    if value.is_nan() {
        return if value.is_sign_negative() {
            "-nan"
        } else {
            "nan"
        }
        .to_string();
    }
    if value.is_infinite() {
        return if value < 0.0 { "-inf" } else { "inf" }.to_string();
    }
    let scientific = format!("{:.*e}", (PRECISION - 1) as usize, value);
    let (mantissa, exponent) = scientific
        .split_once('e')
        .expect("`{:e}` always has an exponent");
    let exponent: i32 = exponent.parse().expect("`{:e}` exponent is an integer");
    if !(-4..PRECISION).contains(&exponent) {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{mantissa}e{sign}{:02}", exponent.abs())
    } else {
        let decimals = (PRECISION - 1 - exponent) as usize;
        format!("{value:.decimals$}")
    }
}

/// The bytes C prints for `value`, or `None` when the form is not ported yet (arrays).
pub fn format_value(value: &Var) -> Option<Vec<u8>> {
    match value {
        Var::Str(bytes) => {
            let mut out = Vec::with_capacity(bytes.len() + 3);
            out.push(b'"');
            out.extend_from_slice(bytes);
            out.extend_from_slice(b"\"\n");
            Some(out)
        }
        Var::Array(array) if array.shape().element_count().ok() == Some(1) => {
            let text = match array.data() {
                ArrayData::Byte(d) => i64::from(*d.first()?).to_string(),
                ArrayData::Short(d) => i64::from(*d.first()?).to_string(),
                ArrayData::Int(d) => i64::from(*d.first()?).to_string(),
                ArrayData::Long(d) => d.first()?.to_string(),
                ArrayData::Float(d) => format_g7(f64::from(*d.first()?)),
                ArrayData::Double(d) => format_g7(*d.first()?),
            };
            Some(format!("{text}\t\n").into_bytes())
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use davinci_core::{Array, Org, Shape};

    #[test]
    fn ints_print_with_a_tab() {
        let one = Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Byte(vec![1]))
                .expect("one element fills a 1x1x1 shape"),
        );
        assert_eq!(format_value(&one).as_deref(), Some(b"1\t\n".as_slice()));
    }

    #[test]
    fn strings_print_quoted() {
        assert_eq!(
            format_value(&Var::Str(b"abc".to_vec())).as_deref(),
            Some(b"\"abc\"\n".as_slice())
        );
    }

    #[test]
    fn floats_and_doubles_print_as_g7_with_a_tab() {
        let float = Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Float(vec![1.5])).expect("one"),
        );
        assert_eq!(
            format_value(&float).as_deref(),
            Some(b"1.500000\t\n".as_slice())
        );
        let double = Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Double(vec![1e39])).expect("one"),
        );
        assert_eq!(
            format_value(&double).as_deref(),
            Some(b"1.000000e+39\t\n".as_slice())
        );
    }

    /// The forms C's `%#.7g` gives, checked against the oracle's output (`basic/math-op/test-real-literal`).
    #[test]
    fn g7_matches_c() {
        assert_eq!(format_g7(1.5), "1.500000");
        assert_eq!(format_g7(0.0), "0.000000");
        assert_eq!(format_g7(-0.0), "-0.000000");
        assert_eq!(format_g7(100000.0), "100000.0");
        assert_eq!(format_g7(1000.0), "1000.000");
        assert_eq!(format_g7(0.015), "0.01500000");
        assert_eq!(format_g7(3.4028235e38), "3.402823e+38");
        assert_eq!(format_g7(1.5e-45), "1.500000e-45");
        assert_eq!(format_g7(123456.789), "123456.8");
        assert_eq!(format_g7(f64::INFINITY), "inf");
        assert_eq!(format_g7(f64::NEG_INFINITY), "-inf");
        assert_eq!(format_g7(f64::NAN), "nan");
        assert_eq!(format_g7(-f64::NAN), "-nan");
    }
}

/// Kani proofs of the value printer. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use davinci_core::{Array, ArrayData, Org, Shape, Var};

    use super::format_value;

    /// A string prints as its bytes in double quotes and a newline, for any bytes.
    #[kani::proof]
    #[kani::unwind(6)]
    fn strings_print_in_quotes_with_a_newline() {
        let len: usize = kani::any();
        kani::assume(len <= 3);
        let buf: [u8; 3] = kani::any();
        let text = buf[..len].to_vec();
        let out = format_value(&Var::Str(text.clone())).expect("strings print");
        assert!(out.len() == len + 3);
        assert!(out[0] == b'"');
        assert!(out[1..=len] == *text.as_slice());
        assert!(out[len + 1] == b'"');
        assert!(out[len + 2] == b'\n');
    }

    /// A one-element short array prints its value in decimal, then a tab and a newline. The
    /// digits are read back and must equal the element.
    #[kani::proof]
    #[kani::unwind(9)]
    fn one_element_integer_arrays_print_with_a_tab() {
        let v: i16 = kani::any();
        let var = Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Short(vec![v]))
                .expect("one element"),
        );
        let out = format_value(&var).expect("integers print");
        assert!(out.len() >= 3 && out.ends_with(b"\t\n"));
        let body = &out[..out.len() - 2];
        let (negative, digits) = match body.first() {
            Some(b'-') => (true, &body[1..]),
            _ => (false, body),
        };
        assert!(!digits.is_empty());
        let mut value: i64 = 0;
        for &d in digits {
            assert!(d.is_ascii_digit());
            value = value * 10 + i64::from(d - b'0');
        }
        if negative {
            value = -value;
        }
        assert!(value == i64::from(v));
    }

    /// Arrays of more than one element are not printed yet: `None`, so the caller refuses them.
    #[kani::proof]
    fn multi_element_arrays_are_not_printed() {
        let two = Var::Array(
            Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Byte(vec![1, 2])).expect("two"),
        );
        assert!(format_value(&two).is_none());
    }
}
