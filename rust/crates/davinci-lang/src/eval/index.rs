//! Indexing `x[ranges]` (C `ID_ARRAY`), reached from `evaluate` in `c/p.c`. `pp_range` in `c/pp.c`
//! takes the base and the ranges; `pp_mk_range`, `pp_mk_rstep` and `pp_add_range` build each range,
//! and `extract_array` in `c/array.c` copies the elements (see `davinci_core::extract`).
//!
//! Numeric cubes are ported. Text, strings and structures are not. C's order of evaluation and of
//! messages is kept: the base, then each range from left to right, then the subset. A range that
//! fails (a bound of the wrong format) reports its message and gives NULL; a failed range makes the
//! whole index NULL without another message, as C does.

use davinci_core::{AxisRange, Format, Var, extract};

use super::{Eval, Interp, Quit, Value};
use crate::ast::{Expr, Subscript};

/// A range bound as C reads it: absent (NULL, which counts as zero), an integer, or a value of the
/// wrong format.
enum Bound {
    Absent,
    Int(i64),
    Invalid,
}

impl Interp<'_> {
    /// `ID_ARRAY`: the base, then the ranges in order, then `pp_range`. A range that is NULL makes the
    /// index NULL. An unset base is reported here, after the ranges have run.
    pub(super) fn index(&mut self, base: &Expr, ranges: &[Subscript]) -> Eval {
        let base = self.eval(base)?;
        // C `ID_RANGES` evaluates a range and then adds it: a fourth range is refused, and once a range
        // is NULL the list is NULL and later ones add nothing.
        let mut spans: Option<Vec<AxisRange>> = Some(Vec::with_capacity(ranges.len()));
        for range in ranges {
            let span = self.subscript(range)?;
            spans = match (spans, span) {
                (Some(mut list), Some(span)) => {
                    if list.len() == 3 {
                        self.message("Too many range values");
                        None
                    } else {
                        list.push(span);
                        Some(list)
                    }
                }
                _ => None,
            };
        }

        // C `pp_range`: a NULL base or a NULL range gives NULL silently.
        let Some(spans) = spans else {
            return Ok(Value::Failed);
        };
        let array = match self.resolve(base) {
            Value::Failed => return Ok(Value::Failed),
            Value::Name(name) => {
                return Ok(self.fail(format!("error: Symbol not found: {name}")));
            }
            Value::Set(Var::Array(array)) => array,
            Value::Set(_) => return Ok(self.not_ported("indexing text, strings and structures")),
        };
        Ok(match extract(&array, &spans) {
            Some(subset) => Value::Set(Var::Array(subset)),
            None => self.fail("Illegal range value."),
        })
    }

    /// One range: `pp_mk_range` for `lo:hi` and `pp_mk_rstep` for a step. `None` is NULL, after the
    /// message for the bad bound has been written.
    fn subscript(&mut self, subscript: &Subscript) -> Result<Option<AxisRange>, Quit> {
        Ok(match subscript {
            Subscript::Single(expr) => {
                // C evaluates the one expression for each bound.
                let lo = self.eval(expr)?;
                let hi = self.eval(expr)?;
                self.pair(lo, hi)
                    .map(|(lo, hi)| AxisRange { lo, hi, step: 0 })
            }
            Subscript::Range { lo, hi } => {
                let lo = self.optional(lo.as_ref())?;
                let hi = self.optional(hi.as_ref())?;
                self.pair(lo, hi)
                    .map(|(lo, hi)| AxisRange { lo, hi, step: 0 })
            }
            Subscript::Stepped { lo, hi, step } => {
                let lo_value = self.optional(lo.as_ref())?;
                let hi_value = self.optional(hi.as_ref())?;
                // C `pp_mk_rstep` with a NULL range builds the whole range, 0 to 0.
                let (lo, hi) = self.pair(lo_value, hi_value).unwrap_or((0, 0));
                let step_value = self.optional(step.as_ref())?;
                match self.bound(step_value) {
                    Bound::Absent => Some(AxisRange { lo, hi, step: 0 }),
                    Bound::Int(step) => Some(AxisRange { lo, hi, step }),
                    Bound::Invalid => {
                        self.message("(r2) Invalid range value");
                        None
                    }
                }
            }
        })
    }

    /// A bound that may be absent, evaluated. An absent bound is NULL.
    fn optional(&mut self, expr: Option<&Expr>) -> Result<Value, Quit> {
        match expr {
            Some(expr) => self.eval(expr),
            None => Ok(Value::Failed),
        }
    }

    /// `pp_mk_range`: the low and high bounds, each read as an integer. The low bound is checked
    /// first. A bound that is NULL counts as zero.
    fn pair(&mut self, lo: Value, hi: Value) -> Option<(i64, i64)> {
        let lo_bound = self.bound(lo);
        let hi_bound = self.bound(hi);
        if matches!(lo_bound, Bound::Invalid) {
            self.message("(r1) Invalid range value.");
            return None;
        }
        if matches!(hi_bound, Bound::Invalid) {
            self.message("(r2) Invalid range value");
            return None;
        }
        Some((as_int(lo_bound), as_int(hi_bound)))
    }

    /// A bound as C reads it (`extract_int` of a byte, short or int array, its first element). A
    /// NULL or unset value is absent. A float, a long, a string or a structure is invalid.
    fn bound(&self, value: Value) -> Bound {
        match self.resolve(value) {
            Value::Set(Var::Array(array)) => match array.format() {
                Format::Byte | Format::Short | Format::Int => {
                    Bound::Int(array.data().int_at(0).unwrap_or(0))
                }
                _ => Bound::Invalid,
            },
            Value::Set(_) => Bound::Invalid,
            Value::Failed | Value::Name(_) => Bound::Absent,
        }
    }
}

fn as_int(bound: Bound) -> i64 {
    match bound {
        Bound::Int(value) => value,
        Bound::Absent | Bound::Invalid => 0,
    }
}
