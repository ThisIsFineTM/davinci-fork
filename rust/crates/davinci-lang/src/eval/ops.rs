//! Binary and unary operators: integer, float and double scalars and arrays, and strings.
//!
//! To port from: `c/pp_math.c` (`pp_math`, `DO_MATH_LOOP`, `DO_RELOP_LOOP`, `math_operable`), `c/pp.c`
//! (`pp_math_strings`, `compare_strings`), `c/string.c` (`pp_add_strings`), `c/p.c` (`ID_UMINUS`).

use std::borrow::Cow;

use davinci_core::{
    Array, ArrayData, Format, Org, Shape, TextArray, Var, broadcast_shape, element_coordinates,
    element_index,
};

use super::argument::NAMELESS;
use super::real::round_to;
use super::{Eval, Interp, Value, int_scalar, int_var, numeric_scalar};
use crate::ast::{BinOp, Expr};
use crate::print::shortest_g7;

/// What `pp_math` finds for an operand.
enum Operand {
    Var(Var),
    /// The unset name a parameter was bound to, which has no type.
    Unset(String),
}

impl Interp<'_> {
    /// Unary minus, C `ID_UMINUS`: `pp_math(NULL, ID_SUB, p1)`. The left operand is the byte zero,
    /// so the result is `0 - operand` in the promoted format. A byte result saturates at 0, as C's
    /// `-` does, so `-(1==1)` is 0. A failed operand has reported itself already, so the negation
    /// fails silently (C returns NULL for it).
    pub(super) fn negate(&mut self, operand: &Expr) -> Eval {
        let value = self.eval(operand)?;
        Ok(self.math(BinOp::Sub, Value::Set(int_var(Format::Byte, 0)), value))
    }

    /// `evaluate` on a binary node, then `pp_math`. Both operands run before the operation, so an
    /// `exit` in either one still runs, and names are read only after that.
    pub(super) fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> Eval {
        let a = self.eval(lhs)?;
        let b = self.eval(rhs)?;
        Ok(self.math(op, a, b))
    }

    /// C `pp_math` on two evaluated operands. A NULL left operand is the byte zero `VZERO` and the
    /// operation goes on; a NULL right operand ends it before the left one is looked at, so no message
    /// is printed for an unset left name.
    pub(super) fn math(&mut self, op: BinOp, a: Value, b: Value) -> Value {
        let a = match a {
            Value::Failed => Value::Set(int_var(Format::Byte, 0)),
            other => other,
        };
        if matches!(b, Value::Failed) {
            return Value::Failed;
        }
        let a = match self.operand(a) {
            Ok(operand) => operand,
            Err(failed) => return failed,
        };
        let b = match self.operand(b) {
            Ok(operand) => operand,
            Err(failed) => return failed,
        };
        match (a, b) {
            (Operand::Var(a), Operand::Var(b)) => self.apply(op, &a, &b),
            // C `pp_math` goes by the other operand's type: strings look the unset value up again.
            (Operand::Unset(name), Operand::Var(Var::Str(_) | Var::Text(_)))
            | (Operand::Var(Var::Str(_) | Var::Text(_)), Operand::Unset(name)) => {
                self.fail(format!("error: Variable not found: {name}"))
            }
            (Operand::Unset(_), Operand::Var(Var::Struct(_)))
            | (Operand::Var(Var::Struct(_)), Operand::Unset(_)) => {
                self.fail("Can only add structs to structs")
            }
            _ => self.fail("math operation illegal on non-values"),
        }
    }

    /// An operand of `pp_math`, read now. An unset name reports itself and the operation fails.
    /// A parameter bound to an unset name is not looked up again.
    fn operand(&mut self, value: Value) -> Result<Operand, Value> {
        if let Value::Name(name) = &value
            && let Some(unset) = self.placeholder(name)
        {
            return Ok(Operand::Unset(unset));
        }
        match self.resolve(value) {
            Value::Set(var) => Ok(Operand::Var(var)),
            Value::Name(name) if name == NAMELESS => {
                Err(self.fail("math operation illegal on non-values"))
            }
            Value::Name(name) => Err(self.fail(format!("error: Variable not found: {name}"))),
            Value::Failed => Err(Value::Failed),
        }
    }

    fn apply(&mut self, op: BinOp, a: &Var, b: &Var) -> Value {
        let textual = |v: &Var| matches!(v, Var::Str(_) | Var::Text(_));
        if textual(a) || textual(b) {
            return self.apply_strings(op, a, b);
        }
        let (Var::Array(x), Var::Array(y)) = (a, b) else {
            return self.not_ported("operations on arrays and non-integer values");
        };
        if is_arithmetic(op) {
            return self.array_math(op, x, y);
        }
        if x.shape() == Shape::new(1, 1, 1) && y.shape() == Shape::new(1, 1, 1) {
            return self.relation(op, a, b);
        }
        self.array_relation(op, x, y)
    }

    /// `DO_RELOP_LOOP` on two numeric cubes (C `pp_math`, `is_relop`). The result has the broadcast
    /// shape, the organization of the larger operand (`b` on a tie), and the format `byte`. Each
    /// element compares in the promoted format, as C's `extract_int`, `extract_long`, `extract_float`
    /// and `extract_double` do.
    fn array_relation(&mut self, op: BinOp, a: &Array, b: &Array) -> Value {
        let Some(shape) = broadcast_shape(a.shape(), b.shape()) else {
            return self.fail(
                "math operation illegal, sizes differ on more than 1 axis or an axis is zero",
            );
        };
        let format = Format::promote(a.format(), b.format());
        let org = if a.data().len() > b.data().len() {
            a.org()
        } else {
            b.org()
        };
        let Ok(count) = shape.element_count() else {
            return self.not_ported("arrays this large");
        };
        let integers = is_integer(format);
        let mut holds = Vec::with_capacity(count);
        for i in 0..count {
            let (x, y, z) = element_coordinates(org, shape, i);
            let (Some(ia), Some(ib)) = (operand_index(a, x, y, z), operand_index(b, x, y, z))
            else {
                return self.not_ported("arrays of this shape");
            };
            let truth_value = if integers {
                let (Some(va), Some(vb)) = (a.data().int_at(ia), b.data().int_at(ib)) else {
                    return self.not_ported("arrays of this shape");
                };
                truth(op, va, vb)
            } else {
                let (Some(va), Some(vb)) = (a.data().value_at(ia), b.data().value_at(ib)) else {
                    return self.not_ported("arrays of this shape");
                };
                truth(op, round_to(format, va), round_to(format, vb))
            };
            holds.push(i64::from(truth_value));
        }
        let Ok(array) = Array::new(org, shape, int_data(Format::Byte, holds)) else {
            return self.not_ported("arrays of this size");
        };
        Value::Set(Var::Array(array))
    }

    /// `pp_math` on two numeric cubes, element by element (C `DO_MATH_LOOP`). The result has the
    /// broadcast shape. Its organization is that of the operand with more elements, or `b` on a tie,
    /// as C takes `V_ORDER` of the larger one. Its format is the promoted format of the operands, and
    /// each operand is converted to it element by element. A zero divisor stores 0 and is counted, and
    /// the count is reported once, after the loop, as C's `pp_math` does.
    fn array_math(&mut self, op: BinOp, a: &Array, b: &Array) -> Value {
        let Some(shape) = broadcast_shape(a.shape(), b.shape()) else {
            return self.fail(
                "math operation illegal, sizes differ on more than 1 axis or an axis is zero",
            );
        };
        let format = Format::promote(a.format(), b.format());
        let org = if a.data().len() > b.data().len() {
            a.org()
        } else {
            b.org()
        };
        let Ok(count) = shape.element_count() else {
            return self.not_ported("arrays this large");
        };
        let mut zero_divisors = 0;
        let integers = is_integer(format);
        let mut ints = Vec::new();
        let mut reals = Vec::new();
        let reserved = if integers {
            ints.try_reserve_exact(count)
        } else {
            reals.try_reserve_exact(count)
        };
        if reserved.is_err() {
            return self.fail(format!(
                "Unable to alloc {} bytes.",
                count.saturating_mul(format.storage_bytes())
            ));
        }
        for i in 0..count {
            let (x, y, z) = element_coordinates(org, shape, i);
            let (Some(ia), Some(ib)) = (operand_index(a, x, y, z), operand_index(b, x, y, z))
            else {
                return self.not_ported("arrays of this shape");
            };
            if integers {
                let (Some(va), Some(vb)) = (a.data().int_at(ia), b.data().int_at(ib)) else {
                    return self.not_ported("arrays of this shape");
                };
                ints.push(int_op(op, format, va, vb, &mut zero_divisors));
            } else {
                let (Some(va), Some(vb)) = (a.data().value_at(ia), b.data().value_at(ib)) else {
                    return self.not_ported("arrays of this shape");
                };
                let (va, vb) = (round_to(format, va), round_to(format, vb));
                reals.push(real_op(op, format, va, vb, &mut zero_divisors));
            }
        }
        let data = if integers {
            int_data(format, ints)
        } else {
            real_data(format, reals)
        };
        let Ok(array) = Array::new(org, shape, data) else {
            return self.not_ported("arrays of this size");
        };
        if zero_divisors > 0 {
            self.message(format!("Division by zero, {zero_divisors} times"));
        }
        Value::Set(Var::Array(array))
    }

    /// Relations and logical operators on two scalars (C `DO_RELOP_LOOP` at one element). The result
    /// is a byte, 0 or 1. Two integers compare exactly. Otherwise both operands are rounded to the
    /// promoted format first, as C's `(T1)` conversions do.
    fn relation(&mut self, op: BinOp, a: &Var, b: &Var) -> Value {
        if let (Some((_, x)), Some((_, y))) = (int_scalar(a), int_scalar(b)) {
            return Value::Set(int_var(Format::Byte, i64::from(truth(op, x, y))));
        }
        let (Some((fa, x)), Some((fb, y))) = (numeric_scalar(a), numeric_scalar(b)) else {
            return self.not_ported("operations on arrays and non-integer values");
        };
        let format = Format::promote(fa, fb);
        let holds = truth(op, round_to(format, x), round_to(format, y));
        Value::Set(int_var(Format::Byte, i64::from(holds)))
    }

    /// `pp_math_strings`: `+` and the comparisons where an operand is a string or a text. Two strings
    /// compare to an int, 0 or 1. A text compares row by row to a 1xNx1 int array, with another text
    /// of as many rows or with a string. With the string on the left C still compares the row with
    /// the string, in that order, and negates the result, so true is -1.
    fn apply_strings(&mut self, op: BinOp, a: &Var, b: &Var) -> Value {
        if matches!(op, BinOp::And | BinOp::Or) {
            return self.fail("Cannot perform boolean logic on type STRING or TEXT");
        }
        if op == BinOp::Add {
            return self.add_strings(a, b);
        }
        let holds = |x: &[u8], y: &[u8]| i32::from(string_truth(op, x, y));
        let rows: Vec<i32> = match (a, b) {
            (Var::Str(x), Var::Str(y)) => {
                return Value::Set(int_var(Format::Int, i64::from(holds(x, y))));
            }
            (Var::Text(x), Var::Text(y)) => {
                if x.len() != y.len() {
                    return self.fail("Text arrays must be the same size");
                }
                let pairs = x.rows().iter().zip(y.rows());
                pairs.map(|(x, y)| holds(x, y)).collect()
            }
            (Var::Text(x), Var::Str(y)) => x.rows().iter().map(|x| holds(x, y)).collect(),
            (Var::Str(x), Var::Text(y)) => y.rows().iter().map(|y| -holds(y, x)).collect(),
            _ => return self.fail("unable to compare strings and non-strings"),
        };
        let shape = Shape::new(1, rows.len(), 1);
        match Array::new(Org::Bsq, shape, ArrayData::Int(rows)) {
            Ok(array) => Value::Set(Var::Array(array)),
            Err(_) => self.not_ported("texts of this size"),
        }
    }

    /// `pp_add_strings`: the operands joined in order. A number joins as its first element is printed
    /// (`addend`). A text takes the other operand on every row, or row by row from a text of as many
    /// rows.
    fn add_strings(&mut self, a: &Var, b: &Var) -> Value {
        if let (Var::Text(x), Var::Text(y)) = (a, b) {
            if x.len() != y.len() {
                return self.fail("Unable to add TEXTs with different number of rows.\n");
            }
            let pairs = x.rows().iter().zip(y.rows());
            let rows = pairs.map(|(x, y)| [x.as_slice(), y].concat()).collect();
            return Value::Set(Var::Text(TextArray::new(rows)));
        }
        if matches!(a, Var::Struct(_)) || matches!(b, Var::Struct(_)) {
            return self.fail("unable to add strings and structs");
        }
        match (a, b) {
            (Var::Text(text), other) | (other, Var::Text(text)) => {
                let Some(other) = addend(other) else {
                    return self.not_ported("adding an empty array to a text");
                };
                let text_first = matches!(a, Var::Text(_));
                let join = |row: &Vec<u8>| {
                    if text_first {
                        [row.as_slice(), &other].concat()
                    } else {
                        [&other, row.as_slice()].concat()
                    }
                };
                let rows = text.rows().iter().map(join).collect();
                Value::Set(Var::Text(TextArray::new(rows)))
            }
            _ => match (addend(a), addend(b)) {
                (Some(x), Some(y)) => Value::Set(Var::Str([x, y].concat())),
                _ => self.not_ported("adding an empty array to a string"),
            },
        }
    }
}

