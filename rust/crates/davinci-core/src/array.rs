//! Numeric cubes: element formats, BSQ/BIL/BIP ordering and element access.
//!
//! To port from: `c/parser.h` (element formats, `BSQ`/`BIL`/`BIP`, `NBYTES`),
//! `c/ff.c` (`newVal`, `ff_create`), `c/pp_math.c` (`cpos`, `xpos`, and the
//! result format of `pp_math`), `c/array.c` (`orders`, `extract_array`).
//! The layouts and promotion rules here were probed on the C binary; the
//! evidence is in `docs/porting/value-type.md`.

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
    fn get(&self, i: usize) -> Option<f64> {
        Some(match self {
            Self::Byte(v) => f64::from(*v.get(i)?),
            Self::Short(v) => f64::from(*v.get(i)?),
            Self::Int(v) => f64::from(*v.get(i)?),
            Self::Long(v) => *v.get(i)? as f64,
            Self::Float(v) => f64::from(*v.get(i)?),
            Self::Double(v) => *v.get(i)?,
        })
    }
}

/// A cube. Its fields are private, so a value exists only if its data length equals
/// its shape's element count.
#[derive(Debug, Clone, PartialEq)]
pub struct Array {
    org: Org,
    shape: Shape,
    data: ArrayData,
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
        Ok(Self { org, shape, data })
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

    pub const fn format(&self) -> Format {
        self.data.format()
    }

    pub const fn data(&self) -> &ArrayData {
        &self.data
    }

    /// The element at 0-based `(x, y, z)`, widened to `f64`, for inspection and tests.
    pub fn element(&self, x: usize, y: usize, z: usize) -> Result<f64, CoreError> {
        let i = element_index(self.org, self.shape, x, y, z)?;
        self.data
            .get(i)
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
