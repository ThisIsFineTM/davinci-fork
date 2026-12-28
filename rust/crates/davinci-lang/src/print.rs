//! Printing a statement's value.
//!
//! To port from: `c/pp.c` (`pp_print`, `pp_print_var`, `dump_var`). Integers print as `%d` (bytes
//! unsigned), longs as `%ld`, floats and doubles as `%#.7g` (the `SCALE` default), each then a tab;
//! a line ends in a newline. An array of more than one element first prints a summary line, and its
//! values follow only when it holds at most 100 elements. Strings print in double quotes and a
//! newline. Structs and text are not ported.

use davinci_core::{Array, ArrayData, Var, element_index};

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

/// The most elements whose values print. C: `dump_var(v, 0, 100)` in `pp_print_var`.
const PRINT_LIMIT: usize = 100;

/// The bytes C prints for `value`, or `None` when the form is not ported yet (structs, text).
pub fn format_value(value: &Var) -> Option<Vec<u8>> {
    match value {
        Var::Str(bytes) => {
            let mut out = Vec::with_capacity(bytes.len() + 3);
            out.push(b'"');
            out.extend_from_slice(bytes);
            out.extend_from_slice(b"\"\n");
            Some(out)
        }
        Var::Array(array) => format_array(array),
        _ => None,
    }
}

/// C's `pp_print_var` for an array at the top level. One element prints its value alone. More
/// elements print the summary line, then the values when there are at most `PRINT_LIMIT` of them.
/// The byte count is grouped with commas, as `commaize` does.
fn format_array(array: &Array) -> Option<Vec<u8>> {
    let shape = array.shape();
    let count = shape.element_count().ok()?;
    let mut out = Vec::new();
    if count != 1 {
        let bytes = count.checked_mul(array.format().storage_bytes())?;
        // C keeps each size in an `int` (`V_SIZE`), so a size from `create(-1,...)` prints as -1.
        out.extend_from_slice(
            format!(
                "{}x{}x{} array of {}, {} format [{} bytes]\n",
                shape.samples() as i32,
                shape.lines() as i32,
                shape.bands() as i32,
                array.format().name()?,
                array.org().name(),
                grouped(bytes),
            )
            .as_bytes(),
        );
    }
    if count <= PRINT_LIMIT {
        dump_values(array, &mut out)?;
    }
    Some(out)
}

/// C's `dump_var` for an array: band by band, line by line, sample by sample. Each value is followed
/// by a tab, each line by a newline, and each band of a cube with more than one band by one more
/// newline. A shape with no samples still prints its newlines.
fn dump_values(array: &Array, out: &mut Vec<u8>) -> Option<()> {
    let shape = array.shape();
    for z in 0..shape.bands() {
        for y in 0..shape.lines() {
            for x in 0..shape.samples() {
                let i = element_index(array.org(), shape, x, y, z).ok()?;
                let text = match array.data() {
                    ArrayData::Byte(d) => d.get(i)?.to_string(),
                    ArrayData::Short(d) => d.get(i)?.to_string(),
                    ArrayData::Int(d) => d.get(i)?.to_string(),
                    ArrayData::Long(d) => d.get(i)?.to_string(),
                    ArrayData::Float(d) => format_g7(f64::from(*d.get(i)?)),
                    ArrayData::Double(d) => format_g7(*d.get(i)?),
                };
                out.extend_from_slice(text.as_bytes());
                out.push(b'\t');
            }
            out.push(b'\n');
        }
        if shape.bands() > 1 {
            out.push(b'\n');
        }
    }
    Some(())
}

