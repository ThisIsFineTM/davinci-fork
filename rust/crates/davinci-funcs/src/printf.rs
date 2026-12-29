//! `sprintf`: a format string filled from davinci values.
//!
//! Ported from: `c/printf.c` (`do_sprintf`, `escape`, `getchr`, `getstr`, `getint`, `getlong`,
//! `getdouble`), and glibc's `vsprintf` for the conversions `c d i o u x X s e E f g G`.
//!
//! The format is used again until the arguments run out. Any error gives nothing at all. Where C
//! reads past the format (a `%` that ends it), reads an unset width (a `*` of zero) or reads an
//! argument that is not there (`%f` with none), this module does what the same format does with the
//! other conversions. C also expands the escapes in the script's own string; here it is not changed.

use davinci_core::Var;

use crate::generate::{first_double, first_int, first_long};

/// An argument after the format, read already. `Unset` is a name that has no value, and `NoValue` is
/// a function's argument that was given one.
#[derive(Debug, Clone, PartialEq)]
pub enum FormatArg {
    Var(Var),
    Unset(String),
    NoValue,
}

/// Why a format gave nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// The arguments ran out in the middle of the format. C says nothing.
    MissingArgument,
    /// A message C writes to stderr with no newline after it.
    Unterminated(Vec<u8>),
    /// A message that is a line.
    Message(String),
}

type Result<T> = std::result::Result<T, FormatError>;

/// The flags of a conversion (`#-+ 0`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Flags {
    alternate: bool,
    left: bool,
    plus: bool,
    space: bool,
    zero: bool,
}

/// What stands between a `%` and its conversion character.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Spec {
    flags: Flags,
    width: usize,
    precision: Option<usize>,
}

/// The arguments, taken from the front.
struct Args<'a>(std::slice::Iter<'a, FormatArg>);

impl<'a> Args<'a> {
    /// The next argument, or `None` for one that is of no type a conversion reads.
    fn next(&mut self) -> Result<Option<&'a Var>> {
        match self.0.next() {
            Some(FormatArg::Var(var)) => Ok(Some(var)),
            Some(FormatArg::NoValue) => Ok(None),
            Some(FormatArg::Unset(name)) => Err(FormatError::Message(format!(
                "error: Variable not found: {name}"
            ))),
            None => Err(FormatError::MissingArgument),
        }
    }

    /// The next argument, which must be numeric. Its first element is read.
    fn number(&mut self) -> Result<&'a Var> {
        match self.next()? {
            Some(var @ Var::Array(_)) => Ok(var),
            _ => Err(FormatError::Message(
                "error: sprintf: Expected a value".to_owned(),
            )),
        }
    }

    fn string(&mut self) -> Result<&'a [u8]> {
        match self.next()? {
            Some(Var::Str(bytes)) => Ok(c_str(bytes)),
            _ => Err(FormatError::Message(
                "sprintf: Expected a string".to_owned(),
            )),
        }
    }

    /// The character of `%c`: a number's low byte, or the first byte of a string. Any other value
    /// gives NUL (C leaves the character unset).
    fn character(&mut self) -> Result<u8> {
        Ok(match self.next()? {
            Some(var @ Var::Array(_)) => first_int(var) as u8,
            Some(Var::Str(bytes)) => bytes.first().copied().unwrap_or(0),
            _ => 0,
        })
    }
}

/// C `do_sprintf`: `format` filled from `args`.
pub fn sprintf(format: &[u8], args: &[FormatArg]) -> Result<Vec<u8>> {
    let format = escape(c_str(format));
    let mut args = Args(args.iter());
    let mut out = Vec::with_capacity(format.len());
    // Set at the end of the format and cleared by a conversion, so a format with none is not used
    // again for ever.
    let mut ended = false;
    let mut at = 0;
    loop {
        let rest = &format[at..];
        let Some(percent) = rest.iter().position(|&b| b == b'%') else {
            if ended {
                return Err(missing_character());
            }
            ended = true;
            out.extend_from_slice(rest);
            if args.0.as_slice().is_empty() {
                return Ok(out);
            }
            at = 0;
            continue;
        };
        out.extend_from_slice(&rest[..percent]);
        at += percent + 1;
        if format.get(at) == Some(&b'%') {
            out.push(b'%');
            at += 1;
            continue;
        }
        let (spec, length) = parse_spec(&format[at..], &mut args)?;
        at += length;
        let Some(&character) = format.get(at) else {
            return Err(missing_character());
        };
        at += 1;
        convert(&mut out, character, spec, &mut args)?;
        ended = false;
    }
}

fn missing_character() -> FormatError {
    FormatError::Unterminated(b"missing format character".to_vec())
}

