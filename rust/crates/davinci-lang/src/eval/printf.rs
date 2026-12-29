//! `printf`, `sprintf` and `fprintf`.
//!
//! Ported from: `c/printf.c` (`ff_printf`, `ff_sprintf`, `ff_fprintf`) and `make_args`
//! (`c/newfunc.c`). The format itself is filled by `davinci_funcs::printf`.

use std::ffi::OsStr;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;

use davinci_core::Var;
use davinci_funcs::printf::{self, FormatArg, FormatError};
use davinci_funcs::strings::{self, ExpandError};

use super::argument::NAMELESS;
use super::{Eval, Interp, Quit, Value};
use crate::ast::CallArg;

impl Interp<'_> {
    /// C `ff_printf`: prints the text, and gives nothing.
    pub(super) fn printf_call(&mut self, args: &[CallArg]) -> Eval {
        let args = self.format_args(args)?;
        if let Some(text) = self.format(&args) {
            self.print(&text);
        }
        Ok(Value::Failed)
    }

    /// C `ff_sprintf`: the text, as a string.
    pub(super) fn sprintf_call(&mut self, args: &[CallArg]) -> Eval {
        let args = self.format_args(args)?;
        Ok(match self.format(&args) {
            Some(text) => Value::Set(Var::Str(text)),
            None => Value::Failed,
        })
    }

    /// C `ff_fprintf`: adds the text to the end of a file, and gives nothing. The file is located
    /// first, as `dv_locate_file` does, and is opened only when there is a text to write.
    pub(super) fn fprintf_call(&mut self, name: &str, args: &[CallArg]) -> Eval {
        let args = self.format_args(args)?;
        let Some((FormatArg::Var(Var::Str(filename)), rest)) = args.split_first() else {
            return Ok(self.fail(format!("{name}: expected a filename and a format string")));
        };
        let path = match strings::locate_file(filename, &self.env) {
            Ok(path) => path,
            Err(ExpandError::Message(message)) => {
                self.message(message);
                let filename = String::from_utf8_lossy(filename);
                return Ok(self.fail(format!("fprintf: Unable to find file: {filename}\n")));
            }
            Err(ExpandError::NotPorted(what)) => return Ok(self.not_ported(what)),
        };
        let Some(text) = self.format(rest) else {
            return Ok(Value::Failed);
        };
        let file = OpenOptions::new()
            .append(true)
            .create(true)
            .open(OsStr::from_bytes(&path));
        match file {
            // C does not look at the result of the write.
            Ok(mut file) => {
                let _ = file.write_all(&text);
            }
            Err(_) => {
                let path = String::from_utf8_lossy(&path);
                self.message(format!("fprintf: Unable to open file: {path}\n"));
            }
        }
        Ok(Value::Failed)
    }

    /// The arguments as `make_args` and the readers of `c/printf.c` see them. All of them are
    /// evaluated, in order, and only then are their names read. A positional argument that failed is
    /// left out. A keyword stands for the variable of its own name, and its value is not used.
    fn format_args(&mut self, args: &[CallArg]) -> Result<Vec<FormatArg>, Quit> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            let value = self.eval(&arg.value)?;
            match (&arg.name, value) {
                (Some(key), _) => values.push(Value::Name(key.clone())),
                (None, Value::Failed) => {}
                (None, value) => values.push(value),
            }
        }
        Ok(values
            .into_iter()
            .filter_map(|value| match self.resolve(value) {
                Value::Set(var) => Some(FormatArg::Var(var)),
                Value::Name(name) if name == NAMELESS => Some(FormatArg::NoValue),
                Value::Name(name) => Some(FormatArg::Unset(name)),
                Value::Failed => None,
            })
            .collect())
    }

    /// C `do_sprintf` on a format and its arguments. An error is reported and gives `None`.
    fn format(&mut self, args: &[FormatArg]) -> Option<Vec<u8>> {
        let Some((format, args)) = args.split_first() else {
            self.message("Format string must be first paramter");
            return None;
        };
        let FormatArg::Var(Var::Str(format)) = format else {
            self.message("Format string not specified");
            return None;
        };
        match printf::sprintf(format, args) {
            Ok(text) => return Some(text),
            Err(FormatError::MissingArgument) => {}
            Err(FormatError::Unterminated(message)) => self.message_unterminated(&message),
            Err(FormatError::Message(message)) => self.message(message),
        }
        None
    }
}
