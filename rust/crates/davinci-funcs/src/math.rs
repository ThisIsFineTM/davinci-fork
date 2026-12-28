//! Element-wise and type-conversion functions.
//!
//! The casts `int`, `long`, `float`, `double`, `byte`, `short` (and the aliases `char`, `atol`,
//! `atod`, which C serves with the same functions) convert one element. [`convert`] is C `ff_conv`
//! on that element.
//!
//! To port from: `c/ff.c` (`ff_conv`), `c/ff.h` (the table rows that name each cast), `c/pp_math.c`
//! (`extract_int`, `extract_long`, `extract_float`, `extract_double`), `c/parser.h` (`saturate`).
//!
//! C converts a float or a double to an integer with `(int)` or `(long)`. For a value that does not
//! fit, and for NaN, that conversion is undefined. The oracle is x86, where it gives the minimum of
//! the type, so [`float_to_int`] and [`float_to_long`] do the same.

use std::f64::consts::PI;

use davinci_core::{Array, ArrayData, Format, Org, Shape, Var};

/// A 1x1x1 number as a cast reads it: an integer of any format, or a float or double. Every integer
/// format fits in `i64` and every float fits in `f64`, so nothing is lost on the way in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Number {
    Integer(i64),
    Real(f64),
}

/// The types a cast converts to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cast {
    Byte,
    Short,
    Int,
    Long,
    Float,
    Double,
}

/// C `(int)` of a double or a float: truncates toward zero. A value outside `int`, and NaN, give
/// `INT_MIN`.
pub fn float_to_int(value: f64) -> i32 {
    let t = value.trunc();
    if (-2_147_483_648.0..=2_147_483_647.0).contains(&t) {
        t as i32
    } else {
        i32::MIN
    }
}

/// C `(long)` of a double or a float: truncates toward zero. A value outside `long`, and NaN, give
/// `LONG_MIN`.
pub fn float_to_long(value: f64) -> i64 {
    let t = value.trunc();
    if (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&t) {
        t as i64
    } else {
        i64::MIN
    }
}

/// C `extract_int`: an integer is cut to 32 bits (`(int)` of a `long` wraps), and a real goes
/// through [`float_to_int`].
fn extract_int(value: Number) -> i32 {
    match value {
        Number::Integer(i) => i as i32,
        Number::Real(r) => float_to_int(r),
    }
}

/// C `ff_conv` on one element: `value` converted to `to`, with C's saturation. A byte is clamped to
/// `0..=255` and a short to `-32768..=32767`, after `extract_int`. An int or a long keeps what
/// `extract_int` or `extract_long` gives. A float or a double rounds to nearest, and a value out of
/// float range becomes infinity.
pub fn convert(to: Cast, value: Number) -> Var {
    let data = match to {
        Cast::Byte => ArrayData::Byte(vec![extract_int(value).clamp(0, 255) as u8]),
        Cast::Short => ArrayData::Short(vec![
            extract_int(value).clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
        ]),
        Cast::Int => ArrayData::Int(vec![extract_int(value)]),
        Cast::Long => ArrayData::Long(vec![match value {
            Number::Integer(i) => i,
            Number::Real(r) => float_to_long(r),
        }]),
        // An integer rounds straight to float, not through double.
        Cast::Float => ArrayData::Float(vec![match value {
            Number::Integer(i) => i as f32,
            Number::Real(r) => r as f32,
        }]),
        Cast::Double => ArrayData::Double(vec![match value {
            Number::Integer(i) => i as f64,
            Number::Real(r) => r,
        }]),
    };
    Var::Array(
        Array::new(Org::Bsq, Shape::new(1, 1, 1), data).expect("one element fills a 1x1x1 shape"),
    )
}

impl Number {
    /// The value as C's `extract_double` reads it: an integer widened to double, a real as it is.
    pub fn to_f64(self) -> f64 {
        match self {
            Number::Integer(i) => i as f64,
            Number::Real(r) => r,
        }
    }
}

/// A C function of one double, as `ff_dfunc` calls it. The rows of `c/ff.h` that name one; the
/// degree forms are `c/ff.c`'s own helpers. `None` for any other name. `my_round` and `floor`
/// and `abs` are not here yet.
pub fn unary(name: &str) -> Option<fn(f64) -> f64> {
    let f: fn(f64) -> f64 = match name {
        "cos" => f64::cos,
        "sin" => f64::sin,
        "tan" => f64::tan,
        "acos" => f64::acos,
        "asin" => f64::asin,
        "atan" => f64::atan,
        "cosd" => cosd,
        "sind" => sind,
        "tand" => tand,
        "acosd" => acosd,
        "asind" => asind,
        "atand" => atand,
        "sqrt" => f64::sqrt,
        "log10" => f64::log10,
        "log" | "ln" => f64::ln,
        "exp" => f64::exp,
        "ceil" => f64::ceil,
        "round" => f64::round,
        _ => return None,
    };
    Some(f)
}

