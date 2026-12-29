//! Statements: an expression statement, `if`, `while`, `break`, `continue`, and the compound
//! statement `{ ... }`.
//!
//! To port from: `c/p.c` (`ID_LINE`, `ID_LIST`, `ID_IF`, `ID_ELSE`, `ID_WHILE`, `ID_BREAK`,
//! `ID_CONT`, `is_zero`).

use davinci_core::Var;

use super::{Interp, Quit, Value, int_scalar, real};
use crate::ast::{Expr, Stmt};

impl Interp<'_> {
    /// Runs one statement and returns the value C prints for it, if any (`pp_print`).
    pub fn stmt(&mut self, stmt: &Stmt) -> Result<Option<Var>, Quit> {
        Ok(match self.stmt_value(stmt)? {
            Some(Value::Set(var)) => Some(var),
            Some(Value::Name(name)) => {
                self.message(format!("Unable to find variable: {name}"));
                None
            }
            Some(Value::Failed) | None => None,
        })
    }

    /// Runs one statement and returns its value unprinted. Only the value of the outermost statement
    /// is printed (see [`Interp::stmt`]), so a statement inside a block drops its value silently: an
    /// unset name in it prints nothing.
    pub(super) fn stmt_value(&mut self, stmt: &Stmt) -> Result<Option<Value>, Quit> {
        match stmt {
            Stmt::Empty => Ok(None),
            Stmt::Expr(expr) => Ok(Some(self.eval_now(expr)?)),
            Stmt::Block(stmts) => {
                let mut value = None;
                for stmt in stmts {
                    // C's statement list stops at a pending `break`, `continue` or `return`. The statements
                    // after it do not run, and the block has no value, since the last statement did not run.
                    // A failed write to stderr also stops it: the run is over (see `Interp::check_io`).
                    if self.broken != 0 || self.returned || self.io_error.is_some() {
                        return Ok(None);
                    }
                    value = self.stmt_value(stmt)?;
                }
                Ok(value)
            }
            Stmt::While { cond, body } => {
                self.run_while(cond, body)?;
                Ok(None)
            }
            // C's statement list checks `broken` before it runs a `for`, and skips the whole loop, init
            // included, when a `break` or `continue` is pending. A `while` is not skipped: it clears
            // `broken` before its first pass.
            Stmt::For {
                init,
                cond,
                step,
                body,
            } => {
                if self.broken == 0 {
                    self.run_for(init.as_ref(), cond.as_ref(), step.as_ref(), body)?;
                }
                Ok(None)
            }
            // C sets `broken` to the loop depth: the innermost loop (depth equal to it) exits. At top
            // level the depth is zero, so `break` does nothing there.
            Stmt::Break => {
                self.broken = self.loop_depth;
                Ok(None)
            }
            Stmt::Define(define) => {
                self.define(define);
                Ok(None)
            }
            // C `ID_RETURN`: the value is read once, here, in the scope of the function. A name that is
            // unset stays a name (C keeps it; reading it later is not ported). `return` prints nothing.
            Stmt::Return(expr) => {
                let value = self.eval(expr)?;
                self.rval = match self.resolve(value) {
                    Value::Failed => None,
                    value => Some(value),
                };
                self.returned = true;
                Ok(None)
            }
            // C sets `broken` one past the depth: the loop goes on with its condition. At top level
            // it stays set, and the next block is skipped.
            Stmt::Continue => {
                self.broken = self.loop_depth + 1;
                Ok(None)
            }
            Stmt::If {
                cond,
                then,
                otherwise,
            } => {
                let take_then = match self.eval_now(cond)? {
                    // C's `is_zero` is false for a struct whatever it holds, so the then-branch runs.
                    Value::Set(Var::Struct(_)) => true,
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

impl Interp<'_> {
    /// `while (cond) body` (C `ID_WHILE`). Each pass tests the condition, clears `broken`, runs the
    /// body and drops its value. The loop exits when the condition is false or a `break` reaches it.
    /// A `continue` just goes on. The loop leaves `broken` at zero.
    fn run_while(&mut self, cond: &Expr, body: &Stmt) -> Result<(), Quit> {
        self.loop_depth += 1;
        let result = self.while_passes(cond, body);
        self.loop_depth -= 1;
        self.broken = 0;
        result
    }

    fn while_passes(&mut self, cond: &Expr, body: &Stmt) -> Result<(), Quit> {
        loop {
            if self.cond_holds(cond, "while")? != Some(true) {
                return Ok(());
            }
            self.broken = 0;
            self.stmt_value(body)?;
            if self.io_error.is_some()
                || self.returned
                || (self.broken != 0 && self.broken <= self.loop_depth)
            {
                return Ok(());
            }
        }
    }

    /// `for (init; cond; step) body` (C `ID_LIST` and `ID_WHILE`). `init` runs once and its value is
    /// dropped; the loop then runs as `while` does, with `step` run after each body that did not
    /// `break`. A missing `cond` never ends the loop, so only a `break` or a refusal does.
    fn run_for(
        &mut self,
        init: Option<&Expr>,
        cond: Option<&Expr>,
        step: Option<&Expr>,
        body: &Stmt,
    ) -> Result<(), Quit> {
        if let Some(init) = init {
            self.eval_now(init)?;
        }
        self.loop_depth += 1;
        let result = self.for_passes(cond, step, body);
        self.loop_depth -= 1;
        self.broken = 0;
        result
    }

    fn for_passes(
        &mut self,
        cond: Option<&Expr>,
        step: Option<&Expr>,
        body: &Stmt,
    ) -> Result<(), Quit> {
        loop {
            if let Some(cond) = cond
                && self.cond_holds(cond, "for")? != Some(true)
            {
                return Ok(());
            }
            self.broken = 0;
            self.stmt_value(body)?;
            if self.io_error.is_some()
                || self.returned
                || (self.broken != 0 && self.broken <= self.loop_depth)
            {
                return Ok(());
            }
            // The step also runs after a `continue`, which leaves `broken` one past the depth.
            if let Some(step) = step {
                self.eval_now(step)?;
            }
        }
    }

    /// Tests a loop condition as C's `is_zero` does, and returns whether the body runs. `None` after a
    /// refusal, for a value C tests element by element (an array), which ends the loop.
    fn cond_holds(&mut self, cond: &Expr, keyword: &str) -> Result<Option<bool>, Quit> {
        Ok(match self.eval_now(cond)? {
            Value::Set(var) => match truth(&var) {
                Some(truth) => Some(truth),
                None => {
                    self.not_ported(&format!("{keyword} on a non-scalar value"));
                    None
                }
            },
            // C's `is_zero` on an unset name is false, so the body runs. No message is printed.
            Value::Name(_) => Some(true),
            // C's `is_zero(NULL)` is true: a failed condition ends the loop.
            Value::Failed => Some(false),
        })
    }
}

/// C `is_zero` for a condition, negated: whether the loop body runs. `None` for a value C tests
/// element by element (arrays), which is not ported. A string or a struct is never zero.
fn truth(var: &Var) -> Option<bool> {
    if matches!(var, Var::Str(_) | Var::Struct(_)) {
        return Some(true);
    }
    match int_scalar(var) {
        Some((_, value)) => Some(value != 0),
        None => real::real_scalar(var).map(|(_, value)| value != 0.0),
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

    /// Runs every statement of `src` in order, as `lib::run` does, and returns the last value printed.
    fn run_program(interp: &mut Interp, src: &str) -> Option<Var> {
        let toks = lex(src.as_bytes());
        let mut parser = Parser::new(&toks);
        let mut last = None;
        loop {
            match parser.statement() {
                Ok(stmt) => last = interp.stmt(&stmt).ok().flatten(),
                Err(crate::parser::ParseError::End) => return last,
                Err(err) => panic!("does not parse: {err:?}"),
            }
        }
    }

    fn value_of(interp: &Interp, name: &str) -> Option<Var> {
        match interp.scope.get(name) {
            Some(Value::Set(var)) => Some(var.clone()),
            _ => None,
        }
    }

    #[test]
    fn a_while_runs_while_its_condition_holds() {
        let mut i = Interp::new();
        run_program(&mut i, "i=0\nwhile(i<3) i++\n");
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 3)));
        assert_eq!(i.loop_depth, 0);
        assert_eq!(i.broken, 0);
    }

    #[test]
    fn break_leaves_only_the_innermost_loop_and_continue_tests_again() {
        let mut i = Interp::new();
        run_program(
            &mut i,
            "n=0\ni=0\nwhile(i<3){\n i++\n j=0\n while(j<5){\n  j++\n  if (j==2) break\n  n=n+1\n }\n}\n",
        );
        assert_eq!(value_of(&i, "n"), Some(int_var(Format::Int, 3)));
        assert_eq!(value_of(&i, "j"), Some(int_var(Format::Int, 2)));

        let mut i = Interp::new();
        run_program(
            &mut i,
            "c=0\ni=0\nwhile(i<5){\n i++\n continue\n c=c+1\n}\n",
        );
        assert_eq!(value_of(&i, "c"), Some(int_var(Format::Int, 0)));
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 5)));
    }

    #[test]
    fn a_block_stopped_by_break_or_continue_has_no_value() {
        let mut i = Interp::new();
        assert_eq!(run(&mut i, "{\n 3\n continue\n 5\n}\n"), None);
        assert_eq!(i.broken, 1, "a top-level continue stays pending");
        // The pending continue skips the next block too, as C does.
        assert_eq!(run(&mut i, "{\n 6\n}\n"), None);
        i.broken = 0;
        assert_eq!(run(&mut i, "{\n 7\n}\n"), Some(int_var(Format::Int, 7)));
    }

    #[test]
    fn a_while_condition_that_fails_or_is_a_string_or_unset() {
        let mut i = Interp::new();
        run_program(&mut i, "c=0\nwhile(zz<3){\n c=c+1\n}\n");
        assert_eq!(value_of(&i, "c"), Some(int_var(Format::Int, 0)));
        assert_eq!(i.messages, ["error: Variable not found: zz"]);

        let mut i = Interp::new();
        run_program(&mut i, "c=0\nwhile(\"text\"){\n c=c+1\n break\n}\n");
        assert_eq!(value_of(&i, "c"), Some(int_var(Format::Int, 1)));
    }

    #[test]
    fn a_while_body_at_the_end_of_input_runs() {
        let mut i = Interp::new();
        run_program(&mut i, "i=0\nwhile(i<2) i++");
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 2)));
    }

    #[test]
    fn a_for_runs_its_step_after_a_continue_but_not_after_a_break() {
        let mut i = Interp::new();
        run_program(
            &mut i,
            "c=0\nfor(i=0;i<5;i++){\n if (i==2) continue\n c=c+1\n}\n",
        );
        assert_eq!(value_of(&i, "c"), Some(int_var(Format::Int, 4)));
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 5)));

        let mut i = Interp::new();
        run_program(&mut i, "c=0\nfor(i=0;i<5;i++){\n c++\n break\n}\n");
        assert_eq!(value_of(&i, "c"), Some(int_var(Format::Int, 1)));
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 0)));
        assert_eq!(i.loop_depth, 0);
        assert_eq!(i.broken, 0);
    }

    #[test]
    fn a_for_without_a_condition_loops_until_a_break() {
        let mut i = Interp::new();
        run_program(&mut i, "i=0\nfor(;;){\n i++\n if (i==4) break\n}\n");
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 4)));
    }

    #[test]
    fn a_for_failed_condition_ends_it_before_the_body() {
        let mut i = Interp::new();
        run_program(&mut i, "c=0\nfor(i=0;zz<3;i++){\n c++\n}\n");
        assert_eq!(value_of(&i, "c"), Some(int_var(Format::Int, 0)));
        assert_eq!(i.messages, ["error: Variable not found: zz"]);
    }

    #[test]
    fn a_for_value_is_dropped_and_a_pending_jump_skips_the_whole_loop() {
        let mut i = Interp::new();
        assert_eq!(run(&mut i, "for(i=0;i<2;i++) 5\n"), None);
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 2)));

        let mut i = Interp::new();
        run_program(&mut i, "i=7\ncontinue\nfor(i=0;i<3;i++) x=1\n");
        assert_eq!(value_of(&i, "i"), Some(int_var(Format::Int, 7)));
        assert_eq!(value_of(&i, "x"), None);
    }

    #[test]
    fn a_block_runs_its_statements_in_order() {
        let mut i = Interp::new();
        run(&mut i, "{\n a=1\n a=a+2\n}\n");
        assert_eq!(i.scope.get("a"), Some(&Value::Set(int_var(Format::Int, 3))));
    }
}
