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
