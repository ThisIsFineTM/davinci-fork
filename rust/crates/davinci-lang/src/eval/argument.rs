//! `$NAME`, `$n`, `$argc` and `$argv`.
//!
//! Ported from: `c/pp.c` (`pp_argv`, `get_env_var`) and `c/scope.c` (`dd_put_argv`, `dd_get_argv`,
//! `dd_get_argc`, `dd_make_arglist`).
//!
//! The positional arguments of a call are in its scope under the names `$1`, `$2` and so on, and
//! their count under `$0`. No variable can have such a name. So `$1` reads, and `g(k=$1)` binds, the
//! caller's own value, as any other name does (see `eval/place.rs`).
//!

use davinci_core::{ArrayData, Format, Structure, Var};

use super::{Eval, Interp, Value, int_scalar, int_var};
use crate::ast::{Argument, Expr};
use crate::scope::{Scope, Slot};

/// The name of an argument that was given a name with no value. C takes the name away from such a
/// value (`dd_put_argv`), so no later assignment gives it one, and messages print it like this.
pub(super) const NAMELESS: &str = "(null)";

/// Where a scope keeps the count of its arguments.
const COUNT: &str = "$0";

fn slot_name(n: i32) -> String {
    format!("${n}")
}

/// A positional argument of a call, and the name `$argv` gives it.
pub(super) struct Positional {
    pub slot: Slot,
    pub name: Option<String>,
}

/// Puts the positional arguments of a call in its scope. The name of `$1` is kept under `$1.name`.
pub(super) fn bind_arguments(scope: &mut Scope, arguments: Vec<Positional>) {
    let count = i32::try_from(arguments.len()).unwrap_or(i32::MAX);
    scope.bind(COUNT, own(int_var(Format::Int, i64::from(count))));
    for (n, argument) in (1..=count).zip(arguments) {
        let slot = slot_name(n);
        if let Some(name) = argument.name {
            scope.bind(&format!("{slot}.name"), own(Var::Str(name.into_bytes())));
        }
        scope.bind(&slot, argument.slot);
    }
}

fn own(var: Var) -> Slot {
    Slot::Own {
        value: Value::Set(var),
        nameless: true,
    }
}

impl Interp<'_> {
    /// Sets the arguments of the top level: the words of the command line after its options.
    pub fn set_arguments(&mut self, words: Vec<Vec<u8>>) {
        let arguments = words
            .into_iter()
            .map(|word| Positional {
                slot: own(Var::Str(word)),
                name: None,
            })
            .collect();
        bind_arguments(&mut self.scope, arguments);
    }

    /// C `ID_ARGV`. The subscript runs first, also where it is then refused.
    pub(super) fn argument(&mut self, argument: &Argument, subscript: Option<&Expr>) -> Eval {
        let Some(subscript) = subscript else {
            return Ok(match argument {
                Argument::Number(n) => self.numbered_argument(*n),
                Argument::Name(name) if name.eq_ignore_ascii_case("argc") => {
                    Value::Set(int_var(Format::Int, i64::from(self.argument_count())))
                }
                Argument::Name(name) if name.eq_ignore_ascii_case("argv") => self.argument_list(),
                Argument::Name(name) => match self.env.get(name.as_bytes()) {
                    Some(value) => Value::Set(Var::Str(value)),
                    None => self.fail(format!("error: Environment variable not found: {name}")),
                },
            });
        };
        let value = self.eval(subscript)?;
        if matches!(value, Value::Failed) {
            // C passes NULL for both a subscript that failed and no subscript.
            return self.argument(argument, None);
        }
        match argument {
            Argument::Name(name) if name.eq_ignore_ascii_case("argv") => {}
            Argument::Name(name) => {
                return Ok(self.fail(format!("error: Unable to subscript ${name}")));
            }
            Argument::Number(n) => {
                return Ok(self.fail(format!("error: Unable to subscript ${n}")));
            }
        }
        Ok(match self.resolve(value) {
            Value::Set(Var::Array(array)) => self.numbered_argument(first_int(array.data())),
            // C `pp_argv` gives one message for a value that is not a number and for no value.
            Value::Set(_) | Value::Name(_) => self.fail("$argv needs a number as its index"),
            Value::Failed => Value::Failed,
        })
    }

    fn argument_count(&self) -> i32 {
        self.lookup(COUNT)
            .and_then(int_scalar)
            .map_or(0, |(_, count)| count as i32)
    }

    /// `$n`, by the name its value is kept under, so it is read when it is used, as C reads it.
    fn numbered_argument(&mut self, n: i32) -> Value {
        if n == 0 {
            return Value::Set(int_var(Format::Int, i64::from(self.argument_count())));
        }
        let name = slot_name(n);
        if self.scope.slot(&name).is_none() {
            return self.fail(format!("Argument does not exist: {name}\n"));
        }
        if self.lookup(&name).is_some() {
            Value::Name(name)
        } else {
            Value::Name(NAMELESS.to_owned())
        }
    }

    /// C `dd_make_arglist`: a structure of the arguments. An argument that was a variable has the
    /// variable's name, and one with no value is a zero byte. C takes a variable's name away while it
    /// is an argument, so one passed on as `$1` has none.
    fn argument_list(&mut self) -> Value {
        let mut list = Structure::new();
        for n in 1..=self.argument_count() {
            let slot = slot_name(n);
            let var = match self.lookup(&slot) {
                Some(var) => var.clone(),
                None => int_var(Format::Byte, 0),
            };
            match self.lookup(&format!("{slot}.name")) {
                Some(Var::Str(name)) => {
                    list.set(name, var);
                }
                _ => list.push_unnamed(var),
            }
        }
        Value::Set(Var::Struct(list))
    }
}