/// C `cosd`, `sind`, `tand` (`c/ff.c`): the radian function of `theta * M_PI / 180.0`, in that order
/// of operations.
fn cosd(theta: f64) -> f64 {
    (theta * PI / 180.0).cos()
}

fn sind(theta: f64) -> f64 {
    (theta * PI / 180.0).sin()
}

fn tand(theta: f64) -> f64 {
    (theta * PI / 180.0).tan()
}

/// C `acosd`, `asind`, `atand`: the inverse in radians, then `* 180.0 / M_PI`.
fn acosd(theta: f64) -> f64 {
    theta.acos() * 180.0 / PI
}

fn asind(theta: f64) -> f64 {
    theta.asin() * 180.0 / PI
}

fn atand(theta: f64) -> f64 {
    theta.atan() * 180.0 / PI
}

/// The `ff_dfunci` functions of `c/ff.h`, which give an int: `isnan` is 1 or 0, and `isinf` is 1
/// for +infinity, -1 for -infinity and 0 otherwise, as glibc's `isinf` gives it.
pub fn predicate(name: &str) -> Option<fn(f64) -> i32> {
    let f: fn(f64) -> i32 = match name {
        "isnan" => |x| i32::from(x.is_nan()),
        "isinf" => |x| {
            if x == f64::INFINITY {
                1
            } else if x == f64::NEG_INFINITY {
                -1
            } else {
                0
            }
        },
        _ => return None,
    };
    Some(f)
}

/// The format `ff_dfunc` stores its result in: a double for a long or a double, else a float.
pub fn dfunc_format(input: Format) -> Format {
    match input {
        Format::Long | Format::Double => Format::Double,
        _ => Format::Float,
    }
}

/// A 1x1x1 array of `format` holding `value`. A float rounds `value` to nearest, as C's `(float)`
/// store does. Any other format is stored as a double.
pub fn real(format: Format, value: f64) -> Var {
    let data = match format {
        Format::Float => ArrayData::Float(vec![value as f32]),
        _ => ArrayData::Double(vec![value]),
    };
    Var::Array(
        Array::new(Org::Bsq, Shape::new(1, 1, 1), data).expect("one element fills a 1x1x1 shape"),
    )
}

/// C `ID_POW` on two numeric scalars, the same as `^`: `pp_math` in `c/pp_math.c`, `DO_MATH_LOOP`
/// for two integers and `apply_real` for a real operand. Both operands take the promoted format.
/// An integer result is `(T2)_S_(pow(v1, v2))`, stored with C's saturation or cast; a real one is
/// `pow` rounded to the format.
///
/// `davinci-lang/src/eval/ops.rs` holds the same arithmetic for `^`, private to that module. Keep
/// the two in step until `^` and `pow` share one function.
pub fn power(a: (Format, Number), b: (Format, Number)) -> Var {
    let format = Format::promote(a.0, b.0);
    match (a.1, b.1) {
        (Number::Integer(x), Number::Integer(y)) => {
            let r = (x as f64).powf(y as f64);
            let stored = match format {
                Format::Byte => saturate(r, 0.0, 255.0) as i64,
                Format::Short => saturate(r, f64::from(i16::MIN), f64::from(i16::MAX)) as i64,
                Format::Int => i64::from(float_to_int(r)),
                _ => float_to_long(r),
            };
            int_var(format, stored)
        }
        (x, y) => {
            let x = round_to(format, x.to_f64());
            let y = round_to(format, y.to_f64());
            real(format, round_to(format, x.powf(y)))
        }
    }
}

/// C's `saturate(v, lo, hi)` macro: `v > lo ? (v < hi ? v : hi) : lo`. NaN takes `lo`.
fn saturate(v: f64, lo: f64, hi: f64) -> f64 {
    if v > lo {
        if v < hi { v } else { hi }
    } else {
        lo
    }
}

/// `value` in `format` as C's float conversion gives it. A double keeps the value.
fn round_to(format: Format, value: f64) -> f64 {
    match format {
        Format::Float => f64::from(value as f32),
        _ => value,
    }
}

