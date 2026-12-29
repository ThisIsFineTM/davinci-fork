//! Printing a statement's value.
//!
//! To port from: `c/pp.c` (`pp_print`, `pp_print_var`, `dump_var`). Integers print as `%d` (bytes
//! unsigned), longs as `%ld`, floats and doubles as `%#.7g` (the `SCALE` default), each then a tab;
//! a line ends in a newline. An array of more than one element first prints a summary line, and its
//! values follow only when it holds at most 100 elements. Strings print in double quotes and a
//! newline. A text prints a Text Buffer line, then its first 10 rows. A struct prints its count, then
//! its fields, each on a line indented four more than its struct, to a depth of two; a struct nested
//! deeper prints its count with `...`. A field of a struct prints as a summary, not its values.

use davinci_core::{Array, ArrayData, TextArray, Var, element_index};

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

/// C's `%.7g`: `format_g7` without the trailing zeros of its fraction, and without a bare `.`.
pub fn shortest_g7(value: f64) -> String {
    let full = format_g7(value);
    let (mantissa, exponent) = match full.find('e') {
        Some(at) => full.split_at(at),
        None => (full.as_str(), ""),
    };
    if !mantissa.contains('.') {
        return full;
    }
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    format!("{mantissa}{exponent}")
}

/// The most elements whose values print. C: `dump_var(v, 0, 100)` in `pp_print_var`.
const PRINT_LIMIT: usize = 100;

/// The most rows of a text whose rows print. C: `dump_var(v, indent+4, 10)` in `pp_print_var`.
const TEXT_ROW_LIMIT: usize = 10;

/// The most depth a struct prints. C: `DEPTH`, 2 by default (`c/globals.c`). `DEPTH` is a reserved
/// name here, so it cannot be set.
const STRUCT_DEPTH: usize = 2;

/// The bytes C prints for a statement's value: `pp_print_var` at the top level, with no name and no
/// indent. `None` when the form is not ported yet.
pub fn format_value(value: &Var) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    print_var(&mut out, value, None, 0, STRUCT_DEPTH)?;
    Some(out)
}

/// C's `pp_print_var`. A value that is named, or below the top level, starts with its indent, its
/// name (empty when it has none) and `: `. Then it prints its form. A struct prints its count and,
/// while `depth` is above zero, its fields one level down: each at `indent + 4`, with `depth - 1`.
fn print_var(
    out: &mut Vec<u8>,
    value: &Var,
    name: Option<&[u8]>,
    indent: usize,
    depth: usize,
) -> Option<()> {
    if indent > 0 || name.is_some() {
        out.resize(out.len() + indent, b' ');
        out.extend_from_slice(name.unwrap_or_default());
        out.extend_from_slice(b": ");
    }
    match value {
        Var::Str(bytes) => {
            out.push(b'"');
            out.extend_from_slice(bytes);
            out.extend_from_slice(b"\"\n");
        }
        Var::Array(array) => format_array(out, array, indent == 0)?,
        Var::Text(text) => format_text(out, text, indent),
        Var::Struct(structure) => {
            let count = structure.len();
            if depth > 0 {
                out.extend_from_slice(format!("struct, {count} elements\n").as_bytes());
                for field in structure.fields() {
                    print_var(
                        out,
                        &field.value,
                        field.name.as_deref(),
                        indent + 4,
                        depth - 1,
                    )?;
                }
            } else {
                out.extend_from_slice(format!("struct, {count} elements...\n").as_bytes());
            }
        }
    }
    Some(())
}

/// C's `pp_print_var` for a text: `Text Buffer with N lines of text`, with N the whole row count.
/// Then `dump_var` prints the first `TEXT_ROW_LIMIT` rows, each indented `indent + 4`, its number
/// from 1, `: ` and the row, and a newline. Rows are bytes and print as they are, so an empty row
/// leaves the `: ` at the end of its line.
fn format_text(out: &mut Vec<u8>, text: &TextArray, indent: usize) {
    out.extend_from_slice(format!("Text Buffer with {} lines of text\n", text.len()).as_bytes());
    for (i, row) in text.rows().iter().take(TEXT_ROW_LIMIT).enumerate() {
        out.resize(out.len() + indent + 4, b' ');
        out.extend_from_slice(format!("{}: ", i + 1).as_bytes());
        out.extend_from_slice(row);
        out.push(b'\n');
    }
}

