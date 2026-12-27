//! Function calls (`ID_FUNCT`). Only `exit` is ported.

use super::{Eval, Interp, Quit, Value, int_scalar};
use crate::ast::Expr;

impl Interp {
    pub(super) fn call(&mut self, name: &str, args: &[Expr]) -> Eval {
        if name != "exit" {
            return Ok(self.not_ported(&format!("function {name}")));
        }
        match args {
            [] => Err(Quit(0)),
            [arg] => match self.eval_now(arg)? {
                Value::Set(var) => match int_scalar(&var) {
                    // C `quit(extract_int(obj, 0))`: the value is truncated to int.
                    Some((_, code)) => Err(Quit(code as i32)),
                    None => Ok(self.not_ported("exit with a non-integer status")),
                },
                // C passes NULL to `ff_exit`, which quits with 0.
                Value::Failed => Err(Quit(0)),
                Value::Name(_) => Ok(self.not_ported("exit with an unset variable")),
            },
            _ => Ok(self.not_ported("exit with more than one argument")),
        }
    }
}
