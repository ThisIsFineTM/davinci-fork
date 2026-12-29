//! Structure members `base.name` (C `ID_DEREF`), from `evaluate` in `c/p.c`, with `find_struct` in
//! `c/ff_struct.c`.
//!
//! C reads the base, then looks up the name. A base that is NULL fails with `dereference with null
//! value`. Otherwise `find_struct` fails for a base that is not a structure and for a missing member,
//! and `ID_DEREF` then reports the member. A base that is not a structure is named first when it has
//! a name (`x: Not a struct`), and is `element is not a struct` when it does not.
//!
//! The name is the variable's, as C's `V_NAME` gives it: a variable names its value, and a parameter
//! bound to a name keeps that name. A value made by an operation, a call, or a member has none.

use davinci_core::Var;

use super::{Eval, Interp, Value};
use crate::ast::Expr;

impl Interp<'_> {
    /// `base.name`: the element `name` of the structure `base` (C `ID_DEREF`). The element is a copy.
    pub(super) fn member(&mut self, base: &Expr, name: &str) -> Eval {
        let base_name = self.variable_name(base);
        let value = self.eval(base)?;
        Ok(match self.resolve(value) {
            Value::Set(Var::Struct(structure)) => match structure.get(name.as_bytes()) {
                Some(element) => Value::Set(element.clone()),
                None => self.fail(format!("structure does not contain member: {name}")),
            },
            Value::Set(_) | Value::Name(_) => {
                let named = match base_name {
                    Some(base_name) => format!("{base_name}: Not a struct"),
                    None => "element is not a struct".to_string(),
                };
                self.message(named);
                self.fail(format!("structure does not contain member: {name}"))
            }
            Value::Failed => self.fail("dereference with null value"),
        })
    }

    /// The name C's `V_NAME` gives a base: the name of a variable, or the caller's name when the
    /// variable is a parameter bound to a name. `None` for any other expression.
    fn variable_name(&self, base: &Expr) -> Option<String> {
        let Expr::Name(name) = base else {
            return None;
        };
        match self.scope.get(name) {
            Some(Value::Name(caller)) => Some(caller.clone()),
            _ => Some(name.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use davinci_core::Format;

    use super::super::{Interp, int_var};
    use crate::lexer::lex;
    use crate::parser::Parser;

    fn run_line(interp: &mut Interp, line: &str) -> Option<davinci_core::Var> {
        let toks = lex(line.as_bytes());
        let stmt = Parser::new(&toks).statement().expect("parses");
        interp.stmt(&stmt).ok().flatten()
    }

    #[test]
    fn members_read_nested_elements_and_parenthesised_structures() {
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1,c={d=2}};");
        assert_eq!(run_line(&mut i, "s.a;"), Some(int_var(Format::Int, 1)));
        assert_eq!(run_line(&mut i, "s.c.d;"), Some(int_var(Format::Int, 2)));
        assert_eq!(run_line(&mut i, "(s).a;"), Some(int_var(Format::Int, 1)));
        assert_eq!(
            run_line(&mut i, "s . a + s.c.d;"),
            Some(int_var(Format::Int, 3))
        );
        assert!(i.messages.is_empty());
    }

    #[test]
    fn a_missing_member_gives_no_value_and_names_the_member() {
        // C `ID_DEREF` and `find_struct`: the element is missing, so the message names it.
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1};");
        assert_eq!(run_line(&mut i, "s.z;"), None);
        assert_eq!(i.messages, ["structure does not contain member: z"]);
    }

    #[test]
    fn a_named_base_that_is_not_a_structure_is_named_in_the_message() {
        let mut i = Interp::new();
        run_line(&mut i, "x=5;");
        assert_eq!(run_line(&mut i, "x.a;"), None);
        assert_eq!(
            i.messages,
            ["x: Not a struct", "structure does not contain member: a"]
        );
    }

    #[test]
    fn an_unset_name_is_reported_as_not_a_struct() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "u.a;"), None);
        assert_eq!(
            i.messages,
            ["u: Not a struct", "structure does not contain member: a"]
        );
    }

    #[test]
    fn an_unnamed_base_is_an_element_that_is_not_a_struct() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "(5).a;"), None);
        assert_eq!(
            i.messages,
            [
                "element is not a struct",
                "structure does not contain member: a"
            ]
        );
    }

    #[test]
    fn a_failed_base_is_a_null_dereference() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "create(0,0,0).a;"), None);
        assert_eq!(
            i.messages.last().map(String::as_str),
            Some("dereference with null value")
        );
    }
}