/// C's `pp_print_var` for an array. One element prints its value alone. More elements print the
/// summary line, and at the top level (`top`) their values too, when there are at most `PRINT_LIMIT`
/// of them. A field of a struct prints the summary only. The byte count is grouped with commas, as
/// `commaize` does.
fn format_array(out: &mut Vec<u8>, array: &Array, top: bool) -> Option<()> {
    let shape = array.shape();
    let count = shape.element_count().ok()?;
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
    if count == 1 || (top && count <= PRINT_LIMIT) {
        dump_values(array, out)?;
    }
    Some(())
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

    /// Observed on the C binary as the text that `"" + x` gives (`basic/string-op/test-add-values`).
    #[test]
    fn shortest_g7_drops_trailing_zeros_as_c_does() {
        for (value, text) in [
            (0.0, "0"),
            (1.5, "1.5"),
            (1e30, "1e+30"),
            (100_000.0, "100000"),
            (1e7, "1e+07"),
            (12_345_678.0, "1.234568e+07"),
            (-1.0 / 3.0, "-0.3333333"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
        ] {
            assert_eq!(shortest_g7(value), text);
        }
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

    fn text(rows: &[&[u8]]) -> Var {
        Var::Text(TextArray::new(rows.iter().map(|r| r.to_vec()).collect()))
    }

    /// Expected text is what the C binary prints (`c/pp.c`), observed on the
    /// `basic/text/test-print-text` pin.
    #[test]
    fn a_text_prints_a_header_then_indented_numbered_rows() {
        assert_eq!(
            format_value(&text(&[b"abc", b"def"])).as_deref(),
            Some(b"Text Buffer with 2 lines of text\n    1: abc\n    2: def\n".as_slice())
        );
    }

    #[test]
    fn an_empty_row_keeps_its_colon_and_space() {
        assert_eq!(
            format_value(&text(&[b"a", b""])).as_deref(),
            Some(b"Text Buffer with 2 lines of text\n    1: a\n    2: \n".as_slice())
        );
    }

    #[test]
    fn a_text_with_no_rows_prints_its_header_alone() {
        assert_eq!(
            format_value(&text(&[])).as_deref(),
            Some(b"Text Buffer with 0 lines of text\n".as_slice())
        );
    }

    /// The header counts every row; only the first ten print.
    #[test]
    fn only_ten_rows_of_a_text_print() {
        let rows: Vec<Vec<u8>> = (1..=12).map(|i| format!("r{i}").into_bytes()).collect();
        let out = format_value(&Var::Text(TextArray::new(rows))).expect("prints");
        let out = String::from_utf8(out).expect("ascii");
        assert!(out.starts_with("Text Buffer with 12 lines of text\n    1: r1\n"));
        assert!(out.contains("    10: r10\n"));
        assert!(!out.contains("r11"));
        assert_eq!(out.lines().count(), 11);
    }

    /// Rows are bytes, not UTF-8, and print unchanged (C writes them with `%s`).
    #[test]
    fn rows_print_their_bytes_as_they_are() {
        assert_eq!(
            format_value(&text(&[b"caf\xe9\tx", b"\xff\xfe"])).as_deref(),
            Some(
                b"Text Buffer with 2 lines of text\n    1: caf\xe9\tx\n    2: \xff\xfe\n"
                    .as_slice()
            )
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
}

#[cfg(test)]
mod struct_tests {
    use super::*;
    use davinci_core::{Org, Shape, Structure, TextArray};

    fn int(value: i32) -> Var {
        Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Int(vec![value])).expect("one"),
        )
    }

    fn with(fields: &[(&str, Var)]) -> Var {
        let mut s = Structure::new();
        for (name, value) in fields {
            s.set(name.as_bytes(), value.clone());
        }
        Var::Struct(s)
    }

    fn print(value: &Var) -> String {
        String::from_utf8(format_value(value).expect("prints")).expect("ascii")
    }

    /// Expected text is what the C binary prints (`c/pp.c`, `pp_print_struct`), observed with
    /// `{a=1,b=2}`, `{1, a=2}` and the nested forms of `basic/struct/test-struct-constructor`.
    #[test]
    fn named_and_unnamed_fields_print_one_level_down() {
        assert_eq!(
            print(&with(&[("a", int(1)), ("b", int(2))])),
            "struct, 2 elements\n    a: 1\t\n    b: 2\t\n"
        );
        let mut s = Structure::new();
        s.push_unnamed(int(1));
        s.set(b"a", int(2));
        assert_eq!(
            print(&Var::Struct(s)),
            "struct, 2 elements\n    : 1\t\n    a: 2\t\n"
        );
        assert_eq!(
            print(&Var::Struct(Structure::new())),
            "struct, 0 elements\n"
        );
    }

    #[test]
    fn a_struct_nested_past_the_depth_prints_its_count_with_dots() {
        let deep = with(&[("a", with(&[("b", with(&[("c", int(1))]))]))]);
        assert_eq!(
            print(&deep),
            "struct, 1 elements\n    a: struct, 1 elements\n        b: struct, 1 elements...\n"
        );
    }

    #[test]
    fn fields_print_strings_arrays_texts_and_reals_as_at_top_level() {
        let text = Var::Text(TextArray::new(vec![b"x".to_vec(), b"y".to_vec()]));
        let array = Var::Array(
            Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Int(vec![1, 2])).expect("two"),
        );
        let real = Var::Array(
            Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Double(vec![1.5])).expect("one"),
        );
        assert_eq!(
            print(&with(&[
                ("r", Var::Str(b"text".to_vec())),
                ("t", text),
                ("n", array),
                ("s", real),
            ])),
            "struct, 4 elements\n    r: \"text\"\n    t: Text Buffer with 2 lines of text\n        1: x\n        2: y\n    n: 2x1x1 array of int, bsq format [8 bytes]\n    s: 1.500000\t\n"
        );
    }
}