/// What `do_add_strings` appends for a string or a number: the string, or the first element as `%d`,
/// `%ld` or, for a float or a double, `%.7g` (C's `SCALE` default). `None` for an array of no
/// elements, and for a text or a structure, which are never passed here.
fn addend(v: &Var) -> Option<Cow<'_, [u8]>> {
    let array = match v {
        Var::Str(bytes) => return Some(Cow::Borrowed(bytes)),
        Var::Array(array) => array,
        Var::Text(_) | Var::Struct(_) => return None,
    };
    let text = if is_integer(array.format()) {
        array.data().int_at(0)?.to_string()
    } else {
        shortest_g7(array.data().value_at(0)?)
    };
    Some(Cow::Owned(text.into_bytes()))
}

/// C `compare_strings`: `strcmp`, then the relation. Any operator that is not a comparison gives 0.
fn string_truth(op: BinOp, x: &[u8], y: &[u8]) -> bool {
    let order = x.cmp(y);
    match op {
        BinOp::Eq => order.is_eq(),
        BinOp::Ne => order.is_ne(),
        BinOp::Lt => order.is_lt(),
        BinOp::Gt => order.is_gt(),
        BinOp::Le => order.is_le(),
        BinOp::Ge => order.is_ge(),
        BinOp::Add
        | BinOp::Sub
        | BinOp::Mul
        | BinOp::Div
        | BinOp::Mod
        | BinOp::Pow
        | BinOp::And
        | BinOp::Or => false,
    }
}

