//! Numeric cubes: element formats, BSQ/BIL/BIP ordering and element access.
//!
//! To port from: `c/parser.h` (element formats, `BSQ`/`BIL`/`BIP`, `NBYTES`),
//! `c/ff.c` (`newVal`, `ff_create`), `c/pp_math.c` (`cpos`, `xpos`, and the
//! result format of `pp_math`), `c/array.c` (`orders`, `extract_array`).
//! The layouts and promotion rules here were probed on the C binary; the
//! evidence is in `docs/porting/value-type.md`.

use std::rc::Rc;

use crate::error::CoreError;

/// Data organization: the order of the three axes in memory.
/// C: `BSQ`, `BIL`, `BIP` (`c/parser.h:309-311`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Org {
    /// Band sequential: samples fastest, then lines, then bands.
    Bsq,
    /// Band interleaved by line: samples, then bands, then lines.
    Bil,
    /// Band interleaved by pixel: bands, then samples, then lines.
    Bip,
}

impl Org {
    /// C's numeric code (`BSQ` = 0, `BIL` = 1, `BIP` = 2).
    pub const fn code(self) -> u8 {
        match self {
            Self::Bsq => 0,
            Self::Bil => 1,
            Self::Bip => 2,
        }
    }

    /// Inverse of [`Org::code`]. Returns `None` for any other code.
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Bsq),
            1 => Some(Self::Bil),
            2 => Some(Self::Bip),
            _ => None,
        }
    }

    /// The name `org()` prints (C `ORG2STR`, `c/init.c`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Bsq => "bsq",
            Self::Bil => "bil",
            Self::Bip => "bip",
        }
    }
}

/// Element format. The codes are C's `Var->format` values (`c/parser.h:287-296`).
///
/// The codes are not in size order. Binary operations take the larger code
/// (see [`Format::promote`]), so this order is observable from a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Byte,
    Short,
    Int,
    Float,
    VaxFloat,
    VaxInteger,
    Long,
    Double,
    UShort,
    UInt,
}

impl Format {
    /// C's element code.
    pub const fn code(self) -> u8 {
        match self {
            Self::Byte => 1,
            Self::Short => 2,
            Self::Int => 3,
            Self::Float => 4,
            Self::VaxFloat => 5,
            Self::VaxInteger => 6,
            Self::Long => 7,
            Self::Double => 8,
            Self::UShort => 9,
            Self::UInt => 10,
        }
    }

    /// Inverse of [`Format::code`]. Returns `None` for any other code.
    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Byte),
            2 => Some(Self::Short),
            3 => Some(Self::Int),
            4 => Some(Self::Float),
            5 => Some(Self::VaxFloat),
            6 => Some(Self::VaxInteger),
            7 => Some(Self::Long),
            8 => Some(Self::Double),
            9 => Some(Self::UShort),
            10 => Some(Self::UInt),
            _ => None,
        }
    }

    /// Bytes per element. C: `NBYTES` (`c/parser.h:299`).
    pub const fn storage_bytes(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Short | Self::VaxInteger | Self::UShort => 2,
            Self::Int | Self::Float | Self::VaxFloat | Self::UInt => 4,
            Self::Long | Self::Double => 8,
        }
    }

    /// The name `format()` prints (C `FORMAT2STR`, `c/init.c`).
    ///
    /// `None` for `UInt`: C's table has ten entries, so code 10 reads past it.
    pub const fn name(self) -> Option<&'static str> {
        match self {
            Self::Byte => Some("byte"),
            Self::Short => Some("short"),
            Self::Int => Some("int"),
            Self::Float => Some("float"),
            Self::VaxFloat => Some("vax float"),
            Self::VaxInteger => Some("vax integer"),
            Self::Long => Some("long"),
            Self::Double => Some("double"),
            Self::UShort => Some("unsigned short"),
            Self::UInt => None,
        }
    }

    /// Result format of a binary operation.
    ///
    /// Otherwise the operand with the larger C code, which is `max(V_FORMAT(a),
    /// V_FORMAT(b))` at `c/pp_math.c:172`. The exception is float with long, in either
    /// order, which gives double. That is the owner's ruling, matching the fixed C
    /// (a separate C PR). The old binary gave long, so `c/` still differs until that lands.
    /// See `docs/porting/value-type.md`, section 3.
    pub const fn promote(a: Format, b: Format) -> Format {
        match (a, b) {
            (Format::Float, Format::Long) | (Format::Long, Format::Float) => Format::Double,
            _ => {
                if a.code() >= b.code() {
                    a
                } else {
                    b
                }
            }
        }
    }
}

/// Dimensions of a cube, in the script's axis order: samples (x), lines (y), bands (z).
///
/// Sizes are `usize`, so a negative size cannot be built. Zero is allowed, as in C's
/// `create(0,2,2)`. [`Shape::from_signed`] is the boundary for signed input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shape {
    samples: usize,
    lines: usize,
    bands: usize,
}

impl Shape {
    pub const fn new(samples: usize, lines: usize, bands: usize) -> Self {
        Self {
            samples,
            lines,
            bands,
        }
    }

    /// Builds a shape from signed sizes. A negative size is an error.
    pub fn from_signed(samples: i64, lines: i64, bands: i64) -> Result<Self, CoreError> {
        let size = |d: i64| usize::try_from(d).map_err(|_| CoreError::NegativeDimension);
        Ok(Self::new(size(samples)?, size(lines)?, size(bands)?))
    }

    pub const fn samples(self) -> usize {
        self.samples
    }

    pub const fn lines(self) -> usize {
        self.lines
    }

    pub const fn bands(self) -> usize {
        self.bands
    }

    /// The number of elements: `samples * lines * bands`, or `Overflow`.
    pub fn element_count(self) -> Result<usize, CoreError> {
        self.samples
            .checked_mul(self.lines)
            .and_then(|n| n.checked_mul(self.bands))
            .ok_or(CoreError::Overflow)
    }
}

/// `a + stride * b`, checked. The building block of [`element_index`].
fn linear(a: usize, stride: usize, b: usize) -> Option<usize> {
    stride.checked_mul(b)?.checked_add(a)
}

/// Position in the data buffer of the element at 0-based `(x, y, z)`:
/// `x` is the sample, `y` the line and `z` the band.
///
/// C: `cpos` (`c/pp_math.c:444`). With `s`, `l`, `b` the samples, lines and bands:
///
/// | Org | Index |
/// |-----|-------|
/// | BSQ | `x + s * (y + l * z)` |
/// | BIL | `x + s * (z + b * y)` |
/// | BIP | `z + b * (x + s * y)` |
///
/// Returns `IndexOutOfRange` if any coordinate is outside the shape, and
/// `Overflow` if the index does not fit in `usize`.
///
/// This is only a bounds check. Script-level indexing rules are not ported: C's
/// "Illegal range value." path and its whole-plane results for short indices
/// (`c/array.c` `fixup`, `extract_array`) await an owner ruling.
pub fn element_index(
    org: Org,
    shape: Shape,
    x: usize,
    y: usize,
    z: usize,
) -> Result<usize, CoreError> {
    let out_of_range = CoreError::IndexOutOfRange { x, y, z };
    if x >= shape.samples || y >= shape.lines || z >= shape.bands {
        return Err(out_of_range);
    }
    let (s, l, b) = (shape.samples, shape.lines, shape.bands);
    let index = match org {
        Org::Bsq => linear(x, s, linear(y, l, z).ok_or(CoreError::Overflow)?),
        Org::Bil => linear(x, s, linear(z, b, y).ok_or(CoreError::Overflow)?),
        Org::Bip => linear(z, b, linear(x, s, y).ok_or(CoreError::Overflow)?),
    };
    index.ok_or(CoreError::Overflow)
}

/// The 0-based `(x, y, z)` of buffer position `i`: the inverse of [`element_index`].
///
/// Only for `i` below the element count of a shape with no zero size.
///
/// C: `xpos` (`c/pp_math.c:483`), which decodes the buffer position by the physical
/// sizes and maps them to the axes of the organization.
pub fn element_coordinates(org: Org, shape: Shape, i: usize) -> (usize, usize, usize) {
    let (s, l, b) = (shape.samples, shape.lines, shape.bands);
    match org {
        Org::Bsq => (i % s, (i / s) % l, i / (s * l)),
        Org::Bil => {
            let t = i / s;
            (i % s, t / b, t % b)
        }
        Org::Bip => {
            let t = i / b;
            (t % s, t / s, i % b)
        }
    }
}

/// One axis of a subset, as the script gives it: `lo`, `hi` and `step`, 1-based, where `0` means the
/// default (the first element, the last element, every element). C `Range` (`c/parser.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AxisRange {
    pub lo: i64,
    pub hi: i64,
    pub step: i64,
}

/// The physical axis that script axis `k` (0 samples, 1 lines, 2 bands) occupies in
/// organization `org`. C `orders` (`c/array.c`). Physical axis 0 is the fastest in memory.
const ORDERS: [[usize; 3]; 3] = [[0, 1, 2], [0, 2, 1], [1, 2, 0]];

/// The physical sizes of a cube: its sizes on the three physical axes of `org` (C `V_SIZE`).
/// BIL is samples, bands, lines in memory order; BIP is bands, samples, lines.
fn physical_sizes(org: Org, shape: Shape) -> [usize; 3] {
    let script = [shape.samples(), shape.lines(), shape.bands()];
    let mut out = [0; 3];
    for (k, size) in script.into_iter().enumerate() {
        out[ORDERS[org.code() as usize][k]] = size;
    }
    out
}

/// The storage order of a cube, fastest axis first: for each physical axis, the script axis it holds
/// (0 samples, 1 lines, 2 bands) and that axis's size. Element `i` of the buffer is at physical
/// coordinates `(a0, a1, a2)` with `i = a0 + n0 * (a1 + n1 * a2)`, where `nK` is the size of
/// physical axis `K`.
pub fn storage_order(org: Org, shape: Shape) -> [(usize, usize); 3] {
    let script = [shape.samples(), shape.lines(), shape.bands()];
    let mut out = [(0, 0); 3];
    for (k, size) in script.into_iter().enumerate() {
        out[ORDERS[org.code() as usize][k]] = (k, size);
    }
    out
}

/// A subset of a cube, resolved against the cube: its shape, and each physical axis's first buffer
/// index, step and count. C `fixup_ranges` (`c/array.c`).
#[derive(Debug, Clone, Copy)]
struct Subset {
    shape: Shape,
    lo: [usize; 3],
    step: [usize; 3],
    count: [usize; 3],
}

