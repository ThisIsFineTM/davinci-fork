//! Function calls (`ID_FUNCT`). Ported: `exit`, the process functions `system`, `syscall` (also
//! `shell`) and `putenv` from `c/ff.c`, the casts `int`, `long`, `float`, `double`, `byte`, `short`
//! (with `char`) from `c/ff.c` (`ff_conv`), and `atoi`, `atol`, `atof`, `atod` from `c/string.c`.
//! The math functions on one scalar: the `ff_dfunc` rows of `c/ff.h` (`exp`, `log`, `sqrt`, the
//! trig functions and their degree forms, `ceil`, `round`), `isnan` and `isinf` (`ff_dfunci`),
//! `atan2` (`ff_bop`) and `pow` (`ff_pow`). The reductions `length`, `sum` and `avg`, the sort
//! `sort`, and `HasValue` (`c/ff_avg.c`, `c/ff_sort.c`, `c/ff.c`, `c/symbol.c`). `printf`, `sprintf`
//! and `fprintf` are in `eval/printf.rs`. Every other function is refused.
//!
//! Arguments are matched by `parse_args` (`c/newfunc.c`), which also takes `name=value` keywords.

use davinci_core::{Array, ArrayData, Format, Org, Shape, TextArray, Var};
use davinci_funcs::generate::{self, CreateSpec, Refusal};
use davinci_funcs::math::{self, Cast, Number};
use davinci_funcs::stats::{self, Reduction, SortError};
use davinci_funcs::{strings, system};

use std::mem;
use std::rc::Rc;

use super::argument::{NAMELESS, Positional, bind_arguments};
use super::real;
use super::{Eval, Interp, Quit, Value, int_scalar, int_var};
use crate::ast::{CallArg, Expr};
use crate::scope::{Scope, Slot};
use crate::ufunc::{Define, is_builtin};

/// Deepest nesting of user function calls. C stops a call when the stack it has used passes the
/// soft stack limit (`dispatch_ufunc`, `stack_nearly_exhausted`). On the build measured for #80 that
/// is between 2600 and 2625 calls (8 MB stack). Rust counts calls, so this is a fixed cap near C's.
/// Each level takes more than 4 KB of stack in a debug build, so the thread that runs the script
/// needs a large stack: the `davinci` binary gives it 256 MB.
pub const MAX_CALL_DEPTH: usize = 2800;

/// The state of the calling function, kept while a user function runs (C `scope_push`, `scope_pop`).
struct Frame {
    broken: usize,
    loop_depth: usize,
    rval: Option<Value>,
    returned: bool,
}

