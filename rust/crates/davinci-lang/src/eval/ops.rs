//! Binary operators: integer scalars and strings.
//!
//! To port from: `c/pp_math.c` (`pp_math`, `pp_math_strings`).

use davinci_core::{Format, Var};

use super::{Eval, Interp, Value, int_scalar, int_var};
use crate::ast::{BinOp, Expr};

impl Interp {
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
            return self.not_ported("operations on arrays and non-integer values");
        };
        let boolean = |t: bool| Value::Set(int_var(Format::Byte, i64::from(t)));
        match op {
            BinOp::Add => Value::Set(arithmetic(Format::promote(fa, fb), x.wrapping_add(y))),
            BinOp::Sub => Value::Set(arithmetic(Format::promote(fa, fb), x.wrapping_sub(y))),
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

    /// `pp_math_strings`: concatenation and comparison of two strings.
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
                    BinOp::Sub | BinOp::And | BinOp::Or => self.not_ported("string subtraction"),
                }
            }
            _ if op == BinOp::Add => self.not_ported("concatenating a string and a number"),
            _ if op.is_relop() => self.fail("unable to compare strings and non-strings"),
            _ => self.not_ported("string arithmetic"),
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
}
