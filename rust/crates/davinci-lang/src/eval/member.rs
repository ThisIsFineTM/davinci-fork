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
//!
//! Writes: `base.name = value` (C `ID_SET` of `ID_DEREF`, `c/p.c`) and `base.name OP= value` (C `ID_INC`,
//! `ID_DEC`, `ID_MULSET`, `ID_DIVSET` of `ID_DEREF`). The store is `pp_set_struct` in `c/pp.c`.

use davinci_core::{Structure, Var};

use super::{Eval, Interp, Value};
use crate::ast::{BinOp, Expr};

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

    /// `base.name = value` (C `ID_SET` of `ID_DEREF`). C evaluates the base, then the value, and then
    /// `pp_set_struct` stores it.
    pub(super) fn assign_member(&mut self, base: &Expr, name: &str, value: &Expr) -> Eval {
        if let Some(refused) = self.refuse_argument_member(base) {
            return Ok(refused);
        }
        let target = self.eval(base)?;
        let value = self.eval(value)?;
        Ok(self.store_member(base, target, name, value))
    }

    /// `base.name OP= value` (C `ID_INC`, `ID_DEC`, `ID_MULSET`, `ID_DIVSET` of `ID_DEREF`). C evaluates the
    /// base and the value, reads the element (which evaluates the base again), does the operation as
    /// `pp_math` does, and stores the result. A missing element reads as NULL, which `pp_math` takes as zero.
    pub(super) fn update_member(
        &mut self,
        base: &Expr,
        name: &str,
        op: BinOp,
        value: &Expr,
    ) -> Eval {
        if let Some(refused) = self.refuse_argument_member(base) {
            return Ok(refused);
        }
        let target = self.eval(base)?;
        let value = self.eval(value)?;
        let current = self.member(base, name)?;
        let result = self.math(op, current, value);
        Ok(self.store_member(base, target, name, result))
    }

    /// A write through a keyword argument is refused: C writes the caller's structure, and the port has
    /// only a copy. `None` when the base is not such a name.
    fn refuse_argument_member(&mut self, base: &Expr) -> Option<Value> {
        let (root, _) = member_path(base)?;
        if !self.scope.is_keyword_arg(root) {
            return None;
        }
        Some(self.not_ported("assignment to a member of an argument, which C passes by reference"))
    }

    /// C `pp_set_struct(base, name, value)`. A NULL base or value ends it silently. A base that is not a
    /// structure is reported by name. An unset name given as the value is reported after that check. A
    /// stored value is a copy. The element is written in place when the base is a name or a member of one;
    /// any other base is a copy that is dropped. The statement gives the value stored.
    fn store_member(&mut self, base: &Expr, target: Value, name: &str, value: Value) -> Value {
        if matches!(target, Value::Failed) || matches!(value, Value::Failed) {
            return Value::Failed;
        }
        if !matches!(self.borrow(&target), Some(Var::Struct(_))) {
            // C's `parse_error` adds a newline after the format's own, so the text ends in two.
            let named = self.variable_name(base).unwrap_or_default();
            self.message(format!("Argument {named} is not a struct\n"));
            return Value::Failed;
        }
        let var = match self.resolve(value) {
            Value::Set(var) => var,
            Value::Name(unset) => return self.fail(format!("Variable not found: {unset}")),
            Value::Failed => return Value::Failed,
        };
        if let Some((root, path)) = member_path(base) {
            self.write_element(root, &path, name, var.clone());
        }
        Value::Set(var)
    }

    /// Stores `value` as the element `name` of the structure at `root` and then `path`, in the scope that
    /// runs. A root bound to a name that is set in this scope is written there, as `resolve` reads it.
    fn write_element(&mut self, root: &str, path: &[&str], name: &str, value: Var) {
        let key = match self.scope.get(root) {
            Some(Value::Set(_)) => root.to_owned(),
            Some(Value::Name(next)) if matches!(self.scope.get(next), Some(Value::Set(_))) => {
                next.clone()
            }
            _ => return,
        };
        let Some(Value::Set(Var::Struct(structure))) = self.scope.get_mut(&key) else {
            return;
        };
        if let Some(inner) = structure_at(structure, path) {
            inner.set(name.as_bytes(), value);
        }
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

/// The variable and the element names that `base` is written through: `name` is the variable, and
/// `name.a.b` is the element `b` of the element `a` of the variable. `None` for any other base, which C
/// writes to a copy.
fn member_path(base: &Expr) -> Option<(&str, Vec<&str>)> {
    match base {
        Expr::Name(root) => Some((root, Vec::new())),
        Expr::Member { base, name } => {
            let (root, mut path) = member_path(base)?;
            path.push(name);
            Some((root, path))
        }
        _ => None,
    }
}

/// The structure at `path` below `structure`. Each name on the way must be an element that is a structure.
fn structure_at<'a>(mut structure: &'a mut Structure, path: &[&str]) -> Option<&'a mut Structure> {
    for name in path {
        structure = match structure.get_mut(name.as_bytes())? {
            Var::Struct(inner) => inner,
            _ => return None,
        };
    }
    Some(structure)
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
    fn a_member_is_assigned_in_place_and_a_missing_one_is_appended() {
        // C `ID_SET` of `ID_DEREF` (`c/p.c`) and `pp_set_struct` (`c/pp.c`): the element keeps its
        // position, and a name that is not there is added at the end.
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1,c={d=2}};");
        assert_eq!(run_line(&mut i, "s.a=5;"), Some(int_var(Format::Int, 5)));
        assert_eq!(run_line(&mut i, "s.c.d=7;"), Some(int_var(Format::Int, 7)));
        assert_eq!(run_line(&mut i, "s.z=3;"), Some(int_var(Format::Int, 3)));
        assert_eq!(run_line(&mut i, "s.a;"), Some(int_var(Format::Int, 5)));
        assert_eq!(run_line(&mut i, "s.c.d;"), Some(int_var(Format::Int, 7)));
        assert_eq!(run_line(&mut i, "s.z;"), Some(int_var(Format::Int, 3)));
        assert!(i.messages.is_empty());
    }

    #[test]
    fn an_assigned_member_is_a_copy_of_its_source() {
        // `pp_set_struct` duplicates a named value, so the structure and its copy do not share it.
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1};");
        run_line(&mut i, "t=s;");
        run_line(&mut i, "t.a=9;");
        assert_eq!(run_line(&mut i, "s.a;"), Some(int_var(Format::Int, 1)));
        assert_eq!(run_line(&mut i, "t.a;"), Some(int_var(Format::Int, 9)));
        assert!(i.messages.is_empty());
    }

    #[test]
    fn a_compound_update_reads_the_element_and_a_missing_one_reads_as_zero() {
        // C reads the element with the message, then `pp_math` takes the NULL left operand as the byte
        // zero: `s.q--` stores -1, and `s.r*=3` stores 0. The stored element is then the result.
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1};");
        assert_eq!(run_line(&mut i, "s.q--;"), Some(int_var(Format::Int, -1)));
        assert_eq!(run_line(&mut i, "s.r*=3;"), Some(int_var(Format::Int, 0)));
        assert_eq!(run_line(&mut i, "s.a++;"), Some(int_var(Format::Int, 2)));
        assert_eq!(run_line(&mut i, "s.q;"), Some(int_var(Format::Int, -1)));
        assert_eq!(
            i.messages,
            [
                "structure does not contain member: q",
                "structure does not contain member: r"
            ]
        );
    }

    #[test]
    fn a_base_that_is_not_a_structure_is_named_and_nothing_is_stored() {
        // C `pp_set_struct`: "Argument NAME is not a struct". A base with no name gives an empty name.
        // The text ends in a newline, as C's `parse_error` format does, so a blank line follows.
        let mut i = Interp::new();
        run_line(&mut i, "x=5;");
        assert_eq!(run_line(&mut i, "x.a=3;"), None);
        assert_eq!(run_line(&mut i, "(5).a=1;"), None);
        assert_eq!(run_line(&mut i, "u.a=2;"), None);
        assert_eq!(
            i.messages,
            [
                "Argument x is not a struct\n",
                "Argument  is not a struct\n",
                "Argument u is not a struct\n"
            ]
        );
        assert_eq!(run_line(&mut i, "x;"), Some(int_var(Format::Int, 5)));
    }

    #[test]
    fn a_member_of_an_index_is_refused_as_a_copy_is_not_a_structure() {
        // C writes to the subset `m[1]`, which is an array and not a structure, so the name is empty.
        let mut i = Interp::new();
        run_line(&mut i, "m=create(2,1,1,format=int,start=1,step=1);");
        assert_eq!(run_line(&mut i, "m[1].a=2;"), None);
        assert_eq!(i.messages, ["Argument  is not a struct\n"]);
    }

    #[test]
    fn a_member_of_a_keyword_argument_is_refused_because_c_passes_it_by_reference() {
        // C binds a keyword argument to the caller's variable, so `z.a = 5` reaches the caller. The port
        // binds a copy, so a write through the argument is refused until by-reference binding is ported.
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1};");
        run_line(&mut i, "define g(z){ z.a=5; return(0); }");
        run_line(&mut i, "g(z=s);");
        assert!(i.refused);
        assert!(
            i.messages
                .last()
                .is_some_and(|m| m.starts_with("not ported: "))
        );
        assert_eq!(run_line(&mut i, "s.a;"), Some(int_var(Format::Int, 1)));
    }

    #[test]
    fn a_failed_base_or_value_stores_nothing_without_a_message() {
        // C returns at once when the base or the value is NULL. An unset name as the value is reported
        // only after the base is found to be a structure.
        let mut i = Interp::new();
        run_line(&mut i, "s={a=1};");
        assert_eq!(run_line(&mut i, "s.z.b=1;"), None);
        assert_eq!(i.messages, ["structure does not contain member: z"]);
        i.messages.clear();
        assert_eq!(run_line(&mut i, "s.a=create(0,0,0);"), None);
        assert_eq!(run_line(&mut i, "s.a=missing;"), None);
        assert_eq!(run_line(&mut i, "s.a;"), Some(int_var(Format::Int, 1)));
        assert_eq!(
            i.messages,
            [
                "create(): invalid dimensions: 0x0x0\n",
                "Variable not found: missing"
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