/// A parameter of a builtin, as C's alist names it. The name is what a keyword matches and what
/// an error message prints.
#[derive(Clone, Copy)]
pub(super) enum Param {
    /// `ID_STRING`.
    Str(&'static str),
    /// `INT`. Only `syscall`'s `maxlinecount` takes one.
    Int(&'static str),
    /// `ID_VAL`: a numeric value. A string or a text is refused with "expected VAL".
    Val(&'static str),
    /// `ID_UNK`: any value. The function checks its type.
    Any(&'static str),
    /// `DOUBLE`: a numeric value, read as its first element. Its refusal says "expected DOUBLE".
    Dbl(&'static str),
    /// `FLOAT`: a numeric value, read as its first element as a float. Its refusal says "expected FLOAT".
    Flt(&'static str),
    /// `ID_ENUM`: a name or a string that matches one of the options, ignoring ASCII case.
    Enum(&'static str, &'static [&'static str]),
}

impl Param {
    fn name(self) -> &'static str {
        match self {
            Param::Str(name)
            | Param::Int(name)
            | Param::Val(name)
            | Param::Any(name)
            | Param::Dbl(name)
            | Param::Flt(name)
            | Param::Enum(name, _) => name,
        }
    }
}

impl Param {
    /// The type as an error message names it.
    fn kind(self) -> &'static str {
        match self {
            Param::Str(_) => "STRING",
            Param::Int(_) => "INT",
            Param::Val(_) => "VAL",
            Param::Dbl(_) => "DOUBLE",
            Param::Flt(_) => "FLOAT",
            Param::Any(_) | Param::Enum(..) => "",
        }
    }
}

/// An argument after `parse_args`. `Missing` is a parameter with no value: C passes NULL for it,
/// which is also what an argument that failed to evaluate becomes.
pub(super) enum Arg {
    Missing,
    Str(Vec<u8>),
    Int(i64),
    Var(Var),
    /// The option an `Enum` parameter matched, as C's canonical spelling.
    Choice(&'static str),
}

impl Interp<'_> {
    /// A call `name(args)` (C `ID_FUNCT` and `V_func`). A C builtin of that name is always the one
    /// that runs; otherwise a define of that name runs; otherwise the name is reported and the call
    /// gives nothing. C clears `returned` after every call, so a `return` ends only its own call.
    pub(super) fn call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let result = if is_builtin(name) {
            self.builtin_call(name, args)
        } else {
            match self.ufuncs.locate(name) {
                Some(define) => self.dispatch(&define, args),
                None => Ok(self.fail(format!("Function not found: {name}"))),
            }
        };
        self.returned = false;
        result
    }

    /// C `dispatch_ufunc`. Every argument is evaluated first, in order. Then each one is bound in
    /// the new scope: a keyword sets the parameter it names (a value with no value unsets it), and a
    /// positional argument is the next of `$1`, `$2` and so on (see `eval/argument.rs`). Either is
    /// bound to the caller's own variable or element where there is one, and to a value of its own
    /// otherwise. The body then runs in that scope and the value of `return` is the call's value.
    fn dispatch(&mut self, define: &Define, args: &[CallArg]) -> Eval {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let value = self.eval(&arg.value)?;
            values.push((arg, value, self.element_reference(&arg.value)));
        }
        let mut scope = Scope::new();
        let mut positional = Vec::new();
        for (arg, value, element) in values {
            match arg.name.as_deref() {
                Some(key) => {
                    if !define.params.iter().any(|param| param == key) {
                        return Ok(self.fail(format!(
                            "error: Unknown keyword to ufunc: {}(... {key}= ...)",
                            define.name
                        )));
                    }
                    // C binds the parameter to the element itself, so a write reaches the structure.
                    if element {
                        return Ok(self.not_ported(
                            "a structure element read by index passed to a function by keyword",
                        ));
                    }
                    match self.slot_for(&arg.value, value) {
                        Some(slot) => scope.bind(key, slot),
                        None => scope.remove(key),
                    }
                }
                None => {
                    // C leaves a positional argument with no value out of the count.
                    let Some(slot) = self.slot_for(&arg.value, value) else {
                        continue;
                    };
                    let name = match &arg.value {
                        Expr::Assign { name, .. } | Expr::Update { name, .. } => {
                            self.variable_name(&Expr::Name(name.clone()))
                        }
                        expr => self.variable_name(expr),
                    };
                    positional.push(Positional { slot, name });
                    let argc = positional.len() as i64;
                    if define.max_args >= 0 && argc > define.max_args {
                        return Ok(self.fail(format!(
                            "error: Too many arguments to ufunc: {}().  Only expecting {}",
                            define.name, define.max_args
                        )));
                    }
                }
            }
        }
        if define.min_args > 0 && (positional.len() as i64) < define.min_args {
            return Ok(self.fail(format!(
                "error: Not enough arguments to ufunc: {}().  Expecting {}.",
                define.name, define.min_args
            )));
        }
        if self.call_depth >= MAX_CALL_DEPTH {
            // C: `parse_error("%s(): recursion too deep", f->name)`. The call gives NULL and the run goes on.
            return Ok(self.fail(format!("{}(): recursion too deep", define.name)));
        }
        bind_arguments(&mut scope, positional);
        let outer = Frame {
            broken: mem::take(&mut self.broken),
            loop_depth: mem::take(&mut self.loop_depth),
            rval: self.rval.take(),
            returned: mem::take(&mut self.returned),
        };
        self.call_depth += 1;
        let ran = self.in_scope(scope, |interp| {
            match (&define.body_refused, &define.body) {
                (Some(reason), _) => {
                    interp.not_ported(reason);
                    Ok(())
                }
                (None, Some(body)) => interp.stmt_value(body).map(|_| ()),
                // A function with no body gives nothing.
                (None, None) => Ok(()),
            }
        });
        self.call_depth -= 1;
        let value = self.rval.take();
        self.broken = outer.broken;
        self.loop_depth = outer.loop_depth;
        self.rval = outer.rval;
        self.returned = outer.returned;
        ran?;
        Ok(match value {
            // C takes the name away from the value it gives the caller.
            Some(Value::Name(_)) => Value::Name(NAMELESS.to_owned()),
            Some(value) => value,
            None => Value::Failed,
        })
    }

    /// What an argument of a call is bound to: the caller's own value where `expr` is one, or else a
    /// value of its own. `None` when it failed.
    fn slot_for(&self, expr: &Expr, value: Value) -> Option<Slot> {
        let place = match &value {
            Value::Failed => return None,
            // The value of `$1` or `$argv[1]` is the name it is kept under.
            Value::Name(name) if matches!(expr, Expr::Argument { .. }) => {
                self.place_of(&Expr::Name(name.clone()))
            }
            _ => self.place_of(expr),
        };
        Some(match place {
            Some(place) => Slot::Ref(place),
            None => {
                let value = self.resolve(value);
                let nameless = !matches!(value, Value::Name(_));
                Slot::Own { value, nameless }
            }
        })
    }

    /// Stores a define, as C's `save_ufunc` does after `load_function` reads it. The checks and the
    /// messages come in C's order: a bad name is printed and nothing else happens; a define with the
    /// same text as the one stored is a silent no-op; otherwise the header and body messages are
    /// printed, the old define is replaced, and "Loaded" or "Replacing" is printed.
    pub(super) fn define(&mut self, define: &Define) {
        if let Some(reason) = &define.refused {
            self.not_ported(reason);
            return;
        }
        if let Some(error) = &define.name_error {
            self.message(error.clone());
            return;
        }
        if self
            .ufuncs
            .locate(&define.name)
            .is_some_and(|old| old.text == define.text)
        {
            return;
        }
        for message in &define.header_messages {
            self.message(message.clone());
        }
        for message in &define.body_messages {
            self.print(format!("{message}\n").as_bytes());
        }
        let replaced = self.ufuncs.destroy(&define.name);
        let verb = if replaced { "Replacing" } else { "Loaded" };
        self.message(format!("{verb} function {}", define.name));
        self.ufuncs.store(Rc::new(define.clone()));
    }

    /// A call to one of the C builtins. The names that are not ported are refused.
    fn builtin_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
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
            "atan2" => self.atan2_call(name, args),
            "pow" => self.pow_call(name, args),
            "create" => self.create_call(args),
            "clone" => self.clone_call(args),
            "text" => self.text_call(args),
            "random" | "rand" | "rnoise" => self.random_call(name, args),
            "length" => self.length_call(args),
            "HasValue" | "hasvalue" => self.has_value_call(args),
            "sum" => self.reduce_call(name, Reduction::Sum, args),
            "avg" => self.reduce_call(name, Reduction::Avg, args),
            "sort" => self.sort_call(args),
            "dim" => self.dim_call(args),
            "cat" => self.cat_call(args),
            "delim" => self.delim_call(args),
            "strstr" => self.strstr_call(args),
            "grep" => self.grep_call(args),
            "translate" => self.translate_call(args),
            "read_lines" => self.read_lines_call(args),
            "printf" => self.printf_call(args),
            "sprintf" => self.sprintf_call(args),
            "fprintf" => self.fprintf_call(name, args),
            "echo" => self.echo_call(args),
            _ => match (math::unary(name), math::predicate(name)) {
                (Some(f), _) => self.dfunc_call(name, f, args),
                (None, Some(p)) => self.predicate_call(name, p, args),
                (None, None) => Ok(self.not_ported(&format!("function {name}"))),
            },
        }
    }

    /// C `ff_cat` (`c/ff.c`): the objects joined along an axis, which is the last argument or the
    /// `axis=` keyword. C reads the axis before the objects.
    fn cat_call(&mut self, args: &[CallArg]) -> Eval {
        // C's `make_args` counts the function name too, so fewer than three arguments are too few.
        if args.len() < 3 {
            return Ok(self.fail("Not enough arguments to cat()"));
        }
        let axis_keyword = args.iter().position(|arg| {
            arg.name
                .as_deref()
                .is_some_and(|name| name.eq_ignore_ascii_case("axis"))
        });
        let keywords = args.iter().filter(|arg| arg.name.is_some()).count();
        if keywords > usize::from(axis_keyword.is_some()) {
            return Ok(self.not_ported("cat with a keyword other than axis"));
        }
        let (axis_expr, objects): (&Expr, Vec<&Expr>) = match axis_keyword {
            Some(k) => (
                &args[k].value,
                args.iter()
                    .enumerate()
                    .filter(|(i, _)| *i != k)
                    .map(|(_, arg)| &arg.value)
                    .collect(),
            ),
            None => {
                let Some((last, rest)) = args.split_last() else {
                    return Ok(Value::Failed);
                };
                (&last.value, rest.iter().map(|arg| &arg.value).collect())
            }
        };
        // C: a string gives the axis; otherwise a bare name gives its own text; anything else is
        // no axis.
        let axis_name = match self.eval_now(axis_expr)? {
            Value::Set(Var::Str(bytes)) => bytes,
            _ => match axis_expr {
                Expr::Name(name) => name.as_bytes().to_vec(),
                _ => return Ok(self.fail("cat(): No axis specified")),
            },
        };
        let Some(axis) = strings::cat_axis(&axis_name) else {
            return Ok(self.fail("cat(): Invalid axis specified"));
        };
        let mut objects = objects.into_iter();
        let (Some(first), Some(second)) = (objects.next(), objects.next()) else {
            return Ok(Value::Failed);
        };
        let a = self.object_value(first)?;
        let b = self.object_value(second)?;
        let mut result = self.cat_step(a, b, axis)?;
        for expr in objects {
            // C returns NULL as soon as one join fails.
            let Value::Set(so_far) = result else {
                return Ok(Value::Failed);
            };
            let next = self.object_value(expr)?;
            result = self.cat_step(Some(so_far), next, axis)?;
        }
        Ok(result)
    }

    /// One object of a builtin, as C's `eval` gives it. A name that is unset or a call that fails is
    /// `None`, which C treats as an object of the wrong type.
    fn object_value(&mut self, expr: &Expr) -> Result<Option<Var>, Quit> {
        Ok(match self.eval_now(expr)? {
            Value::Set(var) => Some(var),
            _ => None,
        })
    }

    /// C `do_cat` for one pair, with its messages.
    fn cat_step(&mut self, a: Option<Var>, b: Option<Var>, axis: usize) -> Eval {
        let (Some(a), Some(b)) = (a, b) else {
            return Ok(self.fail("cat(), improper object specified"));
        };
        match strings::cat_pair(&a, &b, axis) {
            Ok(var) => Ok(Value::Set(var)),
            Err(message) => Ok(self.fail(message)),
        }
    }

    /// C `ff_delim` (`c/ff_text.c`): field `count` of a text, of a string, or of the bytes of a
    /// numeric cube, split on `delim`.
    fn delim_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            "delim",
            args,
            &[
                Param::Any("object"),
                Param::Str("delim"),
                Param::Int("count"),
            ],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([object, delim, count]) = <[Arg; 3]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let Arg::Var(object) = object else {
            return Ok(self.fail("No object specified: delim()\n"));
        };
        let item = match count {
            Arg::Int(value) => value,
            _ => 0,
        };
        if item <= 0 {
            return Ok(self.fail("delim(), count must be greater than 0"));
        }
        if !matches!(object, Var::Text(_) | Var::Str(_) | Var::Array(_)) {
            return Ok(self.fail("delim(), only handles STRING, TEXT and VAL"));
        }
        let delim = match delim {
            Arg::Str(bytes) => bytes,
            // C `ff_delim`: `parse_error("%s(), no delimiter specified")`, before the delimiter is used.
            _ => return Ok(self.fail("delim(), no delimiter specified")),
        };
        let token = match object {
            Var::Text(text) => {
                return Ok(match strings::delim_text(&text, &delim, item) {
                    Ok(out) => Value::Set(Var::Text(out)),
                    Err(message) => self.fail(message),
                });
            }
            Var::Str(bytes) => strings::nth_token(&bytes, &delim, item),
            Var::Array(array) => strings::nth_token(&strings::raw_bytes(&array), &delim, item),
            // Checked above.
            Var::Struct(_) => None,
        };
        Ok(match token {
            Some(bytes) => Value::Set(Var::Str(bytes)),
            // C prints this when VERBOSE is set, and VERBOSE is 2 unless a -v option changes it.
            None => self.fail(format!("delim(), Unable to find delimiter {item}")),
        })
    }

    /// C `ff_read_lines` (`c/ff_text.c`): the lines of a file as a text. Prints the "Read TEXT file"
    /// line that C prints at its default verbosity.
    fn read_lines_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            "read_lines",
            args,
            &[Param::Str("filename"), Param::Int("maxlinecount")],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([filename, max]) = <[Arg; 2]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let Arg::Str(filename) = filename else {
            return Ok(self.fail("Expected filename"));
        };
        let max_line = match max {
            Arg::Int(value) => value,
            _ => 0,
        };
        let mut messages = Vec::new();
        let result = strings::read_lines(&filename, max_line, &self.env, &mut messages);
        for message in messages {
            self.message(message);
        }
        match result {
            Ok(text) => {
                self.message(format!("Read TEXT file: {} lines", text.len()));
                Ok(Value::Set(Var::Text(text)))
            }
            Err(strings::ReadLinesError::Expand(strings::ExpandError::Message(message))) => {
                self.message(message);
                let name = String::from_utf8_lossy(&filename).into_owned();
                Ok(self.fail(format!("error: Cannot find file: {name}\n")))
            }
            Err(strings::ReadLinesError::Expand(strings::ExpandError::NotPorted(what))) => {
                Ok(self.not_ported(what))
            }
            Err(strings::ReadLinesError::Open(path)) => {
                let name = String::from_utf8_lossy(&path).into_owned();
                Ok(self.fail(format!("error: Cannot open file: {name}\n")))
            }
        }
    }

