//! Statements: an expression statement, and `if`.

use davinci_core::Var;

use super::{Interp, Quit, Value, int_scalar};
use crate::ast::Stmt;

impl Interp {
    /// Runs one statement and returns the value C prints for it, if any (`pp_print`).
    pub fn stmt(&mut self, stmt: &Stmt) -> Result<Option<Var>, Quit> {
        match stmt {
            Stmt::Empty => Ok(None),
            Stmt::Expr(expr) => Ok(match self.eval_now(expr)? {
                Value::Set(var) => Some(var),
                Value::Name(name) => {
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
                let take_then = match self.eval_now(cond)? {
                    Value::Set(var) => match int_scalar(&var) {
                        Some((_, value)) => value != 0,
                        None => {
                            self.not_ported("if on a non-integer value");
                            return Ok(None);
                        }
                    },
                    // C's `is_zero` on an unset name is false, so the then-branch runs. No message
                    // is printed for it.
                    Value::Name(_) => true,
                    // C's `is_zero(NULL)` is true, so the else branch runs.
                    Value::Failed => false,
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