/// `+ - * / % ^`: the operators whose result is a number of the promoted format.
fn is_arithmetic(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow
    )
}

/// Whether a promoted format computes in integers (byte, short, int, long) rather than in floats.
fn is_integer(format: Format) -> bool {
    matches!(
        format,
        Format::Byte | Format::Short | Format::Int | Format::Long
    )
}

/// The buffer position of the element that operand `operand` supplies to the result element at
/// `(x, y, z)`. An axis of size 1 is broadcast: the modulo gives 0 there (C `rpos`).
fn operand_index(operand: &Array, x: usize, y: usize, z: usize) -> Option<usize> {
    let shape = operand.shape();
    element_index(
        operand.org(),
        shape,
        x % shape.samples(),
        y % shape.lines(),
        z % shape.bands(),
    )
    .ok()
}

/// The truth value of a relation or logical operator, as C's `DO_RELOP_LOOP` computes it. The
/// arithmetic operators are not relations; they are never passed here and give false.
fn truth<T: PartialOrd + Default>(op: BinOp, x: T, y: T) -> bool {
    let zero = T::default();
    match op {
        BinOp::Or => x != zero || y != zero,
        BinOp::And => x != zero && y != zero,
        BinOp::Eq => x == y,
        BinOp::Ne => x != y,
        BinOp::Lt => x < y,
        BinOp::Gt => x > y,
        BinOp::Le => x <= y,
        BinOp::Ge => x >= y,
        BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Mod | BinOp::Pow => false,
    }
}

