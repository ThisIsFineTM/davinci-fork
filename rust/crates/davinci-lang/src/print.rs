//! Printing a statement's value.
//!
//! To port from: `c/pp.c` (`pp_print`, `pp_print_var`, `dump_var`). Only the scalar forms the
//! slice produces are here: integers print as `%d` then a tab and a newline, strings print in
//! double quotes and a newline.

use davinci_core::{ArrayData, Var};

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
            let number = match array.data() {
                ArrayData::Byte(d) => i64::from(*d.first()?),
                ArrayData::Short(d) => i64::from(*d.first()?),
                ArrayData::Int(d) => i64::from(*d.first()?),
                ArrayData::Long(d) => *d.first()?,
                ArrayData::Float(_) | ArrayData::Double(_) => return None,
            };
            Some(format!("{number}\t\n").into_bytes())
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

    /// Arrays of other sizes, and float arrays, are not printed yet: `None`, so the caller
    /// refuses them.
    #[kani::proof]
    fn multi_element_and_float_arrays_are_not_printed() {
        let two = Var::Array(
            Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Byte(vec![1, 2])).expect("two"),
        );
        assert!(format_value(&two).is_none());
        let float = Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Float(vec![1.0])).expect("one"),
        );
        assert!(format_value(&float).is_none());
    }
}
