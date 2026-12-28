//! Binary and unary operators: integer, float and double scalars, and strings.
//!
//! To port from: `c/pp_math.c` (`pp_math`, `pp_math_strings`, `DO_MATH_LOOP`, `DO_RELOP_LOOP`),
//! `c/p.c` (`ID_UMINUS`).

use davinci_core::{Format, Var};

use super::real::{real_var, round_to};
use super::{Eval, Interp, Value, int_scalar, int_var, numeric_scalar};
use crate::ast::{BinOp, Expr};

impl Interp {
    /// Unary minus, C `ID_UMINUS`: `pp_math(NULL, ID_SUB, p1)`. The left operand is the byte zero,
    /// so the result is `0 - operand` in the promoted format. A byte result saturates at 0, as C's
    /// `-` does, so `-(1==1)` is 0. A failed operand has reported itself already, so the negation
    /// fails silently (C returns NULL for it).
    pub(super) fn negate(&mut self, operand: &Expr) -> Eval {
        let value = self.eval(operand)?;
        let var = match self.operand(value) {
            Ok(var) => var,
            Err(failed) => return Ok(failed),
        };
        let zero = int_var(Format::Byte, 0);
        Ok(self.apply(BinOp::Sub, &zero, &var))
    }

    /// `evaluate` on a binary node, then `pp_math`. Both operands run before the operation, so an
    /// `exit` in either one still runs, and names are read only after that.
    pub(super) fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> Eval {
        let a = self.eval(lhs)?;
        let b = self.eval(rhs)?;
        // C's `pp_math` takes a NULL left operand as the byte zero `VZERO` and goes on.
        let a = match a {
            Value::Failed => Value::Set(int_var(Format::Byte, 0)),
            other => other,
        };
        // A NULL right operand ends the operation before the left one is looked at, so no message
        // is printed for an unset left name.
        if matches!(b, Value::Failed) {
            return Ok(Value::Failed);
        }
        let a = match self.operand(a) {
            Ok(var) => var,
            Err(failed) => return Ok(failed),
        };
        let b = match self.operand(b) {
            Ok(var) => var,
            Err(failed) => return Ok(failed),
        };
        Ok(self.apply(op, &a, &b))
    }

    /// An operand of `pp_math`, read now. An unset name reports itself and the operation fails.
    fn operand(&mut self, value: Value) -> Result<Var, Value> {
        match self.resolve(value) {
            Value::Set(var) => Ok(var),
            Value::Name(name) => Err(self.fail(format!("error: Variable not found: {name}"))),
            Value::Failed => Err(Value::Failed),
        }
    }

    fn apply(&mut self, op: BinOp, a: &Var, b: &Var) -> Value {
        if matches!(a, Var::Str(_)) || matches!(b, Var::Str(_)) {
            return self.apply_strings(op, a, b);
        }
        let (Some((fa, x)), Some((fb, y))) = (int_scalar(a), int_scalar(b)) else {
            return self.apply_real(op, a, b);
        };
        let boolean = |t: bool| Value::Set(int_var(Format::Byte, i64::from(t)));
        match op {
            BinOp::Add => Value::Set(arithmetic(Format::promote(fa, fb), x.wrapping_add(y))),
            BinOp::Sub => Value::Set(arithmetic(Format::promote(fa, fb), x.wrapping_sub(y))),
            BinOp::Mul => Value::Set(arithmetic(Format::promote(fa, fb), x.wrapping_mul(y))),
            BinOp::Div => self.divide(Format::promote(fa, fb), x, y),
            BinOp::Mod => Value::Set(remainder(Format::promote(fa, fb), x, y)),
            BinOp::Pow => Value::Set(power(Format::promote(fa, fb), x, y)),
            BinOp::Or => boolean(x != 0 || y != 0),
            BinOp::And => boolean(x != 0 && y != 0),
            BinOp::Eq => boolean(x == y),
            BinOp::Ne => boolean(x != y),
            BinOp::Lt => boolean(x < y),
            BinOp::Gt => boolean(x > y),
            BinOp::Le => boolean(x <= y),
            BinOp::Ge => boolean(x >= y),
        }
    }

