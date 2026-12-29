//! Writing into an index of a string (C `set_string`, `c/string.c`) or a text array (C `set_text`,
//! `c/ff_text.c`). The ranges are C's `Range`: `lo` and `hi` count from 1, and 0 means absent.
//!
//! Where C reads memory it does not own (a source that is not text, or one with too few rows) the
//! write is refused as not ported.

use davinci_core::AxisRange;

/// The value being written.
pub(super) enum Source<'a> {
    Str(&'a [u8]),
    Text(&'a [Vec<u8>]),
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

/// `to[columns, rows] = from`: in each chosen row the columns are replaced by the source, or by
/// the source's next row. A row that ends before the first column is left alone.
pub(super) fn set_text(
    to: &[Vec<u8>],
    spans: &[AxisRange],
    from: &Source<'_>,
) -> Result<Vec<Vec<u8>>, Refusal> {
    let rows = i64::try_from(to.len()).map_err(|_| Refusal::Unported)?;
    let mut bounds = [(0, 0, 0); 2];
    for (axis, bound) in bounds.iter_mut().enumerate() {
        let (lo, hi, step) = span(spans, axis);
        let lo = if lo == 0 { 1 } else { lo }.saturating_sub(1);
        // C's `MAXINT` for the columns.
        let absent = if axis == 1 { rows } else { i64::from(i32::MAX) };
        let hi = if hi == 0 { absent } else { hi }.saturating_sub(1);
        if hi < lo || lo < 0 || step < 0 {
            return Err(ILLEGAL);
        }
        *bound = (lo, hi, step.max(1));
    }
    let [(first, last, _), (top, bottom, step)] = bounds;
    match from {
        Source::Str(_) => {}
        Source::Text(source) => {
            // C's check: `lo / step` binds before the subtraction.
            let expected = bottom.saturating_sub(top / step).saturating_add(1);
            if source.len() > 1 && i64::try_from(source.len()) != Ok(expected) {
                return Err(Refusal::Message(
                    "Can't subset text arrays of different Row sizes",
                ));
            }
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
            Source::Other => return Err(Refusal::Unported),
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
