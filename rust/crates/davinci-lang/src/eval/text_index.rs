//! Reading and writing an index of a string (C `string_subset` and `set_string`, `c/string.c`) or a
//! text array (C `textarray_subset`, `set_text` and `where_text`, `c/ff_text.c`). The ranges are C's
//! `Range`: `lo` and `hi` count from 1, and 0 means absent. A text takes its columns from the first
//! range and its rows from the second.
//!
//! Where C reads memory it does not own (a source that is not text, one with too few rows, a string
//! read with a negative step) the operation is refused as not ported.

use davinci_core::{AxisRange, TextArray, Var};

/// The value being written.
pub(super) enum Source<'a> {
    Str(&'a [u8]),
    Text(&'a [Vec<u8>]),
    /// A numeric cube. C's `set_text` reads its format code as a row count (the union of `c/parser.h`).
    Array(i64),
    Other,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    /// C's message. The target is left as it was.
    Message(&'static str),
    Unported,
}

const ILLEGAL: Refusal = Refusal::Message("Illegal Range value\n");

fn span(spans: &[AxisRange], axis: usize) -> (i64, i64, i64) {
    spans
        .get(axis)
        .map_or((0, 0, 0), |span| (span.lo, span.hi, span.step))
}

/// A position in `len` bytes, where any larger one means the end.
fn clamp(position: i64, len: usize) -> usize {
    usize::try_from(position).map_or(0, |position| position.min(len))
}

/// `s[lo:hi:step]`. A `hi` that is absent, negative (C compares it unsigned) or past the end is the
/// end. Only the first range counts.
pub(super) fn string_subset(s: &[u8], spans: &[AxisRange]) -> Result<Vec<u8>, Refusal> {
    let (lo, hi, step) = span(spans, 0);
    let len = i64::try_from(s.len()).map_err(|_| Refusal::Unported)?;
    let hi = if hi <= 0 || hi > len { len } else { hi } - 1;
    let lo = if lo == 0 { 1 } else { lo }.saturating_sub(1);
    if lo < 0 || lo >= len || lo > hi {
        return Err(Refusal::Message("Invalid range"));
    }
    // C walks down from `lo` past the start of the string.
    let step = usize::try_from(step).map_err(|_| Refusal::Unported)?.max(1);
    Ok(s[clamp(lo, s.len())..clamp(hi + 1, s.len())]
        .iter()
        .step_by(step)
        .copied()
        .collect())
}

/// One axis of a text index, 0-based and inclusive: the first and last position and the step.
type Bounds = (i64, i64, i64);

/// The columns and rows of `spans` on a text of `rows` rows, as C's `textarray_subset` and
/// `set_text` check them. An absent column `hi` is C's `MAXINT`, an absent row `hi` the last row.
fn text_bounds(spans: &[AxisRange], rows: i64) -> Result<[Bounds; 2], Refusal> {
    let mut bounds = [(0, 0, 0); 2];
    for (axis, bound) in bounds.iter_mut().enumerate() {
        let (lo, hi, step) = span(spans, axis);
        let lo = if lo == 0 { 1 } else { lo }.saturating_sub(1);
        let absent = if axis == 1 { rows } else { i64::from(i32::MAX) };
        let hi = if hi == 0 { absent } else { hi }.saturating_sub(1);
        if hi < lo || lo < 0 || step < 0 {
            return Err(ILLEGAL);
        }
        *bound = (lo, hi, step.max(1));
    }
    Ok(bounds)
}

/// `text[columns, rows]`: each chosen row cut to the columns, and empty if it ends before the first.
/// One row is a string. The step counts rows only.
pub(super) fn text_subset(text: &[Vec<u8>], spans: &[AxisRange]) -> Result<Var, Refusal> {
    let rows = i64::try_from(text.len()).map_err(|_| Refusal::Unported)?;
    let [(left, right, _), (top, bottom, step)] = text_bounds(spans, rows)?;
    if bottom >= rows {
        return Err(Refusal::Message("Illegal range value\n"));
    }
    let step = usize::try_from(step).map_err(|_| Refusal::Unported)?;
    let mut cut: Vec<Vec<u8>> = text[clamp(top, text.len())..clamp(bottom + 1, text.len())]
        .iter()
        .step_by(step)
        .map(|row| {
            let from = clamp(left, row.len());
            row[from..clamp(right.saturating_add(1), row.len())].to_vec()
        })
        .collect();
    Ok(match cut.len() {
        1 => Var::Str(cut.remove(0)),
        _ => Var::Text(TextArray::new(cut)),
    })
}

/// `text[where(mask)] = from`: row `i` becomes `from` where element `i` of the mask is true. The mask
/// must have as many elements on its second physical axis as the text has rows.
pub(super) fn where_text(
    text: &[Vec<u8>],
    mask_rows: usize,
    chosen: impl Fn(usize) -> bool,
    from: &[u8],
) -> Result<Vec<Vec<u8>>, Refusal> {
    if mask_rows != text.len() {
        return Err(Refusal::Message(
            "Target and source need to have the same number of rows",
        ));
    }
    Ok(text
        .iter()
        .enumerate()
        .map(|(i, row)| if chosen(i) { from } else { row }.to_vec())
        .collect())
}

/// `to[lo:hi] = from`: the range is replaced by the source, whatever its length. A `hi` that is
/// absent, negative (C compares it unsigned) or past the end is the end. Only the first range
/// counts, and its step does not.
pub(super) fn set_string(
    to: &[u8],
    spans: &[AxisRange],
    from: &Source<'_>,
) -> Result<Vec<u8>, Refusal> {
    let (lo, hi, _) = span(spans, 0);
    let len = i64::try_from(to.len()).map_err(|_| Refusal::Unported)?;
    let hi = if hi <= 0 || hi > len { len } else { hi } - 1;
    let lo = if lo == 0 { 1 } else { lo }.saturating_sub(1);
    if lo < 0 || lo >= len || lo > hi {
        return Err(Refusal::Message("Invalid range"));
    }
    let Source::Str(from) = from else {
        return Err(Refusal::Message(
            "Hey, what are you trying to do to this little string?!",
        ));
    };
    let (head, tail) = (clamp(lo, to.len()), clamp(hi + 1, to.len()));
    Ok([&to[..head], from, &to[tail..]].concat())
}

/// C `set_text`'s check of a text source: it must have one row, or as many as the rows chosen (`lo /
/// step` binds before the subtraction).
fn check_rows(source: usize, top: i64, bottom: i64, step: i64) -> Result<(), Refusal> {
    let expected = bottom.saturating_sub(top / step).saturating_add(1);
    if source > 1 && i64::try_from(source) != Ok(expected) {
        return Err(Refusal::Message(
            "Can't subset text arrays of different Row sizes",
        ));
    }
    Ok(())
}

/// `to[columns, rows] = from`: in each chosen row the columns are replaced by the source, or by
/// the source's next row. A row that ends before the first column is left alone.
pub(super) fn set_text(
    to: &[Vec<u8>],
    spans: &[AxisRange],
    from: &Source<'_>,
) -> Result<Vec<Vec<u8>>, Refusal> {
    let rows = i64::try_from(to.len()).map_err(|_| Refusal::Unported)?;
    let [(first, last, _), (top, bottom, step)] = text_bounds(spans, rows)?;
    match from {
        Source::Str(_) => {}
        Source::Text(source) => check_rows(source.len(), top, bottom, step)?,
        Source::Array(code) => {
            check_rows(
                usize::try_from(*code).map_err(|_| Refusal::Unported)?,
                top,
                bottom,
                step,
            )?;
            return Err(Refusal::Unported);
        }
        Source::Other => return Err(Refusal::Unported),
    }
    if bottom >= rows {
        return Err(Refusal::Message("Row out of range"));
    }
    let mut result = to.to_vec();
    let step = usize::try_from(step).map_err(|_| Refusal::Unported)?;
    let chosen = result
        .iter_mut()
        .take(clamp(bottom + 1, to.len()))
        .skip(clamp(top, to.len()))
        .step_by(step);
    for (count, row) in chosen.enumerate() {
        let from = match from {
            Source::Str(from) => from,
            Source::Text(source) => source.get(count).ok_or(Refusal::Unported)?.as_slice(),
            Source::Array(_) | Source::Other => return Err(Refusal::Unported),
        };
        let head = clamp(first, row.len());
        if first >= i64::try_from(row.len()).map_err(|_| Refusal::Unported)? && first != 0 {
            continue;
        }
        let tail = clamp(last.saturating_add(1), row.len());
        *row = [&row[..head], from, &row[tail..]].concat();
    }
    Ok(result)
}