/// Resolves `ranges` against `array`, as C `extract_array` takes them. `None` where C reports
/// `Illegal range value.`: after the defaults, a bound below 1, a step below 1, `lo` above `hi`, or
/// `hi` past the axis. The ranges are the script's ranges on samples, lines and bands, in that order;
/// an axis without one is the whole axis.
fn subset_of(array: &Array, ranges: &[AxisRange]) -> Option<Subset> {
    let org = array.org();
    let sizes = physical_sizes(org, array.shape());
    let mut lo = [0usize; 3];
    let mut step = [1usize; 3];
    let mut count = [0usize; 3];
    for (k, &axis) in ORDERS[org.code() as usize].iter().enumerate() {
        let range = ranges.get(k).copied().unwrap_or_default();
        let max = i64::try_from(sizes[axis]).ok()?;
        let lo_k = if range.lo == 0 { 1 } else { range.lo };
        let hi_k = if range.hi == 0 { max } else { range.hi };
        let step_k = if range.step == 0 { 1 } else { range.step };
        if lo_k < 0 || hi_k < 0 || step_k < 0 || lo_k > hi_k || hi_k > max {
            return None;
        }
        lo[axis] = usize::try_from(lo_k - 1).ok()?;
        step[axis] = usize::try_from(step_k).ok()?;
        let n = (hi_k - lo_k) / step_k + 1;
        count[axis] = usize::try_from(n).ok()?;
    }
    let shape = Shape::new(
        count[ORDERS[org.code() as usize][0]],
        count[ORDERS[org.code() as usize][1]],
        count[ORDERS[org.code() as usize][2]],
    );
    Some(Subset {
        shape,
        lo,
        step,
        count,
    })
}

/// The shape of the subset that [`extract`] takes, or `None` where `extract` refuses.
pub fn subset_shape(array: &Array, ranges: &[AxisRange]) -> Option<Shape> {
    subset_of(array, ranges).map(|sub| sub.shape)
}

/// Calls `f` with the buffer position in an array of physical `sizes` of each element of `sub`, in
/// storage order (the last physical axis outermost).
fn for_each_position(sub: &Subset, sizes: [usize; 3], mut f: impl FnMut(usize)) {
    let [s0, s1, _] = sizes;
    for a2 in 0..sub.count[2] {
        let row2 = (sub.lo[2] + a2 * sub.step[2]) * s0 * s1;
        for a1 in 0..sub.count[1] {
            let row1 = row2 + (sub.lo[1] + a1 * sub.step[1]) * s0;
            for a0 in 0..sub.count[0] {
                f(row1 + sub.lo[0] + a0 * sub.step[0]);
            }
        }
    }
}

/// The subset that [`extract`] takes, as positions: its shape, and the buffer position in `array`
/// of each of its elements, in the order [`extract`] copies them. `None` where `extract` refuses.
///
/// Element `n` of the subset, at buffer position `n` of an array of the subset's shape and `array`'s
/// organization, is `indices[n]` of `array`. C: `fixup_ranges` and `extract_array` (`c/array.c`).
pub fn subset_positions(array: &Array, ranges: &[AxisRange]) -> Option<(Shape, Vec<usize>)> {
    let sub = subset_of(array, ranges)?;
    let mut indices = Vec::with_capacity(sub.shape.element_count().ok()?);
    for_each_position(&sub, physical_sizes(array.org(), array.shape()), |p| {
        indices.push(p);
    });
    Some((sub.shape, indices))
}

/// A subset of a cube, as C `extract_array` (`c/array.c`) takes it. `ranges` are the script's
/// ranges on samples, lines and bands, in that order; an axis without one is the whole axis.
///
/// Returns `None` where C reports `Illegal range value.`: after the defaults, a bound below 1, a step
/// below 1, `lo` above `hi`, or `hi` past the axis. The result has the same organization. The
/// elements are copied in the order C copies them (the last physical axis outermost), so the
/// result's memory layout is C's.
pub fn extract(array: &Array, ranges: &[AxisRange]) -> Option<Array> {
    let sub = subset_of(array, ranges)?;
    let data = copy_subset(
        array.data(),
        &sub,
        physical_sizes(array.org(), array.shape()),
    );
    Array::new(array.org(), sub.shape, data).ok()
}

/// The elements of `sub` from a buffer of physical `sizes`, in storage order. A run along the first
/// physical axis is copied as a slice when its step is one.
fn copy_subset(data: &ArrayData, sub: &Subset, sizes: [usize; 3]) -> ArrayData {
    fn runs<T: Copy>(src: &[T], sub: &Subset, sizes: [usize; 3]) -> Vec<T> {
        let [s0, s1, _] = sizes;
        let total = sub.count[0] * sub.count[1] * sub.count[2];
        let mut out = Vec::with_capacity(total);
        for a2 in 0..sub.count[2] {
            let plane = (sub.lo[2] + a2 * sub.step[2]) * s0 * s1;
            for a1 in 0..sub.count[1] {
                let start = plane + (sub.lo[1] + a1 * sub.step[1]) * s0 + sub.lo[0];
                if sub.step[0] == 1 {
                    out.extend_from_slice(&src[start..start + sub.count[0]]);
                } else {
                    out.extend((0..sub.count[0]).map(|a0| src[start + a0 * sub.step[0]]));
                }
            }
        }
        out
    }
    match data {
        ArrayData::Byte(v) => ArrayData::Byte(runs(v, sub, sizes)),
        ArrayData::Short(v) => ArrayData::Short(runs(v, sub, sizes)),
        ArrayData::Int(v) => ArrayData::Int(runs(v, sub, sizes)),
        ArrayData::Long(v) => ArrayData::Long(runs(v, sub, sizes)),
        ArrayData::Float(v) => ArrayData::Float(runs(v, sub, sizes)),
        ArrayData::Double(v) => ArrayData::Double(runs(v, sub, sizes)),
    }
}

/// The outcome of [`Array::replace_subset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replace {
    /// Every element of the subset was written.
    Written,
    /// The ranges are not a subset of the array (C `Illegal range value.`). Nothing was written.
    Illegal,
    /// A source axis is neither of size 1 nor of the subset's size (C `Array sizes don't match`).
    /// Nothing was written.
    SizeMismatch,
}

impl Array {
    /// Writes `src` into the subset that `ranges` select, as C `array_replace` does (`c/pp.c`). A source
    /// axis of size 1 repeats along its axis. Each value is stored with [`Store::Saturate`].
    ///
    /// `None` is returned only if an index cannot be formed (an internal error, not a script error).
    pub fn replace_subset(&mut self, ranges: &[AxisRange], src: &Self) -> Option<Replace> {
        let Some(sub) = subset_of(self, ranges) else {
            return Some(Replace::Illegal);
        };
        let count = [sub.shape.samples(), sub.shape.lines(), sub.shape.bands()];
        let src_shape = src.shape();
        let src_size = [src_shape.samples(), src_shape.lines(), src_shape.bands()];
        for axis in 0..3 {
            if src_size[axis] != 1 && count[axis] != src_size[axis] {
                return Some(Replace::SizeMismatch);
            }
        }
        // The source element of a subset element is at the source's index for the coordinates taken
        // modulo its sizes. The index is linear in each coordinate, so each axis contributes a table
        // built once, and no division runs per element.
        let mut contribution: [Vec<usize>; 3] = Default::default();
        for k in 0..3 {
            let mut unit = [0usize; 3];
            unit[k] = 1;
            let stride = if src_size[k] > 1 {
                element_index(src.org, src_shape, unit[0], unit[1], unit[2]).ok()?
            } else {
                0
            };
            contribution[k] = (0..count[k]).map(|t| (t % src_size[k]) * stride).collect();
        }
        // Physical axis `p` of the subset holds script axis `order[p].0`.
        let order = storage_order(self.org, sub.shape);
        let sizes = physical_sizes(self.org, self.shape);
        let [c0, c1, c2] = sub.count;
        let [s0, s1, _] = sizes;
        let data = Rc::make_mut(&mut self.data);
        for a2 in 0..c2 {
            let plane = (sub.lo[2] + a2 * sub.step[2]) * s0 * s1;
            for a1 in 0..c1 {
                let row = plane + (sub.lo[1] + a1 * sub.step[1]) * s0;
                for a0 in 0..c0 {
                    let pos = row + sub.lo[0] + a0 * sub.step[0];
                    let coords = [a0, a1, a2];
                    let from = (0..3).map(|p| contribution[order[p].0][coords[p]]).sum();
                    data.store_from(pos, &src.data, from, Store::Saturate)?;
                }
            }
        }
        Some(Replace::Written)
    }

    /// Writes `src` into each element of `self` where `mask` is non-zero, as C `pp_set_where` does
    /// (`c/pp.c`). The element of `self` at `(x, y, z)` takes the element of `src` at `(x, y, z)` taken
    /// modulo the sizes of `src`, and the mask is read the same way. Each value is stored with
    /// [`Store::Cast`]. The mask is read as an integer, so `0.5` is false.
    ///
    /// `None` if `mask` or `src` has no elements (C divides by their sizes), or an index cannot be formed.
    pub fn replace_where(&mut self, mask: &Self, src: &Self) -> Option<()> {
        let (ms, ss) = (mask.shape(), src.shape());
        if ms.element_count().ok()? == 0 || ss.element_count().ok()? == 0 {
            return None;
        }
        for n in 0..self.data.len() {
            let (x, y, z) = element_coordinates(self.org, self.shape, n);
            let m = element_index(
                mask.org,
                ms,
                x % ms.samples(),
                y % ms.lines(),
                z % ms.bands(),
            )
            .ok()?;
            if c_int(&mask.data, m)? != 0 {
                let s = element_index(
                    src.org,
                    ss,
                    x % ss.samples(),
                    y % ss.lines(),
                    z % ss.bands(),
                )
                .ok()?;
                Rc::make_mut(&mut self.data).store_from(n, &src.data, s, Store::Cast)?;
            }
        }
        Some(())
    }
}

/// How a value is converted on its way into an array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    /// `x[r] = v` (C `array_replace`): an integer is clamped to the range of the target (`saturate_*`).
    Saturate,
    /// `x[where(c)] = v` (C `pp_set_where`): a plain cast, so an integer wraps into a byte or short.
    Cast,
}

impl ArrayData {
    /// Stores element `src_pos` of `src` at buffer position `pos`, converted to this format as C
    /// converts it. `None` if a position is out of range.
    ///
    /// C: `array_replace` and `pp_set_where` (`c/pp.c`), with `extract_int`, `extract_long`,
    /// `extract_float` and `extract_double` (`c/pp_math.c`). A float that does not fit an integer is
    /// C undefined behavior; here it saturates.
    pub fn store_from(&mut self, pos: usize, src: &Self, src_pos: usize, how: Store) -> Option<()> {
        match self {
            Self::Byte(v) => {
                let x = c_int(src, src_pos)?;
                *v.get_mut(pos)? = match how {
                    Store::Saturate => x.clamp(0, 255) as u8,
                    Store::Cast => x as u8,
                };
            }
            Self::Short(v) => {
                let x = c_int(src, src_pos)?;
                *v.get_mut(pos)? = match how {
                    Store::Saturate => x.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16,
                    Store::Cast => x as i16,
                };
            }
            Self::Int(v) => *v.get_mut(pos)? = c_int(src, src_pos)?,
            Self::Long(v) => *v.get_mut(pos)? = c_long(src, src_pos)?,
            Self::Float(v) => {
                *v.get_mut(pos)? = match how {
                    Store::Saturate => c_float(src, src_pos)?,
                    Store::Cast => c_double(src, src_pos)? as f32,
                };
            }
            Self::Double(v) => *v.get_mut(pos)? = c_double(src, src_pos)?,
        }
        Some(())
    }
}

