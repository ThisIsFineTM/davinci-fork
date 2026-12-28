//! Indexing `x[ranges]` (C `ID_ARRAY`), reached from `evaluate` in `c/p.c`. `pp_range` in `c/pp.c`
//! takes the base and the ranges; `pp_mk_range`, `pp_mk_rstep` and `pp_add_range` build each range,
//! and `extract_array` in `c/array.c` copies the elements (see `davinci_core::extract`).
//!
//! Numeric cubes are ported. Text, strings and structures are not. C's order of evaluation and of
//! messages is kept: the base, then each range from left to right, then the subset. A range that
//! fails (a bound of the wrong format) reports its message and gives NULL; a failed range makes the
//! whole index NULL without another message, as C does.

use davinci_core::{Array, AxisRange, Format, Replace, Shape, Var, extract};

use super::{Eval, Interp, Quit, Value};
use crate::ast::{Expr, Subscript};
use crate::scope::RESERVED;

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
        // C `pp_range`: a NULL base or a NULL range gives NULL silently.
        let Some(spans) = self.spans(ranges)? else {
            return Ok(Value::Failed);
        };
        if base == Value::Failed {
            return Ok(Value::Failed);
        }
        // The variable is borrowed: a slice must not copy the whole array, which may be gigabytes.
        let subset = match self.borrow(&base) {
            Some(Var::Array(array)) => extract(array, &spans),
            Some(_) => return Ok(self.not_ported("indexing text, strings and structures")),
            None => {
                return Ok(match self.resolve(base) {
                    Value::Name(name) => self.fail(format!("error: Symbol not found: {name}")),
                    _ => Value::Failed,
                });
            }
        };
        Ok(match subset {
            Some(subset) => Value::Set(Var::Array(subset)),
            None => self.fail("Illegal range value."),
        })
    }

    /// The ranges of an index, as C `ID_RANGES` builds them. `None` is C's NULL list: a bound that is not
    /// an integer, or a fourth range (which prints `Too many range values`).
    fn spans(&mut self, ranges: &[Subscript]) -> Result<Option<Vec<AxisRange>>, Quit> {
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
        Ok(spans)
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

impl Interp<'_> {
    /// `name[ranges] = value` (C `ID_SET` of `ID_ARRAY`, `pp_set_var` with a range, `c/pp.c`). The ranges
    /// run first, then the value, then the write. The value is the subset as it is after the write.
    pub(super) fn assign_index(&mut self, name: &str, ranges: &[Subscript], value: &Expr) -> Eval {
        let spans = self.spans(ranges)?;
        let value = self.eval(value)?;
        // C `pp_set_var`: a NULL value returns before the range is looked at.
        if value == Value::Failed {
            return Ok(Value::Failed);
        }
        // C takes a NULL range as no range and replaces the whole variable (`a[1.5] = 1` makes `a` 1).
        // That is not ported.
        let Some(spans) = spans else {
            return Ok(
                self.not_ported("assignment to an index with a range C reads as the whole name")
            );
        };
        // A name bound to an array is written in place, so the array is not copied. A name bound to
        // another name is written through a copy, which is stored back on success.
        let copied = match self.scope.get(name) {
            Some(Value::Set(Var::Array(_))) => None,
            _ => match self.resolve(Value::Name(name.to_string())) {
                Value::Set(Var::Array(array)) => Some(array),
                Value::Set(_) => {
                    return Ok(
                        self.not_ported("assignment to an index of text, strings and structures")
                    );
                }
                // An unset name has no size, so the range check fails on it.
                Value::Name(_) | Value::Failed => return Ok(self.fail("Illegal range value.")),
            },
        };
        let Some(shape) = self
            .target(name, &copied)
            .and_then(|array| davinci_core::array::subset_shape(array, &spans))
        else {
            return Ok(self.fail("Illegal range value."));
        };
        let src = match self.resolve(value) {
            Value::Set(Var::Array(src)) => src,
            // An unset value has no size, so C's size check fails on it. Nothing is written, and the
            // subset is still given.
            Value::Name(_) => {
                let subset = self.target_subset(name, &copied, &spans);
                self.message("Array sizes don't match");
                return Ok(subset);
            }
            Value::Set(_) | Value::Failed => {
                return Ok(self.not_ported("assignment of text or a string into an index"));
            }
        };
        // C's size check: nothing is written when it fails, so it is made before the write.
        let count = [shape.samples(), shape.lines(), shape.bands()];
        let src_shape = src.shape();
        let src_size = [src_shape.samples(), src_shape.lines(), src_shape.bands()];
        if (0..3).any(|axis| src_size[axis] != 1 && count[axis] != src_size[axis]) {
            let subset = self.target_subset(name, &copied, &spans);
            self.message("Array sizes don't match");
            return Ok(subset);
        }
        if RESERVED.contains(&name) {
            return Ok(self.not_ported(&format!("assigning {name}")));
        }
        let outcome = match copied {
            Some(mut array) => {
                let outcome = array.replace_subset(&spans, &src);
                if outcome == Some(Replace::Written) {
                    let subset = subset_value(&array, &spans);
                    self.scope.put(name, Value::Set(Var::Array(array)));
                    return Ok(subset);
                }
                outcome
            }
            None => match self.scope.get_mut(name) {
                Some(Value::Set(Var::Array(array))) => array.replace_subset(&spans, &src),
                _ => None,
            },
        };
        match outcome {
            Some(Replace::Written) => Ok(self.target_subset(name, &None, &spans)),
            // The checks above cover every other outcome of the write, so these are not reached.
            Some(Replace::Illegal | Replace::SizeMismatch) | None => {
                Ok(self.not_ported("assignment to an index: no element index can be formed"))
            }
        }
    }

    /// The array `name` writes to: the copy it was read as, or the array bound to it.
    fn target<'a>(&'a self, name: &str, copied: &'a Option<Array>) -> Option<&'a Array> {
        match copied {
            Some(array) => Some(array),
            None => match self.scope.get(name) {
                Some(Value::Set(Var::Array(array))) => Some(array),
                _ => None,
            },
        }
    }

    /// The subset `spans` of the target of an assignment, as it is now.
    fn target_subset(&self, name: &str, copied: &Option<Array>, spans: &[AxisRange]) -> Value {
        self.target(name, copied)
            .map_or(Value::Failed, |array| subset_value(array, spans))
    }

    /// `name[where(cond)] = value` (C `ID_SET` of `ID_WHERE`, `pp_set_where`, `c/pp.c`). The condition
    /// runs, then the value, then the checks in C's order. The value is the whole array after the write.
    pub(super) fn assign_where(&mut self, name: &str, cond: &Expr, value: &Expr) -> Eval {
        let cond = self.eval(cond)?;
        let value = self.eval(value)?;
        // C `pp_set_where`: a NULL value returns before anything else.
        if value == Value::Failed {
            return Ok(Value::Failed);
        }
        let src = match self.resolve(value) {
            Value::Set(Var::Array(src)) => src,
            Value::Name(_) => return Ok(self.fail("rhs is NULL.\n")),
            Value::Set(_) | Value::Failed => {
                return Ok(self.not_ported("assignment of text or a string into an index"));
            }
        };
        let array = match self.resolve(Value::Name(name.to_string())) {
            Value::Set(Var::Array(array)) => array,
            Value::Set(_) => {
                return Ok(
                    self.not_ported("assignment to an index of text, strings and structures")
                );
            }
            Value::Name(_) | Value::Failed => return Ok(self.fail("lhs does not exist\n")),
        };
        let mask = match self.resolve(cond) {
            Value::Set(Var::Array(mask)) => mask,
            Value::Set(_) => return Ok(self.not_ported("a mask that is not a numeric cube")),
            Value::Name(_) | Value::Failed => return Ok(self.fail("'where' does not exist\n")),
        };
        if src.shape().element_count().is_ok_and(|n| n != 1) {
            for _ in 0..sizes_disagree(array.shape(), mask.shape(), src.shape()) {
                self.message("Sizes don't match\n");
            }
        }
        let mut updated = array;
        if updated.replace_where(&mask, &src).is_none() {
            return Ok(self.not_ported("assignment under a mask of an empty array"));
        }
        if RESERVED.contains(&name) {
            return Ok(self.not_ported(&format!("assigning {name}")));
        }
        self.scope
            .put(name, Value::Set(Var::Array(updated.clone())));
        Ok(Value::Set(Var::Array(updated)))
    }
}

