//! Indexing `x[ranges]` (C `ID_ARRAY`), reached from `evaluate` in `c/p.c`. `pp_range` in `c/pp.c`
//! takes the base and the ranges; `pp_mk_range`, `pp_mk_rstep` and `pp_add_range` build each range,
//! and `extract_array` in `c/array.c` copies the elements (see `davinci_core::extract`).
//!
//! Numeric cubes, strings (`text_index`), text and structures are read. A structure is indexed by
//! position: `varray_subset` in `c/ff_struct.c` (see `davinci_core::Structure::subset`). One picked
//! element is the element itself in C, so a write through it changes the structure; such writes are
//! not ported and are refused. C's order of evaluation and of
//! messages is kept: the base, then each range from left to right, then the subset. A range that
//! fails (a bound of the wrong format) reports its message and gives NULL; a failed range makes the
//! whole index NULL without another message, as C does.

use davinci_core::array::storage_order;
use davinci_core::{Array, AxisRange, Format, Picked, Replace, Shape, TextArray, Var, extract};

use super::member::member_path;
use super::text_index::{
    Refusal, Source, set_string, set_text, string_subset, text_subset, where_text,
};
use super::{Eval, Interp, Quit, Value};
use crate::ast::{BinOp, Expr, Subscript};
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
        // C `pp_range` finds the unset value a parameter was bound to, not a missing symbol.
        if let Value::Name(name) = &base
            && let Some(unset) = self.placeholder(name)
        {
            return Ok(self.fail(format!("Illegal type: {unset}")));
        }
        // A structure has one axis (C `fixup_ranges`).
        if spans.len() != 1 && matches!(self.borrow(&base), Some(Var::Struct(_))) {
            self.message("Too many range values specified.");
            return Ok(self.fail("Illegal range value."));
        }
        let mut element = false;
        // The variable is borrowed: a slice must not copy the whole array, which may be gigabytes.
        let subset = match self.borrow(&base) {
            Some(Var::Array(array)) => extract(array, &spans)
                .map(Var::Array)
                .ok_or(Refusal::Message("Illegal range value.")),
            Some(Var::Str(bytes)) => string_subset(bytes, &spans).map(Var::Str),
            Some(Var::Text(text)) => text_subset(text.rows(), &spans),
            Some(Var::Struct(structure)) => spans
                .first()
                .and_then(|&range| structure.subset(range))
                .map(|picked| match picked {
                    Picked::Element(var) => {
                        element = true;
                        var
                    }
                    Picked::Slice(slice) => Var::Struct(slice),
                })
                .ok_or(Refusal::Message("Illegal range value.")),
            None => {
                return Ok(match self.resolve(base) {
                    Value::Name(name) => self.fail(format!("error: Symbol not found: {name}")),
                    _ => Value::Failed,
                });
            }
        };
        self.element_read = element;
        Ok(match subset {
            Ok(subset) => Value::Set(subset),
            Err(Refusal::Message(message)) => self.fail(message),
            Err(Refusal::Unported) => self.not_ported("this index of a string or text"),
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
    /// `base[ranges] = value` (C `ID_SET` of `ID_ARRAY`, `pp_set_var` with a range, `c/pp.c`). The ranges
    /// run first, then the value, then the write. The value is the subset as it is after the write.
    pub(super) fn assign_index(&mut self, base: &Expr, ranges: &[Subscript], value: &Expr) -> Eval {
        let Some((name, path)) = self.index_target(base)? else {
            // C evaluates the range and the value, and then crashes on the missing element.
            self.spans(ranges)?;
            self.eval(value)?;
            return Ok(Value::Failed);
        };
        let spans = self.spans(ranges)?;
        let value = self.eval(value)?;
        self.store_index(name, &path, spans, value)
    }

    /// `base[ranges] OP= value` (C `ID_INC` and friends of `ID_ARRAY`, `c/p.c`). The base and the
    /// ranges run, then the value, then the base and the ranges again to read the subset. `pp_math`
    /// works on that and the result is stored through the first ranges. A missing member is
    /// reported by both reads and nothing is stored.
    pub(super) fn update_index(
        &mut self,
        base: &Expr,
        ranges: &[Subscript],
        op: BinOp,
        value: &Expr,
    ) -> Eval {
        let target = self.index_target(base)?;
        let spans = self.spans(ranges)?;
        let value = self.eval(value)?;
        let current = self.index(base, ranges)?;
        let Some((name, path)) = target else {
            return Ok(Value::Failed);
        };
        // C stores the result as an element of the structure (`set_varray`), which is not ported.
        if matches!(self.lookup_path(name, &path), Some(Var::Struct(_))) {
            return Ok(self.not_ported("assignment to an index of a structure"));
        }
        let result = self.math(op, current, value);
        self.store_index(name, &path, spans, result)
    }

    /// C `pp_set_var` with a range, once the target, the ranges and the value are known.
    fn store_index(
        &mut self,
        name: &str,
        path: &[&str],
        spans: Option<Vec<AxisRange>>,
        value: Value,
    ) -> Eval {
        // C `pp_set_var`: a NULL value returns before the range is looked at.
        if value == Value::Failed {
            return Ok(Value::Failed);
        }
        // C takes a NULL range as no range and replaces the whole variable (`a[1.5] = 1` makes `a` 1).
        // That is not ported.
        let Some(spans) = spans else {
            // An element has no name, so C's store does nothing and the value is the statement's.
            if !path.is_empty() {
                return Ok(self.resolve(value));
            }
            return Ok(
                self.not_ported("assignment to an index with a range C reads as the whole name")
            );
        };
        if matches!(
            self.lookup_path(name, path),
            Some(Var::Str(_) | Var::Text(_))
        ) {
            return Ok(self.store_text(name, path, &spans, value));
        }
        // A name bound to an array is written in place, so the array is not copied. A name bound to
        // another name is written through a copy, which is stored back on success.
        let copied = match self.lookup_path(name, path) {
            Some(Var::Array(_)) => None,
            Some(_) if !path.is_empty() => {
                return Ok(self.not_ported("assignment to an index of a structure"));
            }
            _ => match self.resolve(Value::Name(name.to_string())) {
                Value::Set(Var::Array(array)) => Some(array),
                Value::Set(_) => {
                    return Ok(self.not_ported("assignment to an index of a structure"));
                }
                // An unset name has no size, so the range check fails on it.
                Value::Name(_) | Value::Failed => return Ok(self.fail("Illegal range value.")),
            },
        };
        let Some(shape) = self
            .target(name, path, &copied)
            .and_then(|array| davinci_core::array::subset_shape(array, &spans))
        else {
            return Ok(self.fail("Illegal range value."));
        };
        let src = match self.resolve(value) {
            Value::Set(Var::Array(src)) => src,
            // An unset value has no size, so C's size check fails on it. Nothing is written, and the
            // subset is still given.
            Value::Name(_) => {
                let subset = self.target_subset(name, path, &copied, &spans);
                self.message("Array sizes don't match");
                return Ok(subset);
            }
            Value::Set(_) | Value::Failed => {
                return Ok(self.not_ported("assignment of text or a string into an array"));
            }
        };
        // C's size check: nothing is written when it fails, so it is made before the write.
        let count = [shape.samples(), shape.lines(), shape.bands()];
        let src_shape = src.shape();
        let src_size = [src_shape.samples(), src_shape.lines(), src_shape.bands()];
        if (0..3).any(|axis| src_size[axis] != 1 && count[axis] != src_size[axis]) {
            let subset = self.target_subset(name, path, &copied, &spans);
            self.message("Array sizes don't match");
            return Ok(subset);
        }
        if path.is_empty() && RESERVED.contains(&name) {
            return Ok(self.not_ported(&format!("assigning {name}")));
        }
        let outcome = match copied {
            Some(mut array) => {
                let outcome = array.replace_subset(&spans, &src);
                if outcome == Some(Replace::Written) {
                    let subset = subset_value(&array, &spans);
                    self.write(name, Var::Array(array));
                    return Ok(subset);
                }
                outcome
            }
            None => match self.lookup_path_mut(name, path) {
                Some(Var::Array(array)) => array.replace_subset(&spans, &src),
                _ => None,
            },
        };
        match outcome {
            Some(Replace::Written) => Ok(self.target_subset(name, path, &None, &spans)),
            // The checks above cover every other outcome of the write, so these are not reached.
            Some(Replace::Illegal | Replace::SizeMismatch) | None => {
                Ok(self.not_ported("assignment to an index: no element index can be formed"))
            }
        }
    }

    /// C `set_string` and `set_text`, which `pp_set_var` calls before it looks at the range. The
    /// value of the statement is the source.
    fn store_text(
        &mut self,
        name: &str,
        path: &[&str],
        spans: &[AxisRange],
        value: Value,
    ) -> Value {
        let value = self.resolve(value);
        let source = match &value {
            Value::Set(Var::Str(bytes)) => Source::Str(bytes),
            Value::Set(Var::Text(text)) => Source::Text(text.rows()),
            Value::Set(_) => Source::NotText,
            _ => Source::Other,
        };
        let written = match self.lookup_path(name, path) {
            Some(Var::Str(to)) => set_string(to, spans, &source).map(Var::Str),
            Some(Var::Text(to)) => {
                set_text(to.rows(), spans, &source).map(|rows| Var::Text(TextArray::new(rows)))
            }
            _ => Err(Refusal::Unported),
        };
        match written {
            Ok(written) => {
                if path.is_empty() && RESERVED.contains(&name) {
                    return self.not_ported(&format!("assigning {name}"));
                }
                if let Some(target) = self.lookup_path_mut(name, path) {
                    *target = written;
                }
                value
            }
            Err(Refusal::Message(message)) => self.fail(message),
            Err(Refusal::Unported) => {
                self.not_ported("this assignment of a value into a string or text")
            }
        }
    }

    /// The variable and element names that an indexed assignment writes. A base that is a member
    /// which is not there is read, to report it as C does, and gives `None`.
    fn index_target<'a>(
        &mut self,
        base: &'a Expr,
    ) -> Result<Option<(&'a str, Vec<&'a str>)>, Quit> {
        let Some((name, path)) = member_path(base) else {
            return Ok(None);
        };
        if !path.is_empty() && self.lookup_path(name, &path).is_none() {
            self.eval(base)?;
            return Ok(None);
        }
        Ok(Some((name, path)))
    }

    /// The array `name` writes to: the copy it was read as, or the array bound to it.
    fn target<'a>(
        &'a self,
        name: &str,
        path: &[&str],
        copied: &'a Option<Array>,
    ) -> Option<&'a Array> {
        match copied {
            Some(array) => Some(array),
            None => match self.lookup_path(name, path) {
                Some(Var::Array(array)) => Some(array),
                _ => None,
            },
        }
    }

    /// The subset `spans` of the target of an assignment, as it is now.
    fn target_subset(
        &self,
        name: &str,
        path: &[&str],
        copied: &Option<Array>,
        spans: &[AxisRange],
    ) -> Value {
        self.target(name, path, copied)
            .map_or(Value::Failed, |array| subset_value(array, spans))
    }

    /// `text[where(mask)] = string` (C `where_text`): writes the rows and yields the string.
    fn store_where_text(
        &mut self,
        name: &str,
        path: &[&str],
        text: &TextArray,
        mask: &Array,
        from: Vec<u8>,
    ) -> Value {
        // C reads `V_SIZE(where)[1]`, and element `i` of the mask's data as an `int`.
        let mask_rows = storage_order(mask.org(), mask.shape())[1].1;
        let data = mask.data();
        let chosen = |i| {
            data.int_at(i)
                .map(|v| v as i32)
                .or_else(|| data.value_at(i).map(|v| v as i32))
                .is_some_and(|v| v != 0)
        };
        let rows = match where_text(text.rows(), mask_rows, chosen, &from) {
            Ok(rows) => rows,
            Err(Refusal::Message(message)) => return self.fail(message),
            Err(Refusal::Unported) => return self.not_ported("this assignment under a mask"),
        };
        if path.is_empty() && RESERVED.contains(&name) {
            return self.not_ported(&format!("assigning {name}"));
        }
        let written = Var::Text(TextArray::new(rows));
        match self.lookup_path_mut(name, path) {
            Some(target) if !path.is_empty() => *target = written,
            _ => self.write(name, written),
        }
        Value::Set(Var::Str(from))
    }

    /// `name[where(cond)] = value` (C `ID_SET` of `ID_WHERE`, `pp_set_where`, `c/pp.c`). The condition
    /// runs, then the value, then the checks in C's order. The value is the whole array after the write.
    pub(super) fn assign_where(&mut self, base: &Expr, cond: &Expr, value: &Expr) -> Eval {
        let Some((name, path)) = self.index_target(base)? else {
            self.eval(cond)?;
            let value = self.eval(value)?;
            // C `pp_set_where` checks the value and then finds no target.
            return Ok(match self.resolve(value) {
                Value::Failed => Value::Failed,
                Value::Name(_) => self.fail("rhs is NULL.\n"),
                Value::Set(_) => self.fail("lhs does not exist\n"),
            });
        };
        let cond = self.eval(cond)?;
        let value = self.eval(value)?;
        // C `pp_set_where`: a NULL value returns before anything else.
        if value == Value::Failed {
            return Ok(Value::Failed);
        }
        let value = self.resolve(value);
        if matches!(value, Value::Name(_)) {
            return Ok(self.fail("rhs is NULL.\n"));
        }
        let current = match self.lookup_path(name, &path) {
            Some(var) => Value::Set(var.clone()),
            None => self.resolve(Value::Name(name.to_string())),
        };
        if !matches!(current, Value::Set(_)) {
            return Ok(self.fail("lhs does not exist\n"));
        }
        let mask = match self.resolve(cond) {
            Value::Set(Var::Array(mask)) => mask,
            Value::Set(_) => return Ok(self.not_ported("a mask that is not a numeric cube")),
            Value::Name(_) | Value::Failed => return Ok(self.fail("'where' does not exist\n")),
        };
        let (array, src) = match (current, value) {
            (Value::Set(Var::Array(array)), Value::Set(Var::Array(src))) => (array, src),
            (Value::Set(Var::Text(text)), Value::Set(Var::Str(from))) => {
                return Ok(self.store_where_text(name, &path, &text, &mask, from));
            }
            (Value::Set(Var::Array(_)), _) => {
                return Ok(self.not_ported("assignment of text or a string into an array"));
            }
            _ => return Ok(self.not_ported("this assignment under a mask")),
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
        if path.is_empty() && RESERVED.contains(&name) {
            return Ok(self.not_ported(&format!("assigning {name}")));
        }
        match self.lookup_path_mut(name, &path) {
            Some(target) if !path.is_empty() => *target = Var::Array(updated.clone()),
            _ => self.write(name, Var::Array(updated.clone())),
        }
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