    /// C `ff_echo` (`c/ff.c`): prints a value as a statement does, and gives nothing.
    fn echo_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args("echo", args, &[Param::Any("obj")])? else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Var(var)] => self.print_value(var),
            _ => self.message("echo(): null argument passed"),
        }
        Ok(Value::Failed)
    }

    fn exit_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args("exit", args, &[Param::Val("object")])? else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Var(var)] => match int_scalar(var) {
                // C `quit(extract_int(obj, 0))`: the value is truncated to int.
                Some((_, code)) => Err(Quit(code as i32)),
                None => Ok(self.not_ported("exit with a non-integer status")),
            },
            // C passes NULL to `ff_exit`, which quits with 0. That is also what no argument gives.
            _ => Err(Quit(0)),
        }
    }

    /// The parameter a keyword names (C `parse_args`). A keyword matches a parameter whose name
    /// starts with it, ignoring ASCII case. One match gives its index. No match or more than one
    /// prints the error and gives `None`, and the call stops.
    fn keyword_param(&mut self, name: &str, key: &str, params: &[Param]) -> Option<usize> {
        let matches: Vec<usize> = params
            .iter()
            .enumerate()
            .filter(|(_, param)| {
                param
                    .name()
                    .as_bytes()
                    .get(..key.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(key.as_bytes()))
            })
            .map(|(j, _)| j)
            .collect();
        match matches.as_slice() {
            [j] => Some(*j),
            [] => {
                self.fail(format!(
                    "Unknown keyword to function: {name}(... {key}= ...)"
                ));
                None
            }
            _ => {
                let mut message = format!(
                    "error: Non-unique keyword match: {name}(...{key}=...)\nPossible matches:\n"
                );
                for j in matches {
                    message.push_str(&format!("\t{}\n", params[j].name()));
                }
                self.fail(message);
                None
            }
        }
    }

    /// C `parse_args` (`c/newfunc.c`): evaluates the arguments in order and fills the parameters.
    /// A positional argument fills the first parameter no argument has set. A keyword fills the
    /// parameter it names, even one already set. A NULL positional argument takes no parameter, so
    /// the next argument fills its place. The first problem is printed and the call stops, so
    /// `None` means the function returns NULL.
    pub(super) fn parse_args(
        &mut self,
        name: &str,
        args: &[CallArg],
        params: &[Param],
    ) -> Result<Option<Vec<Arg>>, Quit> {
        let mut slots: Vec<Option<Arg>> = params.iter().map(|_| None).collect();
        if !self.fill_args(name, args, params, &mut slots)? {
            return Ok(None);
        }
        Ok(Some(
            slots
                .into_iter()
                .map(|slot| slot.unwrap_or(Arg::Missing))
                .collect(),
        ))
    }

    /// `parse_args` into `slots`, which keep what was read before a refused argument, as C's
    /// variables do. `false` if one was refused.
    fn fill_args(
        &mut self,
        name: &str,
        args: &[CallArg],
        params: &[Param],
        slots: &mut [Option<Arg>],
    ) -> Result<bool, Quit> {
        for call_arg in args {
            // A bare name stays unread until its parameter is known.
            let word = match &call_arg.value {
                Expr::Name(word) => Some(word.as_bytes()),
                _ => None,
            };
            let value = match word {
                Some(_) => self.eval(&call_arg.value)?,
                None => self.eval_now(&call_arg.value)?,
            };
            // C: `if (v == NULL) continue;`. A keyword is resolved first, below.
            if matches!(value, Value::Failed) && call_arg.name.is_none() {
                continue;
            }
            let j = match &call_arg.name {
                Some(key) => match self.keyword_param(name, key, params) {
                    Some(j) => j,
                    None => return Ok(false),
                },
                None => match slots.iter().position(Option::is_none) {
                    Some(j) => j,
                    None => {
                        self.fail(format!("Too many arguments to function: {name}()"));
                        return Ok(false);
                    }
                },
            };
            // C `ID_ENUM`: a bare name that is an option is that option, whatever a variable of the
            // name holds.
            if let Param::Enum(_, options) = params[j]
                && let Some(option) = word.and_then(|word| choose(options, word))
            {
                slots[j] = Some(Arg::Choice(option));
                continue;
            }
            let parsed = match (self.resolve(value), params[j]) {
                // A keyword whose value is NULL: C `"Illegal argument to function %s()\n"`.
                (Value::Failed, _) => {
                    self.fail(format!("Illegal argument to function {name}()\n"));
                    return Ok(false);
                }
                // C `ID_ENUM`: otherwise a string, or an unset name, is matched against the options,
                // and anything else is refused.
                (value, Param::Enum(key, options)) => {
                    let text = match &value {
                        Value::Name(text) => Some(text.as_bytes()),
                        Value::Set(Var::Str(bytes)) => Some(bytes.as_slice()),
                        _ => None,
                    };
                    match text.and_then(|text| choose(options, text)) {
                        Some(option) => Arg::Choice(option),
                        None => {
                            self.fail(format!("Illegal argument to function {name}(...{key}...)"));
                            return Ok(false);
                        }
                    }
                }
                // An argument with no value is of the wrong type for any parameter that has one.
                (Value::Name(var), param) if var == NAMELESS => {
                    match param {
                        Param::Str(_) => self.fail(format!(
                            "Illegal argument to function {name}(), expected STRING"
                        )),
                        Param::Int(key) | Param::Val(key) | Param::Dbl(key) | Param::Flt(key) => {
                            let kind = param.kind();
                            self.fail(format!(
                                "Illegal argument {name}(...{key}=...), expected {kind}"
                            ))
                        }
                        Param::Any(_) | Param::Enum(..) => {
                            self.not_ported(&format!("{name} of an argument with no value"))
                        }
                    };
                    return Ok(false);
                }
                (Value::Name(var), _) => {
                    self.fail(format!("{name}: Variable not found: {var}"));
                    return Ok(false);
                }
                (Value::Set(Var::Str(bytes)), Param::Str(_)) => Arg::Str(bytes),
                // C: an INT argument must have a format up to int, so a long is refused too.
                (Value::Set(var), Param::Int(key)) => match int_scalar(&var) {
                    Some((format, value)) if format != Format::Long => Arg::Int(value),
                    _ => {
                        self.fail(format!(
                            "Illegal argument {name}(...{key}=...), expected INT"
                        ));
                        return Ok(false);
                    }
                },
                (Value::Set(_), Param::Str(_)) => {
                    self.fail(format!(
                        "Illegal argument to function {name}(), expected STRING"
                    ));
                    return Ok(false);
                }
                (Value::Set(var), Param::Val(key)) => match var {
                    Var::Str(_) | Var::Text(_) | Var::Struct(_) => {
                        self.fail(format!(
                            "Illegal argument {name}(...{key}=...), expected VAL"
                        ));
                        return Ok(false);
                    }
                    _ => Arg::Var(var),
                },
                (Value::Set(var), Param::Dbl(key)) => match var {
                    Var::Str(_) | Var::Text(_) | Var::Struct(_) => {
                        self.fail(format!(
                            "Illegal argument {name}(...{key}=...), expected DOUBLE"
                        ));
                        return Ok(false);
                    }
                    _ => Arg::Var(var),
                },
                (Value::Set(var), Param::Flt(key)) => match var {
                    Var::Str(_) | Var::Text(_) | Var::Struct(_) => {
                        self.fail(format!(
                            "Illegal argument {name}(...{key}=...), expected FLOAT"
                        ));
                        return Ok(false);
                    }
                    _ => Arg::Var(var),
                },
                (Value::Set(var), Param::Any(_)) => Arg::Var(var),
            };
            slots[j] = Some(parsed);
        }
        Ok(true)
    }

    /// C `ff_create_text` (`c/ff_text.c`): a text of `count` empty rows. C goes on with whatever
    /// was read when an argument is refused.
    fn text_call(&mut self, args: &[CallArg]) -> Eval {
        let mut slots = [None];
        self.fill_args("text", args, &[Param::Int("count")], &mut slots)?;
        let count = slots[0].as_ref().map_or(0, |arg| int_arg(arg, 0));
        // C makes a text with a negative row count, which its allocator cannot hold.
        let Ok(count) = usize::try_from(count) else {
            return Ok(self.fail("Invalid argument to text.  count must be greater than 0."));
        };
        let mut rows = Vec::new();
        if rows.try_reserve_exact(count).is_err() {
            return Ok(self.not_ported("text of this many rows"));
        }
        rows.resize(count, Vec::new());
        Ok(Value::Set(Var::Text(TextArray::new(rows))))
    }

    /// C `ff_create`: a cube of `x` by `y` by `z` elements, filled from `start` and `step` when `init`
    /// is nonzero. The sizes are C's `size_t`s written from INT arguments (see `size_arg`).
    fn create_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            "create",
            args,
            &[
                Param::Int("x"),
                Param::Int("y"),
                Param::Int("z"),
                Param::Enum("org", generate::ORGS),
                Param::Enum("format", generate::FORMATS),
                Param::Dbl("start"),
                Param::Dbl("step"),
                Param::Int("init"),
            ],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([x, y, z, org, format, start, step, init]) = <[Arg; 8]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let spec = CreateSpec {
            x: size_arg(&x),
            y: size_arg(&y),
            z: size_arg(&z),
            org: match org {
                Arg::Choice(option) => generate::org_named(option),
                _ => Org::Bsq,
            },
            format: match format {
                Arg::Choice(option) => generate::format_named(option),
                _ => Format::Int,
            },
            start: match start {
                Arg::Var(var) => generate::first_double(&var),
                _ => 0.0,
            },
            step: match step {
                Arg::Var(var) => generate::first_double(&var),
                _ => 1.0,
            },
            init: match init {
                Arg::Int(value) => value != 0,
                _ => true,
            },
        };
        Ok(match generate::create(spec) {
            Ok(var) => Value::Set(var),
            Err(refusal) => self.refusal(refusal),
        })
    }

    /// C `ff_replicate`: the object tiled `x` by `y` by `z` times. The object is an array, a string or
    /// a text, and its count arguments are C's `int`s.
    fn clone_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            "clone",
            args,
            &[
                Param::Any("object"),
                Param::Int("x"),
                Param::Int("y"),
                Param::Int("z"),
            ],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([object, x, y, z]) = <[Arg; 4]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let Arg::Var(object) = object else {
            // C: `v == NULL`.
            return Ok(self.fail("clone: No object specified\n"));
        };
        Ok(
            match generate::clone(&object, int_arg(&x, 1), int_arg(&y, 1), int_arg(&z, 1)) {
                Ok(var) => Value::Set(var),
                Err(refusal) => self.refusal(refusal),
            },
        )
    }

    /// C `ff_dim` (`c/ff.c`): the samples, lines and bands of a numeric cube, as a 3x1x1 int.
    fn dim_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args("dim", args, &[Param::Val("object")])? else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Var(Var::Array(array))] => {
                let shape = array.shape();
                let dims = vec![
                    shape.samples() as i32,
                    shape.lines() as i32,
                    shape.bands() as i32,
                ];
                let out = Array::new(Org::Bsq, Shape::new(3, 1, 1), ArrayData::Int(dims));
                match out {
                    Ok(out) => Ok(Value::Set(Var::Array(out))),
                    Err(_) => Ok(self.not_ported("dim of this shape")),
                }
            }
            [Arg::Var(_)] => Ok(self.not_ported("dim of a structure")),
            _ => Ok(self.fail("Not enough arguments to function: dim()")),
        }
    }

    /// C `ff_length`: `v_length` of the object, as an int. Zero or more arguments are parse errors.
    fn length_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args("length", args, &[Param::Any("obj")])? else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Var(var)] => Ok(Value::Set(int_var(Format::Int, stats::length(var) as i64))),
            _ => Ok(self.fail("Expected object")),
        }
    }

    /// C `HasValue` (`c/symbol.c`): 1 when the one positional argument evaluates to a value, else 0.
    /// Any other argument list gives 0 without evaluating anything, and so does a keyword.
    fn has_value_call(&mut self, args: &[CallArg]) -> Eval {
        let set = match args {
            // C finds an argument that was given a name with no value to be a value.
            [arg] if arg.name.is_none() => match self.eval_now(&arg.value)? {
                Value::Set(_) => true,
                Value::Name(name) => name == NAMELESS,
                Value::Failed => false,
            },
            _ => false,
        };
        Ok(Value::Set(int_var(Format::Int, i64::from(set))))
    }

    /// C `ff_avg2` for `sum` and `avg`: the reduction over the axes `axis=` names (all when none).
    /// `ignore=` drops the elements equal to its first value. `both=` (a struct result) is refused.
    fn reduce_call(&mut self, name: &str, kind: Reduction, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            name,
            args,
            &[
                Param::Val("object"),
                Param::Enum("axis", stats::AXES),
                Param::Val("both"),
                Param::Val("ignore"),
            ],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([object, axis, both, ignore]) = <[Arg; 4]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let Arg::Var(Var::Array(object)) = object else {
            // C: `obj == NULL`.
            return Ok(self.fail(format!("{name}: No object specified\n")));
        };
        // C `ff_avg2`: `sum` ignores `both=` and gives the plain sum. `avg` with `both=` gives a struct.
        if !matches!(both, Arg::Missing) && kind != Reduction::Sum {
            return Ok(self.not_ported(&format!("{name} with both=")));
        }
        let axes = match axis {
            Arg::Choice(option) => stats::Axes::named(option),
            _ => stats::Axes::ALL,
        };
        let ignore = match ignore {
            Arg::Var(Var::Array(value)) => match value.data().value_at(0) {
                Some(first) => Some(first),
                None => return Ok(self.not_ported(&format!("{name} ignore= of no elements"))),
            },
            _ => None,
        };
        Ok(match stats::reduce(&object, axes, kind, ignore) {
            Ok(array) => Value::Set(Var::Array(array)),
            Err(error) => self.not_ported(&format!("{name}: {error}")),
        })
    }

    /// C `ff_sort`: the object in sorted order, by its own values or by `by=`. `descend=` above zero
    /// reverses the order. The messages and the NULL results are C's.
    fn sort_call(&mut self, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            "sort",
            args,
            &[
                Param::Any("object"),
                Param::Any("by"),
                Param::Flt("descend"),
            ],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([object, by, descend]) = <[Arg; 3]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let Arg::Var(object) = object else {
            return Ok(self.fail("\nNo object specified\n"));
        };
        let by = match by {
            Arg::Var(var) => Some(var),
            _ => None,
        };
        let descend = match descend {
            Arg::Var(Var::Array(value)) => match stats::first_float(&value) {
                Some(first) => first,
                None => return Ok(self.not_ported("sort descend= of no elements")),
            },
            _ => 0.0,
        };
        Ok(match stats::sort(&object, by.as_ref(), descend) {
            Ok(var) => Value::Set(var),
            Err(SortError::Dimensions) => {
                self.fail("Dimensions of 'object' and 'by' are incompatible")
            }
            Err(SortError::ObjectType) => {
                self.fail("Incompatible object type. Must be TEXT or VAL.")
            }
            Err(SortError::NotPorted(what)) => self.not_ported(what),
        })
    }

    /// C `ff_random`, as `random`, `rand` and `rnoise` (each with its own default `type`). The seed is
    /// C's `extract_int` of the first element.
    fn random_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            name,
            args,
            &[
                Param::Int("x"),
                Param::Int("y"),
                Param::Int("z"),
                Param::Val("seed"),
                Param::Enum("type", generate::TYPES),
            ],
        )?
        else {
            return Ok(Value::Failed);
        };
        let Ok([x, y, z, seed, kind]) = <[Arg; 5]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let dims = [int_arg(&x, 1), int_arg(&y, 1), int_arg(&z, 1)];
        let seed = match seed {
            Arg::Var(var) => Some(generate::first_int(&var)),
            _ => None,
        };
        let source = match kind {
            Arg::Choice(option) => generate::source_for(option),
            _ => generate::default_source(name),
        };
        Ok(
            match generate::random(&mut self.rng, name, dims, seed, source) {
                Ok(var) => Value::Set(var),
                Err(refusal) => self.refusal(refusal),
            },
        )
    }

    /// Reports a refusal from a generator: an error prints and gives NULL, and not ported stops the run.
    fn refusal(&mut self, refusal: Refusal) -> Value {
        match refusal {
            Refusal::Error(message) => self.fail(message),
            Refusal::NotPorted(what) => self.not_ported(&what),
        }
    }

    /// C `ff_system`: the command's wait status, as an int.
    fn system_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Str("command")])? else {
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
    fn syscall_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(
            name,
            args,
            &[Param::Str("command"), Param::Int("maxlinecount")],
        )?
        else {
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
        for message in messages {
            self.message(message);
        }
        Ok(match lines {
            Some(text) => Value::Set(Var::Text(text)),
            None => Value::Failed,
        })
    }

    /// C `ff_putenv`: sets the variable, and returns NULL.
    fn putenv_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) =
            self.parse_args(name, args, &[Param::Str("name"), Param::Str("value")])?
        else {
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
    fn conversion_call(&mut self, name: &str, to: Cast, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Val("object")])? else {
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

    /// C `ff_dfunc`: one function of one number, computed in double. The result is a float for an
    /// int, float or byte input and a double for a long or a double. An array of more than one
    /// element is an array in C; it is refused here.
    fn dfunc_call(&mut self, name: &str, f: fn(f64) -> f64, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Val("object")])? else {
            return Ok(Value::Failed);
        };
        let var = match parsed.as_slice() {
            [Arg::Var(var)] => var,
            // C: `v == NULL`, for a missing argument or one that failed to evaluate.
            _ => return Ok(self.fail(format!("Not enough arguments to function: {name}()"))),
        };
        match scalar(var) {
            Some((format, value)) => Ok(Value::Set(math::real(
                math::dfunc_format(format),
                f(value.to_f64()),
            ))),
            None => Ok(self.not_ported(&format!("{name} of more than one element"))),
        }
    }

    /// C `ff_dfunci`: `isnan` or `isinf` of one number, an int.
    fn predicate_call(&mut self, name: &str, f: fn(f64) -> i32, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Val("object")])? else {
            return Ok(Value::Failed);
        };
        let var = match parsed.as_slice() {
            [Arg::Var(var)] => var,
            _ => return Ok(self.fail(format!("Not enough arguments to function: {name}()"))),
        };
        match scalar(var) {
            Some((_, value)) => Ok(Value::Set(int_var(
                Format::Int,
                i64::from(f(value.to_f64())),
            ))),
            None => Ok(self.not_ported(&format!("{name} of more than one element"))),
        }
    }

    /// C `ff_bop` with `atan2`: `atan2(y, x)` of two numbers, as a double.
    fn atan2_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) =
            self.parse_args(name, args, &[Param::Val("object"), Param::Val("object")])?
        else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Var(y), Arg::Var(x)] => match (scalar(y), scalar(x)) {
                (Some((_, y)), Some((_, x))) => Ok(Value::Set(math::real(
                    Format::Double,
                    y.to_f64().atan2(x.to_f64()),
                ))),
                _ => Ok(self.not_ported(&format!("{name} of more than one element"))),
            },
            _ => Ok(self.fail(format!("Not enough arguments to function: {name}()"))),
        }
    }

    /// C `ff_pow`: `pp_math(ob1, ID_POW, ob2)`, which is `^`.
    fn pow_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Val("ob1"), Param::Val("ob2")])?
        else {
            return Ok(Value::Failed);
        };
        match parsed.as_slice() {
            [Arg::Var(a), Arg::Var(b)] => match (scalar(a), scalar(b)) {
                (Some(a), Some(b)) => Ok(Value::Set(math::power(a, b))),
                _ => Ok(self.not_ported(&format!("{name} of more than one element"))),
            },
            [Arg::Missing, _] => Ok(self.fail(format!("{name}(), two objects required."))),
            _ => Ok(self.fail(format!("{name}(), second object not specified"))),
        }
    }

    /// C `ff_atoi` and `ff_atof`: `strtod` of a string, or of a one-line text, as the cast the name
    /// gives: `atoi` int, `atol` long, `atof` float, `atod` double. A text of more lines is an
    /// array in C, and it is refused here.
    fn ascii_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let Some(parsed) = self.parse_args(name, args, &[Param::Any("object")])? else {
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

/// An INT argument as C reads it. A missing one keeps its default, `1` here.
fn int_arg(arg: &Arg, default: i32) -> i32 {
    match arg {
        Arg::Int(value) => *value as i32,
        _ => default,
    }
}

/// A size argument of `create`. C keeps the sizes in `size_t`s that start at 1 and take an INT in
/// their low four bytes, so a negative value becomes `2^32` minus its magnitude.
fn size_arg(arg: &Arg) -> u64 {
    u64::from(int_arg(arg, 1) as u32)
}

/// The option of an `ID_ENUM` that `text` names, ignoring ASCII case (C `strcasecmp`).
fn choose(options: &'static [&'static str], text: &[u8]) -> Option<&'static str> {
    options
        .iter()
        .copied()
        .find(|option| option.as_bytes().eq_ignore_ascii_case(text))
}