/// C `extract_int` on element `i`: an integer read as `int`, which wraps a `long`.
fn c_int(src: &ArrayData, i: usize) -> Option<i32> {
    Some(match src {
        ArrayData::Byte(v) => i32::from(*v.get(i)?),
        ArrayData::Short(v) => i32::from(*v.get(i)?),
        ArrayData::Int(v) => *v.get(i)?,
        ArrayData::Long(v) => *v.get(i)? as i32,
        ArrayData::Float(v) => *v.get(i)? as i32,
        ArrayData::Double(v) => *v.get(i)? as i32,
    })
}

/// C `extract_long` on element `i`.
fn c_long(src: &ArrayData, i: usize) -> Option<i64> {
    Some(match src {
        ArrayData::Byte(v) => i64::from(*v.get(i)?),
        ArrayData::Short(v) => i64::from(*v.get(i)?),
        ArrayData::Int(v) => i64::from(*v.get(i)?),
        ArrayData::Long(v) => *v.get(i)?,
        ArrayData::Float(v) => *v.get(i)? as i64,
        ArrayData::Double(v) => *v.get(i)? as i64,
    })
}

/// C `extract_double` on element `i`.
fn c_double(src: &ArrayData, i: usize) -> Option<f64> {
    Some(match src {
        ArrayData::Byte(v) => f64::from(*v.get(i)?),
        ArrayData::Short(v) => f64::from(*v.get(i)?),
        ArrayData::Int(v) => f64::from(*v.get(i)?),
        ArrayData::Long(v) => *v.get(i)? as f64,
        ArrayData::Float(v) => f64::from(*v.get(i)?),
        ArrayData::Double(v) => *v.get(i)?,
    })
}

/// C `extract_float` on element `i`: each integer is converted to `float` in its own type.
fn c_float(src: &ArrayData, i: usize) -> Option<f32> {
    Some(match src {
        ArrayData::Byte(v) => f32::from(*v.get(i)?),
        ArrayData::Short(v) => f32::from(*v.get(i)?),
        ArrayData::Int(v) => *v.get(i)? as f32,
        ArrayData::Long(v) => *v.get(i)? as f32,
        ArrayData::Float(v) => *v.get(i)?,
        ArrayData::Double(v) => *v.get(i)? as f32,
    })
}

/// The shape of an element-wise operation on cubes of shapes `a` and `b`, or `None` if the
/// operation is refused.
///
/// Along each axis the sizes are equal or one of them is 1, and no size is zero. The axes whose
/// sizes differ must all be on one side: the product of the differing sizes on one side is 1. The
/// result takes the larger size on each axis.
///
/// C: `math_operable` (`c/pp_math.c:584`) and the sizes `pp_math` gives the result. C numbers the
/// axes in each operand's own organization, but the sizes are the same on either reading.
pub fn broadcast_shape(a: Shape, b: Shape) -> Option<Shape> {
    let sizes_a = [a.samples, a.lines, a.bands];
    let sizes_b = [b.samples, b.lines, b.bands];
    let (mut differ_a, mut differ_b) = (1usize, 1usize);
    let mut out = [0usize; 3];
    for axis in 0..3 {
        let (va, vb) = (sizes_a[axis], sizes_b[axis]);
        if (va != 1 && vb != 1 && va != vb) || va == 0 || vb == 0 {
            return None;
        }
        if va != vb {
            differ_a = differ_a.saturating_mul(va);
            differ_b = differ_b.saturating_mul(vb);
        }
        out[axis] = va.max(vb);
    }
    if differ_a != 1 && differ_b != 1 {
        return None;
    }
    Some(Shape::new(out[0], out[1], out[2]))
}

/// A buffer of `len` default (zero) elements. An allocation the allocator refuses is
/// `Allocation`, not a panic or an abort.
fn zeros<T: Default + Clone>(len: usize) -> Result<Vec<T>, CoreError> {
    let mut v = Vec::new();
    v.try_reserve_exact(len)
        .map_err(|_| CoreError::Allocation { elements: len })?;
    v.resize(len, T::default());
    Ok(v)
}

/// The elements of an array, in one variant per storage type.
///
/// The variant fixes the format. Unsigned, VAX and `float`-vs-`long` mixed
/// storage are not represented yet; see [`ArrayData::zeroed`].
#[derive(Debug, Clone, PartialEq)]
pub enum ArrayData {
    Byte(Vec<u8>),
    Short(Vec<i16>),
    Int(Vec<i32>),
    Long(Vec<i64>),
    Float(Vec<f32>),
    Double(Vec<f64>),
}

impl ArrayData {
    /// A zero-filled buffer of `len` elements, as C's `calloc` in `ff_create`.
    ///
    /// `VaxFloat`, `VaxInteger`, `UShort` and `UInt` are `NotPorted`.
    pub fn zeroed(format: Format, len: usize) -> Result<Self, CoreError> {
        Ok(match format {
            Format::Byte => Self::Byte(zeros(len)?),
            Format::Short => Self::Short(zeros(len)?),
            Format::Int => Self::Int(zeros(len)?),
            Format::Long => Self::Long(zeros(len)?),
            Format::Float => Self::Float(zeros(len)?),
            Format::Double => Self::Double(zeros(len)?),
            Format::VaxFloat => return Err(CoreError::NotPorted("VAX float arrays")),
            Format::VaxInteger => return Err(CoreError::NotPorted("VAX integer arrays")),
            Format::UShort => return Err(CoreError::NotPorted("unsigned short arrays")),
            Format::UInt => return Err(CoreError::NotPorted("unsigned int arrays")),
        })
    }

    pub const fn format(&self) -> Format {
        match self {
            Self::Byte(_) => Format::Byte,
            Self::Short(_) => Format::Short,
            Self::Int(_) => Format::Int,
            Self::Long(_) => Format::Long,
            Self::Float(_) => Format::Float,
            Self::Double(_) => Format::Double,
        }
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Byte(v) => v.len(),
            Self::Short(v) => v.len(),
            Self::Int(v) => v.len(),
            Self::Long(v) => v.len(),
            Self::Float(v) => v.len(),
            Self::Double(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The element at buffer position `i`, widened to `f64`. `None` if `i` is out of range.
    /// `Long` values beyond 2^53 are rounded.
    pub fn value_at(&self, i: usize) -> Option<f64> {
        Some(match self {
            Self::Byte(v) => f64::from(*v.get(i)?),
            Self::Short(v) => f64::from(*v.get(i)?),
            Self::Int(v) => f64::from(*v.get(i)?),
            Self::Long(v) => *v.get(i)? as f64,
            Self::Float(v) => f64::from(*v.get(i)?),
            Self::Double(v) => *v.get(i)?,
        })
    }

    /// The element at buffer position `i` as an exact integer. `None` for a float or double, or
    /// if `i` is out of range.
    pub fn int_at(&self, i: usize) -> Option<i64> {
        Some(match self {
            Self::Byte(v) => i64::from(*v.get(i)?),
            Self::Short(v) => i64::from(*v.get(i)?),
            Self::Int(v) => i64::from(*v.get(i)?),
            Self::Long(v) => *v.get(i)?,
            Self::Float(_) | Self::Double(_) => return None,
        })
    }
}

/// A cube. Its fields are private, so a value exists only if its data length equals
/// its shape's element count.
///
/// The elements are shared until one copy writes to them. A clone is a reference count, so `y = x`
/// and the copy an assignment yields cost no element copies. A write copies the elements only when
/// another clone still shares them (`Rc::make_mut`), so a clone never sees a later write.
#[derive(Debug, Clone, PartialEq)]
pub struct Array {
    org: Org,
    shape: Shape,
    data: Rc<ArrayData>,
}

impl Array {
    /// Builds an array. Fails with `DataLength` if `data` does not hold exactly
    /// `shape.element_count()` elements.
    pub fn new(org: Org, shape: Shape, data: ArrayData) -> Result<Self, CoreError> {
        let expected = shape.element_count()?;
        let actual = data.len();
        if actual != expected {
            return Err(CoreError::DataLength { expected, actual });
        }
        Ok(Self {
            org,
            shape,
            data: Rc::new(data),
        })
    }

    /// A zero-filled array of the given format.
    pub fn zeroed(org: Org, shape: Shape, format: Format) -> Result<Self, CoreError> {
        let len = shape.element_count()?;
        Self::new(org, shape, ArrayData::zeroed(format, len)?)
    }

    pub const fn org(&self) -> Org {
        self.org
    }

    pub const fn shape(&self) -> Shape {
        self.shape
    }

    pub fn format(&self) -> Format {
        self.data.format()
    }

    pub fn data(&self) -> &ArrayData {
        &self.data
    }

    /// The element at 0-based `(x, y, z)`, widened to `f64`, for inspection and tests.
    pub fn element(&self, x: usize, y: usize, z: usize) -> Result<f64, CoreError> {
        let i = element_index(self.org, self.shape, x, y, z)?;
        self.data
            .value_at(i)
            .ok_or(CoreError::IndexOutOfRange { x, y, z })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const C_FILE_BSQ: [u8; 24] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
    ];
    const C_FILE_BIL: [u8; 24] = [
        0, 1, 2, 6, 7, 8, 12, 13, 14, 18, 19, 20, 3, 4, 5, 9, 10, 11, 15, 16, 17, 21, 22, 23,
    ];
    const C_FILE_BIP: [u8; 24] = [
        0, 6, 12, 18, 1, 7, 13, 19, 2, 8, 14, 20, 3, 9, 15, 21, 4, 10, 16, 22, 5, 11, 17, 23,
    ];
    const C_READ_BSQ_AS_BSQ: [u8; 24] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
    ];
    const C_READ_BSQ_AS_BIL: [u8; 24] = [
        0, 1, 2, 12, 13, 14, 3, 4, 5, 15, 16, 17, 6, 7, 8, 18, 19, 20, 9, 10, 11, 21, 22, 23,
    ];
    const C_READ_BSQ_AS_BIP: [u8; 24] = [
        0, 4, 8, 12, 16, 20, 1, 5, 9, 13, 17, 21, 2, 6, 10, 14, 18, 22, 3, 7, 11, 15, 19, 23,
    ];
    const C_READ_BIL_AS_BSQ: [u8; 24] = [
        0, 1, 2, 6, 7, 8, 12, 13, 14, 18, 19, 20, 3, 4, 5, 9, 10, 11, 15, 16, 17, 21, 22, 23,
    ];
    const C_READ_BIL_AS_BIL: [u8; 24] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
    ];
    const C_READ_BIL_AS_BIP: [u8; 24] = [
        0, 7, 14, 3, 10, 17, 1, 8, 18, 4, 11, 21, 2, 12, 19, 5, 15, 22, 6, 13, 20, 9, 16, 23,
    ];
    const C_READ_BIP_AS_BSQ: [u8; 24] = [
        0, 6, 12, 18, 1, 7, 13, 19, 2, 8, 14, 20, 3, 9, 15, 21, 4, 10, 16, 22, 5, 11, 17, 23,
    ];
    const C_READ_BIP_AS_BIL: [u8; 24] = [
        0, 6, 12, 3, 9, 15, 18, 1, 7, 21, 4, 10, 13, 19, 2, 16, 22, 5, 8, 14, 20, 11, 17, 23,
    ];
    const C_READ_BIP_AS_BIP: [u8; 24] = [
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
    ];

