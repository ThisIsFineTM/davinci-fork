//! `strstr`, `grep` and `translate`.
//!
//! Ported from: `c/ff_text.c` (`ff_strstr`, `ff_grep`) and `c/array.c` (`ff_translate`).

use davinci_core::{Array, ArrayData, Org, Shape, TextArray, Var};
use davinci_funcs::search::{self, Pattern, PatternError};
use davinci_funcs::transpose;

use super::call::{Arg, Param};
use super::{Eval, Interp, Value};
use crate::ast::CallArg;

const AXES: &[&str] = &["x", "y", "z"];

impl Interp<'_> {
    /// C `ff_strstr`: where the pattern starts in a string, or in each row of a text.
    pub(super) fn strstr_call(&mut self, args: &[CallArg]) -> Eval {
        let params = [Param::Any("obj"), Param::Str("pattern")];
        let Some(parsed) = self.parse_args("strstr", args, &params)? else {
            return Ok(Value::Failed);
        };
        let Ok([Arg::Var(object), Arg::Str(pattern)]) = <[Arg; 2]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let finder = memchr::memmem::Finder::new(&pattern);
        let found: Vec<i32> = match &object {
            Var::Text(text) => text
                .rows()
                .iter()
                .map(|row| search::position(row, &finder))
                .collect(),
            Var::Str(bytes) => vec![search::position(bytes, &finder)],
            _ => return Ok(self.fail("Invalid type...but thanks for playing!")),
        };
        let shape = Shape::new(1, found.len(), 1);
        Ok(match Array::new(Org::Bsq, shape, ArrayData::Int(found)) {
            Ok(array) => Value::Set(Var::Array(array)),
            Err(_) => self.not_ported("strstr of a text this long"),
        })
    }

    /// C `ff_grep`: the rows of a text that match an extended regular expression, or with `invert`
    /// the rows that do not. No match at all is an error even with `invert`.
    pub(super) fn grep_call(&mut self, args: &[CallArg]) -> Eval {
        let params = [
            Param::Any("obj"),
            Param::Str("pattern"),
            Param::Int("icase"),
            Param::Int("invert"),
        ];
        let Some(parsed) = self.parse_args("grep", args, &params)? else {
            return Ok(Value::Failed);
        };
        let Ok([Arg::Var(object), Arg::Str(pattern), icase, invert]) = <[Arg; 4]>::try_from(parsed)
        else {
            return Ok(Value::Failed);
        };
        let Var::Text(text) = object else {
            return Ok(self.fail("Can only grep Text Arrays\n"));
        };
        if text.is_empty() {
            return Ok(self.fail("No Match"));
        }
        // C folds case only for an `icase` of exactly 1.
        let found = Pattern::new(&pattern, matches!(icase, Arg::Int(1)))
            .and_then(|pattern| search::partition(&text, &pattern));
        let (matched, others) = match found {
            Ok(found) => found,
            // C crashes here.
            Err(PatternError::Invalid) => {
                return Ok(self.fail("grep: invalid regular expression"));
            }
            Err(PatternError::NotPorted) => {
                return Ok(self.not_ported("grep with this regular expression"));
            }
        };
        if matched.is_empty() {
            return Ok(self.fail("No Match"));
        }
        let rows = match invert {
            Arg::Int(value) if value != 0 => others,
            _ => matched,
        };
        Ok(Value::Set(Var::Text(TextArray::new(rows))))
    }

    /// C `ff_translate`: two axes of a numeric cube swapped.
    pub(super) fn translate_call(&mut self, args: &[CallArg]) -> Eval {
        let params = [
            Param::Val("object"),
            Param::Enum("from", AXES),
            Param::Enum("to", AXES),
            Param::Int("flip"),
        ];
        let Some(parsed) = self.parse_args("translate", args, &params)? else {
            return Ok(Value::Failed);
        };
        let Ok([object, from, to, flip]) = <[Arg; 4]>::try_from(parsed) else {
            return Ok(Value::Failed);
        };
        let Arg::Var(object) = object else {
            return Ok(self.fail("translate(), No object specified."));
        };
        let axis = |arg: &Arg| match arg {
            Arg::Choice(name) => AXES.iter().position(|axis| axis == name),
            _ => None,
        };
        let Some(from) = axis(&from) else {
            return Ok(self.fail("translate(), No from axis specified."));
        };
        let Some(to) = axis(&to) else {
            return Ok(self.fail("translate(), No to axis specified."));
        };
        let Var::Array(array) = object else {
            return Ok(self.not_ported("translate of this value"));
        };
        let flip = matches!(flip, Arg::Int(value) if value != 0);
        Ok(match transpose::translate(&array, from, to, flip) {
            Some(out) => Value::Set(Var::Array(out)),
            None => self.not_ported("translate of this array"),
        })
    }
}