/// One element of an integer operation, stored in `format` (C `DO_MATH_LOOP` with integer types).
/// A zero divisor stores 0 and is counted. The relations are never passed here.
fn int_op(op: BinOp, format: Format, x: i64, y: i64, zero_divisors: &mut usize) -> i64 {
    match op {
        BinOp::Add => arithmetic(format, x.wrapping_add(y)),
        BinOp::Sub => arithmetic(format, x.wrapping_sub(y)),
        BinOp::Mul => arithmetic(format, x.wrapping_mul(y)),
        // `wrapping_div` keeps the one overflow, `MIN / -1`, from trapping. C wraps it too.
        BinOp::Div => {
            if y == 0 {
                *zero_divisors += 1;
                0
            } else {
                arithmetic(format, x.wrapping_div(y))
            }
        }
        BinOp::Mod => stored_double(format, (x as f64) % (y as f64)),
        BinOp::Pow => stored_double(format, (x as f64).powf(y as f64)),
        BinOp::Or
        | BinOp::And
        | BinOp::Eq
        | BinOp::Ne
        | BinOp::Lt
        | BinOp::Gt
        | BinOp::Le
        | BinOp::Ge => 0,
    }
}

/// One element of a float or double operation, stored in `format` (C `DO_MATH_LOOP` with float and
/// double types). The operands are already rounded to `format`. A zero divisor stores 0 and is
/// counted, as for integers.
fn real_op(op: BinOp, format: Format, x: f64, y: f64, zero_divisors: &mut usize) -> f64 {
    let stored = |v: f64| round_to(format, v);
    match op {
        BinOp::Add => stored(x + y),
        BinOp::Sub => stored(x - y),
        BinOp::Mul => stored(x * y),
        BinOp::Div => {
            if y == 0.0 {
                *zero_divisors += 1;
                0.0
            } else {
                stored(x / y)
            }
        }
        // C `fmod` and `pow` on doubles, stored in the format.
        BinOp::Mod => stored(x % y),
        BinOp::Pow => stored(x.powf(y)),
        BinOp::Or
        | BinOp::And
        | BinOp::Eq
        | BinOp::Ne
        | BinOp::Lt
        | BinOp::Gt
        | BinOp::Le
        | BinOp::Ge => 0.0,
    }
}

/// The element buffer of an integer result. Each value is already in the range of `format`.
fn int_data(format: Format, values: Vec<i64>) -> ArrayData {
    match format {
        Format::Byte => ArrayData::Byte(values.into_iter().map(|v| v as u8).collect()),
        Format::Short => ArrayData::Short(values.into_iter().map(|v| v as i16).collect()),
        Format::Long => ArrayData::Long(values),
        _ => ArrayData::Int(values.into_iter().map(|v| v as i32).collect()),
    }
}

/// The element buffer of a float or double result. Each value is already rounded to `format`.
fn real_data(format: Format, values: Vec<f64>) -> ArrayData {
    match format {
        Format::Float => ArrayData::Float(values.into_iter().map(|v| v as f32).collect()),
        _ => ArrayData::Double(values),
    }
}

/// The stored value of `+` or `-` in `format`. C computes it in the promoted format and stores it
/// with `saturate_byte` or `saturate_short` (`c/pp_math.c`, `DO_MATH_LOOP`): a byte result clamps to
/// 0..=255 and a short one to the short range. An int result wraps to 32 bits, and a long one is
/// kept, as C's stores do.
fn arithmetic(format: Format, value: i64) -> i64 {
    match format {
        Format::Byte => value.clamp(0, 255),
        Format::Short => value.clamp(i64::from(i16::MIN), i64::from(i16::MAX)),
        Format::Int => i64::from(value as i32),
        _ => value,
    }
}