/// The subset `spans` of `array`, as C `pp_range` gives it after an assignment.
fn subset_value(array: &Array, spans: &[AxisRange]) -> Value {
    match extract(array, spans) {
        Some(subset) => Value::Set(Var::Array(subset)),
        None => Value::Failed,
    }
}

/// C `pp_set_where`'s size check, which reports and carries on: on each axis where the target or the
/// mask or the value has size 1, the other two must agree. Returns how many axes disagree.
fn sizes_disagree(target: Shape, mask: Shape, src: Shape) -> usize {
    let sizes = |s: Shape| [s.samples(), s.lines(), s.bands()];
    let (j, k, l) = (sizes(target), sizes(mask), sizes(src));
    let mut count = 0;
    for axis in 0..3 {
        if j[axis] == 1 {
            if k[axis] == 1 || l[axis] == 1 {
                continue;
            }
            if k[axis] != l[axis] {
                count += 1;
            }
        }
        if k[axis] == 1 {
            if j[axis] == 1 || l[axis] == 1 {
                continue;
            }
            if j[axis] != l[axis] {
                count += 1;
            }
        }
        if l[axis] == 1 {
            if j[axis] == 1 || k[axis] == 1 {
                continue;
            }
            if j[axis] != k[axis] {
                count += 1;
            }
        }
    }
    count
}