/// The flags, width and precision at the start of `text`, and how many bytes they take. A `*` takes
/// an argument: a negative width is the `-` flag, and a negative precision is none.
fn parse_spec(text: &[u8], args: &mut Args) -> Result<(Spec, usize)> {
    let mut spec = Spec::default();
    let mut at = 0;
    while let Some(byte) = text.get(at) {
        match byte {
            b'#' => spec.flags.alternate = true,
            b'-' => spec.flags.left = true,
            b'+' => spec.flags.plus = true,
            b' ' => spec.flags.space = true,
            b'0' => spec.flags.zero = true,
            _ => break,
        }
        at += 1;
    }
    if text.get(at) == Some(&b'*') {
        let width = first_int(args.number()?);
        spec.flags.left |= width < 0;
        spec.width = width.unsigned_abs() as usize;
        at += 1;
    } else {
        spec.width = digits(text, &mut at);
    }
    if text.get(at) == Some(&b'.') {
        at += 1;
        if text.get(at) == Some(&b'*') {
            spec.precision = usize::try_from(first_int(args.number()?)).ok();
            at += 1;
        } else {
            spec.precision = Some(digits(text, &mut at));
        }
    }
    Ok((spec, at))
}

/// The decimal number at `at`, which moves past it. No digits give 0.
fn digits(text: &[u8], at: &mut usize) -> usize {
    let mut value = 0usize;
    while let Some(digit) = text.get(*at).filter(|b| b.is_ascii_digit()) {
        value = value
            .saturating_mul(10)
            .saturating_add(usize::from(digit - b'0'));
        *at += 1;
    }
    value
}

/// Adds one conversion to `out`.
fn convert(out: &mut Vec<u8>, character: u8, spec: Spec, args: &mut Args) -> Result<()> {
    let known = matches!(
        character,
        b'c' | b's' | b'd' | b'i' | b'o' | b'u' | b'x' | b'X' | b'e' | b'E' | b'f' | b'g' | b'G'
    );
    if !known {
        let mut message = b"illegal format character ".to_vec();
        message.push(character);
        return Err(FormatError::Unterminated(message));
    }
    reserve(out, spec)?;
    match character {
        b'c' => match args.character()? {
            // C adds the result as a string, which the NUL ends: only the padding before it is left.
            0 if spec.flags.left => {}
            0 => out.resize(out.len() + spec.width.saturating_sub(1), b' '),
            byte => pad(out, spec, false, b"", &[byte]),
        },
        b's' => {
            let text = args.string()?;
            let length = spec.precision.unwrap_or(text.len()).min(text.len());
            pad(out, spec, false, b"", &text[..length]);
        }
        b'd' | b'i' => {
            let value = first_int(args.number()?);
            let text = value.unsigned_abs().to_string();
            integer(out, spec, sign(spec.flags, value < 0), &text);
        }
        // C reads `%o` as an int and prints it as a long.
        b'o' => {
            let value = i64::from(first_int(args.number()?)) as u64;
            octal(out, spec, value);
        }
        b'u' => {
            let value = first_long(args.number()?) as u64;
            integer(out, spec, b"", &value.to_string());
        }
        b'x' | b'X' => {
            let value = first_long(args.number()?) as u64;
            let (prefix, text): (&[u8], _) = if character == b'x' {
                (b"0x", format!("{value:x}"))
            } else {
                (b"0X", format!("{value:X}"))
            };
            let shown = spec.flags.alternate && value != 0;
            integer(out, spec, if shown { prefix } else { b"" }, &text);
        }
        _ => {
            let value = first_double(args.number()?);
            real(out, spec, character, value);
        }
    }
    Ok(())
}

/// Makes room for the width and the precision, so that a size the machine cannot hold is an error
/// and not an abort. glibc refuses one past `INT_MAX`.
fn reserve(out: &mut Vec<u8>, spec: Spec) -> Result<()> {
    let widest = spec.width.max(spec.precision.unwrap_or(0));
    if widest >= i32::MAX as usize || out.try_reserve(widest).is_err() {
        return Err(FormatError::Message(
            "sprintf: field width or precision is too large".to_owned(),
        ));
    }
    Ok(())
}

/// The sign of a signed conversion.
fn sign(flags: Flags, negative: bool) -> &'static [u8] {
    match (negative, flags.plus, flags.space) {
        (true, _, _) => b"-",
        (_, true, _) => b"+",
        (_, _, true) => b" ",
        _ => b"",
    }
}