/// Stores a double result in `format` as C's `(T2)_S_(v)` does, for `%` and `^`. A NaN, which `fmod`
/// gives for a zero divisor, is stored at the lower bound of byte and short (0 and -32768), and at
/// the minimum of int and long (`cvttsd2si` on x86-64).
fn stored_double(format: Format, r: f64) -> i64 {
    match format {
        Format::Byte => saturate(r, 0.0, 255.0) as i64,
        Format::Short => saturate(r, f64::from(i16::MIN), f64::from(i16::MAX)) as i64,
        Format::Int => c_int(r),
        _ => c_long(r),
    }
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
        assert_eq!(arithmetic(Format::Byte, -1), 0);
        assert_eq!(arithmetic(Format::Byte, 256), 255);
        assert_eq!(arithmetic(Format::Short, -40000), -32768);
        assert_eq!(arithmetic(Format::Int, 2_147_483_648), -2_147_483_648);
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
        let mut zero_divisors = 0;
        assert_eq!(
            int_op(BinOp::Mod, Format::Byte, 1, 0, &mut zero_divisors),
            0
        );
        assert_eq!(
            int_op(BinOp::Mod, Format::Short, 1, 0, &mut zero_divisors),
            -32768
        );
        assert_eq!(zero_divisors, 0);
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

#[cfg(test)]
mod array_tests {
    //! Element-wise arithmetic on cubes. Values are given by logical coordinates `(x, y, z)`, as C's
    //! `a[i,j,k]` reads them; `buffer_of` places each one at its position in the organization. The
    //! expected values were printed by the C binary (`create` and `a[i,j,k]` probes in the W20 PR).
    use davinci_core::Org;

    use super::*;
    use crate::lexer::lex;
    use crate::parser::Parser;

    fn name(n: &str) -> Expr {
        Expr::Name(n.to_string())
    }

    fn int(v: i64) -> Expr {
        Expr::Int(v)
    }

    fn binary(op: BinOp, a: Expr, b: Expr) -> Expr {
        Expr::Binary {
            op,
            lhs: Box::new(a),
            rhs: Box::new(b),
        }
    }

    fn cube(org: Org, shape: Shape, data: ArrayData) -> Var {
        Var::Array(Array::new(org, shape, data).expect("the data fills the shape"))
    }

    /// The buffer of an integer cube of `org` and `shape` whose element at `(x, y, z)` is
    /// `value(x, y, z)`.
    fn buffer_of(org: Org, shape: Shape, value: impl Fn(usize, usize, usize) -> i32) -> ArrayData {
        let count = shape.element_count().expect("a small shape");
        let mut data = vec![0; count];
        for z in 0..shape.bands() {
            for y in 0..shape.lines() {
                for x in 0..shape.samples() {
                    let at = element_index(org, shape, x, y, z).expect("inside the shape");
                    data[at] = value(x, y, z);
                }
            }
        }
        ArrayData::Int(data)
    }

    /// The position of `(x, y, z)` in the logical order `x`, then `y`, then `z`.
    fn logical(shape: Shape, x: usize, y: usize, z: usize) -> i32 {
        (x + shape.samples() * (y + shape.lines() * z)) as i32
    }

    /// The organization, shape and buffer of an array result.
    fn parts(value: Value) -> (Org, Shape, ArrayData) {
        match value {
            Value::Set(Var::Array(array)) => (array.org(), array.shape(), array.data().clone()),
            other => panic!("not an array: {other:?}"),
        }
    }

    /// Evaluates one expression statement of the script language.
    fn run(i: &mut Interp, source: &str) -> Value {
        let toks = lex(format!("{source};").as_bytes());
        let stmt = Parser::new(&toks).statement().expect("parses");
        let crate::ast::Stmt::Expr(expr) = stmt else {
            panic!("an expression statement");
        };
        i.eval(&expr).expect("no exit")
    }

    #[test]
    fn a_scalar_broadcasts_and_byte_meets_int_as_int() {
        // C: byte x with int 10, 2, 251 gives int results (probed).
        let mut i = Interp::new();
        i.scope.put(
            "x",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Byte(vec![250, 253, 255]),
            )),
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Add, name("x"), int(10))).unwrap()),
            (
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![260, 263, 265])
            )
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Mul, name("x"), int(2))).unwrap()),
            (
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![500, 506, 510])
            )
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Sub, name("x"), int(251))).unwrap()),
            (
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![-1, 2, 4])
            )
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn zero_divisors_are_counted_per_element_and_reported_once() {
        // C: `x/0` prints `Division by zero, 3 times` and gives 0 3 times; `x%0` gives INT_MIN (no
        // message); `x/(x-250)` has one zero element and prints `Division by zero, 1 times`.
        let mut i = Interp::new();
        i.scope.put(
            "x",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Byte(vec![250, 253, 255]),
            )),
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Div, name("x"), int(0))).unwrap()),
            (Org::Bsq, Shape::new(3, 1, 1), ArrayData::Int(vec![0, 0, 0]))
        );
        assert_eq!(i.messages, ["Division by zero, 3 times"]);
        assert_eq!(
            parts(i.eval(&binary(BinOp::Mod, name("x"), int(0))).unwrap()),
            (
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![i32::MIN; 3])
            )
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Pow, name("x"), int(2))).unwrap()),
            (
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![62500, 64009, 65025])
            )
        );
        let minus = binary(BinOp::Sub, name("x"), int(250));
        assert_eq!(
            parts(i.eval(&binary(BinOp::Div, name("x"), minus)).unwrap()),
            (
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![0, 84, 51])
            )
        );
        assert_eq!(
            i.messages,
            ["Division by zero, 3 times", "Division by zero, 1 times"]
        );
    }

    #[test]
    fn int_results_wrap_and_minimum_over_minus_one_wraps() {
        // C: `z-2`, `z/-1` and `z%7` on [-2147483647, -2147483648] (probed).
        let mut i = Interp::new();
        i.scope.put(
            "z",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Int(vec![-2_147_483_647, -2_147_483_648]),
            )),
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Sub, name("z"), int(2))).unwrap()).2,
            ArrayData::Int(vec![2_147_483_647, 2_147_483_646])
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Div, name("z"), int(-1))).unwrap()).2,
            ArrayData::Int(vec![2_147_483_647, -2_147_483_648])
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Mod, name("z"), int(7))).unwrap()).2,
            ArrayData::Int(vec![-1, -2])
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn short_results_saturate_and_long_products_wrap() {
        // C: short [-32000, -32768] minus 1000 is int; short divided by -1 is int; long squared wraps;
        // long divided by a zero array counts both elements.
        let mut i = Interp::new();
        i.scope.put(
            "y",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Short(vec![-32000, -32768]),
            )),
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Sub, name("y"), int(1000))).unwrap()).2,
            ArrayData::Int(vec![-33000, -33768])
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Div, name("y"), int(-1))).unwrap()).2,
            ArrayData::Int(vec![32000, 32768])
        );
        i.scope.put(
            "q",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Long(vec![4_294_967_296, 4_294_967_296]),
            )),
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Mul, name("q"), name("q"))).unwrap()).2,
            ArrayData::Long(vec![0, 0])
        );
        let q_minus_q = binary(BinOp::Sub, name("q"), name("q"));
        assert_eq!(
            parts(i.eval(&binary(BinOp::Div, name("q"), q_minus_q)).unwrap()).2,
            ArrayData::Long(vec![0, 0])
        );
        assert_eq!(i.messages, ["Division by zero, 2 times"]);
    }

    #[test]
    fn a_bil_and_a_bsq_operand_meet_by_their_coordinates() {
        // C: the element at (x, y, z) of `a+b` is a(x,y,z) + b(x,y,z), probed with a[i,j,k]. `a+b` is
        // bsq (b breaks the tie on the size) and `b+a` is bil.
        let mut i = Interp::new();
        let shape = Shape::new(3, 2, 2);
        i.scope.put(
            "a",
            Value::Set(cube(
                Org::Bil,
                shape,
                buffer_of(Org::Bil, shape, |x, y, z| 1 + logical(shape, x, y, z)),
            )),
        );
        i.scope.put(
            "b",
            Value::Set(cube(
                Org::Bsq,
                shape,
                buffer_of(Org::Bsq, shape, |x, y, z| {
                    100 + 10 * logical(shape, x, y, z)
                }),
            )),
        );
        let sum = |x, y, z| 101 + 11 * logical(shape, x, y, z);
        assert_eq!(
            parts(i.eval(&binary(BinOp::Add, name("a"), name("b"))).unwrap()),
            (Org::Bsq, shape, buffer_of(Org::Bsq, shape, sum))
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Add, name("b"), name("a"))).unwrap()),
            (Org::Bil, shape, buffer_of(Org::Bil, shape, sum))
        );
    }

    #[test]
    fn a_bip_vector_broadcasts_along_the_samples() {
        // C: `a*c` and `c-a` with a bil 3x2x2 and c bip 3x1x1 = [1000, 1100, 1200] give bil results.
        let mut i = Interp::new();
        let shape = Shape::new(3, 2, 2);
        i.scope.put(
            "a",
            Value::Set(cube(
                Org::Bil,
                shape,
                buffer_of(Org::Bil, shape, |x, y, z| 1 + logical(shape, x, y, z)),
            )),
        );
        i.scope.put(
            "c",
            Value::Set(cube(
                Org::Bip,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![1000, 1100, 1200]),
            )),
        );
        let column = |x: usize| 1000 + 100 * x as i32;
        assert_eq!(
            parts(i.eval(&binary(BinOp::Mul, name("a"), name("c"))).unwrap()),
            (
                Org::Bil,
                shape,
                buffer_of(Org::Bil, shape, |x, y, z| {
                    (1 + logical(shape, x, y, z)) * column(x)
                })
            )
        );
        assert_eq!(
            parts(i.eval(&binary(BinOp::Sub, name("c"), name("a"))).unwrap()),
            (
                Org::Bil,
                shape,
                buffer_of(Org::Bil, shape, |x, y, z| {
                    column(x) - (1 + logical(shape, x, y, z))
                })
            )
        );
    }

    #[test]
    fn arrays_of_unmatched_sizes_are_refused_with_the_c_message() {
        // C: 2x3 against 3x2, 3x1 against 1x2, and 2x1 against 3x1 all print the message and give
        // NULL (probed).
        let mut i = Interp::new();
        i.scope.put(
            "p",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 3, 1),
                ArrayData::Int(vec![1; 6]),
            )),
        );
        i.scope.put(
            "r",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(3, 2, 1),
                ArrayData::Int(vec![1; 6]),
            )),
        );
        i.scope.put(
            "s",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(3, 1, 1),
                ArrayData::Int(vec![1; 3]),
            )),
        );
        i.scope.put(
            "t",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(1, 2, 1),
                ArrayData::Int(vec![1; 2]),
            )),
        );
        i.scope.put(
            "u",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Int(vec![1; 2]),
            )),
        );
        for (a, b) in [("p", "r"), ("s", "t"), ("u", "s")] {
            assert_eq!(run(&mut i, &format!("{a}+{b}")), Value::Failed);
        }
        let message = "math operation illegal, sizes differ on more than 1 axis or an axis is zero";
        assert_eq!(i.messages, [message, message, message]);
        assert!(!i.refused);
    }

    #[test]
    fn float_results_are_floats_and_zero_divisors_are_counted() {
        // C: `a+1.5` on [1, 2] is float [2.5, 3.5] (probed); a zero array divisor counts two.
        let mut i = Interp::new();
        i.scope.put(
            "a",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Int(vec![1, 2]),
            )),
        );
        assert_eq!(
            parts(run(&mut i, "a+1.5")),
            (
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Float(vec![2.5, 3.5])
            )
        );
        let zero = binary(BinOp::Sub, name("a"), name("a"));
        let scaled = binary(BinOp::Mul, name("a"), Expr::Real("1.5".into()));
        assert_eq!(
            parts(i.eval(&binary(BinOp::Div, scaled, zero)).unwrap()).2,
            ArrayData::Float(vec![0.0, 0.0])
        );
        assert_eq!(i.messages, ["Division by zero, 2 times"]);
    }

    #[test]
    fn relations_on_arrays_give_a_byte_cube() {
        let mut i = Interp::new();
        i.scope.put(
            "a",
            Value::Set(cube(
                Org::Bsq,
                Shape::new(2, 1, 1),
                ArrayData::Int(vec![1, 2]),
            )),
        );
        let Value::Set(Var::Array(out)) = run(&mut i, "a<2") else {
            panic!("a byte cube");
        };
        assert_eq!(out.format(), Format::Byte);
        assert_eq!(out.data(), &ArrayData::Byte(vec![1, 0]));
        assert!(!i.refused);
    }
}

