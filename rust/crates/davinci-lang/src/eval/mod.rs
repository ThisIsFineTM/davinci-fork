//! Tree evaluation: the values, the interpreter state, and the expression dispatch.
//!
//! To port from: `c/p.c` (`evaluate`), `c/pp.c` (`pp_set_var`, `pp_func`), `c/pp_math.c`
//! (`pp_math`, `pp_math_strings`).
//!
//! C reports an error by printing it and returning NULL, and the statement carries on. This module
//! does the same: `Interp::message` writes the text to stderr as it occurs, and [`Value::Failed`]
//! stands for the NULL. The printed text is C's, so it can be compared with the oracle.
//!
//! The evaluator is split by family: `ops` (binary operators), `real` (float and double scalars),
//! `call` (functions) and `stmt` (statements).

mod argument;
mod call;
mod concat;
mod index;
mod member;
mod ops;
mod place;
mod printf;
mod real;
mod search;
mod stmt;
mod text_index;

use std::io::{self, Write};

use davinci_core::{Array, ArrayData, Format, Org, Shape, Structure, Var};
use davinci_funcs::system::Environment;

use crate::ast::{BinOp, CallArg, Expr};
use crate::print;
use crate::scope::{RESERVED, Scope};
use crate::ufunc::Ufuncs;
use argument::NAMELESS;

/// What an expression produced.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// A value.
    Set(Var),
    /// A name, not read yet. C pushes the name (`ID_ID`) and reads it when the operation that uses
    /// it runs, so an assignment in the other operand is seen. A name that is unset when it is read
    /// fails there (`ID_UNK`).
    Name(String),
    /// The operation already reported why it failed (C returns NULL).
    Failed,
}

/// `exit(n)` ran. The script ends with this status (C `quit`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quit(pub i32);

type Eval = Result<Value, Quit>;

/// Interpreter state for one run: the symbols, and the messages C prints to stderr.
#[derive(Default)]
pub struct Interp<'w> {
    pub scope: Scope,
    /// The scopes of the callers, the top level first (C `scope_stack` below the running one).
    outer: Vec<Scope>,
    /// Where messages go as they occur, as C prints them. `None` keeps them in `messages` instead.
    stderr: Option<&'w mut dyn Write>,
    /// The first write to `stdout` or `stderr` that failed. Once set, nothing more is written and the
    /// loops stop; the run returns this error ([`Interp::check_io`]).
    io_error: Option<io::Error>,
    /// Messages kept when there is no `stderr`, in order, without newlines.
    pub messages: Vec<String>,
    /// Set once anything is refused as not ported. The run then ends with `NOT_PORTED_STATUS`.
    pub refused: bool,
    /// Whether the index read last gave an element of a structure, which in C is the element itself
    /// (see `element_reference`).
    element_read: bool,
    /// Variables set by `putenv`, passed to the child processes that `system` and `syscall` start.
    pub env: Environment,
    /// Loops being run, outermost first (C `scope->loop`). Zero outside any `while`.
    pub loop_depth: usize,
    /// Set by `break` (to the loop depth) and `continue` (to one more), and read by the loop and the
    /// statement list (C `scope->broken`). Zero when nothing is pending. It is not reset between
    /// top-level statements, so a `continue` at top level skips the next block (as C does).
    pub broken: usize,
    /// The user functions defined so far (C `ufunc_list`).
    pub ufuncs: Ufuncs,
    /// The value of the last `return` in the running function (C `scope->rval`). `None` when it gave
    /// nothing or there is no `return` yet.
    pub rval: Option<Value>,
    /// Set by `return` and read by the statement list and the loops, which then stop (C
    /// `scope->returned`). It is cleared after every call.
    pub returned: bool,
    /// User functions running, outermost first. C segfaults at about 3000 (see `call.rs`).
    pub call_depth: usize,
    /// Where printed output goes as it occurs, as C prints it. `None` keeps it in `printed` instead.
    stdout: Option<&'w mut dyn Write>,
    /// Output kept when there is no `stdout`.
    pub printed: Vec<u8>,
    /// The generator state of `random`, `rand` and `rnoise`: glibc's `random` and `drand48` streams,
    /// which C seeds from the clock when it starts.
    pub rng: davinci_funcs::generate::Rng,
}