/// A 1x1x1 integer array of `format`. The value wraps into byte, short and int as C's stores do;
/// a long keeps it. Only integer formats reach here.
fn int_var(format: Format, value: i64) -> Var {
    let data = match format {
        Format::Byte => ArrayData::Byte(vec![value as u8]),
        Format::Short => ArrayData::Short(vec![value as i16]),
        Format::Long => ArrayData::Long(vec![value]),
        _ => ArrayData::Int(vec![value as i32]),
    };
    Var::Array(
        Array::new(Org::Bsq, Shape::new(1, 1, 1), data).expect("one element fills a 1x1x1 shape"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int_of(var: &Var) -> i64 {
        let Var::Array(a) = var else {
            panic!("not an array")
        };
        match a.data() {
            ArrayData::Byte(d) => i64::from(d[0]),
            ArrayData::Short(d) => i64::from(d[0]),
            ArrayData::Int(d) => i64::from(d[0]),
            ArrayData::Long(d) => d[0],
            other => panic!("not an integer: {other:?}"),
        }
    }

    fn format_of(var: &Var) -> Format {
        let Var::Array(a) = var else {
            panic!("not an array")
        };
        match a.data() {
            ArrayData::Byte(_) => Format::Byte,
            ArrayData::Short(_) => Format::Short,
            ArrayData::Int(_) => Format::Int,
            ArrayData::Long(_) => Format::Long,
            ArrayData::Float(_) => Format::Float,
            ArrayData::Double(_) => Format::Double,
        }
    }

    #[test]
    fn a_real_that_does_not_fit_int_is_int_min() {
        assert_eq!(float_to_int(3e9), i32::MIN);
        assert_eq!(float_to_int(-3e9), i32::MIN);
        assert_eq!(float_to_int(f64::NAN), i32::MIN);
        assert_eq!(float_to_int(-2_147_483_648.0), i32::MIN);
        assert_eq!(float_to_int(-5.7), -5);
        // Truncation first: 2147483647.9 is 2147483647, which fits.
        assert_eq!(float_to_int(2_147_483_647.9), i32::MAX);
        assert_eq!(float_to_int(2_147_483_648.0), i32::MIN);
    }

    #[test]
    fn a_real_that_does_not_fit_long_is_long_min() {
        assert_eq!(float_to_long(1e19), i64::MIN);
        assert_eq!(float_to_long(3e9), 3_000_000_000);
        assert_eq!(float_to_long(f64::INFINITY), i64::MIN);
    }

    #[test]
    fn an_integer_wraps_to_int_and_saturates_to_byte_and_short() {
        // C `(int)` of a long: 4294967301 is 5 in 32 bits.
        assert_eq!(
            int_of(&convert(Cast::Int, Number::Integer(4_294_967_301))),
            5
        );
        assert_eq!(
            int_of(&convert(Cast::Int, Number::Integer(3_000_000_000))),
            -1_294_967_296
        );
        assert_eq!(int_of(&convert(Cast::Byte, Number::Integer(300))), 255);
        assert_eq!(int_of(&convert(Cast::Byte, Number::Integer(-5))), 0);
        assert_eq!(
            int_of(&convert(Cast::Byte, Number::Integer(4_294_967_301))),
            5
        );
        assert_eq!(
            int_of(&convert(Cast::Short, Number::Integer(40_000))),
            32_767
        );
        assert_eq!(
            int_of(&convert(Cast::Short, Number::Integer(-40_000))),
            -32_768
        );
    }

    #[test]
    fn a_real_saturates_to_byte_and_short_after_int() {
        assert_eq!(int_of(&convert(Cast::Byte, Number::Real(256.9))), 255);
        assert_eq!(int_of(&convert(Cast::Byte, Number::Real(-0.5))), 0);
        assert_eq!(int_of(&convert(Cast::Byte, Number::Real(2.5e9))), 0);
        assert_eq!(int_of(&convert(Cast::Short, Number::Real(3e9))), -32_768);
    }

    #[test]
    fn a_cast_has_its_own_format() {
        let n = Number::Integer(3);
        assert_eq!(format_of(&convert(Cast::Byte, n)), Format::Byte);
        assert_eq!(format_of(&convert(Cast::Short, n)), Format::Short);
        assert_eq!(format_of(&convert(Cast::Int, n)), Format::Int);
        assert_eq!(format_of(&convert(Cast::Long, n)), Format::Long);
        assert_eq!(format_of(&convert(Cast::Float, n)), Format::Float);
        assert_eq!(format_of(&convert(Cast::Double, n)), Format::Double);
    }

    #[test]
    fn a_float_rounds_to_nearest_and_overflows_to_infinity() {
        let Var::Array(a) = convert(Cast::Float, Number::Integer(16_777_217)) else {
            panic!("not an array")
        };
        assert_eq!(a.data(), &ArrayData::Float(vec![16_777_216.0]));
        let Var::Array(a) = convert(Cast::Float, Number::Real(1e39)) else {
            panic!("not an array")
        };
        assert_eq!(a.data(), &ArrayData::Float(vec![f32::INFINITY]));
    }
}
