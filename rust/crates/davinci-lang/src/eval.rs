//! Tree evaluation and operators.
//!
//! To port from: `c/p.c` (`evaluate`), `c/pp.c` (`pp_set_var`, `pp_func`), `c/pp_math.c`
//! (`pp_math`, `pp_math_strings`).
//!
//! C reports an error by printing it and returning NULL, and the statement carries on. This module
//! does the same: `Interp::messages` collects the text for stderr, and [`Value::Failed`] stands for
//! the NULL. The printed text is C's, so it can be compared with the oracle.

use davinci_core::{Array, ArrayData, Format, Org, Shape, Var};

use crate::ast::{BinOp, Expr, Stmt};
use crate::scope::{RESERVED, Scope};

/// What an expression produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A value.
    Set(Var),
    /// A name with no value. C pushes the unresolved name and fails where it is used (`ID_UNK`).
    Unbound(String),
    /// The operation already reported why it failed (C returns NULL).
    Failed,
}

/// `exit(n)` ran. The script ends with this status (C `quit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quit(pub i32);

type Eval = Result<Value, Quit>;

/// Interpreter state for one run: the symbols, and the messages C prints to stderr.
#[derive(Debug, Default)]
pub struct Interp {
    pub scope: Scope,
    /// Messages for stderr, in order, without newlines.
    pub messages: Vec<String>,
    /// Set once anything is refused as not ported. The run then ends with `NOT_PORTED_STATUS`.
    pub refused: bool,
}

impl Interp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a message and returns the failed value.
    fn fail(&mut self, message: impl Into<String>) -> Value {
        self.messages.push(message.into());
        Value::Failed
    }

    fn not_ported(&mut self, what: &str) -> Value {
        self.refused = true;
        self.fail(format!("not ported: {what}"))
    }

    /// Evaluates an expression.
    pub fn eval(&mut self, expr: &Expr) -> Eval {
        Ok(match expr {
            Expr::Int(value) => {
                // C `make_sym`: an integer literal is `int`, or `long` when it does not fit.
                let format = if i32::try_from(*value).is_ok() {
                    Format::Int
                } else {
                    Format::Long
                };
                Value::Set(int_var(format, *value))
            }
            Expr::Real(_) => self.not_ported("real numbers"),
            Expr::Str(bytes) => Value::Set(Var::Str(bytes.clone())),
            Expr::Name(name) => match self.scope.get(name) {
                Some(var) => Value::Set(var.clone()),
                None => Value::Unbound(name.clone()),
            },
            Expr::Assign { name, value } => return self.assign(name, value),
            Expr::Binary { op, lhs, rhs } => return self.binary(*op, lhs, rhs),
            Expr::Call { name, args } => return self.call(name, args),
        })
    }

    /// `pp_set_var`: stores a copy and yields it.
    fn assign(&mut self, name: &str, value: &Expr) -> Eval {
        Ok(match self.eval(value)? {
            Value::Set(var) => {
                if RESERVED.contains(&name) {
                    return Ok(self.not_ported(&format!("assigning {name}")));
                }
                self.scope.put(name, var.clone());
                Value::Set(var)
            }
            Value::Unbound(source) => self.fail(format!("Variable not found: {source}")),
            Value::Failed => Value::Failed,
        })
    }

    /// `evaluate` on a binary node, then `pp_math`. Both operands run before the operation, so an
    /// `exit` in either one still runs.
    fn binary(&mut self, op: BinOp, lhs: &Expr, rhs: &Expr) -> Eval {
        let a = self.eval(lhs)?;
        let b = self.eval(rhs)?;
        // C's `pp_math` takes a NULL left operand as the byte zero `VZERO` and goes on.
        let a = match a {
            Value::Set(var) => var,
            Value::Unbound(name) => {
                return Ok(self.fail(format!("error: Variable not found: {name}")));
            }
            Value::Failed => int_var(Format::Byte, 0),
        };
        // A NULL right operand ends the operation with no further message.
        let b = match b {
            Value::Set(var) => var,
            Value::Unbound(name) => {
                return Ok(self.fail(format!("error: Variable not found: {name}")));
            }
            Value::Failed => return Ok(Value::Failed),
        };
        Ok(self.apply(op, &a, &b))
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
            BinOp::Add => Value::Set(int_var(Format::promote(fa, fb), x.wrapping_add(y))),
            BinOp::Sub => Value::Set(int_var(Format::promote(fa, fb), x.wrapping_sub(y))),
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

    /// `ID_FUNCT`. Only `exit` is ported.
    fn call(&mut self, name: &str, args: &[Expr]) -> Eval {
        if name != "exit" {
            return Ok(self.not_ported(&format!("function {name}")));
        }
        match args {
            [] => Err(Quit(0)),
            [arg] => match self.eval(arg)? {
                Value::Set(var) => match int_scalar(&var) {
                    // C `quit(extract_int(obj, 0))`: the value is truncated to int.
                    Some((_, code)) => Err(Quit(code as i32)),
                    None => Ok(self.not_ported("exit with a non-integer status")),
                },
                // C passes NULL to `ff_exit`, which quits with 0.
                Value::Failed => Err(Quit(0)),
                Value::Unbound(_) => Ok(self.not_ported("exit with an unset variable")),
            },
            _ => Ok(self.not_ported("exit with more than one argument")),
        }
    }

    /// Runs one statement and returns the value C prints for it, if any (`pp_print`).
    pub fn stmt(&mut self, stmt: &Stmt) -> Result<Option<Var>, Quit> {
        match stmt {
            Stmt::Empty => Ok(None),
            Stmt::Expr(expr) => Ok(match self.eval(expr)? {
                Value::Set(var) => Some(var),
                Value::Unbound(name) => {
                    self.messages
                        .push(format!("Unable to find variable: {name}"));
                    None
                }
                Value::Failed => None,
            }),
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                let take_then = match self.eval(cond)? {
                    Value::Set(var) => match int_scalar(&var) {
                        Some((_, value)) => value != 0,
                        None => {
                            self.not_ported("if on a non-integer value");
                            return Ok(None);
                        }
                    },
                    // C takes the else branch for an unset name and for a failed condition
                    // (`is_zero(NULL)` is true), with no message for the unset name.
                    Value::Unbound(_) | Value::Failed => false,
                };
                match (take_then, otherwise) {
                    (true, _) => self.stmt(then),
                    (false, Some(other)) => self.stmt(other),
                    (false, None) => Ok(None),
                }
            }
        }
    }
}