/// Kani proofs of the operator code. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use davinci_core::{Format, Var};

    use super::{arithmetic, int_op, stored_double};
    use crate::ast::BinOp;
    use crate::eval::real::real_var;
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
        assert!(arithmetic(Format::Byte, v) == v.clamp(0, 255));
    }

    /// Short results clamp to the short range, as C's `saturate_short` does.
    #[kani::proof]
    fn arithmetic_clamps_short_results() {
        let v: i64 = kani::any();
        let (lo, hi) = range(Format::Short);
        assert!(arithmetic(Format::Short, v) == v.clamp(lo, hi));
    }

    /// Int results wrap to 32 bits: the store truncates, as C's does.
    #[kani::proof]
    fn arithmetic_wraps_int_results() {
        let v: i64 = kani::any();
        assert!(arithmetic(Format::Int, v) == i64::from(v as i32));
    }

    /// Long results are stored as they are.
    #[kani::proof]
    fn arithmetic_keeps_long_results() {
        let v: i64 = kani::any();
        assert!(arithmetic(Format::Long, v) == v);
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
        assert!(scalar(&var) == (format, arithmetic(format, x.wrapping_add(y))));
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
        assert!(scalar(&var) == (format, arithmetic(format, x.wrapping_sub(y))));
        assert!(scalar(&var).0 == format);
    }

    /// One proof per operand-format pair keeps each search small. Same-format pairs cover every
    /// format; mixed pairs cover the promotion rule.
    #[kani::proof]
    #[kani::unwind(6)]
    fn add_byte_byte() {
        add_case(
            Format::Byte,
            Format::Byte,
            any_in(Format::Byte),
            any_in(Format::Byte),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn add_short_short() {
        add_case(
            Format::Short,
            Format::Short,
            any_in(Format::Short),
            any_in(Format::Short),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn add_int_int() {
        add_case(
            Format::Int,
            Format::Int,
            any_in(Format::Int),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn add_long_long() {
        add_case(
            Format::Long,
            Format::Long,
            any_in(Format::Long),
            any_in(Format::Long),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn add_byte_int_takes_int() {
        add_case(
            Format::Byte,
            Format::Int,
            any_in(Format::Byte),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn add_short_long_takes_long() {
        add_case(
            Format::Short,
            Format::Long,
            any_in(Format::Short),
            any_in(Format::Long),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sub_byte_byte() {
        sub_case(
            Format::Byte,
            Format::Byte,
            any_in(Format::Byte),
            any_in(Format::Byte),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sub_short_short() {
        sub_case(
            Format::Short,
            Format::Short,
            any_in(Format::Short),
            any_in(Format::Short),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sub_int_int() {
        sub_case(
            Format::Int,
            Format::Int,
            any_in(Format::Int),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sub_long_long() {
        sub_case(
            Format::Long,
            Format::Long,
            any_in(Format::Long),
            any_in(Format::Long),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn sub_byte_int_takes_int() {
        sub_case(
            Format::Byte,
            Format::Int,
            any_in(Format::Byte),
            any_in(Format::Int),
        );
    }

    #[kani::proof]
    #[kani::unwind(6)]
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

    /// `%` by zero is NaN, and a NaN stores the lower bound of byte and short and the minimum of
    /// int and long (C `cvttsd2si`). Checked on fixed dividends in every format, through `int_op`.
    #[kani::proof]
    fn remainder_by_zero_stores_the_format_minimum() {
        for format in FORMATS {
            let expected = match format {
                Format::Byte => 0,
                Format::Short => i64::from(i16::MIN),
                Format::Int => i64::from(i32::MIN),
                _ => i64::MIN,
            };
            for x in [-3, 0, 5, i64::MIN, i64::MAX] {
                let mut zero_divisors = 0;
                assert!(int_op(BinOp::Mod, format, x, 0, &mut zero_divisors) == expected);
            }
        }
    }

    /// `^` past the int range gives the int minimum, and past the long range the long minimum,
    /// through `int_op`.
    #[kani::proof]
    fn power_past_the_range_gives_the_minimum() {
        let mut zero_divisors = 0;
        assert!(int_op(BinOp::Pow, Format::Int, 2, 40, &mut zero_divisors) == i64::from(i32::MIN));
        assert!(int_op(BinOp::Pow, Format::Long, 2, 70, &mut zero_divisors) == i64::MIN);
    }

    /// `stored_double` truncates toward zero. Byte and short saturate, and a NaN stores their
    /// lower bound. Int and long give their minimum when the value is out of range or NaN.
    /// Checked on fixed values covering NaN, the infinities, the range edges and the fractions
    /// near them, in every format.
    #[kani::proof]
    fn stored_double_follows_the_c_store() {
        const VALUES: [f64; 14] = [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -0.5,
            0.0,
            0.9,
            254.9,
            255.0,
            256.5,
            -1.7,
            32767.5,
            2_147_483_647.5,
            9.3e18,
            -9.3e18,
        ];
        for format in FORMATS {
            for r in VALUES {
                let t = r.trunc();
                let expected: i64 = match format {
                    Format::Byte => {
                        if r.is_nan() {
                            0
                        } else {
                            t.clamp(0.0, 255.0) as i64
                        }
                    }
                    Format::Short => {
                        if r.is_nan() {
                            i64::from(i16::MIN)
                        } else {
                            t.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i64
                        }
                    }
                    Format::Int => {
                        if r.is_nan() || !(-2_147_483_648.0..=2_147_483_647.0).contains(&t) {
                            i64::from(i32::MIN)
                        } else {
                            t as i64
                        }
                    }
                    _ => {
                        if r.is_nan()
                            || !(-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0)
                                .contains(&t)
                        {
                            i64::MIN
                        } else {
                            t as i64
                        }
                    }
                };
                assert!(stored_double(format, r) == expected);
            }
        }
    }

    /// Any operator on two strings of up to 2 bytes: `+` concatenates, the six comparisons follow
    /// byte order, `&` and `|` are refused with C's message, and every other operator gives int 0.
    /// Checked on every operator and on the strings "", "a", "ab", "b" and "ba", since a symbolic
    /// operator and symbolic bytes are too large for Kani.
    fn string_operator_follows_c(op: BinOp) {
        const STRINGS: [&[u8]; 5] = [b"", b"a", b"ab", b"b", b"ba"];
        for x in STRINGS {
            for y in STRINGS {
                let mut interp = Interp::new();
                let got = interp.apply(op, &Var::Str(x.to_vec()), &Var::Str(y.to_vec()));
                match op {
                    BinOp::Add => {
                        let Value::Set(Var::Str(cat)) = got else {
                            panic!("concatenation yields a string");
                        };
                        assert!(cat == [x, y].concat());
                    }
                    BinOp::And | BinOp::Or => {
                        assert!(got == Value::Failed);
                        assert!(
                            interp.messages
                                == vec![
                                    "Cannot perform boolean logic on type STRING or TEXT"
                                        .to_string()
                                ]
                        );
                    }
                    BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Gt | BinOp::Le | BinOp::Ge => {
                        let order = x.cmp(y);
                        let t = match op {
                            BinOp::Eq => order.is_eq(),
                            BinOp::Ne => order.is_ne(),
                            BinOp::Lt => order.is_lt(),
                            BinOp::Gt => order.is_gt(),
                            BinOp::Le => order.is_le(),
                            _ => order.is_ge(),
                        };
                        assert!(got == Value::Set(int_var(Format::Int, i64::from(t))));
                        assert!(interp.messages.is_empty());
                    }
                    _ => {
                        assert!(got == Value::Set(int_var(Format::Int, 0)));
                        assert!(interp.messages.is_empty());
                    }
                }
            }
        }
    }

    macro_rules! string_operator_proof {
        ($name:ident, $op:expr) => {
            #[kani::proof]
            #[kani::unwind(60)]
            fn $name() {
                string_operator_follows_c($op);
            }
        };
    }

    string_operator_proof!(string_or_follows_c, BinOp::Or);
    string_operator_proof!(string_and_follows_c, BinOp::And);
    string_operator_proof!(string_eq_follows_c, BinOp::Eq);
    string_operator_proof!(string_ne_follows_c, BinOp::Ne);
    string_operator_proof!(string_lt_follows_c, BinOp::Lt);
    string_operator_proof!(string_gt_follows_c, BinOp::Gt);
    string_operator_proof!(string_le_follows_c, BinOp::Le);
    string_operator_proof!(string_ge_follows_c, BinOp::Ge);
    string_operator_proof!(string_sub_follows_c, BinOp::Sub);
    string_operator_proof!(string_mul_follows_c, BinOp::Mul);
    string_operator_proof!(string_div_follows_c, BinOp::Div);
    string_operator_proof!(string_mod_follows_c, BinOp::Mod);
    string_operator_proof!(string_pow_follows_c, BinOp::Pow);

    /// A string with a number under a comparison or `*` fails with C's message. The operator is
    /// concrete in each harness, so Kani does not explore every arm of `apply_strings`.
    fn mixed_string_and_number_fails(op: BinOp) {
        let mut interp = Interp::new();
        let got = interp.apply(op, &Var::Str(vec![b'a']), &int_var(Format::Int, 3));
        assert!(got == Value::Failed);
        assert!(!interp.refused);
        assert!(interp.messages == vec!["unable to compare strings and non-strings".to_string()]);
    }

    #[kani::proof]
    #[kani::unwind(60)]
    fn mixed_string_and_number_compare_fails_with_c_message() {
        mixed_string_and_number_fails(BinOp::Lt);
    }

    #[kani::proof]
    #[kani::unwind(60)]
    fn mixed_string_and_number_mul_fails_with_c_message() {
        mixed_string_and_number_fails(BinOp::Mul);
    }

    /// Each relational operator on two doubles gives C's truth value. NaN compares unequal and
    /// unordered, as IEEE comparison does. One harness per operator keeps the operator concrete.
    fn real_relation_follows_ieee(op: BinOp) {
        let a: f64 = kani::any();
        let b: f64 = kani::any();
        let mut interp = Interp::new();
        let got = interp.apply(
            op,
            &real_var(Format::Double, a),
            &real_var(Format::Double, b),
        );
        let t = match op {
            BinOp::Eq => a == b,
            BinOp::Ne => a != b,
            BinOp::Lt => a < b,
            BinOp::Gt => a > b,
            BinOp::Le => a <= b,
            _ => a >= b,
        };
        assert!(got == Value::Set(int_var(Format::Byte, i64::from(t))));
    }

    #[kani::proof]
    fn real_relation_eq_follows_ieee() {
        real_relation_follows_ieee(BinOp::Eq);
    }

    #[kani::proof]
    fn real_relation_ne_follows_ieee() {
        real_relation_follows_ieee(BinOp::Ne);
    }

    #[kani::proof]
    fn real_relation_lt_follows_ieee() {
        real_relation_follows_ieee(BinOp::Lt);
    }

    #[kani::proof]
    fn real_relation_gt_follows_ieee() {
        real_relation_follows_ieee(BinOp::Gt);
    }

    #[kani::proof]
    fn real_relation_le_follows_ieee() {
        real_relation_follows_ieee(BinOp::Le);
    }

    #[kani::proof]
    fn real_relation_ge_follows_ieee() {
        real_relation_follows_ieee(BinOp::Ge);
    }

    /// The sum of two floats is the float sum: the operation rounds its result to float.
    #[kani::proof]
    fn float_sum_rounds_to_float() {
        let a: f32 = kani::any();
        let b: f32 = kani::any();
        kani::assume(a.is_finite() && b.is_finite());
        let mut interp = Interp::new();
        let got = interp.apply(
            BinOp::Add,
            &real_var(Format::Float, f64::from(a)),
            &real_var(Format::Float, f64::from(b)),
        );
        assert!(got == Value::Set(real_var(Format::Float, f64::from(a + b))));
    }

    /// An int operand with a float is rounded to float before the operation: 2^24 + 1 is not a
    /// float, so it becomes 2^24 when added to a float zero.
    #[kani::proof]
    fn int_operand_rounds_to_float_before_the_operation() {
        let mut interp = Interp::new();
        let got = interp.apply(
            BinOp::Add,
            &int_var(Format::Int, 16_777_217),
            &real_var(Format::Float, 0.0),
        );
        assert!(got == Value::Set(real_var(Format::Float, 16_777_216.0)));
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
