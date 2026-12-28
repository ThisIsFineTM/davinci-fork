//! Function calls (`ID_FUNCT`). Ported: `exit`, the process functions `system`, `syscall` (also
//! `shell`) and `putenv` from `c/ff.c`, the casts `int`, `long`, `float`, `double`, `byte`, `short`
//! (with `char`) from `c/ff.c` (`ff_conv`), and `atoi`, `atol`, `atof`, `atod` from `c/string.c`.
//! Every other function is refused.

use davinci_core::{Format, Var};
use davinci_funcs::math::{self, Cast, Number};
use davinci_funcs::{strings, system};

use super::real;
use super::{Eval, Interp, Quit, Value, int_scalar, int_var};
use crate::ast::Expr;

/// A parameter of a builtin, as C's `parse_args` sees it.
#[derive(Clone, Copy)]
enum Param {
    /// `ID_STRING`.
    Str,
    /// `INT`. Only `syscall`'s `maxlinecount` takes one.
    Int,
    /// `ID_VAL`: a numeric value. A string or a text is refused with "expected VAL".
    Val,
    /// `ID_UNK`: any value. The function checks its type.
    Any,
}

/// An argument after `parse_args`. `Missing` is a parameter with no value: C passes NULL for it,
/// which is also what an argument that failed to evaluate becomes.
enum Arg {
    Missing,
    Str(Vec<u8>),
    Int(i64),
    Var(Var),
}

impl Interp {
    pub(super) fn call(&mut self, name: &str, args: &[Expr]) -> Eval {
        match name {
            "exit" => self.exit_call(args),
            "system" => self.system_call(name, args),
            "syscall" | "shell" => self.syscall_call(name, args),
            "putenv" => self.putenv_call(name, args),
            "int" => self.conversion_call(name, Cast::Int, args),
            "long" => self.conversion_call(name, Cast::Long, args),
            "float" => self.conversion_call(name, Cast::Float, args),
            "double" => self.conversion_call(name, Cast::Double, args),
            "byte" | "char" => self.conversion_call(name, Cast::Byte, args),
            "short" => self.conversion_call(name, Cast::Short, args),
            "atoi" | "atol" | "atof" | "atod" => self.ascii_call(name, args),
            _ => Ok(self.not_ported(&format!("function {name}"))),
        }
    }