impl<'w> Interp<'w> {
    /// An interpreter that keeps its messages in `messages`.
    pub fn new() -> Self {
        Self::default()
    }

    /// An interpreter that writes what is printed to `stdout` and each message to `stderr`, as they
    /// occur.
    pub fn streaming(stdout: &'w mut dyn Write, stderr: &'w mut dyn Write) -> Self {
        Self {
            stdout: Some(stdout),
            stderr: Some(stderr),
            ..Self::default()
        }
    }

    /// Reports a message. It is written now when there is a `stderr`, as C prints it, so a loop
    /// that fails on every pass does not hold its messages. A failed write is kept for
    /// [`Interp::check_io`], and later messages are dropped.
    pub fn message(&mut self, text: impl Into<String>) {
        let text = text.into();
        if self.stderr.is_some() {
            self.write_stderr(format!("{text}\n").as_bytes());
        } else {
            self.messages.push(text);
        }
    }

    /// Reports a message that C writes with no newline after it.
    fn message_unterminated(&mut self, text: &[u8]) {
        if self.stderr.is_some() {
            self.write_stderr(text);
        } else {
            self.messages
                .push(String::from_utf8_lossy(text).into_owned());
        }
    }

    fn write_stderr(&mut self, bytes: &[u8]) {
        if self.io_error.is_none()
            && let Some(stderr) = &mut self.stderr
            && let Err(error) = stderr.write_all(bytes)
        {
            self.io_error = Some(error);
        }
    }

    /// Prints bytes to standard output, now. A failed write is kept for [`Interp::check_io`].
    pub fn print(&mut self, bytes: &[u8]) {
        match &mut self.stdout {
            Some(stdout) => {
                if self.io_error.is_none()
                    && let Err(error) = stdout.write_all(bytes)
                {
                    self.io_error = Some(error);
                }
            }
            None => self.printed.extend_from_slice(bytes),
        }
    }

    /// Prints a value as a statement does (C `pp_print`).
    pub fn print_value(&mut self, value: &Var) {
        match print::format_value(value) {
            Some(bytes) => self.print(&bytes),
            None => {
                self.not_ported("printing structs");
            }
        }
    }

    /// Returns the write error that stopped the run, if one happened.
    pub fn check_io(&mut self) -> io::Result<()> {
        self.io_error.take().map_or(Ok(()), Err)
    }

    /// Records a message and returns the failed value.
    fn fail(&mut self, message: impl Into<String>) -> Value {
        self.message(message);
        Value::Failed
    }

    fn not_ported(&mut self, what: &str) -> Value {
        self.refused = true;
        self.fail(format!("not ported: {what}"))
    }

    /// Evaluates an expression.
    pub fn eval(&mut self, expr: &Expr) -> Eval {
        Ok(match expr {
            Expr::Int(value) => {
                // C `make_sym`: an integer literal is `int`, or `long` when it does not fit.
                let format = if i32::try_from(*value).is_ok() {
                    Format::Int
                } else {
                    Format::Long
                };
                Value::Set(int_var(format, *value))
            }
            Expr::Real(text) => Value::Set(real::literal(text)),
            Expr::Str(bytes) => Value::Set(Var::Str(bytes.clone())),
            Expr::Name(name) => Value::Name(name.clone()),
            Expr::Assign { name, value } => return self.assign(name, value),
            Expr::Update { name, op, value } => return self.update(name, *op, value),
            Expr::Argument {
                argument,
                subscript,
            } => return self.argument(argument, subscript.as_deref()),
            Expr::Neg(operand) => return self.negate(operand),
            Expr::Binary { op, lhs, rhs } => return self.binary(*op, lhs, rhs),
            Expr::Concat { lhs, rhs } => return self.concat(lhs, rhs),
            Expr::Call { name, args } => return self.call(name, args),
            Expr::Construct(args) => return self.construct(args),
            Expr::Index { base, ranges } => return self.index(base, ranges),
            Expr::Member { base, name } => return self.member(base, name),
            Expr::AssignMember { base, name, value } => {
                return self.assign_member(base, name, value);
            }
            Expr::UpdateMember {
                base,
                name,
                op,
                value,
            } => return self.update_member(base, name, *op, value),
            Expr::AssignIndex {
                base,
                ranges,
                value,
            } => return self.assign_index(base, ranges, value),
            Expr::UpdateIndex {
                base,
                ranges,
                op,
                value,
            } => return self.update_index(base, ranges, *op, value),
            Expr::AssignWhere { base, cond, value } => return self.assign_where(base, cond, value),
            Expr::WhereIndex { .. } => {
                return Ok(self.not_ported("assignment to an index"));
            }
        })
    }

