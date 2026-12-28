//! Statements: an expression statement, `if`, and the compound statement `{ ... }`.
//!
//! To port from: `c/p.c` (`ID_LINE`, `ID_LIST`, `ID_IF`, `ID_ELSE`).

use davinci_core::Var;

use super::{Interp, Quit, Value, int_scalar};
use crate::ast::Stmt;

impl Interp {
    /// Runs one statement and returns the value C prints for it, if any (`pp_print`).
    pub fn stmt(&mut self, stmt: &Stmt) -> Result<Option<Var>, Quit> {
        Ok(match self.stmt_value(stmt)? {
            Some(Value::Set(var)) => Some(var),
            Some(Value::Name(name)) => {
                self.messages
                    .push(format!("Unable to find variable: {name}"));
                None
            }
            Some(Value::Failed) | None => None,
        })
    }

    /// Runs one statement and returns its value unprinted. Only the value of the outermost statement
    /// is printed (see [`Interp::stmt`]), so a statement inside a block drops its value silently: an
    /// unset name in it prints nothing.
    fn stmt_value(&mut self, stmt: &Stmt) -> Result<Option<Value>, Quit> {
        match stmt {
            Stmt::Empty => Ok(None),
            Stmt::Expr(expr) => Ok(Some(self.eval_now(expr)?)),
            Stmt::Block(stmts) => {
                let mut value = None;
                for stmt in stmts {
                    value = self.stmt_value(stmt)?;
                }
                Ok(value)
            }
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
                    (true, _) => self.stmt_value(then),
                    (false, Some(other)) => self.stmt_value(other),
                    (false, None) => Ok(None),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use davinci_core::Format;

    use super::*;
    use crate::eval::int_var;
    use crate::lexer::lex;
    use crate::parser::Parser;

    fn run(interp: &mut Interp, src: &str) -> Option<Var> {
        let toks = lex(src.as_bytes());
        let stmt = Parser::new(&toks).statement().expect("parses");
        interp.stmt(&stmt).ok().flatten()
    }

    #[test]
    fn a_block_prints_its_last_value_and_drops_the_others() {
        let mut i = Interp::new();
        assert_eq!(run(&mut i, "{ 3; 4; }\n"), Some(int_var(Format::Int, 4)));
        assert_eq!(run(&mut i, "{ 3; ; }\n"), Some(int_var(Format::Int, 3)));
        assert_eq!(run(&mut i, "{ ; }\n"), None);
    }

    #[test]
    fn an_unset_name_prints_only_as_the_last_value() {
        let mut i = Interp::new();
        assert_eq!(run(&mut i, "{ y; 4; }\n"), Some(int_var(Format::Int, 4)));
        assert!(i.messages.is_empty());
        assert_eq!(run(&mut i, "{ 4; y; }\n"), None);
        assert_eq!(i.messages, ["Unable to find variable: y"]);
    }

    #[test]
    fn a_block_runs_its_statements_in_order() {
        let mut i = Interp::new();
        run(&mut i, "{\n a=1\n a=a+2\n}\n");
        assert_eq!(i.scope.get("a"), Some(&int_var(Format::Int, 3)));
    }
}