    fn exit_call(&mut self, args: &[Expr]) -> Eval {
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

    /// C `parse_args`: evaluates the arguments, then fills the parameters in order. The first
    /// problem is printed and the call stops, so `None` means the function returns NULL.
    fn parse_args(
        &mut self,
        name: &str,
        args: &[Expr],
        params: &[Param],
    ) -> Result<Option<Vec<Arg>>, Quit> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval_now(arg)?);
        }
        if values.len() > params.len() {
            self.fail(format!("Too many arguments to function: {name}()"));
            return Ok(None);
        }
        let mut out = Vec::with_capacity(params.len());
        for (i, param) in params.iter().enumerate() {
            let Some(value) = values.get(i) else {
                out.push(Arg::Missing);
                continue;
            };
            let arg = match (value, param) {
                (Value::Failed, _) => Arg::Missing,
                (Value::Name(var), _) => {
                    self.fail(format!("{name}: Variable not found: {var}"));
                    return Ok(None);
                }
                (Value::Set(Var::Str(bytes)), Param::Str) => Arg::Str(bytes.clone()),
                (Value::Set(var), Param::Int) => match int_scalar(var) {
                    Some((_, value)) => Arg::Int(value),
                    None => {
                        self.fail(format!(
                            "Illegal argument {name}(...maxlinecount=...), expected INT"
                        ));
                        return Ok(None);
                    }
                },
                (Value::Set(_), Param::Str) => {
                    self.fail(format!(
                        "Illegal argument to function {name}(), expected STRING"
                    ));
                    return Ok(None);
                }
                (Value::Set(var), Param::Val) => match var {
                    Var::Str(_) | Var::Text(_) | Var::Struct(_) => {
                        self.fail(format!(
                            "Illegal argument {name}(...object=...), expected VAL"
                        ));
                        return Ok(None);
                    }
                    _ => Arg::Var(var.clone()),
                },
                (Value::Set(var), Param::Any) => Arg::Var(var.clone()),
            };
            out.push(arg);
        }
        Ok(Some(out))
    }

    /// C `ff_system`: the command's wait status, as an int.
    fn system_call(&mut self, name: &str, args: &[Expr]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Str])? else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Str(command)] => {
                let status = system::system(command, &self.env);
                Ok(Value::Set(int_var(Format::Int, i64::from(status))))
            }
            _ => Ok(self.fail(format!("Not enough arguments to function: {name}()"))),
        }
    }

    /// C `ff_syscall`: the lines of the command's output, or NULL when there are none.
    fn syscall_call(&mut self, name: &str, args: &[Expr]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Str, Param::Int])? else {
            return Ok(Value::Failed);
        };
        let (command, max_line) = match parsed.as_slice() {
            [Arg::Str(command), max] => (
                command,
                match max {
                    Arg::Int(value) => *value,
                    _ => 0,
                },
            ),
            // C returns NULL without a message when there is no command.
            _ => return Ok(Value::Failed),
        };
        let mut messages = Vec::new();
        let lines = system::syscall(command, max_line, &self.env, &mut messages);
        self.messages.append(&mut messages);
        Ok(match lines {
            Some(text) => Value::Set(Var::Text(text)),
            None => Value::Failed,
        })
    }

    /// C `ff_putenv`: sets the variable, and returns NULL.
    fn putenv_call(&mut self, name: &str, args: &[Expr]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Str, Param::Str])? else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Str(var), Arg::Str(value)] => {
                system::putenv(&mut self.env, var, value);
                Ok(Value::Failed)
            }
            [Arg::Str(_), _] => Ok(self.fail(format!("{name}: No value specified."))),
            _ => Ok(self.fail(format!("{name}: No name specified."))),
        }
    }

    /// C `ff_conv`: one numeric element converted to `to`. An array of more elements is an array in
    /// C, and it is refused here.
    fn conversion_call(&mut self, name: &str, to: Cast, args: &[Expr]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Val])? else {
            return Ok(Value::Failed);
        };
        let var = match parsed.as_slice() {
            [Arg::Var(var)] => var,
            // C: `v == NULL`, for a missing argument or one that failed to evaluate.
            _ => return Ok(self.fail(format!("Not enough arguments to function: {name}()"))),
        };
        match number(var) {
            Some(number) => Ok(Value::Set(math::convert(to, number))),
            None => Ok(self.not_ported(&format!("{name} of more than one element"))),
        }
    }

    /// C `ff_atoi` and `ff_atof`: `strtod` of a string, or of a one-line text, as the cast the name
    /// gives: `atoi` int, `atol` long, `atof` float, `atod` double. A text of more lines is an
    /// array in C, and it is refused here.
    fn ascii_call(&mut self, name: &str, args: &[Expr]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Any])? else {
            return Ok(Value::Failed);
        };
        let var = match parsed.as_slice() {
            [Arg::Var(var)] => var,
            // C: `v == NULL`.
            _ => return Ok(self.fail(format!("{name}(): expected a string."))),
        };
        let value = match var {
            Var::Str(bytes) => strings::strtod(bytes),
            Var::Text(text) => match text.rows() {
                [line] => strings::strtod(line),
                _ => {
                    return Ok(
                        self.not_ported(&format!("{name} of a text with {} lines", text.len()))
                    );
                }
            },
            _ => {
                // C's `ff_atoi` names the function, `ff_atof` does not.
                let message = match name {
                    "atoi" | "atol" => format!("{name}: Invalid object type"),
                    _ => "Invalid object type".to_owned(),
                };
                return Ok(self.fail(message));
            }
        };
        let to = match name {
            "atoi" => Cast::Int,
            "atol" => Cast::Long,
            "atof" => Cast::Float,
            _ => Cast::Double,
        };
        Ok(Value::Set(math::convert(to, Number::Real(value))))
    }
}

/// A 1x1x1 numeric array as a cast reads it. `None` for any other shape.
fn number(var: &Var) -> Option<Number> {
    match int_scalar(var) {
        Some((_, value)) => Some(Number::Integer(value)),
        None => real::real_scalar(var).map(|(_, value)| Number::Real(value)),
    }
}