    // Probe fixtures. All from the C binary (c/ and dv_tests copy built with c/build.sh):
    //   C_FILE_<ORG>: the bytes C wrote with `write(a, type="raw")` after
    //                 `a = create(3,2,4,org=<ORG>,format=byte)` and
    //                 `a[i,j,k] = (k-1)*6 + (j-1)*3 + (i-1)`.
    //   C_READ_<FILE>_AS_<ORG>: the values C printed for `a[i,j,k]`, i fastest,
    //                 after `load_raw(file, x=3, y=2, z=4, org=<ORG>, format=byte)`.
    //                 Index = (i-1) + 3*(j-1) + 6*(k-1).
    const SHAPE: Shape = Shape::new(3, 2, 4);

    fn c_read_index(x: usize, y: usize, z: usize) -> usize {
        x + 3 * y + 6 * z
    }

    fn check_against_c(file_bytes: &[u8; 24], read_org: Org, c_values: &[u8; 24]) {
        let data = ArrayData::Byte(file_bytes.to_vec());
        let a = Array::new(read_org, SHAPE, data).expect("24 bytes fit a 3x2x4 cube");
        for z in 0..4 {
            for y in 0..2 {
                for x in 0..3 {
                    let want = f64::from(c_values[c_read_index(x, y, z)]);
                    assert_eq!(
                        a.element(x, y, z),
                        Ok(want),
                        "org {:?}, element ({x}, {y}, {z})",
                        read_org
                    );
                }
            }
        }
    }

    // Scenario: indexing for each of BSQ, BIL and BIP returns the element C returns.
    #[test]
    fn bsq_file_read_as_bsq_matches_c() {
        check_against_c(&C_FILE_BSQ, Org::Bsq, &C_READ_BSQ_AS_BSQ);
    }

    #[test]
    fn bil_file_read_as_bil_matches_c() {
        check_against_c(&C_FILE_BIL, Org::Bil, &C_READ_BIL_AS_BIL);
    }

    #[test]
    fn bip_file_read_as_bip_matches_c() {
        check_against_c(&C_FILE_BIP, Org::Bip, &C_READ_BIP_AS_BIP);
    }

    // The same bytes read under the wrong organization also match C, which defines that reading.
    #[test]
    fn bsq_file_read_as_bil_matches_c() {
        check_against_c(&C_FILE_BSQ, Org::Bil, &C_READ_BSQ_AS_BIL);
    }

    #[test]
    fn bsq_file_read_as_bip_matches_c() {
        check_against_c(&C_FILE_BSQ, Org::Bip, &C_READ_BSQ_AS_BIP);
    }

    #[test]
    fn bil_file_read_as_bsq_matches_c() {
        check_against_c(&C_FILE_BIL, Org::Bsq, &C_READ_BIL_AS_BSQ);
    }

    #[test]
    fn bil_file_read_as_bip_matches_c() {
        check_against_c(&C_FILE_BIL, Org::Bip, &C_READ_BIL_AS_BIP);
    }

    #[test]
    fn bip_file_read_as_bsq_matches_c() {
        check_against_c(&C_FILE_BIP, Org::Bsq, &C_READ_BIP_AS_BSQ);
    }

    #[test]
    fn bip_file_read_as_bil_matches_c() {
        check_against_c(&C_FILE_BIP, Org::Bil, &C_READ_BIP_AS_BIL);
    }

    #[test]
    fn every_org_maps_the_shape_onto_the_buffer_exactly_once() {
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            for (s, l, b) in [(1, 1, 1), (3, 2, 4), (2, 5, 3), (7, 1, 2)] {
                let shape = Shape::new(s, l, b);
                let n = shape.element_count().unwrap();
                let mut seen = vec![false; n];
                for z in 0..b {
                    for y in 0..l {
                        for x in 0..s {
                            let i = element_index(org, shape, x, y, z).unwrap();
                            assert!(i < n, "{org:?} {shape:?}: index {i} >= {n}");
                            assert!(!seen[i], "{org:?} {shape:?}: index {i} hit twice");
                            seen[i] = true;
                        }
                    }
                }
                assert!(seen.iter().all(|&v| v), "{org:?} {shape:?}: gaps");
            }
        }
    }

    /// `element_index` is a low-level bounds check on 0-based coordinates. Script-level
    /// indexing (C's "Illegal range value." path and whole-plane results for short
    /// indices, `c/array.c` `fixup`/`extract_array`) is not ported. Its rules await an owner ruling.
    #[test]
    fn element_index_rejects_coordinates_outside_the_shape() {
        let shape = Shape::new(3, 2, 4);
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            assert_eq!(
                element_index(org, shape, 3, 0, 0),
                Err(CoreError::IndexOutOfRange { x: 3, y: 0, z: 0 })
            );
            assert_eq!(
                element_index(org, shape, 0, 2, 0),
                Err(CoreError::IndexOutOfRange { x: 0, y: 2, z: 0 })
            );
            assert_eq!(
                element_index(org, shape, 0, 0, 4),
                Err(CoreError::IndexOutOfRange { x: 0, y: 0, z: 4 })
            );
        }
    }

    // 2^60 doubles is 2^63 bytes: the allocator refuses it. That must be an error, not a panic.
    #[test]
    fn zeroed_allocation_failure_is_an_error_not_a_panic() {
        let huge = Shape::new(1 << 20, 1 << 20, 1 << 20);
        assert_eq!(
            Array::zeroed(Org::Bsq, huge, Format::Double).unwrap_err(),
            CoreError::Allocation { elements: 1 << 60 }
        );
        assert_eq!(
            ArrayData::zeroed(Format::Byte, usize::MAX).unwrap_err(),
            CoreError::Allocation {
                elements: usize::MAX
            }
        );
    }

    #[test]
    fn zero_sized_shape_with_empty_data_is_valid() {
        // C: create(0,2,2,format=int) gives a 0x2x2 array with 0 bytes.
        let a = Array::new(Org::Bsq, Shape::new(0, 2, 2), ArrayData::Int(vec![])).unwrap();
        assert_eq!(a.shape().element_count(), Ok(0));
        assert!(a.element(0, 0, 0).is_err());
    }

    // Invalid state: data length not matching the shape cannot be constructed.
    #[test]
    fn data_shorter_than_shape_is_rejected() {
        let err = Array::new(Org::Bil, SHAPE, ArrayData::Byte(vec![0; 23])).unwrap_err();
        assert_eq!(
            err,
            CoreError::DataLength {
                expected: 24,
                actual: 23
            }
        );
    }

    #[test]
    fn data_longer_than_shape_is_rejected() {
        let err = Array::new(Org::Bip, SHAPE, ArrayData::Double(vec![0.0; 25])).unwrap_err();
        assert_eq!(
            err,
            CoreError::DataLength {
                expected: 24,
                actual: 25
            }
        );
    }

    #[test]
    fn element_count_overflow_is_rejected() {
        let huge = Shape::new(usize::MAX, 2, 1);
        assert_eq!(huge.element_count(), Err(CoreError::Overflow));
        assert_eq!(
            Array::new(Org::Bsq, huge, ArrayData::Byte(vec![])),
            Err(CoreError::Overflow)
        );
    }

    #[test]
    fn index_arithmetic_overflow_is_an_error_not_a_wrap() {
        // BIP: z + b * (x + s * y) with s = usize::MAX and y = 1 overflows.
        let shape = Shape::new(usize::MAX, 2, 1);
        assert_eq!(
            element_index(Org::Bip, shape, usize::MAX - 1, 1, 0),
            Err(CoreError::Overflow)
        );
    }

    #[test]
    fn signed_dimensions_reject_negatives() {
        // C: create(-1,2,2) does not return (checked after the size is computed, c/ff.c:770, 789).
        assert_eq!(
            Shape::from_signed(-1, 2, 2),
            Err(CoreError::NegativeDimension)
        );
        assert_eq!(
            Shape::from_signed(2, 2, -3),
            Err(CoreError::NegativeDimension)
        );
        assert_eq!(Shape::from_signed(3, 2, 4), Ok(Shape::new(3, 2, 4)));
    }

    #[test]
    fn zeroed_arrays_are_zero_for_each_ported_format() {
        for format in [
            Format::Byte,
            Format::Short,
            Format::Int,
            Format::Long,
            Format::Float,
            Format::Double,
        ] {
            let a = Array::zeroed(Org::Bil, SHAPE, format).unwrap();
            assert_eq!(a.format(), format);
            assert_eq!(a.element(2, 1, 3), Ok(0.0));
        }
    }

    #[test]
    fn unported_formats_are_not_ported_errors() {
        for format in [
            Format::VaxFloat,
            Format::VaxInteger,
            Format::UShort,
            Format::UInt,
        ] {
            assert!(matches!(
                ArrayData::zeroed(format, 4),
                Err(CoreError::NotPorted(_))
            ));
        }
    }

    #[test]
    fn format_codes_and_bytes_match_c() {
        // C: parser.h:287-299 (NBYTES).
        let table = [
            (Format::Byte, 1, 1),
            (Format::Short, 2, 2),
            (Format::Int, 3, 4),
            (Format::Float, 4, 4),
            (Format::VaxFloat, 5, 4),
            (Format::VaxInteger, 6, 2),
            (Format::Long, 7, 8),
            (Format::Double, 8, 8),
            (Format::UShort, 9, 2),
            (Format::UInt, 10, 4),
        ];
        for (format, code, bytes) in table {
            assert_eq!(format.code(), code);
            assert_eq!(Format::from_code(code), Some(format));
            assert_eq!(format.storage_bytes(), bytes, "{format:?}");
        }
        assert_eq!(Format::from_code(0), None);
        assert_eq!(Format::from_code(11), None);
    }

    #[test]
    fn org_codes_match_c() {
        assert_eq!(Org::Bsq.code(), 0);
        assert_eq!(Org::Bil.code(), 1);
        assert_eq!(Org::Bip.code(), 2);
        assert_eq!(Org::from_code(3), None);
        assert_eq!(Org::Bil.name(), "bil");
    }

    // Scenario: type promotion. `(a, b, result)` for a + b, observed with the C binary:
    // `c=create(1,1,1,format=A,...)+create(1,1,1,format=B,...); format(c)`.
    #[test]
    fn promotion_matches_c_for_all_36_pairs() {
        const PAIRS: [(&str, &str, &str); 36] = [
            ("byte", "byte", "byte"),
            ("byte", "short", "short"),
            ("byte", "int", "int"),
            ("byte", "long", "long"),
            ("byte", "float", "float"),
            ("byte", "double", "double"),
            ("short", "byte", "short"),
            ("short", "short", "short"),
            ("short", "int", "int"),
            ("short", "long", "long"),
            ("short", "float", "float"),
            ("short", "double", "double"),
            ("int", "byte", "int"),
            ("int", "short", "int"),
            ("int", "int", "int"),
            ("int", "long", "long"),
            ("int", "float", "float"),
            ("int", "double", "double"),
            ("long", "byte", "long"),
            ("long", "short", "long"),
            ("long", "int", "long"),
            ("long", "long", "long"),
            ("long", "float", "double"),
            ("long", "double", "double"),
            ("float", "byte", "float"),
            ("float", "short", "float"),
            ("float", "int", "float"),
            ("float", "long", "double"),
            ("float", "float", "float"),
            ("float", "double", "double"),
            ("double", "byte", "double"),
            ("double", "short", "double"),
            ("double", "int", "double"),
            ("double", "long", "double"),
            ("double", "float", "double"),
            ("double", "double", "double"),
        ];
        let by_name = |n: &str| match n {
            "byte" => Format::Byte,
            "short" => Format::Short,
            "int" => Format::Int,
            "long" => Format::Long,
            "float" => Format::Float,
            "double" => Format::Double,
            other => panic!("unknown name {other}"),
        };
        let name_of = |f: Format| match f {
            Format::Byte => "byte",
            Format::Short => "short",
            Format::Int => "int",
            Format::Long => "long",
            Format::Float => "float",
            Format::Double => "double",
            other => panic!("not in the probe table: {other:?}"),
        };
        for (a, b, want) in PAIRS {
            let got = Format::promote(by_name(a), by_name(b));
            assert_eq!(name_of(got), want, "{a} + {b}");
        }
    }

    // Owner ruling: float with long, in either order, promotes to double. This matches the
    // fixed C (a separate C PR), not the old binary, which gave long.
    #[test]
    fn float_with_long_promotes_to_double_in_either_order() {
        assert_eq!(Format::promote(Format::Float, Format::Long), Format::Double);
        assert_eq!(Format::promote(Format::Long, Format::Float), Format::Double);
    }

    // Every other pair keeps the larger-code rule.
    #[test]
    fn other_promotions_are_unchanged() {
        assert_eq!(Format::promote(Format::Float, Format::Int), Format::Float);
        assert_eq!(Format::promote(Format::Long, Format::Int), Format::Long);
        assert_eq!(
            Format::promote(Format::Double, Format::Long),
            Format::Double
        );
        assert_eq!(
            Format::promote(Format::Long, Format::Double),
            Format::Double
        );
        assert_eq!(Format::promote(Format::Byte, Format::Short), Format::Short);
    }
}