/// C `extract_int` of the first element: a real number gives its integer part.
fn first_int(data: &ArrayData) -> i32 {
    match data {
        ArrayData::Byte(d) => d.first().map_or(0, |&v| i32::from(v)),
        ArrayData::Short(d) => d.first().map_or(0, |&v| i32::from(v)),
        ArrayData::Int(d) => d.first().copied().unwrap_or(0),
        ArrayData::Long(d) => d.first().map_or(0, |&v| v as i32),
        ArrayData::Float(d) => d.first().map_or(0, |&v| v as i32),
        ArrayData::Double(d) => d.first().map_or(0, |&v| v as i32),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run;

    fn script(src: &str) -> (String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        run(src.as_bytes(), &mut out, &mut err).expect("writes to memory");
        (
            String::from_utf8(out).expect("utf8"),
            String::from_utf8(err).expect("utf8"),
        )
    }

    #[test]
    fn a_subscript_is_the_integer_part_of_the_first_element() {
        assert_eq!(first_int(&ArrayData::Byte(vec![1, 1])), 1);
        assert_eq!(first_int(&ArrayData::Float(vec![1.5])), 1);
        assert_eq!(first_int(&ArrayData::Double(vec![1.5])), 1);
        assert_eq!(first_int(&ArrayData::Int(vec![])), 0);
    }

    #[test]
    fn subscripts_that_crash_c_are_errors() {
        for (subscript, message) in [
            ("-1", "Argument does not exist: $-1\n\n"),
            ("nosuch", "$argv needs a number as its index\n"),
            ("\"a\"", "$argv needs a number as its index\n"),
        ] {
            let (out, err) = script(&format!("$argv[{subscript}]\n7\n"));
            assert_eq!((out.as_str(), err.as_str()), ("7\t\n", message));
        }
        let (_, err) = script("$1[2]\n");
        assert_eq!(err, "error: Unable to subscript $1\n");
    }

    #[test]
    fn a_variable_passed_twice_is_there_twice() {
        // C takes the variable's name away with the first one, and the second has no value.
        let (out, _) = script("define f(){ return($1+$2); }\na=4;\nf(a,a)\n");
        assert_eq!(out, "4\t\n8\t\n");
    }
}