    /// C `ID_DIV` on scalars: the quotient truncates toward zero, in the promoted format. A zero
    /// divisor stores 0 and prints `Division by zero, 1 times` (`pp_math`, `dzero`); the operation
    /// carries on. `wrapping_div` keeps the one overflow, `MIN / -1`, from trapping. The int case
    /// wraps through `int_var`, and long wraps here.
    fn divide(&mut self, format: Format, x: i64, y: i64) -> Value {
        if y == 0 {
            self.messages.push("Division by zero, 1 times".to_string());
            return Value::Set(int_var(format, 0));
        }
        Value::Set(arithmetic(format, x.wrapping_div(y)))
    }

    /// `pp_math` for a float or double operand, with the other one an integer or real scalar. The
    /// operation runs in `promote_format` of the two formats: a float with a long computes in double,
    /// and other pairs take the larger format. Each operand is first converted to that format, so a
    /// float rounds an int operand as C does. A result is rounded to the format too, which gives the
    /// float result C's `(float)` store gives. Relational results are bytes.
    fn apply_real(&mut self, op: BinOp, a: &Var, b: &Var) -> Value {
        let (Some((fa, x)), Some((fb, y))) = (numeric_scalar(a), numeric_scalar(b)) else {
            return self.not_ported("operations on arrays and non-integer values");
        };
        let format = Format::promote(fa, fb);
        let (x, y) = (round_to(format, x), round_to(format, y));
        let stored = |v: f64| Value::Set(real_var(format, round_to(format, v)));
        let boolean = |t: bool| Value::Set(int_var(Format::Byte, i64::from(t)));
        match op {
            BinOp::Add => stored(x + y),
            BinOp::Sub => stored(x - y),
            BinOp::Mul => stored(x * y),
            BinOp::Div => {
                // C: a zero divisor stores 0 and counts one division by zero, as for integers.
                if y == 0.0 {
                    self.messages.push("Division by zero, 1 times".to_string());
                    stored(0.0)
                } else {
                    stored(x / y)
                }
            }
            // C `fmod` and `pow` on doubles, stored in the format.
            BinOp::Mod => stored(x % y),
            BinOp::Pow => stored(x.powf(y)),
            BinOp::Or => boolean(x != 0.0 || y != 0.0),
            BinOp::And => boolean(x != 0.0 && y != 0.0),
            BinOp::Eq => boolean(x == y),
            BinOp::Ne => boolean(x != y),
            BinOp::Lt => boolean(x < y),
            BinOp::Gt => boolean(x > y),
            BinOp::Le => boolean(x <= y),
            BinOp::Ge => boolean(x >= y),
        }
    }

    /// `pp_math_strings`: concatenation and comparison of two strings. Any other operator on two
    /// strings gives the int 0, as C's `compare_strings` does. Mixed string and non-string operands
    /// print `unable to compare strings and non-strings` for every operator but `+`.
    fn apply_strings(&mut self, op: BinOp, a: &Var, b: &Var) -> Value {
        if matches!(op, BinOp::And | BinOp::Or) {
            return self.fail("Cannot perform boolean logic on type STRING or TEXT");
        }
        match (a, b) {
            (Var::Str(x), Var::Str(y)) => {
                let order = x.cmp(y);
                let compare = |t: bool| Value::Set(int_var(Format::Int, i64::from(t)));
                match op {
                    BinOp::Add => Value::Set(Var::Str([x.as_slice(), y.as_slice()].concat())),
                    BinOp::Eq => compare(order.is_eq()),
                    BinOp::Ne => compare(order.is_ne()),
                    BinOp::Lt => compare(order.is_lt()),
                    BinOp::Gt => compare(order.is_gt()),
                    BinOp::Le => compare(order.is_le()),
                    BinOp::Ge => compare(order.is_ge()),
                    // C `compare_strings` returns 0 for any other operator. The boolean operators
                    // were refused above.
                    BinOp::Sub
                    | BinOp::Mul
                    | BinOp::Div
                    | BinOp::Mod
                    | BinOp::Pow
                    | BinOp::And
                    | BinOp::Or => Value::Set(int_var(Format::Int, 0)),
                }
            }
            _ if op == BinOp::Add => self.not_ported("concatenating a string and a number"),
            _ => self.fail("unable to compare strings and non-strings"),
        }
    }
}