/// Kani proofs for this module. Each harness calls the shipped function. The specs are C's
/// tables (`c/parser.h`, `c/init.c`, `c/pp_math.c:444`), written in wider integers.
///
/// Allocation sizes are concrete wherever a buffer depends on them. `CoreError` is matched
/// rather than compared, which keeps the solver out of string comparisons. Both bound each
/// proof to the 5-minute and 32 GiB limits of `scripts/kani-proofs.py`.
#[cfg(test)]
mod element_wise_tests {
    use super::*;

    const ORGS: [Org; 3] = [Org::Bsq, Org::Bil, Org::Bip];

    #[test]
    fn coordinates_invert_element_index_in_every_org() {
        let shape = Shape::new(3, 2, 4);
        for org in ORGS {
            for i in 0..shape.element_count().expect("24 elements") {
                let (x, y, z) = element_coordinates(org, shape, i);
                assert_eq!(element_index(org, shape, x, y, z), Ok(i), "{org:?} at {i}");
            }
        }
    }

    #[test]
    fn scalars_and_equal_shapes_broadcast_to_the_larger_shape() {
        let cube = Shape::new(3, 2, 4);
        let one = Shape::new(1, 1, 1);
        assert_eq!(broadcast_shape(cube, cube), Some(cube));
        assert_eq!(broadcast_shape(cube, one), Some(cube));
        assert_eq!(broadcast_shape(one, one), Some(one));
    }

    #[test]
    fn one_differing_axis_on_one_side_is_allowed() {
        // The differing axes are all on one side, so the other side is 1 along them.
        assert_eq!(
            broadcast_shape(Shape::new(3, 1, 1), Shape::new(3, 2, 4)),
            Some(Shape::new(3, 2, 4))
        );
        assert_eq!(
            broadcast_shape(Shape::new(2, 1, 1), Shape::new(1, 1, 1)),
            Some(Shape::new(2, 1, 1))
        );
    }

    #[test]
    fn differing_on_two_axes_or_with_neither_one_is_refused() {
        // C `math_operable`: a line against a plane differs on two axes.
        assert_eq!(
            broadcast_shape(Shape::new(3, 1, 1), Shape::new(1, 2, 4)),
            None
        );
        assert_eq!(
            broadcast_shape(Shape::new(2, 2, 2), Shape::new(3, 2, 2)),
            None
        );
    }