    /// `pp_set_var`: stores a copy and yields it. The source name is read here, after the value
    /// has been evaluated.
    fn assign(&mut self, name: &str, value: &Expr) -> Eval {
        let value = self.eval(value)?;
        self.store(name, value)
    }

    /// `name OP= value` (C `ID_INC` and friends, `c/p.c`): `name = name OP value`. The operation reads
    /// the name after the value has run, so `k += (k = 10)` adds 10, and a failed operation leaves
    /// the name as it was.
    fn update(&mut self, name: &str, op: BinOp, value: &Expr) -> Eval {
        let current = Expr::Name(name.to_string());
        let result = self.binary(op, &current, value)?;
        self.store(name, result)
    }

    /// Stores a value under a name and yields it. A failed value stores nothing.
    fn store(&mut self, name: &str, value: Value) -> Eval {
        Ok(match self.resolve(value) {
            Value::Set(var) => {
                if RESERVED.contains(&name) {
                    return Ok(self.not_ported(&format!("assigning {name}")));
                }
                self.write(name, var.clone());
                Value::Set(var)
            }
            // C stores an argument that has no value without a word, and the name stays unset.
            Value::Name(source) if source == NAMELESS => Value::Failed,
            Value::Name(source) => self.fail(format!("Variable not found: {source}")),
            Value::Failed => Value::Failed,
        })
    }

    /// `{ args }` (C `ID_CONSTRUCT` and `create_struct`, `c/ff_struct.c`). Every argument is evaluated
    /// first, in order (C `ID_ARGS`), so an assignment in one is seen by the others. A positional
    /// argument that failed is left out, as C leaves out a NULL argument. Then the fields are made in
    /// order: a name that is unset fails the constructor with C's message, and a repeated name
    /// replaces its value in place. A failed keyword value fails it silently: C crashes there.
    fn construct(&mut self, args: &[CallArg]) -> Eval {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let value = self.eval(&arg.value)?;
            if arg.name.is_none() && matches!(value, Value::Failed) {
                continue;
            }
            values.push((arg.name.as_deref(), value));
        }
        let mut structure = Structure::new();
        for (name, value) in values {
            let var = match self.resolve(value) {
                Value::Set(var) => var,
                Value::Name(unset) if unset == NAMELESS => {
                    return Ok(self.not_ported("a structure with an element that has no value"));
                }
                Value::Name(unset) => {
                    return Ok(self.fail(format!("Unable to find variable: {unset}")));
                }
                Value::Failed => return Ok(Value::Failed),
            };
            match name {
                Some(name) => {
                    structure.set(name.as_bytes(), var);
                }
                None => structure.push_unnamed(var),
            }
        }
        Ok(Value::Set(Var::Struct(structure)))
    }

    /// Evaluates an expression and reads its name, if it is one, now. For a consumer that reads
    /// its operand straight away (`exit`, `if`, a bare statement).
    fn eval_now(&mut self, expr: &Expr) -> Eval {
        let value = self.eval(expr)?;
        Ok(self.resolve(value))
    }
}

/// An integer scalar of any integer format: its format and value. `None` for anything else.
fn int_scalar(var: &Var) -> Option<(Format, i64)> {
    let Var::Array(array) = var else {
        return None;
    };
    if array.shape() != Shape::new(1, 1, 1) {
        return None;
    }
    match array.data() {
        ArrayData::Byte(d) => Some((Format::Byte, i64::from(*d.first()?))),
        ArrayData::Short(d) => Some((Format::Short, i64::from(*d.first()?))),
        ArrayData::Int(d) => Some((Format::Int, i64::from(*d.first()?))),
        ArrayData::Long(d) => Some((Format::Long, *d.first()?)),
        ArrayData::Float(_) | ArrayData::Double(_) => None,
    }
}

