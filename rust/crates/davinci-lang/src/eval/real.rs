//! Real scalars: the value a real literal makes, and the reads the real operators use.
//!
//! To port from: `c/globals.c` (`make_sym`, the `FLOAT` and `DOUBLE` cases), `c/pp_math.c`
//! (`promote_format`, and the `(T1)` conversions that `DO_MATH_LOOP` makes on each operand).

use davinci_core::{Array, ArrayData, Format, Org, Shape, Var};

/// C `make_sym` for a real token (`real1`, `real2`, `ereal` in `c/lexer.l`): a float when the value
/// fits in float, else a double. A zero is a float. The text is read as `strtod` reads it, so an
/// out-of-range exponent gives infinity and an underflow gives zero.
pub(super) fn literal(text: &str) -> Var {
    let value: f64 = text.parse().expect("the lexer's real tokens parse as f64");
    let range = f64::from(f32::MIN_POSITIVE)..=f64::from(f32::MAX);
    let fits = value == 0.0 || range.contains(&value);
    real_var(if fits { Format::Float } else { Format::Double }, value)
}

/// A 1x1x1 float or double, as its format and value. Every float is exact in double.
pub(super) fn real_scalar(var: &Var) -> Option<(Format, f64)> {
    let Var::Array(array) = var else {
        return None;
    };
    if array.shape() != Shape::new(1, 1, 1) {
        return None;
    }
    match array.data() {
        ArrayData::Float(d) => Some((Format::Float, f64::from(*d.first()?))),
        ArrayData::Double(d) => Some((Format::Double, *d.first()?)),
        ArrayData::Byte(_) | ArrayData::Short(_) | ArrayData::Int(_) | ArrayData::Long(_) => None,
    }
}

/// `value` in `format`, as C's `(T1)` conversion gives it: a float rounds to nearest, a double keeps
/// the value.
pub(super) fn round_to(format: Format, value: f64) -> f64 {
    match format {
        Format::Float => f64::from(value as f32),
        _ => value,
    }
}

/// A 1x1x1 array of `format` holding `value`. `value` must already be rounded to `format`, as
/// [`round_to`] gives it. A format other than float is stored as a double.
pub(super) fn real_var(format: Format, value: f64) -> Var {
    let data = match format {
        Format::Float => ArrayData::Float(vec![value as f32]),
        _ => ArrayData::Double(vec![value]),
    };
    Var::Array(
        Array::new(Org::Bsq, Shape::new(1, 1, 1), data).expect("one element fills a 1x1x1 shape"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_of(var: &Var) -> Option<Format> {
        real_scalar(var).map(|(format, _)| format)
    }

    #[test]
    fn a_literal_is_a_float_when_it_fits_and_a_double_when_not() {
        assert_eq!(format_of(&literal("1.5")), Some(Format::Float));
        assert_eq!(format_of(&literal("1.")), Some(Format::Float));
        assert_eq!(format_of(&literal(".5")), Some(Format::Float));
        assert_eq!(format_of(&literal("0.0")), Some(Format::Float));
        // FLT_MAX is 3.4028234663852886e38: the largest float, so the edge is exact.
        assert_eq!(format_of(&literal("3.4028234e38")), Some(Format::Float));
        assert_eq!(format_of(&literal("3.4028235e38")), Some(Format::Double));
        assert_eq!(format_of(&literal("1e39")), Some(Format::Double));
        assert_eq!(format_of(&literal("1e-40")), Some(Format::Double));
        assert_eq!(format_of(&literal("1e400")), Some(Format::Double));
    }

    #[test]
    fn a_literal_reads_its_value() {
        assert_eq!(
            real_scalar(&literal("1.e5")),
            Some((Format::Float, 100000.0))
        );
        assert_eq!(real_scalar(&literal("1E+2")), Some((Format::Float, 100.0)));
        assert_eq!(
            real_scalar(&literal("1e400")),
            Some((Format::Double, f64::INFINITY))
        );
    }

    #[test]
    fn a_float_rounds_and_a_double_keeps_its_value() {
        assert_eq!(round_to(Format::Float, 16_777_217.0), 16_777_216.0);
        assert_eq!(round_to(Format::Double, 16_777_217.0), 16_777_217.0);
    }
}

/// Kani proofs of the real scalars. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use davinci_core::{Format, Var};

    use super::{literal, real_scalar, real_var, round_to};

    /// Rounding to float gives a float value, and a float is its own rounding. A double is kept.
    #[kani::proof]
    fn round_to_float_gives_a_float_and_is_idempotent() {
        let v: f64 = kani::any();
        kani::assume(!v.is_nan());
        let r = round_to(Format::Float, v);
        assert!(f64::from(r as f32) == r);
        assert!(round_to(Format::Float, r) == r);
        assert!(round_to(Format::Double, v) == v);
    }

    /// A value made by `real_var` reads back with its format and its value, for a float and a
    /// double. The value is rounded to its format first, as the callers do. Checked on fixed
    /// values, since a symbolic float conversion is too large for Kani.
    #[kani::proof]
    #[kani::unwind(12)]
    fn real_var_reads_back_its_format_and_value() {
        for v in [
            0.0,
            -0.0,
            1.5,
            -2.25,
            16_777_217.0,
            3.4e38,
            1e-45,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            for format in [Format::Float, Format::Double] {
                let value = round_to(format, v);
                assert!(real_scalar(&real_var(format, value)) == Some((format, value)));
            }
        }
    }

    /// A string is not a real scalar.
    #[kani::proof]
    fn real_scalar_rejects_a_string() {
        assert!(real_scalar(&Var::Str(vec![b'1'])).is_none());
    }

    /// A literal is a float when it fits in float, and a double when it does not. Zero is a float.
    /// These are concrete texts, since the parse itself is not symbolic.
    #[kani::proof]
    fn literal_is_a_float_when_it_fits_and_a_double_when_not() {
        assert!(real_scalar(&literal("1.5")) == Some((Format::Float, 1.5)));
        assert!(real_scalar(&literal("0.0")).map(|(f, _)| f) == Some(Format::Float));
        assert!(real_scalar(&literal("1e39")).map(|(f, _)| f) == Some(Format::Double));
        assert!(real_scalar(&literal("1e-50")).map(|(f, _)| f) == Some(Format::Double));
    }
}