/// A 1x1x1 numeric array as a cast reads it. `None` for any other shape.
fn number(var: &Var) -> Option<Number> {
    scalar(var).map(|(_, value)| value)
}

/// A 1x1x1 numeric array: its format and value. `None` for any other shape.
fn scalar(var: &Var) -> Option<(Format, Number)> {
    match int_scalar(var) {
        Some((format, value)) => Some((format, Number::Integer(value))),
        None => real::real_scalar(var).map(|(format, value)| (format, Number::Real(value))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Expr, Stmt};
    use crate::lexer::lex;
    use crate::parser::Parser;

    fn run_line(interp: &mut Interp, line: &str) -> Option<Var> {
        let toks = lex(line.as_bytes());
        let stmt = Parser::new(&toks).statement().expect("parses");
        interp.stmt(&stmt).ok().flatten()
    }

    #[test]
    fn keywords_and_positional_arguments_parse_in_order() {
        let toks = lex(b"exp(obj=0, 1);");
        let Stmt::Expr(Expr::Call { name, args }) = Parser::new(&toks).statement().unwrap() else {
            panic!("not a call statement");
        };
        assert_eq!(name, "exp");
        assert_eq!(args[0].name.as_deref(), Some("obj"));
        assert_eq!(args[1].name, None);
    }

    #[test]
    fn a_keyword_matches_a_prefix_and_overwrites_the_parameter() {
        let mut i = Interp::new();
        // `ob2=3` sets ob2, and the positional 2 then fills ob1.
        assert_eq!(
            run_line(&mut i, "pow(ob2=3, 2);"),
            Some(int_var(Format::Int, 8))
        );
        // The second `ob2` overwrites the first.
        assert_eq!(
            run_line(&mut i, "pow(OB1=2, ob2=3, ob2=4);"),
            Some(int_var(Format::Int, 16))
        );
    }

    #[test]
    fn keyword_errors_print_and_stop_the_call() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "exp(x=0);"), None);
        assert_eq!(i.messages, ["Unknown keyword to function: exp(... x= ...)"]);

        i.messages.clear();
        assert_eq!(run_line(&mut i, "pow(ob=2, ob2=3);"), None);
        assert_eq!(
            i.messages,
            ["error: Non-unique keyword match: pow(...ob=...)\nPossible matches:\n\tob1\n\tob2\n"]
        );

        i.messages.clear();
        assert_eq!(run_line(&mut i, "exp(0, 1);"), None);
        assert_eq!(i.messages, ["Too many arguments to function: exp()"]);
    }
}