/// A 1x1x1 numeric scalar of any format: its format and value widened to double. Only the real
/// operators read it, and a long meets one only when the other operand is a double or a float, so
/// the widening is the conversion `DO_MATH_LOOP` makes to double.
fn numeric_scalar(var: &Var) -> Option<(Format, f64)> {
    match int_scalar(var) {
        Some((format, value)) => Some((format, value as f64)),
        None => real::real_scalar(var),
    }
}

/// A 1x1x1 integer array. The value is truncated to the format, as C's stores are.
/// Only integer formats reach here, so anything else is built as `int`.
fn int_var(format: Format, value: i64) -> Var {
    let data = match format {
        Format::Byte => ArrayData::Byte(vec![value as u8]),
        Format::Short => ArrayData::Short(vec![value as i16]),
        Format::Long => ArrayData::Long(vec![value]),
        _ => ArrayData::Int(vec![value as i32]),
    };
    Var::Array(
        Array::new(Org::Bsq, Shape::new(1, 1, 1), data).expect("one element fills a 1x1x1 shape"),
    )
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
    fn ints_promote_and_relops_are_bytes() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "x=1+2;"), Some(int_var(Format::Int, 3)));
        assert_eq!(run_line(&mut i, "1==1;"), Some(int_var(Format::Byte, 1)));
        assert_eq!(run_line(&mut i, "1&&0;"), Some(int_var(Format::Byte, 0)));
    }

    #[test]
    fn strings_compare_to_int_and_concatenate() {
        let mut i = Interp::new();
        assert_eq!(
            run_line(&mut i, "\"a\"==\"a\";"),
            Some(int_var(Format::Int, 1))
        );
        assert_eq!(
            run_line(&mut i, "\"a\"+\"b\";"),
            Some(Var::Str(b"ab".to_vec()))
        );
    }

    #[test]
    fn errors_are_messages_and_the_statement_is_dropped() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "x=y+1;"), None);
        assert_eq!(i.messages, ["error: Variable not found: y"]);
        assert_eq!(run_line(&mut i, "x=1+(y+1);"), None);
        assert_eq!(i.scope.get("x"), None);
    }

    #[test]
    fn a_failed_left_operand_is_byte_zero() {
        // C: `x=(1+y)+2` reports y and then gives 2.
        let mut i = Interp::new();
        assert_eq!(
            run_line(&mut i, "x=(1+y)+2;"),
            Some(int_var(Format::Int, 2))
        );
    }

    #[test]
    fn compound_assignment_reads_the_name_after_the_value() {
        // C `c/p.c`: `k += (k = 10)` is 10 + 10, since the name is read after the right side runs.
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "k=1;"), Some(int_var(Format::Int, 1)));
        assert_eq!(
            run_line(&mut i, "k+=(k=10);"),
            Some(int_var(Format::Int, 20))
        );
        assert_eq!(
            i.scope.get("k"),
            Some(&Value::Set(int_var(Format::Int, 20)))
        );
    }

    #[test]
    fn increments_yield_the_new_value() {
        let mut i = Interp::new();
        run_line(&mut i, "k=3;");
        assert_eq!(run_line(&mut i, "k++;"), Some(int_var(Format::Int, 4)));
        assert_eq!(run_line(&mut i, "k--;"), Some(int_var(Format::Int, 3)));
        assert_eq!(run_line(&mut i, "k--;"), Some(int_var(Format::Int, 2)));
    }

    #[test]
    fn a_failed_compound_assignment_keeps_the_name() {
        // C: a string times a number reports the mixed operands and the name keeps its value.
        let mut i = Interp::new();
        run_line(&mut i, "s=\"ab\";");
        assert_eq!(run_line(&mut i, "s*=2;"), None);
        assert_eq!(
            i.scope.get("s"),
            Some(&Value::Set(Var::Str(b"ab".to_vec())))
        );
        assert_eq!(i.messages, ["unable to compare strings and non-strings"]);
    }

    #[test]
    fn compound_assignment_to_an_unset_name_reports_it_and_stores_nothing() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "u+=1;"), None);
        assert_eq!(i.messages, ["error: Variable not found: u"]);
        assert_eq!(i.scope.get("u"), None);
    }

    #[test]
    fn a_constructor_keeps_its_fields_in_order_and_replaces_a_repeated_name() {
        let mut i = Interp::new();
        let Some(Var::Struct(s)) = run_line(&mut i, "x={a=1, b=2, a=3};") else {
            panic!("a struct");
        };
        let names: Vec<_> = s.fields().iter().map(|f| f.name.clone()).collect();
        assert_eq!(names, [Some(b"a".to_vec()), Some(b"b".to_vec())]);
        assert_eq!(s.get(b"a"), Some(&int_var(Format::Int, 3)));
        assert!(i.messages.is_empty());
    }

    #[test]
    fn a_constructor_reads_names_after_every_value_is_evaluated() {
        let mut i = Interp::new();
        run_line(&mut i, "u=1;");
        let Some(Var::Struct(s)) = run_line(&mut i, "{a=u, b=(u=7)};") else {
            panic!("a struct");
        };
        assert_eq!(s.get(b"a"), Some(&int_var(Format::Int, 7)));
        assert_eq!(s.get(b"b"), Some(&int_var(Format::Int, 7)));
    }

    #[test]
    fn an_unset_name_fails_the_constructor_and_the_assignment_stores_nothing() {
        let mut i = Interp::new();
        run_line(&mut i, "y={a=1};");
        assert_eq!(run_line(&mut i, "y={a=2, b=missing};"), None);
        assert_eq!(i.messages, ["Unable to find variable: missing"]);
        let Some(Var::Struct(s)) = run_line(&mut i, "y;") else {
            panic!("y keeps its struct");
        };
        assert_eq!(s.get(b"a"), Some(&int_var(Format::Int, 1)));
    }

    #[test]
    fn a_failed_positional_value_is_left_out_and_a_failed_keyword_fails_the_whole() {
        let mut i = Interp::new();
        let Some(Var::Struct(s)) = run_line(&mut i, "{1, u+1, 2};") else {
            panic!("a struct");
        };
        assert_eq!(s.len(), 2);
        assert_eq!(run_line(&mut i, "{a=u+1};"), None);
    }

    #[test]
    fn an_empty_constructor_is_a_struct_with_no_fields() {
        let mut i = Interp::new();
        assert_eq!(run_line(&mut i, "{};"), Some(Var::Struct(Structure::new())));
    }

    #[test]
    fn exit_quits_with_its_argument() {
        let mut i = Interp::new();
        let toks = lex(b"exit(7);");
        let stmt = Parser::new(&toks).statement().expect("parses");
        assert_eq!(i.stmt(&stmt), Err(Quit(7)));
    }
}

/// Kani proofs of the integer value helpers. Run with
/// `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use davinci_core::Format;

    use super::{int_scalar, int_var};

    /// An integer stored in a format reads back as the value truncated to that format.
    #[kani::proof]
    #[kani::unwind(3)]
    fn int_var_truncates_to_its_format_byte() {
        let v: i64 = kani::any();
        assert!(int_scalar(&int_var(Format::Byte, v)) == Some((Format::Byte, i64::from(v as u8))));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn int_var_truncates_to_its_format_short() {
        let v: i64 = kani::any();
        assert!(
            int_scalar(&int_var(Format::Short, v)) == Some((Format::Short, i64::from(v as i16)))
        );
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn int_var_truncates_to_its_format_int() {
        let v: i64 = kani::any();
        assert!(int_scalar(&int_var(Format::Int, v)) == Some((Format::Int, i64::from(v as i32))));
    }

    #[kani::proof]
    #[kani::unwind(3)]
    fn int_var_keeps_long_values() {
        let v: i64 = kani::any();
        assert!(int_scalar(&int_var(Format::Long, v)) == Some((Format::Long, v)));
    }
}