/// `prefix` and `body` in a field of the width: spaces before them, zeros between them when `zeros`
/// is set, or spaces after them with the `-` flag.
fn pad(out: &mut Vec<u8>, spec: Spec, zeros: bool, prefix: &[u8], body: &[u8]) {
    let fill = spec.width.saturating_sub(prefix.len() + body.len());
    let start = out.len();
    if !spec.flags.left && !zeros {
        out.resize(start + fill, b' ');
    }
    out.extend_from_slice(prefix);
    if !spec.flags.left && zeros {
        out.resize(start + prefix.len() + fill, b'0');
    }
    out.extend_from_slice(body);
    if spec.flags.left {
        out.resize(out.len() + fill, b' ');
    }
}

/// An integer's digits, with zeros up to the precision. Zero with a precision of zero has no digits.
/// The `0` flag pads only when there is no precision.
fn integer(out: &mut Vec<u8>, spec: Spec, prefix: &[u8], text: &str) {
    let Some(precision) = spec.precision else {
        return pad(out, spec, spec.flags.zero, prefix, text.as_bytes());
    };
    let text = if precision == 0 && text == "0" {
        ""
    } else {
        text
    };
    pad(
        out,
        spec,
        false,
        prefix,
        format!("{text:0>precision$}").as_bytes(),
    );
}

/// `%o`. The `#` flag raises the precision until the first digit is a zero.
fn octal(out: &mut Vec<u8>, spec: Spec, value: u64) {
    let text = format!("{value:o}");
    let mut spec = spec;
    if spec.flags.alternate {
        match spec.precision {
            Some(precision) if value != 0 || precision == 0 => {
                let digits = if value == 0 { 0 } else { text.len() };
                spec.precision = Some(precision.max(digits + 1));
            }
            // The zero is a digit, so the `0` flag pads before it.
            None if value != 0 => {
                return pad(
                    out,
                    spec,
                    spec.flags.zero,
                    b"",
                    format!("0{text}").as_bytes(),
                );
            }
            _ => {}
        }
    }
    integer(out, spec, b"", &text);
}

/// Past this many digits a double has only zeros, in fixed and in exponent form. Rust's formatter
/// takes a precision of at most `u16::MAX`, so the rest of a longer one is added as zeros.
const EXACT_DIGITS: usize = 1100;

/// `%e %E %f %g %G`.
fn real(out: &mut Vec<u8>, spec: Spec, character: u8, value: f64) {
    let prefix = sign(spec.flags, value.is_sign_negative());
    let value = value.abs();
    if !value.is_finite() {
        let upper = character.is_ascii_uppercase();
        let word: &[u8] = match (value.is_nan(), upper) {
            (true, false) => b"nan",
            (true, true) => b"NAN",
            (false, false) => b"inf",
            (false, true) => b"INF",
        };
        return pad(out, spec, false, prefix, word);
    }
    let alternate = spec.flags.alternate;
    let precision = spec.precision.unwrap_or(6);
    let mut text = match character {
        b'f' => fixed(value, precision, alternate),
        b'e' | b'E' => scientific(value, precision, alternate),
        _ => general(value, precision.max(1), alternate),
    };
    if character.is_ascii_uppercase() {
        text.make_ascii_uppercase();
    }
    pad(out, spec, spec.flags.zero, prefix, text.as_bytes());
}

/// `%f` of a value that is not negative.
fn fixed(value: f64, precision: usize, point: bool) -> String {
    let exact = precision.min(EXACT_DIGITS);
    let mut text = format!("{value:.exact$}");
    if precision == 0 && point {
        text.push('.');
    }
    text.extend(std::iter::repeat_n('0', precision - exact));
    text
}

/// The digits of `%e` and the exponent, which is at least two digits long when printed.
fn mantissa(value: f64, precision: usize, point: bool) -> (String, i32) {
    let exact = precision.min(EXACT_DIGITS);
    let text = format!("{value:.exact$e}");
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let mut digits = digits.to_owned();
    if precision == 0 && point {
        digits.push('.');
    }
    digits.extend(std::iter::repeat_n('0', precision - exact));
    (digits, exponent.parse().unwrap_or(0))
}

fn with_exponent(digits: &str, exponent: i32) -> String {
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{digits}e{sign}{:02}", exponent.unsigned_abs())
}

/// `%e` of a value that is not negative.
fn scientific(value: f64, precision: usize, point: bool) -> String {
    let (digits, exponent) = mantissa(value, precision, point);
    with_exponent(&digits, exponent)
}