/// The stored result of `+` or `-` in `format`. C computes it in the promoted format and stores it
/// with `saturate_byte` or `saturate_short` (`c/pp_math.c`, `DO_MATH_LOOP`): a byte result clamps to
/// 0..=255 and a short one to the short range. Int and long wrap, as C's stores do.
fn arithmetic(format: Format, value: i64) -> Var {
    let stored = match format {
        Format::Byte => value.clamp(0, 255),
        Format::Short => value.clamp(i64::from(i16::MIN), i64::from(i16::MAX)),
        _ => value,
    };
    int_var(format, stored)
}

/// C `ID_MOD` on scalars, `DO_MATH_LOOP`: `(T2)_S_(fmod((double)v1, (double)v2))`. Both operands go through
/// `double`, so a long above 2^53 loses low bits, as in C.
fn remainder(format: Format, x: i64, y: i64) -> Var {
    stored_double(format, (x as f64) % (y as f64))
}

/// C `ID_POW` on scalars, `DO_MATH_LOOP`: `(T2)_S_(pow((double)v1, (double)v2))`. The double result is stored
/// as `%` stores its own, so an int result past the int range gives INT_MIN and a long one gives LONG_MIN.
fn power(format: Format, x: i64, y: i64) -> Var {
    stored_double(format, (x as f64).powf(y as f64))
}

/// Stores a double result in `format` as C's `(T2)_S_(v)` does. A NaN, which `fmod` gives for a zero divisor,
/// is stored at the lower bound of byte and short (0 and -32768), and at the minimum of int and long
/// (`cvttsd2si` on x86-64).
fn stored_double(format: Format, r: f64) -> Var {
    let stored = match format {
        Format::Byte => saturate(r, 0.0, 255.0) as i64,
        Format::Short => saturate(r, f64::from(i16::MIN), f64::from(i16::MAX)) as i64,
        Format::Int => c_int(r),
        _ => c_long(r),
    };
    int_var(format, stored)
}

/// C's `saturate(v, lo, hi)` macro: `v > lo ? (v < hi ? v : hi) : lo`. NaN fails `v > lo` and takes `lo`.
fn saturate(v: f64, lo: f64, hi: f64) -> f64 {
    if v > lo {
        if v < hi { v } else { hi }
    } else {
        lo
    }
}

/// C `(int)` cast of a double on x86-64: truncates toward zero, and NaN or an out-of-range value gives `INT_MIN`.
fn c_int(v: f64) -> i64 {
    let t = v.trunc();
    if t.is_nan() || !(-2_147_483_648.0..=2_147_483_647.0).contains(&t) {
        i64::from(i32::MIN)
    } else {
        t as i64
    }
}