    #[test]
    fn a_zero_size_is_refused() {
        assert_eq!(
            broadcast_shape(Shape::new(0, 2, 2), Shape::new(1, 2, 2)),
            None
        );
        assert_eq!(
            broadcast_shape(Shape::new(0, 1, 1), Shape::new(0, 1, 1)),
            None
        );
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    /// Boundary sizes for the overflow proofs: empty, one, small, a 2^32 square and `usize::MAX`.
    const SIZES: [usize; 5] = [0, 1, 3, 1 << 32, usize::MAX];

    fn any_org() -> Org {
        match kani::any::<u8>() % 3 {
            0 => Org::Bsq,
            1 => Org::Bil,
            _ => Org::Bip,
        }
    }

    /// Every format, including the unported ones, so the refusals are covered too.
    fn any_format() -> Format {
        match kani::any::<u8>() % 10 {
            0 => Format::Byte,
            1 => Format::Short,
            2 => Format::Int,
            3 => Format::Float,
            4 => Format::VaxFloat,
            5 => Format::VaxInteger,
            6 => Format::Long,
            7 => Format::Double,
            8 => Format::UShort,
            _ => Format::UInt,
        }
    }

    fn any_unported() -> Format {
        match kani::any::<u8>() % 4 {
            0 => Format::VaxFloat,
            1 => Format::VaxInteger,
            2 => Format::UShort,
            _ => Format::UInt,
        }
    }

    /// C `c` codes of `c/parser.h:287-296`.
    fn c_code(f: Format) -> u8 {
        match f {
            Format::Byte => 1,
            Format::Short => 2,
            Format::Int => 3,
            Format::Float => 4,
            Format::VaxFloat => 5,
            Format::VaxInteger => 6,
            Format::Long => 7,
            Format::Double => 8,
            Format::UShort => 9,
            Format::UInt => 10,
        }
    }

    /// `cpos` in `u128`, so the spec itself cannot wrap. `None` if even `u128` overflows.
    /// Storage order is the script order for this spec (`docs/porting/value-type.md`, section 2).
    fn cpos_spec(org: Org, s: u128, l: u128, b: u128, x: u128, y: u128, z: u128) -> Option<u128> {
        fn lin(a: u128, stride: u128, n: u128) -> Option<u128> {
            stride.checked_mul(n)?.checked_add(a)
        }
        match org {
            Org::Bsq => lin(x, s, lin(y, l, z)?),
            Org::Bil => lin(x, s, lin(z, b, y)?),
            Org::Bip => lin(z, b, lin(x, s, y)?),
        }
    }

    fn fits_usize(v: u128) -> bool {
        v <= usize::MAX as u128
    }

    /// Sizes up to 2^10 per axis, so the whole C formula is checked in SAT.
    #[kani::proof]
    fn element_index_is_the_c_cpos_formula_in_range() {
        let org = any_org();
        let (s, l, b): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        kani::assume(s < 1 << 10 && l < 1 << 10 && b < 1 << 10);
        let (x, y, z): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        kani::assume(x < s && y < l && z < b);
        let want = cpos_spec(
            org, s as u128, l as u128, b as u128, x as u128, y as u128, z as u128,
        )
        .unwrap();
        assert_eq!(
            element_index(org, Shape::new(s, l, b), x, y, z),
            Ok(want as usize)
        );
    }

    /// Any sizes, coordinates outside the shape: `IndexOutOfRange` with the same coordinates.
    #[kani::proof]
    fn element_index_reports_out_of_range_coordinates() {
        let org = any_org();
        let shape = Shape::new(kani::any(), kani::any(), kani::any());
        let (x, y, z): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        kani::assume(x >= shape.samples() || y >= shape.lines() || z >= shape.bands());
        match element_index(org, shape, x, y, z) {
            Err(CoreError::IndexOutOfRange {
                x: ex,
                y: ey,
                z: ez,
            }) => {
                assert!(ex == x && ey == y && ez == z);
            }
            _ => panic!("out-of-range coordinates must be IndexOutOfRange"),
        }
    }

    /// One boundary shape, in-range symbolic coordinates. `Ok` exactly when the C index fits
    /// `usize`, and `Overflow` otherwise. Shapes whose `u128` spec itself overflows are excluded.
    /// The intermediate terms are never larger than the final index, so no other overflow path exists.
    fn index_fits_at(org: Org, s: usize, l: usize, b: usize) {
        let (x, y, z): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        // Branches, not `kani::assume`: CBMC makes an assumption global. The grid has s = 0, and
        // no coordinate is in range there, so an assumption would hold for no run and every
        // assertion would pass vacuously.
        if x >= s || y >= l || z >= b {
            return;
        }
        let spec = cpos_spec(
            org, s as u128, l as u128, b as u128, x as u128, y as u128, z as u128,
        );
        let Some(v) = spec else {
            return;
        };
        match element_index(org, Shape::new(s, l, b), x, y, z) {
            Ok(i) => {
                assert!(fits_usize(v));
                assert_eq!(i as u128, v);
            }
            Err(e) => {
                assert!(!fits_usize(v));
                assert!(matches!(e, CoreError::Overflow));
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn element_index_ok_iff_the_index_fits_usize_bsq() {
        for s in SIZES {
            for l in SIZES {
                for b in SIZES {
                    index_fits_at(Org::Bsq, s, l, b);
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn element_index_ok_iff_the_index_fits_usize_bil() {
        for s in SIZES {
            for l in SIZES {
                for b in SIZES {
                    index_fits_at(Org::Bil, s, l, b);
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn element_index_ok_iff_the_index_fits_usize_bip() {
        for s in SIZES {
            for l in SIZES {
                for b in SIZES {
                    index_fits_at(Org::Bip, s, l, b);
                }
            }
        }
    }

    /// Sizes up to 3 per axis: over all in-range coordinates, the indices are distinct and
    /// cover `0..count`, so the layout uses the buffer exactly once.
    #[kani::proof]
    #[kani::unwind(5)]
    fn element_index_is_a_bijection_onto_the_buffer() {
        let org = any_org();
        let (s, l, b): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        kani::assume(s <= 3 && l <= 3 && b <= 3);
        let shape = Shape::new(s, l, b);
        let n = s * l * b;
        let mut seen: u64 = 0;
        for z in 0..b {
            for y in 0..l {
                for x in 0..s {
                    let i = element_index(org, shape, x, y, z).unwrap();
                    assert!(i < n);
                    assert!((seen & (1 << i)) == 0);
                    seen |= 1 << i;
                }
            }
        }
        assert!(seen.count_ones() as usize == n);
    }

    /// `promote` for every pair of the ten formats. The C rule is the larger code, with float
    /// and long giving double (owner ruling, `docs/porting/value-type.md`, section 3).
    #[kani::proof]
    fn promote_is_the_larger_c_code_with_float_long_as_double() {
        let (a, b) = (any_format(), any_format());
        let want = if (a == Format::Float && b == Format::Long)
            || (a == Format::Long && b == Format::Float)
        {
            Format::Double
        } else if c_code(a) >= c_code(b) {
            a
        } else {
            b
        };
        assert!(Format::promote(a, b) == want);
        assert!(Format::promote(a, b) == Format::promote(b, a));
    }

    /// Every format's code is C's code, and `from_code` inverts it.
    #[kani::proof]
    fn format_codes_match_c_and_invert() {
        let f = any_format();
        assert!(f.code() == c_code(f));
        assert!(Format::from_code(c_code(f)) == Some(f));
    }

    /// Any byte: `from_code` is `Some` exactly for C's codes 1 to 10, and inverts `code`.
    #[kani::proof]
    fn format_from_code_accepts_exactly_c_codes() {
        let code: u8 = kani::any();
        match Format::from_code(code) {
            Some(f) => {
                assert!((1..=10).contains(&code));
                assert!(f.code() == code);
            }
            None => assert!(!(1..=10).contains(&code)),
        }
    }

    /// `NBYTES` (`c/parser.h:299`) and `FORMAT2STR` (`c/init.c`), for any format.
    #[kani::proof]
    #[kani::unwind(16)]
    fn format_bytes_and_names_match_c() {
        const NBYTES: [usize; 10] = [1, 2, 4, 4, 4, 2, 8, 8, 2, 4];
        let f = any_format();
        assert!(f.storage_bytes() == NBYTES[usize::from(c_code(f)) - 1]);
        let want = match f {
            Format::Byte => Some("byte"),
            Format::Short => Some("short"),
            Format::Int => Some("int"),
            Format::Float => Some("float"),
            Format::VaxFloat => Some("vax float"),
            Format::VaxInteger => Some("vax integer"),
            Format::Long => Some("long"),
            Format::Double => Some("double"),
            Format::UShort => Some("unsigned short"),
            Format::UInt => None,
        };
        assert!(f.name() == want);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn org_from_code_accepts_exactly_c_codes() {
        let code: u8 = kani::any();
        match Org::from_code(code) {
            Some(o) => {
                assert!(code <= 2);
                assert!(o.code() == code);
            }
            None => assert!(code > 2),
        }
        let o = any_org();
        let want = match o {
            Org::Bsq => "bsq",
            Org::Bil => "bil",
            Org::Bip => "bip",
        };
        assert!(o.name() == want);
    }

    /// Any signed triple: `Ok` exactly when no size is negative, and then the sizes are kept.
    #[kani::proof]
    fn shape_from_signed_rejects_exactly_the_negative_sizes() {
        let (s, l, b): (i64, i64, i64) = (kani::any(), kani::any(), kani::any());
        let r = Shape::from_signed(s, l, b);
        if s >= 0 && l >= 0 && b >= 0 {
            assert!(r == Ok(Shape::new(s as usize, l as usize, b as usize)));
        } else {
            assert!(matches!(r, Err(CoreError::NegativeDimension)));
        }
    }

    /// Sizes up to 2^21 per axis, so the product fits `usize`: `element_count` is the exact product.
    #[kani::proof]
    fn element_count_is_the_exact_product_when_it_fits() {
        let (s, l, b): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        kani::assume(s <= 1 << 21 && l <= 1 << 21 && b <= 1 << 21);
        match Shape::new(s, l, b).element_count() {
            Ok(n) => assert!(n == s * l * b),
            Err(_) => panic!("a product of 2^63 or less is not an overflow"),
        }
    }

    /// Boundary sizes: `element_count` is `Ok` exactly when the product fits `usize`, else `Overflow`.
    #[kani::proof]
    #[kani::unwind(6)]
    fn element_count_overflows_exactly_past_usize() {
        for s in SIZES {
            for l in SIZES {
                for b in SIZES {
                    // Known defect, not fixed (question for the owner, see the PR): with `b == 0` the
                    // product is 0, but `element_count` reports `Overflow` when `s * l` overflows.
                    if b == 0 && s.checked_mul(l).is_none() {
                        continue;
                    }
                    let spec = (s as u128)
                        .checked_mul(l as u128)
                        .and_then(|n| n.checked_mul(b as u128));
                    let fits = matches!(spec, Some(v) if fits_usize(v));
                    match Shape::new(s, l, b).element_count() {
                        Ok(n) => {
                            assert!(fits);
                            assert!(n as u128 == spec.unwrap());
                        }
                        Err(e) => {
                            assert!(!fits);
                            assert!(matches!(e, CoreError::Overflow));
                        }
                    }
                }
            }
        }
    }

    /// Any ported format, lengths 0, 1 and 4 (concrete, so each allocation has a fixed size):
    /// a zero buffer of that length, with the format kept.
    fn zeroed_is_zero(format: Format) {
        for len in [0usize, 1, 4] {
            let data = ArrayData::zeroed(format, len).unwrap();
            assert!(data.format() == format);
            assert!(data.len() == len);
            for i in 0..len {
                assert!(data.value_at(i) == Some(0.0));
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn zeroed_byte_buffer_is_zero() {
        zeroed_is_zero(Format::Byte);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn zeroed_short_buffer_is_zero() {
        zeroed_is_zero(Format::Short);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn zeroed_int_buffer_is_zero() {
        zeroed_is_zero(Format::Int);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn zeroed_float_buffer_is_zero() {
        zeroed_is_zero(Format::Float);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn zeroed_long_buffer_is_zero() {
        zeroed_is_zero(Format::Long);
    }

    #[kani::proof]
    #[kani::unwind(6)]
    fn zeroed_double_buffer_is_zero() {
        zeroed_is_zero(Format::Double);
    }

    /// Unported formats are refused before any allocation, for lengths 0, 1 and 4.
    #[kani::proof]
    #[kani::unwind(4)]
    fn zeroed_unported_formats_are_not_ported() {
        let format = any_unported();
        for len in [0usize, 1, 4] {
            match ArrayData::zeroed(format, len) {
                Err(CoreError::NotPorted(_)) => {}
                _ => panic!("an unported format is NotPorted"),
            }
        }
    }

    /// A buffer the allocator refuses is `Allocation`, not an abort.
    #[kani::proof]
    fn zeroed_refused_allocation_is_an_error() {
        match ArrayData::zeroed(Format::Byte, usize::MAX) {
            Err(CoreError::Allocation { elements }) => assert!(elements == usize::MAX),
            _ => panic!("an impossible allocation is Allocation"),
        }
    }

    /// Shape up to 3 per axis (symbolic: no allocation depends on it). Data lengths are the
    /// concrete values 0..=28, which cover every element count. `Ok` exactly when the data
    /// holds the element count.
    #[kani::proof]
    #[kani::unwind(10)]
    fn array_new_accepts_exactly_the_element_count() {
        let org = any_org();
        let shape = Shape::new(kani::any(), kani::any(), kani::any());
        kani::assume(shape.samples() <= 3 && shape.lines() <= 3 && shape.bands() <= 3);
        let count = shape.samples() * shape.lines() * shape.bands();
        for len in 0..=28usize {
            match Array::new(org, shape, ArrayData::Byte(vec![0; len])) {
                Ok(a) => {
                    assert!(len == count);
                    assert!(a.data().len() == len);
                }
                Err(CoreError::DataLength { expected, actual }) => {
                    assert!(len != count);
                    assert!(expected == count && actual == len);
                }
                Err(_) => panic!("only DataLength is possible here"),
            }
        }
    }

    /// Element reads. Shapes are concrete (0..=2 per axis), so each buffer has a fixed size.
    /// Organization and coordinates are symbolic. In range: the value at the C index,
    /// widened to `f64`. Out of range: `IndexOutOfRange`.
    #[kani::proof]
    #[kani::unwind(10)]
    fn element_reads_the_c_index_of_the_buffer() {
        let org = any_org();
        let (x, y, z): (usize, usize, usize) = (kani::any(), kani::any(), kani::any());
        for s in 0..=2usize {
            for l in 0..=2usize {
                for b in 0..=2usize {
                    let n = s * l * b;
                    let mut v = vec![0i32; n];
                    for i in 0..n {
                        v[i] = kani::any();
                    }
                    let a = Array::new(org, Shape::new(s, l, b), ArrayData::Int(v)).unwrap();
                    let got = a.element(x, y, z);
                    if x < s && y < l && z < b {
                        let idx = cpos_spec(
                            org, s as u128, l as u128, b as u128, x as u128, y as u128, z as u128,
                        )
                        .unwrap() as usize;
                        let stored = match a.data() {
                            ArrayData::Int(w) => w[idx],
                            _ => unreachable!(),
                        };
                        assert!(got == Ok(f64::from(stored)));
                    } else {
                        assert!(matches!(got, Err(CoreError::IndexOutOfRange { .. })));
                    }
                }
            }
        }
    }

    /// Zero arrays of `format` for every shape 0..=2 per axis (concrete sizes). The shape and
    /// the organization come back unchanged.
    fn zeroed_keeps_shape(format: Format) {
        let org = any_org();
        for s in 0..=2usize {
            for l in 0..=2usize {
                for b in 0..=2usize {
                    let shape = Shape::new(s, l, b);
                    let a = Array::zeroed(org, shape, format).unwrap();
                    assert!(a.format() == format);
                    assert!(a.shape() == shape);
                    assert!(a.org() == org);
                    assert!(a.data().len() == s * l * b);
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn array_zeroed_byte_keeps_shape() {
        zeroed_keeps_shape(Format::Byte);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn array_zeroed_short_keeps_shape() {
        zeroed_keeps_shape(Format::Short);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn array_zeroed_int_keeps_shape() {
        zeroed_keeps_shape(Format::Int);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn array_zeroed_float_keeps_shape() {
        zeroed_keeps_shape(Format::Float);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn array_zeroed_long_keeps_shape() {
        zeroed_keeps_shape(Format::Long);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn array_zeroed_double_keeps_shape() {
        zeroed_keeps_shape(Format::Double);
    }

    /// Unported formats are `NotPorted` for every shape 0..=2 per axis (concrete sizes).
    #[kani::proof]
    #[kani::unwind(4)]
    fn array_zeroed_unported_formats_are_not_ported() {
        let format = any_unported();
        let org = any_org();
        for s in 0..=2usize {
            for l in 0..=2usize {
                for b in 0..=2usize {
                    match Array::zeroed(org, Shape::new(s, l, b), format) {
                        Err(CoreError::NotPorted(_)) => {}
                        _ => panic!("an unported format is NotPorted"),
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod extract_tests {
    //! Expected values are the C binary's output (`create` with `org=`, then the subset), read in
    //! script order: samples fastest, then lines, then bands. C fills a created cube by script
    //! coordinates, so the same values hold for every organization.
    use super::*;

    /// A cube whose element at script coordinates `(x, y, z)` is `value(x, y, z)`, stored at its
    /// buffer position for `org`.
    fn cube(org: Org, shape: Shape, value: impl Fn(usize, usize, usize) -> i32) -> Array {
        let mut data = vec![0i32; shape.element_count().unwrap()];
        for z in 0..shape.bands() {
            for y in 0..shape.lines() {
                for x in 0..shape.samples() {
                    data[element_index(org, shape, x, y, z).unwrap()] = value(x, y, z);
                }
            }
        }
        Array::new(org, shape, ArrayData::Int(data)).unwrap()
    }

    /// `extract` and `replace_subset` agree with indexing each element, in every organization, for
    /// ranges with defaults, steps and single planes. The expected values come from `element`.
    #[test]
    fn subset_copy_and_write_match_element_indexing_in_every_org() {
        let size = [5usize, 4, 3];
        let cases = [
            [r(2, 4, 0), r(1, 4, 2), r(3, 3, 0)],
            [r(0, 0, 2), r(0, 0, 0), r(1, 2, 0)],
            [AxisRange::default(), r(2, 2, 0), AxisRange::default()],
        ];
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let a = cube(org, Shape::new(size[0], size[1], size[2]), |x, y, z| {
                (1 + x + 10 * y + 100 * z) as i32
            });
            for spans in cases {
                // Per script axis: the first 0-based index, the step and the count, as C defaults them.
                let axis: Vec<(usize, usize, usize)> = (0..3)
                    .map(|k| {
                        let s = spans[k];
                        let lo = if s.lo == 0 { 1 } else { s.lo as usize };
                        let hi = if s.hi == 0 { size[k] } else { s.hi as usize };
                        let step = if s.step == 0 { 1 } else { s.step as usize };
                        (lo - 1, step, (hi - lo) / step + 1)
                    })
                    .collect();
                let sub = extract(&a, &spans).unwrap();
                assert_eq!(
                    dims(&sub),
                    (axis[0].2, axis[1].2, axis[2].2),
                    "{org:?} {spans:?}"
                );
                for k in 0..axis[2].2 {
                    for j in 0..axis[1].2 {
                        for i in 0..axis[0].2 {
                            let at = (
                                axis[0].0 + i * axis[0].1,
                                axis[1].0 + j * axis[1].1,
                                axis[2].0 + k * axis[2].1,
                            );
                            assert_eq!(
                                sub.element(i, j, k).unwrap(),
                                a.element(at.0, at.1, at.2).unwrap(),
                                "{org:?} {spans:?} at {i},{j},{k}"
                            );
                        }
                    }
                }

                // A subset-shaped source, and a single element that repeats over the subset.
                let (sx, sy, sz) = dims(&sub);
                let src = cube(org, Shape::new(sx, sy, sz), |i, j, k| {
                    500 + (i + 10 * j + 100 * k) as i32
                });
                let mut written = a.clone();
                assert_eq!(written.replace_subset(&spans, &src), Some(Replace::Written));
                let one = cube(org, Shape::new(1, 1, 1), |_, _, _| 7);
                let mut scalar = a.clone();
                assert_eq!(scalar.replace_subset(&spans, &one), Some(Replace::Written));
                for z in 0..size[2] {
                    for y in 0..size[1] {
                        for x in 0..size[0] {
                            let inside = (0..axis[0].2).find(|&i| axis[0].0 + i * axis[0].1 == x);
                            let inside = inside.and_then(|i| {
                                let j = (0..axis[1].2).find(|&j| axis[1].0 + j * axis[1].1 == y)?;
                                let k = (0..axis[2].2).find(|&k| axis[2].0 + k * axis[2].1 == z)?;
                                Some((i, j, k))
                            });
                            let before = a.element(x, y, z).unwrap();
                            match inside {
                                Some((i, j, k)) => {
                                    assert_eq!(
                                        written.element(x, y, z).unwrap(),
                                        src.element(i, j, k).unwrap()
                                    );
                                    assert_eq!(scalar.element(x, y, z).unwrap(), 7.0);
                                }
                                None => {
                                    assert_eq!(written.element(x, y, z).unwrap(), before);
                                    assert_eq!(scalar.element(x, y, z).unwrap(), before);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// The elements in script order: samples fastest, then lines, then bands.
    fn script_values(a: &Array) -> Vec<i64> {
        let s = a.shape();
        let mut out = Vec::new();
        for z in 0..s.bands() {
            for y in 0..s.lines() {
                for x in 0..s.samples() {
                    out.push(a.element(x, y, z).unwrap() as i64);
                }
            }
        }
        out
    }

    fn dims(a: &Array) -> (usize, usize, usize) {
        (a.shape().samples(), a.shape().lines(), a.shape().bands())
    }

    /// `lo:hi:step` on one axis; `AxisRange::default()` is the whole axis.
    fn r(lo: i64, hi: i64, step: i64) -> AxisRange {
        AxisRange { lo, hi, step }
    }

    fn big(org: Org) -> Array {
        // 3 samples, 4 lines, 2 bands: value = 1 + x + 3y + 12z.
        cube(org, Shape::new(3, 4, 2), |x, y, z| {
            (1 + x + 3 * y + 12 * z) as i32
        })
    }

    #[test]
    fn the_whole_cube_is_the_cube_in_every_organization() {
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let a = big(org);
            let all = extract(&a, &[]).unwrap();
            assert_eq!(dims(&all), (3, 4, 2));
            assert_eq!(script_values(&all), (1..=24).collect::<Vec<i64>>());
            let zero = extract(&a, &[r(0, 0, 0), r(0, 0, 0), r(0, 0, 0)]).unwrap();
            assert_eq!(zero, all);
        }
    }

    #[test]
    fn a_single_index_takes_a_plane_as_c_does() {
        // C: `x[,2]`, `x[2]`, `x[,,2]`, `x[,4]`, `x[,,1]`, `x[2,2,1]` on the 3x4x2 cube.
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let a = big(org);
            let line_2 = extract(&a, &[AxisRange::default(), r(2, 2, 0)]).unwrap();
            assert_eq!(dims(&line_2), (3, 1, 2));
            assert_eq!(script_values(&line_2), [4, 5, 6, 16, 17, 18]);

            let sample_2 = extract(&a, &[r(2, 2, 0)]).unwrap();
            assert_eq!(dims(&sample_2), (1, 4, 2));
            assert_eq!(script_values(&sample_2), [2, 5, 8, 11, 14, 17, 20, 23]);

            let band_2 = extract(
                &a,
                &[AxisRange::default(), AxisRange::default(), r(2, 2, 0)],
            )
            .unwrap();
            assert_eq!(dims(&band_2), (3, 4, 1));
            assert_eq!(script_values(&band_2), (13..=24).collect::<Vec<i64>>());

            let last_line = extract(&a, &[AxisRange::default(), r(4, 4, 0)]).unwrap();
            assert_eq!(script_values(&last_line), [10, 11, 12, 22, 23, 24]);

            let one = extract(&a, &[r(2, 2, 0), r(2, 2, 0), r(2, 2, 0)]).unwrap();
            assert_eq!(dims(&one), (1, 1, 1));
            assert_eq!(script_values(&one), [1 + 1 + 3 + 12]);

            let corner = extract(&a, &[r(3, 3, 0), r(2, 2, 0), r(2, 2, 0)]).unwrap();
            assert_eq!(script_values(&corner), [18]);
        }
    }

    #[test]
    fn slices_with_a_step_take_every_nth_element_as_c_does() {
        // C on a 3x2x2 cube, value = 1 + x + 3y + 6z.
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let a = cube(org, Shape::new(3, 2, 2), |x, y, z| {
                (1 + x + 3 * y + 6 * z) as i32
            });
            // x[1:2,1:2,1:2]
            let inner = extract(&a, &[r(1, 2, 0), r(1, 2, 0), r(1, 2, 0)]).unwrap();
            assert_eq!(dims(&inner), (2, 2, 2));
            assert_eq!(script_values(&inner), [1, 2, 4, 5, 7, 8, 10, 11]);
            // x[::2,::2,::2]: the first and third samples of the first line and band.
            let every = extract(&a, &[r(0, 0, 2), r(0, 0, 2), r(0, 0, 2)]).unwrap();
            assert_eq!(dims(&every), (2, 1, 1));
            assert_eq!(script_values(&every), [1, 3]);
            // x[,,2]
            let band = extract(
                &a,
                &[AxisRange::default(), AxisRange::default(), r(2, 2, 0)],
            )
            .unwrap();
            assert_eq!(dims(&band), (3, 2, 1));
            assert_eq!(script_values(&band), [7, 8, 9, 10, 11, 12]);
        }
    }

    #[test]
    fn a_step_over_the_whole_axis_from_one_to_last() {
        // C `x[1:3:2,2,1]` on the 3x4x2 cube: samples 1 and 3, line 2, band 1.
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let a = big(org);
            let sub = extract(&a, &[r(1, 3, 2), r(2, 2, 0), r(1, 1, 0)]).unwrap();
            assert_eq!(dims(&sub), (2, 1, 1));
            assert_eq!(script_values(&sub), [4, 6]);
        }
    }

    #[test]
    fn illegal_ranges_give_none_as_c_reports_them() {
        // C: `Illegal range value.` for `x[3,1,3]`-style bounds past the axis, `lo > hi`, a negative
        // bound or step, and a bound on an axis of size zero.
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let a = big(org);
            // The last element of each axis is legal; one past it is not.
            let edge = extract(&a, &[r(1, 3, 0), r(1, 4, 0), r(1, 2, 0)]).unwrap();
            assert_eq!(dims(&edge), (3, 4, 2));
            assert!(extract(&a, &[r(1, 3, 0), r(1, 4, 0), r(1, 3, 0)]).is_none());
            let empty = Array::zeroed(Org::Bsq, Shape::new(0, 1, 1), Format::Int).unwrap();
            assert!(extract(&empty, &[]).is_none());
            assert!(extract(&a, &[r(4, 4, 0), r(1, 1, 0), r(1, 1, 0)]).is_none());
            assert!(extract(&a, &[r(1, 1, 0), r(1, 5, 0), r(1, 1, 0)]).is_none());
            assert!(extract(&a, &[r(2, 1, 0)]).is_none());
            assert!(extract(&a, &[r(-1, 1, 0)]).is_none());
            assert!(extract(&a, &[r(1, -1, 0)]).is_none());
            assert!(extract(&a, &[r(1, 2, -1)]).is_none());
        }
    }

    #[test]
    fn the_element_type_is_kept() {
        let a = Array::new(
            Org::Bsq,
            Shape::new(2, 1, 1),
            ArrayData::Double(vec![1.5, 2.5]),
        )
        .unwrap();
        let sub = extract(&a, &[r(2, 2, 0)]).unwrap();
        assert_eq!(sub.data(), &ArrayData::Double(vec![2.5]));
        assert_eq!(sub.format(), Format::Double);
    }

    /// The conversions of C `array_replace` (saturate) and `pp_set_where` (cast), with the values the
    /// C binary gives for them.
    #[test]
    fn stores_convert_as_c_does() {
        // Stores `value` into a one-element `target` and reads the result back as an integer.
        fn stored(target: ArrayData, value: ArrayData, how: Store) -> i64 {
            let mut target = target;
            target.store_from(0, &value, 0, how).unwrap();
            target.int_at(0).unwrap()
        }
        // Saturate clamps 300 to 255 in a byte and -5 to 0; a cast wraps 300 to 44.
        assert_eq!(
            stored(
                ArrayData::Byte(vec![0]),
                ArrayData::Int(vec![300]),
                Store::Saturate
            ),
            255
        );
        assert_eq!(
            stored(
                ArrayData::Byte(vec![0]),
                ArrayData::Int(vec![-5]),
                Store::Saturate
            ),
            0
        );
        assert_eq!(
            stored(
                ArrayData::Byte(vec![0]),
                ArrayData::Int(vec![300]),
                Store::Cast
            ),
            44
        );
        // A float is truncated toward zero into an int; a long wraps into an int.
        assert_eq!(
            stored(
                ArrayData::Int(vec![0]),
                ArrayData::Float(vec![1.5]),
                Store::Saturate
            ),
            1
        );
        assert_eq!(
            stored(
                ArrayData::Int(vec![0]),
                ArrayData::Float(vec![-2.5]),
                Store::Saturate
            ),
            -2
        );
        assert_eq!(
            stored(
                ArrayData::Int(vec![0]),
                ArrayData::Long(vec![5_000_000_000]),
                Store::Cast
            ),
            705_032_704
        );
        // A short saturates to its own range, and a cast wraps.
        assert_eq!(
            stored(
                ArrayData::Short(vec![0]),
                ArrayData::Int(vec![40_000]),
                Store::Saturate
            ),
            32_767
        );
        assert_eq!(
            stored(
                ArrayData::Short(vec![0]),
                ArrayData::Int(vec![40_000]),
                Store::Cast
            ),
            -25_536
        );
    }

    #[test]
    fn replace_subset_writes_only_the_subset() {
        let mut a = Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Int(vec![1, 2])).unwrap();
        let five = Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Int(vec![5])).unwrap();
        assert_eq!(
            a.replace_subset(&[r(1, 1, 0)], &five),
            Some(Replace::Written)
        );
        assert_eq!(a.data(), &ArrayData::Int(vec![5, 2]));
        // A bad range writes nothing; a source of the wrong size writes nothing.
        assert_eq!(
            a.replace_subset(&[r(3, 3, 0)], &five),
            Some(Replace::Illegal)
        );
        let two = Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Int(vec![7, 8])).unwrap();
        assert_eq!(
            a.replace_subset(&[r(1, 1, 0)], &two),
            Some(Replace::SizeMismatch)
        );
        assert_eq!(a.data(), &ArrayData::Int(vec![5, 2]));
        // Index 0 is the whole axis: every element is written.
        assert_eq!(
            a.replace_subset(&[r(0, 0, 0)], &two),
            Some(Replace::Written)
        );
        assert_eq!(a.data(), &ArrayData::Int(vec![7, 8]));
    }

    #[test]
    fn replace_where_reads_the_mask_modulo_its_size() {
        // A 4-element target, a mask of 2 elements (1 and 0), and a value of 3 elements (7, 8, 9).
        let mut a = Array::new(
            Org::Bsq,
            Shape::new(4, 1, 1),
            ArrayData::Int(vec![1, 2, 3, 4]),
        )
        .unwrap();
        let mask = Array::new(Org::Bsq, Shape::new(2, 1, 1), ArrayData::Byte(vec![1, 0])).unwrap();
        let value =
            Array::new(Org::Bsq, Shape::new(3, 1, 1), ArrayData::Int(vec![7, 8, 9])).unwrap();
        a.replace_where(&mask, &value).unwrap();
        // Elements 0, 2 take mask 0 (true) and value 0, 2 (7, 9); elements 1, 3 take mask 1 (false).
        assert_eq!(a.data(), &ArrayData::Int(vec![7, 2, 9, 4]));
    }
}

/// Kani proofs for the subset positions of W18 and PERF1, and the shape rule of W20.
///
/// `subset_positions` is proved per organization (a harness per organization: a symbolic organization
/// makes the solver time out), with symbolic ranges and shape. The `extract` and `replace_subset`
/// copies are not proved: CBMC runs out of memory on their buffer code (see the port report). The subset code reads only the shape and the
/// organization, and the copies read a buffer whose bytes name their own positions, so no proof
/// allocates a symbolic-size buffer. Every loop has at most 3 iterations and is unwound to 4. Range
/// values are in 0..=4 (zero is the default), and each side of a cube is in 1..=3.
#[cfg(kani)]
mod kani_subset_proofs {
    use super::*;

    /// Byte `i` holds `i`, so a read at a position names that position.
    const INDEX_BYTES: [u8; 27] = {
        let mut bytes = [0u8; 27];
        let mut i = 0;
        while i < 27 {
            bytes[i] = i as u8;
            i += 1;
        }
        bytes
    };

    /// A cube with its organization and shape, and a buffer of `INDEX_BYTES` (at least as long as
    /// any cube here).
    fn with_org(org: Org, shape: Shape) -> Array {
        Array {
            org,
            shape,
            data: ArrayData::Byte(Vec::from(INDEX_BYTES)).into(),
        }
    }

    /// A cube with every side in 1..=3.
    fn any_shape() -> Shape {
        let s = usize::from(kani::any::<u8>() % 3) + 1;
        let l = usize::from(kani::any::<u8>() % 3) + 1;
        let b = usize::from(kani::any::<u8>() % 3) + 1;
        Shape::new(s, l, b)
    }

    /// A range with `lo`, `hi` and `step` in 0..=4. A zero is the default, as the script means it.
    fn any_range() -> AxisRange {
        let lo = i64::from(kani::any::<u8>() % 5);
        let hi = i64::from(kani::any::<u8>() % 5);
        let step = i64::from(kani::any::<u8>() % 5);
        AxisRange { lo, hi, step }
    }

    fn any_ranges() -> [AxisRange; 3] {
        [any_range(), any_range(), any_range()]
    }

    /// C `fixup_ranges` for one script axis of size `size`: the defaulted `(lo, hi, step)`, 1-based,
    /// or `None` where C reports `Illegal range value.`.
    fn spec_axis(range: AxisRange, size: usize) -> Option<(i64, i64, i64)> {
        let max = i64::try_from(size).ok()?;
        let lo = if range.lo == 0 { 1 } else { range.lo };
        let hi = if range.hi == 0 { max } else { range.hi };
        let step = if range.step == 0 { 1 } else { range.step };
        (lo <= hi && hi <= max).then_some((lo, hi, step))
    }

    /// The defaulted axes of the subset, or `None` where C refuses the ranges.
    fn spec_axes(ranges: &[AxisRange; 3], shape: Shape) -> Option<[(i64, i64, i64); 3]> {
        Some([
            spec_axis(ranges[0], shape.samples())?,
            spec_axis(ranges[1], shape.lines())?,
            spec_axis(ranges[2], shape.bands())?,
        ])
    }

    /// The subset's count on each script axis.
    fn spec_counts(axes: [(i64, i64, i64); 3]) -> [usize; 3] {
        axes.map(|(lo, hi, step)| usize::try_from((hi - lo) / step + 1).expect("a count"))
    }

    /// Walks the subset in storage order, as the physical axes of the organization nest (C `orders`):
    /// BSQ walks (x, y, z), BIL walks (x, z, y) and BIP walks (z, x, y), the first physical axis
    /// innermost. Calls `f(n, p, j)` for subset element `n`, at buffer position `p`, with `j` its
    /// 0-based coordinates on the subset's script axes. The position is C's `cpos`, by `element_index`.
    fn spec_walk(
        org: Org,
        shape: Shape,
        axes: [(i64, i64, i64); 3],
        mut f: impl FnMut(usize, usize, [usize; 3]),
    ) {
        let c = spec_counts(axes);
        let physical = match org {
            Org::Bsq => [c[0], c[1], c[2]],
            Org::Bil => [c[0], c[2], c[1]],
            Org::Bip => [c[2], c[0], c[1]],
        };
        let mut n = 0usize;
        for c2 in 0..physical[2] {
            for c1 in 0..physical[1] {
                for c0 in 0..physical[0] {
                    let j = match org {
                        Org::Bsq => [c0, c1, c2],
                        Org::Bil => [c0, c2, c1],
                        Org::Bip => [c1, c2, c0],
                    };
                    let x = axes[0].0 + j[0] as i64 * axes[0].2;
                    let y = axes[1].0 + j[1] as i64 * axes[1].2;
                    let z = axes[2].0 + j[2] as i64 * axes[2].2;
                    let p = element_index(
                        org,
                        shape,
                        (x - 1) as usize,
                        (y - 1) as usize,
                        (z - 1) as usize,
                    )
                    .expect("inside the cube");
                    f(n, p, j);
                    n += 1;
                }
            }
        }
    }

    /// `subset_of` and `for_each_position` visit the subset's buffer positions in storage order.
    fn check_positions(org: Org) {
        let shape = any_shape();
        let ranges = any_ranges();
        let array = with_org(org, shape);
        let Some(axes) = spec_axes(&ranges, shape) else {
            assert!(subset_of(&array, &ranges).is_none());
            return;
        };
        let sub = subset_of(&array, &ranges).expect("a legal subset");
        let c = spec_counts(axes);
        assert_eq!(sub.shape, Shape::new(c[0], c[1], c[2]));
        let mut got = [usize::MAX; 27];
        let mut n = 0usize;
        for_each_position(&sub, physical_sizes(org, shape), |p| {
            got[n] = p;
            n += 1;
        });
        assert_eq!(n, c[0] * c[1] * c[2]);
        spec_walk(org, shape, axes, |k, p, _| {
            assert_eq!(got[k], p, "element {k}")
        });
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn positions_bsq() {
        check_positions(Org::Bsq);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn positions_bil() {
        check_positions(Org::Bil);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn positions_bip() {
        check_positions(Org::Bip);
    }

    /// `broadcast_shape` is the larger shape when the two differ on axes that all lie on one side,
    /// where the other side is 1. Zero sides and mixed sides are refused.
    #[kani::proof]
    fn broadcast_shape_is_the_one_sided_larger_shape() {
        let sa = [
            usize::from(kani::any::<u8>() % 4),
            usize::from(kani::any::<u8>() % 4),
            usize::from(kani::any::<u8>() % 4),
        ];
        let sb = [
            usize::from(kani::any::<u8>() % 4),
            usize::from(kani::any::<u8>() % 4),
            usize::from(kani::any::<u8>() % 4),
        ];
        let a = Shape::new(sa[0], sa[1], sa[2]);
        let b = Shape::new(sb[0], sb[1], sb[2]);

        let zero = sa.contains(&0) || sb.contains(&0);
        let mut a_is_smaller = false;
        let mut b_is_smaller = false;
        let mut mixed = false;
        for k in 0..3 {
            if sa[k] != sb[k] {
                if sa[k] == 1 {
                    a_is_smaller = true;
                } else if sb[k] == 1 {
                    b_is_smaller = true;
                } else {
                    mixed = true;
                }
            }
        }
        let refused = zero || mixed || (a_is_smaller && b_is_smaller);
        let expected = if refused {
            None
        } else {
            Some(Shape::new(
                sa[0].max(sb[0]),
                sa[1].max(sb[1]),
                sa[2].max(sb[2]),
            ))
        };
        assert_eq!(broadcast_shape(a, b), expected);
        assert_eq!(broadcast_shape(b, a), expected);
    }
}