/// `%g` with `significant` digits (at least 1): the fixed form when the exponent, taken after
/// rounding, is in `-4..significant`, and the exponent form otherwise. Without `#` the zeros that end
/// the fraction are dropped.
fn general(value: f64, significant: usize, alternate: bool) -> String {
    let (digits, exponent) = mantissa(value, significant - 1, alternate);
    // Both sides are far inside `i64`: the exponent of a double has three digits.
    let last = significant as i64 - 1 - i64::from(exponent);
    if exponent >= -4 && last >= 0 {
        let text = fixed(value, last as usize, alternate);
        if alternate {
            text
        } else {
            without_zeros(&text).to_owned()
        }
    } else if alternate {
        with_exponent(&digits, exponent)
    } else {
        with_exponent(without_zeros(&digits), exponent)
    }
}

/// `text` without the zeros that end its fraction, and without a point that ends it.
fn without_zeros(text: &str) -> &str {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        text
    }
}

/// C `escape`: the backslash escapes of a format, expanded. An octal escape has up to three digits
/// and is cut to a byte. An escape that gives NUL ends the format. Any other character stands for
/// itself, and a backslash that ends the format is kept.
fn escape(format: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(format.len());
    let mut at = 0;
    while let Some(&byte) = format.get(at) {
        at += 1;
        if byte != b'\\' {
            out.push(byte);
            continue;
        }
        let Some(&escaped) = format.get(at) else {
            out.push(b'\\');
            break;
        };
        at += 1;
        let value = match escaped {
            b'a' => 7,
            b'b' => 8,
            b'f' => 12,
            b'n' => b'\n',
            b'r' => b'\r',
            b't' => b'\t',
            b'v' => 11,
            b'0'..=b'7' => {
                let mut value = u32::from(escaped - b'0');
                for _ in 0..2 {
                    let Some(digit @ b'0'..=b'7') = format.get(at) else {
                        break;
                    };
                    value = value * 8 + u32::from(digit - b'0');
                    at += 1;
                }
                value as u8
            }
            other => other,
        };
        if value == 0 {
            break;
        }
        out.push(value);
    }
    out
}

/// The bytes of a C string: up to the first NUL.
fn c_str(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

#[cfg(test)]
mod tests {
    use super::*;
    use davinci_core::{Array, ArrayData, Org, Shape};

    fn one(data: ArrayData) -> FormatArg {
        let array = Array::new(Org::Bsq, Shape::new(1, 1, 1), data).expect("one element");
        FormatArg::Var(Var::Array(array))
    }

    fn int(value: i32) -> FormatArg {
        one(ArrayData::Int(vec![value]))
    }

    fn text(format: &str, args: &[FormatArg]) -> Result<String> {
        sprintf(format.as_bytes(), args).map(|out| String::from_utf8(out).expect("utf8"))
    }

    #[test]
    fn a_percent_that_ends_the_format_is_missing_its_character() {
        // C reads past the format here, and prints whatever byte it finds.
        for format in ["%", "abc %", "%5", "%-08.3"] {
            assert_eq!(text(format, &[int(1)]), Err(missing_character()));
        }
    }

    #[test]
    fn a_star_of_zero_is_a_width_or_a_precision_of_zero() {
        // C passes too few values to `vsprintf` here.
        assert_eq!(text("%-*d|", &[int(0), int(42)]), Ok("42|".to_owned()));
        assert_eq!(
            text("%*.*d|", &[int(8), int(0), int(42)]),
            Ok("      42|".to_owned())
        );
    }

    #[test]
    fn a_missing_number_gives_nothing_for_every_conversion() {
        // C crashes on `%f`.
        for format in ["%d", "%f", "%f %f", "%s", "%c", "%*d"] {
            assert_eq!(text(format, &[]), Err(FormatError::MissingArgument));
        }
    }

    #[test]
    fn a_percent_sign_does_not_end_a_format_that_is_used_again() {
        // C cuts its own copy of the format at the `%%`.
        assert_eq!(
            text("%d%% x|", &[int(5), int(6)]),
            Ok("5% x|6% x|".to_owned())
        );
    }

    #[test]
    fn a_width_too_large_to_hold_is_an_error() {
        for format in ["%99999999999999999999999d", "%.2147483647d"] {
            assert!(matches!(
                text(format, &[int(1)]),
                Err(FormatError::Message(_))
            ));
        }
    }

    #[test]
    fn a_long_precision_is_exact_and_then_zeros() {
        let value = one(ArrayData::Double(vec![0.5]));
        let out = text("%.70000f", std::slice::from_ref(&value)).expect("formats");
        assert_eq!(out.len(), 70_002);
        assert!(out.starts_with("0.5000"));
        let out = text("%.70000e", &[value]).expect("formats");
        assert!(out.starts_with("5.000") && out.ends_with("0e-01"));
    }
}