/// C `(long)` cast of a double on x86-64: truncates toward zero, and NaN or an out-of-range value gives `LONG_MIN`.
fn c_long(v: f64) -> i64 {
    let t = v.trunc();
    if t.is_nan() || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&t) {
        i64::MIN
    } else {
        t as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_and_short_results_saturate_and_int_wraps() {
        // C `saturate_byte` and `saturate_short` clamp; int stores wrap.
        assert_eq!(arithmetic(Format::Byte, -1), int_var(Format::Byte, 0));
        assert_eq!(arithmetic(Format::Byte, 256), int_var(Format::Byte, 255));
        assert_eq!(
            arithmetic(Format::Short, -40000),
            int_var(Format::Short, -32768)
        );
        assert_eq!(
            arithmetic(Format::Int, 2_147_483_648),
            int_var(Format::Int, -2_147_483_648)
        );
    }

    #[test]
    fn unary_minus_is_zero_minus_the_operand() {
        // C `ID_UMINUS`: `0 - operand` in the promoted format, so a byte result saturates at 0 and an
        // int at the bottom of its range wraps. The probes were run on the C oracle.
        let mut i = Interp::new();
        let neg = |e: Expr| Expr::Neg(Box::new(e));
        assert_eq!(
            i.eval(&neg(Expr::Int(3))),
            Ok(Value::Set(int_var(Format::Int, -3)))
        );
        let relation = Expr::Binary {
            op: BinOp::Eq,
            lhs: Box::new(Expr::Int(1)),
            rhs: Box::new(Expr::Int(1)),
        };
        assert_eq!(
            i.eval(&neg(relation)),
            Ok(Value::Set(int_var(Format::Byte, 0)))
        );
        assert_eq!(
            i.eval(&neg(Expr::Int(-2_147_483_648))),
            Ok(Value::Set(int_var(Format::Int, -2_147_483_648)))
        );
        assert_eq!(
            i.eval(&neg(Expr::Int(2_147_483_648))),
            Ok(Value::Set(int_var(Format::Long, -2_147_483_648)))
        );
    }

    #[test]
    fn product_wraps_in_its_promoted_format() {
        // C `ID_MULT`: `v1*v2` in the promoted format. Int products wrap at 32 bits, and a product
        // of a long operand stays long. The values were observed on the C oracle.
        let mut i = Interp::new();
        let product = |a: i64, b: i64| Expr::Binary {
            op: BinOp::Mul,
            lhs: Box::new(Expr::Int(a)),
            rhs: Box::new(Expr::Int(b)),
        };
        assert_eq!(
            i.eval(&product(3, 4)),
            Ok(Value::Set(int_var(Format::Int, 12)))
        );
        assert_eq!(
            i.eval(&product(2_147_483_647, 2)),
            Ok(Value::Set(int_var(Format::Int, -2)))
        );
        assert_eq!(
            i.eval(&product(4_294_967_296, 2)),
            Ok(Value::Set(int_var(Format::Long, 8_589_934_592)))
        );
    }

    #[test]
    fn unary_minus_of_an_unset_name_reports_it_and_fails() {
        let mut i = Interp::new();
        let value = i.eval(&Expr::Neg(Box::new(Expr::Name("y".into()))));
        assert_eq!(value, Ok(Value::Failed));
        assert_eq!(i.messages, ["error: Variable not found: y"]);
    }

    fn binary(op: BinOp, a: Expr, b: Expr) -> Expr {
        Expr::Binary {
            op,
            lhs: Box::new(a),
            rhs: Box::new(b),
        }
    }

    #[test]
    fn quotient_truncates_toward_zero_in_the_promoted_format() {
        // C `ID_DIV`: `v1/v2` in the promoted format. The values were observed on the C oracle.
        let mut i = Interp::new();
        let quotient = |a: i64, b: i64| binary(BinOp::Div, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&quotient(-7, 2)),
            Ok(Value::Set(int_var(Format::Int, -3)))
        );
        assert_eq!(
            i.eval(&quotient(7, -2)),
            Ok(Value::Set(int_var(Format::Int, -3)))
        );
        assert_eq!(
            i.eval(&quotient(4_294_967_296, 2)),
            Ok(Value::Set(int_var(Format::Long, 2_147_483_648)))
        );
    }

    #[test]
    fn division_by_zero_stores_zero_and_reports_it() {
        // C prints `Division by zero, 1 times` and the operation returns 0 in the promoted format.
        let mut i = Interp::new();
        let quotient = |a: i64, b: i64| binary(BinOp::Div, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&quotient(7, 0)),
            Ok(Value::Set(int_var(Format::Int, 0)))
        );
        assert_eq!(
            i.eval(&quotient(4_294_967_296, 0)),
            Ok(Value::Set(int_var(Format::Long, 0)))
        );
        assert_eq!(
            i.messages,
            ["Division by zero, 1 times", "Division by zero, 1 times"]
        );
    }

    #[test]
    fn min_over_minus_one_wraps_instead_of_trapping() {
        // C traps (SIGFPE) on INT_MIN / -1. The port wraps, as `*` and `-` do.
        let mut i = Interp::new();
        let quotient = |a: i64, b: i64| binary(BinOp::Div, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&quotient(-2_147_483_648, -1)),
            Ok(Value::Set(int_var(Format::Int, -2_147_483_648)))
        );
        assert_eq!(
            i.eval(&quotient(i64::MIN, -1)),
            Ok(Value::Set(int_var(Format::Long, i64::MIN)))
        );
    }

    #[test]
    fn remainder_is_fmod_stored_in_the_promoted_format() {
        // C `ID_MOD`: `fmod` on doubles, then the store. The values were observed on the C oracle.
        let mut i = Interp::new();
        let modulus = |a: i64, b: i64| binary(BinOp::Mod, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&modulus(-7, 3)),
            Ok(Value::Set(int_var(Format::Int, -1)))
        );
        assert_eq!(
            i.eval(&modulus(7, -3)),
            Ok(Value::Set(int_var(Format::Int, 1)))
        );
        assert_eq!(
            i.eval(&modulus(-2_147_483_648, -1)),
            Ok(Value::Set(int_var(Format::Int, 0)))
        );
        assert_eq!(
            i.eval(&modulus(i64::MAX, 10)),
            Ok(Value::Set(int_var(Format::Long, 8)))
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn remainder_by_zero_stores_the_minimum_of_the_format_or_zero_for_byte() {
        // C: NaN from `fmod`. `saturate` takes its lower bound for byte (0) and short (-32768); the
        // int and long casts of NaN give the type's minimum. No message is printed.
        let mut i = Interp::new();
        let modulus = |a: i64, b: i64| binary(BinOp::Mod, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&modulus(7, 0)),
            Ok(Value::Set(int_var(Format::Int, -2_147_483_648)))
        );
        assert_eq!(
            i.eval(&modulus(4_294_967_296, 0)),
            Ok(Value::Set(int_var(Format::Long, i64::MIN)))
        );
        assert_eq!(remainder(Format::Byte, 1, 0), int_var(Format::Byte, 0));
        assert_eq!(
            remainder(Format::Short, 1, 0),
            int_var(Format::Short, -32768)
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn power_is_pow_stored_in_the_promoted_format() {
        // C `ID_POW`: `pow` on doubles, then the store. An int result is cast without saturating, so
        // 2^31 is INT_MIN and 0^-1 (infinity) is INT_MIN. The values were observed on the C oracle.
        let mut i = Interp::new();
        let power_of = |a: i64, b: i64| binary(BinOp::Pow, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&power_of(2, 5)),
            Ok(Value::Set(int_var(Format::Int, 32)))
        );
        assert_eq!(
            i.eval(&power_of(2, -1)),
            Ok(Value::Set(int_var(Format::Int, 0)))
        );
        assert_eq!(
            i.eval(&power_of(0, -1)),
            Ok(Value::Set(int_var(Format::Int, i64::from(i32::MIN))))
        );
        assert_eq!(
            i.eval(&power_of(2, 31)),
            Ok(Value::Set(int_var(Format::Int, i64::from(i32::MIN))))
        );
        assert_eq!(
            i.eval(&power_of(10, 10)),
            Ok(Value::Set(int_var(Format::Int, i64::from(i32::MIN))))
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn power_with_a_long_operand_is_long_and_past_its_range_gives_the_minimum() {
        // A long operand promotes the result to long. `pow` rounds through double, as `%` does.
        let mut i = Interp::new();
        let power_of = |a: i64, b: i64| binary(BinOp::Pow, Expr::Int(a), Expr::Int(b));
        assert_eq!(
            i.eval(&power_of(9_007_199_254_740_993, 1)),
            Ok(Value::Set(int_var(Format::Long, 9_007_199_254_740_992)))
        );
        assert_eq!(
            i.eval(&power_of(3_037_000_499, 2)),
            Ok(Value::Set(int_var(Format::Long, 9_223_372_030_926_248_960)))
        );
        assert_eq!(
            i.eval(&power_of(4_294_967_296, 2)),
            Ok(Value::Set(int_var(Format::Long, i64::MIN)))
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn strings_under_other_operators_give_zero_or_refuse_mixed_operands() {
        // C `compare_strings` gives 0 for `-`, `*`, `/`, `%` and `^` of two strings. A string with a
        // number prints `unable to compare strings and non-strings`.
        let mut i = Interp::new();
        let string = |t: &str| Expr::Str(t.as_bytes().to_vec());
        for op in [BinOp::Sub, BinOp::Mul, BinOp::Div, BinOp::Mod, BinOp::Pow] {
            assert_eq!(
                i.eval(&binary(op, string("ab"), string("cd"))),
                Ok(Value::Set(int_var(Format::Int, 0)))
            );
        }
        assert!(i.messages.is_empty());
        assert_eq!(
            i.eval(&binary(BinOp::Mul, string("ab"), Expr::Int(3))),
            Ok(Value::Failed)
        );
        assert_eq!(i.messages, ["unable to compare strings and non-strings"]);
        assert!(!i.refused);
    }
}

/// Kani proofs of the operator code. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use davinci_core::{Format, Var};

    use super::arithmetic;
    use crate::ast::{BinOp, Expr};
    use crate::eval::{Interp, Value, int_scalar, int_var};

    /// The integer formats a binary operation can see, with the range each one holds.
    const FORMATS: [Format; 4] = [Format::Byte, Format::Short, Format::Int, Format::Long];

    fn range(format: Format) -> (i64, i64) {
        match format {
            Format::Byte => (0, 255),
            Format::Short => (i16::MIN.into(), i16::MAX.into()),
            Format::Int => (i32::MIN.into(), i32::MAX.into()),
            _ => (i64::MIN, i64::MAX),
        }
    }

    /// A symbolic value of `format`, inside the range that format holds.
    fn any_in(format: Format) -> i64 {
        let (lo, hi) = range(format);
        let v: i64 = kani::any();
        kani::assume(v >= lo && v <= hi);
        v
    }

    fn any_format() -> Format {
        FORMATS[usize::from(kani::any::<u8>() % 4)]
    }

    /// `(format, value)` of an integer scalar.
    fn scalar(var: &Var) -> (Format, i64) {
        match int_scalar(var) {
            Some(scalar) => scalar,
            None => panic!("not an integer scalar"),
        }
    }

    /// The format a binary integer operation yields: the operand with the larger C format code.
    /// Byte is 1, Short 2, Int 3 and Long 7, so Long beats Int beats Short beats Byte.
    fn result_format(a: Format, b: Format) -> Format {
        let has = |f: Format| a == f || b == f;
        if has(Format::Long) {
            Format::Long
        } else if has(Format::Int) {
            Format::Int
        } else if has(Format::Short) {
            Format::Short
        } else {
            Format::Byte
        }
    }

    /// Byte results clamp to 0..=255, as C's `saturate_byte` does.
    #[kani::proof]
    fn arithmetic_clamps_byte_results() {
        let v: i64 = kani::any();
        assert!(scalar(&arithmetic(Format::Byte, v)) == (Format::Byte, v.clamp(0, 255)));
    }

    /// Short results clamp to the short range, as C's `saturate_short` does.
    #[kani::proof]
    fn arithmetic_clamps_short_results() {
        let v: i64 = kani::any();
        let (lo, hi) = range(Format::Short);
        assert!(scalar(&arithmetic(Format::Short, v)) == (Format::Short, v.clamp(lo, hi)));
    }

    /// Int results wrap to 32 bits: the store truncates, as C's does.
    #[kani::proof]
    fn arithmetic_wraps_int_results() {
        let v: i64 = kani::any();
        assert!(scalar(&arithmetic(Format::Int, v)) == (Format::Int, i64::from(v as i32)));
    }

    /// Long results are stored as they are.
    #[kani::proof]
    fn arithmetic_keeps_long_results() {
        let v: i64 = kani::any();
        assert!(scalar(&arithmetic(Format::Long, v)) == (Format::Long, v));
    }

    /// Relational and logical operators on two integers: the result is a byte, 0 or 1, that
    /// says whether the relation holds. Operands are `long` and byte, so both ends of the range
    /// are reached.
    #[kani::proof]
    #[kani::unwind(3)]
    fn integer_relations_yield_a_byte_truth_value() {
        let x: i64 = kani::any();
        let y: i64 = any_in(Format::Byte);
        let op = match kani::any::<u8>() % 8 {
            0 => BinOp::Or,
            1 => BinOp::And,
            2 => BinOp::Eq,
            3 => BinOp::Ne,
            4 => BinOp::Lt,
            5 => BinOp::Gt,
            6 => BinOp::Le,
            _ => BinOp::Ge,
        };
        let mut interp = Interp::new();
        let got = interp.apply(op, &int_var(Format::Long, x), &int_var(Format::Byte, y));
        let Value::Set(var) = got else {
            panic!("a relation yields a value");
        };
        let truth = match op {
            BinOp::Or => x != 0 || y != 0,
            BinOp::And => x != 0 && y != 0,
            BinOp::Eq => x == y,
            BinOp::Ne => x != y,
            BinOp::Lt => x < y,
            BinOp::Gt => x > y,
            BinOp::Le => x <= y,
            _ => x >= y,
        };
        assert!(scalar(&var) == (Format::Byte, i64::from(truth)));
        assert!(interp.messages.is_empty());
    }

    /// `+` on two integers, for one pair of operand formats: the result takes the larger format
    /// and is stored as `arithmetic` stores it.
    fn add_case(fa: Format, fb: Format, x: i64, y: i64) {
        let mut interp = Interp::new();
        let got = interp.apply(BinOp::Add, &int_var(fa, x), &int_var(fb, y));
        let Value::Set(var) = got else {
            panic!("an addition yields a value");
        };
        let format = result_format(fa, fb);
        assert!(scalar(&var) == scalar(&arithmetic(format, x.wrapping_add(y))));
        assert!(scalar(&var).0 == format);
    }

    /// `-` on two integers, for one pair of operand formats.
    fn sub_case(fa: Format, fb: Format, x: i64, y: i64) {
        let mut interp = Interp::new();
        let got = interp.apply(BinOp::Sub, &int_var(fa, x), &int_var(fb, y));
        let Value::Set(var) = got else {
            panic!("a subtraction yields a value");
        };
        let format = result_format(fa, fb);
        assert!(scalar(&var) == scalar(&arithmetic(format, x.wrapping_sub(y))));
        assert!(scalar(&var).0 == format);
    }

    /// One proof per operand-format pair keeps each search small. Same-format pairs cover every
    /// format; mixed pairs cover the promotion rule.
    #[kani::proof]
    #[kani::unwind(3)]
    fn add_byte_byte() {
        add_case(
            Format::Byte,
            Format::Byte,
            any_in(Format::Byte),
            any_in(Format::Byte),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn add_short_short() {
        add_case(
            Format::Short,
            Format::Short,
            any_in(Format::Short),
            any_in(Format::Short),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn add_int_int() {
        add_case(
            Format::Int,
            Format::Int,
            any_in(Format::Int),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn add_long_long() {
        add_case(
            Format::Long,
            Format::Long,
            any_in(Format::Long),
            any_in(Format::Long),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn add_byte_int_takes_int() {
        add_case(
            Format::Byte,
            Format::Int,
            any_in(Format::Byte),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn add_short_long_takes_long() {
        add_case(
            Format::Short,
            Format::Long,
            any_in(Format::Short),
            any_in(Format::Long),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn sub_byte_byte() {
        sub_case(
            Format::Byte,
            Format::Byte,
            any_in(Format::Byte),
            any_in(Format::Byte),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn sub_short_short() {
        sub_case(
            Format::Short,
            Format::Short,
            any_in(Format::Short),
            any_in(Format::Short),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn sub_int_int() {
        sub_case(
            Format::Int,
            Format::Int,
            any_in(Format::Int),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn sub_long_long() {
        sub_case(
            Format::Long,
            Format::Long,
            any_in(Format::Long),
            any_in(Format::Long),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn sub_byte_int_takes_int() {
        sub_case(
            Format::Byte,
            Format::Int,
            any_in(Format::Byte),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn sub_short_long_takes_long() {
        sub_case(
            Format::Short,
            Format::Long,
            any_in(Format::Short),
            any_in(Format::Long),
        );
    }

    /// Strings concatenate with `+`, and compare in byte order, for strings of up to 2 bytes.
    #[kani::proof]
    #[kani::unwind(8)]
    fn string_concatenation_and_comparison() {
        let la: usize = kani::any();
        let lb: usize = kani::any();
        kani::assume(la <= 2 && lb <= 2);
        let a: [u8; 2] = kani::any();
        let b: [u8; 2] = kani::any();
        let mut interp = Interp::new();
        let a_var = Var::Str(a[..la].to_vec());
        let b_var = Var::Str(b[..lb].to_vec());

        let Value::Set(Var::Str(cat)) = interp.apply(BinOp::Add, &a_var, &b_var) else {
            panic!("concatenation yields a string");
        };
        assert!(cat.len() == la + lb);
        assert!(cat[..la] == a[..la]);
        assert!(cat[la..] == b[..lb]);

        // Byte order: the first differing byte decides; a prefix is smaller.
        let mut lt = la < lb;
        let mut decided = false;
        for i in 0..2 {
            if !decided && i < la && i < lb && a[i] != b[i] {
                lt = a[i] < b[i];
                decided = true;
            }
        }
        let got = interp.apply(BinOp::Lt, &a_var, &b_var);
        assert!(got == Value::Set(int_var(Format::Int, i64::from(lt))));
    }

    /// Boolean operators on strings are refused with C's message.
    #[kani::proof]
    #[kani::unwind(8)]
    fn string_boolean_logic_is_refused() {
        let mut interp = Interp::new();
        let got = interp.apply(BinOp::And, &Var::Str(vec![b'a']), &Var::Str(vec![b'b']));
        assert!(got == Value::Failed);
        assert!(interp.messages.len() == 1);
    }
}

#[cfg(test)]
mod real_tests {
    use super::*;
    use crate::eval::real::{self, literal};

    fn real_binary(op: BinOp, a: &str, b: &str) -> Expr {
        // Literals are the only real values the parser makes, so the tests build them the same way.
        let lit = |text: &str| Expr::Real(text.to_string());
        Expr::Binary {
            op,
            lhs: Box::new(lit(a)),
            rhs: Box::new(lit(b)),
        }
    }

    fn scalar(value: Value) -> (Format, f64) {
        match value {
            Value::Set(var) => real::real_scalar(&var).expect("a float or double"),
            other => panic!("not a value: {other:?}"),
        }
    }

    #[test]
    fn float_operations_round_to_float() {
        // C computes float operands in float: 16777216 + 1 stays at 16777216.
        let mut i = Interp::new();
        let sum = i.eval(&real_binary(BinOp::Add, "16777216.0", "1")).unwrap();
        assert_eq!(scalar(sum), (Format::Float, 16_777_216.0));
        let third = i.eval(&real_binary(BinOp::Div, "1", "3.0")).unwrap();
        assert_eq!(scalar(third), (Format::Float, f64::from(1.0_f32 / 3.0_f32)));
    }

    #[test]
    fn a_long_with_a_float_computes_in_double() {
        // C `promote_format`: float with long is double.
        let mut i = Interp::new();
        let product = Expr::Binary {
            op: BinOp::Mul,
            lhs: Box::new(Expr::Real("1.5".into())),
            rhs: Box::new(Expr::Int(4_294_967_296)),
        };
        assert_eq!(
            scalar(i.eval(&product).unwrap()),
            (Format::Double, 6_442_450_944.0)
        );
    }

    #[test]
    fn a_zero_divisor_stores_zero_and_counts_one() {
        let mut i = Interp::new();
        let quotient = i.eval(&real_binary(BinOp::Div, "1.5", "0.0")).unwrap();
        assert_eq!(scalar(quotient), (Format::Float, 0.0));
        assert_eq!(i.messages, ["Division by zero, 1 times"]);
    }

    #[test]
    fn relations_and_or_yield_a_byte() {
        let mut i = Interp::new();
        let less = i.eval(&real_binary(BinOp::Lt, "1.5", "2")).unwrap();
        assert_eq!(less, Value::Set(int_var(Format::Byte, 1)));
        let or = i.eval(&real_binary(BinOp::Or, "0.0", "0.5")).unwrap();
        assert_eq!(or, Value::Set(int_var(Format::Byte, 1)));
    }

    #[test]
    fn a_double_literal_is_kept_as_a_double() {
        let var = literal("1e39");
        assert_eq!(real::real_scalar(&var), Some((Format::Double, 1e39)));
    }
}