/// A decimal number with a comma before each group of three digits, as C's `commaize` writes it.
fn grouped(n: usize) -> String {
    let digits = n.to_string();
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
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

    fn print(array: Array) -> String {
        String::from_utf8(format_value(&Var::Array(array)).expect("prints")).expect("ascii")
    }

    /// Expected text is what the C binary prints (`c/pp.c`), observed with `c/build.sh` on the
    /// `basic/array/test-print-arrays` pin and on `create` probes of each format and organization.
    #[test]
    fn two_element_arrays_print_a_summary_then_values() {
        let ints =
            Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Int(vec![1, 2])).expect("two");
        assert_eq!(
            print(ints),
            "2x1x1 array of int, bsq format [8 bytes]\n1\t2\t\n"
        );
        let floats = Array::new(
            Org::Bsq,
            Shape::new(2, 1, 1),
            ArrayData::Float(vec![1.5, 2.5]),
        )
        .expect("two");
        assert_eq!(
            print(floats),
            "2x1x1 array of float, bsq format [8 bytes]\n1.500000\t2.500000\t\n"
        );
        let doubles = Array::new(
            Org::Bsq,
            Shape::new(2, 1, 1),
            ArrayData::Double(vec![1e39, 2e39]),
        )
        .expect("two");
        assert_eq!(
            print(doubles),
            "2x1x1 array of double, bsq format [16 bytes]\n1.000000e+39\t2.000000e+39\t\n"
        );
    }

    #[test]
    fn byte_short_and_long_print_as_c() {
        let bytes =
            Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Byte(vec![255, 0])).expect("two");
        assert_eq!(
            print(bytes),
            "2x1x1 array of byte, bsq format [2 bytes]\n255\t0\t\n"
        );
        let shorts = Array::new(
            Org::Bsq,
            Shape::new(2, 1, 1),
            ArrayData::Short(vec![-300, -293]),
        )
        .expect("two");
        assert_eq!(
            print(shorts),
            "2x1x1 array of short, bsq format [4 bytes]\n-300\t-293\t\n"
        );
        let longs = Array::new(
            Org::Bsq,
            Shape::new(2, 1, 1),
            ArrayData::Long(vec![-300, -293]),
        )
        .expect("two");
        assert_eq!(
            print(longs),
            "2x1x1 array of long, bsq format [16 bytes]\n-300\t-293\t\n"
        );
    }

    /// The values follow the coordinates, whatever the organization: element `(x, y, z)` is read
    /// through `element_index`. Values are placed in print order, 1 to 12.
    #[test]
    fn every_organization_prints_in_coordinate_order() {
        let shape = Shape::new(2, 2, 3);
        let expected = "2x2x3 array of int, {} format [48 bytes]\n1\t2\t\n3\t4\t\n\n5\t6\t\n7\t8\t\n\n9\t10\t\n11\t12\t\n\n";
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let mut data = vec![0i32; 12];
            let mut next = 1;
            for z in 0..3 {
                for y in 0..2 {
                    for x in 0..2 {
                        let i = element_index(org, shape, x, y, z).expect("in range");
                        data[i] = next;
                        next += 1;
                    }
                }
            }
            let text = print(Array::new(org, shape, ArrayData::Int(data)).expect("12"));
            assert_eq!(text, expected.replace("{}", org.name()));
        }
    }

    #[test]
    fn zero_size_shapes_print_their_newlines() {
        let empty =
            Array::zeroed(Org::Bsq, Shape::new(0, 2, 2), davinci_core::Format::Int).expect("zero");
        assert_eq!(
            print(empty),
            "0x2x2 array of int, bsq format [0 bytes]\n\n\n\n\n\n\n"
        );
        let no_lines =
            Array::zeroed(Org::Bsq, Shape::new(2, 0, 1), davinci_core::Format::Int).expect("zero");
        assert_eq!(
            print(no_lines),
            "2x0x1 array of int, bsq format [0 bytes]\n"
        );
    }

    /// C prints a size as an `int`: `create(-1,0,0)` holds `2^32 - 1` and prints `-1x0x0`.
    #[test]
    fn sizes_print_as_c_ints() {
        let negative = Array::zeroed(
            Org::Bsq,
            Shape::new(u32::MAX as usize, 0, 0),
            davinci_core::Format::Int,
        )
        .expect("zero");
        assert_eq!(
            print(negative),
            "-1x0x0 array of int, bsq format [0 bytes]\n"
        );
    }

    /// Values print for at most 100 elements. A 101-element array prints its summary only.
    #[test]
    fn values_print_up_to_one_hundred_elements() {
        let hundred = Array::zeroed(Org::Bsq, Shape::new(100, 1, 1), davinci_core::Format::Int)
            .expect("zero");
        let text = print(hundred);
        assert!(text.starts_with("100x1x1 array of int, bsq format [400 bytes]\n0\t0\t"));
        assert_eq!(text.lines().count(), 2);
        let too_many = Array::zeroed(Org::Bsq, Shape::new(101, 1, 1), davinci_core::Format::Int)
            .expect("zero");
        assert_eq!(
            print(too_many),
            "101x1x1 array of int, bsq format [404 bytes]\n"
        );
    }

    #[test]
    fn byte_counts_are_grouped_with_commas() {
        assert_eq!(grouped(400), "400");
        assert_eq!(grouped(1000), "1,000");
        assert_eq!(grouped(4000), "4,000");
        assert_eq!(grouped(1_000_000), "1,000,000");
        let big = Array::zeroed(Org::Bsq, Shape::new(1000, 1, 1), davinci_core::Format::Int)
            .expect("zero");
        assert_eq!(
            print(big),
            "1000x1x1 array of int, bsq format [4,000 bytes]\n"
        );
    }

    #[test]
    fn non_finite_elements_print_as_c() {
        let v = Array::new(
            Org::Bsq,
            Shape::new(2, 1, 1),
            ArrayData::Float(vec![f32::INFINITY, f32::NEG_INFINITY]),
        )
        .expect("two");
        assert_eq!(
            print(v),
            "2x1x1 array of float, bsq format [8 bytes]\ninf\t-inf\t\n"
        );
    }

    #[test]
    fn a_single_element_prints_its_value_alone() {
        let one = Array::new(
            Org::Bsq,
            Shape::new(1, 1, 1),
            ArrayData::Double(vec![0.015]),
        )
        .expect("one");
        assert_eq!(print(one), "0.01500000\t\n");
    }
}

/// Kani proofs of the value printer. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use davinci_core::{Array, ArrayData, Org, Shape, Var};

    use super::{format_g7, format_value};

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
    /// NaN prints as `nan`, or `-nan` when its sign bit is set, and infinity as `inf` or `-inf`,
    /// as C's `%#.7g` does. Checked on the four non-finite values: a symbolic float keeps the finite
    /// branches of `format_g7` in the model, and that is too large for Kani. Finite values are not
    /// proved here: the formatting is too large for Kani.
    #[kani::proof]
    #[kani::unwind(12)]
    fn non_finite_values_print_as_c_does() {
        for (v, expected) in [
            (f64::NAN, "nan"),
            (-f64::NAN, "-nan"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
        ] {
            assert!(format_g7(v) == expected);
        }
    }
}