/// An integer scalar of any integer format: its format and value. `None` for anything else.
fn int_scalar(var: &Var) -> Option<(Format, i64)> {
    let Var::Array(array) = var else {
        return None;
    };
    if array.shape() != Shape::new(1, 1, 1) {
        return None;
    }
    match array.data() {
        ArrayData::Byte(d) => Some((Format::Byte, i64::from(*d.first()?))),
        ArrayData::Short(d) => Some((Format::Short, i64::from(*d.first()?))),
        ArrayData::Int(d) => Some((Format::Int, i64::from(*d.first()?))),
        ArrayData::Long(d) => Some((Format::Long, *d.first()?)),
        ArrayData::Float(_) | ArrayData::Double(_) => None,
    }
}

/// A 1x1x1 integer array. The value is truncated to the format, as C's stores are.
/// Only integer formats reach here, so anything else is built as `int`.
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
    use crate::lexer::lex;
    use crate::parser::Parser;

    fn run_line(interp: &mut Interp, line: &str) -> Option<Var> {
        let toks = lex(line.as_bytes());
        let stmt = Parser::new(&toks).statement().expect("parses");
        interp.stmt(&stmt).ok().flatten()
    }

    #[test]
    fn ints_promote_and_relops_are_bytes() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "x=1+2;"), Some(int_var(Format::Int, 3)));
        assert_eq!(run_line(&mut i, "1==1;"), Some(int_var(Format::Byte, 1)));
        assert_eq!(run_line(&mut i, "1&&0;"), Some(int_var(Format::Byte, 0)));
    }

    #[test]
    fn strings_compare_to_int_and_concatenate() {
        let mut i = Interp::new();
        assert_eq!(
            run_line(&mut i, "\"a\"==\"a\";"),
            Some(int_var(Format::Int, 1))
        );
        assert_eq!(
            run_line(&mut i, "\"a\"+\"b\";"),
            Some(Var::Str(b"ab".to_vec()))
        );
    }

    #[test]
    fn errors_are_messages_and_the_statement_is_dropped() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "x=y+1;"), None);
        assert_eq!(i.messages, ["error: Variable not found: y"]);
        assert_eq!(run_line(&mut i, "x=1+(y+1);"), None);
        assert_eq!(i.scope.get("x"), None);
    }

    #[test]
    fn a_failed_left_operand_is_byte_zero() {
        // C: `x=(1+y)+2` reports y and then gives 2.
        let mut i = Interp::new();
        assert_eq!(
            run_line(&mut i, "x=(1+y)+2;"),
            Some(int_var(Format::Int, 2))
        );
    }

    #[test]
    fn exit_quits_with_its_argument() {
        let mut i = Interp::new();
        let toks = lex(b"exit(7);");
        let stmt = Parser::new(&toks).statement().expect("parses");
        assert_eq!(i.stmt(&stmt), Err(Quit(7)));
    }
}
