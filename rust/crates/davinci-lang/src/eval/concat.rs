//! Concatenation `//` (C `ID_CAT`): `do_cat` and `cat_string_text` in `c/ff.c`, reached from the
//! `ID_CAT` case of `evaluate` in `c/p.c`.
//!
//! Two strings join. A number on one side is refused with C's message. Two numbers make a
//! two-element array in C, and arrays are not ported, so that case is refused. Text is not ported.

use davinci_core::Var;

use super::{Eval, Interp, Value};
use crate::ast::Expr;

impl Interp<'_> {
    /// `ID_CAT`: both operands run, then `do_cat`. C tests for NULL first, so a NULL operand gives
    /// the other one unchecked. An unset name on that side comes back as a name.
    pub(super) fn concat(&mut self, lhs: &Expr, rhs: &Expr) -> Eval {
        let a = self.eval(lhs)?;
        let b = self.eval(rhs)?;
        let a = self.resolve(a);
        let b = self.resolve(b);
        if matches!(a, Value::Failed) {
            return Ok(b);
        }
        if matches!(b, Value::Failed) {
            return Ok(a);
        }
        let (Value::Set(a), Value::Set(b)) = (a, b) else {
            return Ok(self.fail("cat(), improper object specified"));
        };
        Ok(self.join(&a, &b))
    }

    /// The `do_cat` checks after the NULL tests, in C's order: a structure or an unset name is
    /// improper, a number meets only a number, and then the two strings join.
    fn join(&mut self, a: &Var, b: &Var) -> Value {
        if matches!(a, Var::Struct(_)) || matches!(b, Var::Struct(_)) {
            return self.fail("cat(), improper object specified");
        }
        match (a, b) {
            (Var::Str(x), Var::Str(y)) => {
                Value::Set(Var::Str([x.as_slice(), y.as_slice()].concat()))
            }
            (Var::Array(x), Var::Array(y)) => {
                if x.format() != y.format() {
                    return self.fail("cat(), Data formats must match.");
                }
                self.not_ported("concatenating numbers")
            }
            (Var::Array(_), _) | (_, Var::Array(_)) => {
                self.fail("cat(), Can't mix numbers with non-numbers!")
            }
            _ => self.not_ported("concatenating text"),
        }
    }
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
    fn strings_join_in_order_and_bind_looser_than_plus() {
        let mut i = Interp::new();
        assert_eq!(
            run_line(&mut i, "\"a\"//\"b\"//\"c\";"),
            Some(Var::Str(b"abc".to_vec()))
        );
        assert_eq!(run_line(&mut i, "\"\"//\"\";"), Some(Var::Str(Vec::new())));
        assert_eq!(
            run_line(&mut i, "\"a\"+\"b\"//\"c\";"),
            Some(Var::Str(b"abc".to_vec()))
        );
    }

    #[test]
    fn a_number_meets_only_a_number() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "\"a\"//1;"), None);
        assert_eq!(i.messages, ["cat(), Can't mix numbers with non-numbers!"]);
    }

    #[test]
    fn a_failed_operand_gives_the_other_one() {
        // C: `1//"a"` reports the mix and gives NULL, and NULL//"b" is "b".
        let mut i = Interp::new();
        assert_eq!(
            run_line(&mut i, "1//\"a\"//\"b\";"),
            Some(Var::Str(b"b".to_vec()))
        );
        assert_eq!(i.messages, ["cat(), Can't mix numbers with non-numbers!"]);
    }

    #[test]
    fn two_numbers_make_an_array_and_are_not_ported() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "1//2;"), None);
        assert!(i.refused);
    }
}