#[cfg(test)]
mod call_tests {
    use crate::run;

    /// Runs `src` as a script and returns its status, stdout and stderr.
    fn script(src: &str) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let status = run(src.as_bytes(), &mut out, &mut err).expect("writes to memory");
        (
            status,
            String::from_utf8(out).expect("utf8"),
            String::from_utf8(err).expect("utf8"),
        )
    }

    #[test]
    fn keywords_bind_the_parameters_of_the_call() {
        let (status, out, err) = script("define kw(a,b){ return(a*10+b) }\nkw(b=2,a=1)\n");
        assert_eq!((status, out.as_str()), (0, "12\t\n"));
        assert_eq!(err, "Loaded function kw\n");
    }

    #[test]
    fn an_unknown_keyword_and_too_many_arguments_are_reported_and_give_nothing() {
        let (status, out, err) = script("define kw(a,0,1){ return(a) }\nkw(b=1)\nkw(1,2)\n");
        assert_eq!((status, out.as_str()), (0, ""));
        assert_eq!(
            err,
            "Loaded function kw\n\
             error: Unknown keyword to ufunc: kw(... b= ...)\n\
             error: Too many arguments to ufunc: kw().  Only expecting 1\n"
        );
    }

    #[test]
    fn a_builtin_is_called_before_a_define_of_the_same_name() {
        // The define would print 0; the builtin prints the root.
        let (_, out, _) = script("define sqrt(x){ return(0) }\nsqrt(4)\n");
        assert!(out.starts_with('2'), "{out:?}");
    }

    #[test]
    fn recursion_past_the_limit_is_an_error_and_the_run_goes_on() {
        // The script runs on a thread with a large stack, as the `davinci` binary runs it. C's
        // "recursion too deep" is printed and the call gives nothing; the script carries on (fix #80).
        let worker = std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| script("define r(n){ return(r(n=n+1)) }\nr(n=0)\nx=1\nx\n"))
            .expect("thread");
        let (status, out, err) = worker.join().expect("no overflow");
        assert_eq!(status, 0);
        assert_eq!(out, "1\t\n1\t\n");
        assert!(err.ends_with("r(): recursion too deep\n"), "{err:?}");
    }

    #[test]
    fn recursion_below_the_limit_returns_its_value() {
        let worker = std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(|| {
                script("define f(n){ if (n==0) return(0); return(1+f(n=n-1)); }\nf(n=2000)\n")
            })
            .expect("thread");
        let (status, out, _) = worker.join().expect("no overflow");
        assert_eq!(status, 0);
        assert_eq!(out, "2000\t\n");
    }
}
