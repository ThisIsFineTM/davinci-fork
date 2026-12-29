//! Array generators: `create`, `clone`, and the random fills `random`, `rand` and `rnoise`.
//!
//! To port from: `c/ff.c` (`ff_create`, `ff_replicate`, `replicate_text`), `c/ff_random.c`
//! (`ff_random`, `g_random`), and the glibc generators the C binary calls: `random` (`rand` is the
//! same stream), `srandom`, `drand48`, `srand48` and `mrand48`. The glibc algorithms are reproduced,
//! so one seed gives the same stream in both binaries. The unseeded streams start from the clock, as
//! they do in C, so their values differ from run to run.
//!
//! Each function returns what C prints as a [`Refusal`] instead of printing it: an error message (C
//! `parse_error`, and the call gives NULL) or a construct that is not ported.

use davinci_core::{Array, ArrayData, Format, Org, Shape, TextArray, Var, element_index};

use crate::math::{Number, float_to_int};

#[cfg(not(kani))]
use std::time::{SystemTime, UNIX_EPOCH};

/// The `type` options of `random`, in C's order (`c/ff_random.c`).
pub const TYPES: &[&str] = &[
    "normal", "gaussian", "rand", "random", "mrand48", "drand48", "uniform", "rnoise",
];

/// The `org` options of `create` (`c/ff.c`).
pub const ORGS: &[&str] = &["bsq", "bil", "bip", "xyz", "xzy", "zxy"];

/// The `format` options of `create` (`c/ff.c`).
pub const FORMATS: &[&str] = &["byte", "short", "int", "long", "float", "double"];

/// Why a generator did not give a value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// C prints this message and the call gives NULL.
    Error(String),
    /// The construct is not ported; the run stops with the not-ported status.
    NotPorted(String),
}

impl From<davinci_core::CoreError> for Refusal {
    fn from(error: davinci_core::CoreError) -> Self {
        Self::NotPorted(error.to_string())
    }
}

/// The glibc generator state: the `random_r` table, the `drand48` 48-bit state, and the pending
/// normal deviate of `g_random`.
#[derive(Debug, Clone)]
pub struct Rng {
    /// The `random_r` table (TYPE_3: degree 31, separation 3).
    words: [u32; DEGREE],
    /// `fptr` and `rptr`: the front and rear positions in `words`.
    front: usize,
    rear: usize,
    /// The `drand48` state.
    lcg: u64,
    /// `g_random`'s `iset` (a value is pending in `gset`) and `gset`.
    pending: bool,
    gset: f32,
}

const DEGREE: usize = 31;
const SEPARATION: usize = 3;
const LCG_MASK: u64 = (1 << 48) - 1;
/// C `MAXLONG` as a double: `2^63`. A value at or past it converts to `LONG_MIN` on x86.
const LONG_LIMIT: f64 = 9_223_372_036_854_775_808.0;

impl Default for Rng {
    /// C seeds both generators from the clock when it starts: `srand(time)` and `srand48(time)`.
    fn default() -> Self {
        let mut rng = Self {
            words: [0; DEGREE],
            front: 0,
            rear: 0,
            lcg: 0,
            pending: false,
            gset: 0.0,
        };
        // Under Kani the generators stay unseeded: it cannot read the clock, and the seeding loop
        // exceeds the unwind bound of every proof that only needs an `Interp`.
        #[cfg(not(kani))]
        rng.seed_from_clock();
        rng
    }
}

impl Rng {
    #[cfg(not(kani))]
    fn seed_from_clock(&mut self) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let seed = now as u32;
        self.srandom(seed);
        self.srand48(i64::from(seed));
    }

    /// glibc `srandom`: the table from `seed` (0 is taken as 1), then 310 outputs are discarded.
    pub fn srandom(&mut self, seed: u32) {
        let seed = if seed == 0 { 1 } else { seed };
        let mut words = [0_u32; DEGREE];
        words[0] = seed;
        // glibc keeps the running word in an `int32_t`, so a seed of 2^31 or more starts negative.
        let mut word = seed as i32;
        for slot in words.iter_mut().skip(1) {
            let hi = i64::from(word / 127_773);
            let lo = i64::from(word % 127_773);
            let mut next = 16_807 * lo - 2_836 * hi;
            if next < 0 {
                next += 2_147_483_647;
            }
            word = next as i32;
            *slot = word as u32;
        }
        self.words = words;
        self.front = SEPARATION;
        self.rear = 0;
        for _ in 0..10 * DEGREE {
            self.next_word();
        }
    }

    /// glibc `random_r`: the next value, from 0 to 2^31 - 1.
    fn next_word(&mut self) -> u32 {
        let sum = self.words[self.front].wrapping_add(self.words[self.rear]);
        self.words[self.front] = sum;
        self.front = (self.front + 1) % DEGREE;
        self.rear = (self.rear + 1) % DEGREE;
        sum >> 1
    }

    /// C `random()` and `rand()`.
    pub fn random(&mut self) -> i32 {
        self.next_word() as i32
    }

    /// glibc `srand48`: the low 32 bits of `seed` in the high half of the state, and `0x330E` below.
    pub fn srand48(&mut self, seed: i64) {
        self.lcg = ((seed as u64 & 0xffff_ffff) << 16) | 0x330E;
    }

    fn next48(&mut self) -> u64 {
        self.lcg = 0x5_DEEC_E66D_u64.wrapping_mul(self.lcg).wrapping_add(0xB) & LCG_MASK;
        self.lcg
    }

    /// C `drand48()`: a double in `[0, 1)`.
    pub fn drand48(&mut self) -> f64 {
        self.next48() as f64 / (1_u64 << 48) as f64
    }

    /// C `mrand48()`: the high 32 bits of the state, signed.
    pub fn mrand48(&mut self) -> i64 {
        i64::from((self.next48() >> 16) as u32 as i32)
    }

    /// C `g_random()`: a standard normal deviate by the polar method. Each pair of uniform draws gives
    /// two deviates: the second is returned now and the first waits in `gset`.
    pub fn g_random(&mut self) -> f32 {
        if self.pending {
            self.pending = false;
            return self.gset;
        }
        self.pending = true;
        let mut r = 3.0_f32;
        let (mut v1, mut v2) = (0.0_f32, 0.0_f32);
        while r >= 1.0 {
            v1 = (2.0 * self.drand48() - 1.0) as f32;
            v2 = (2.0 * self.drand48() - 1.0) as f32;
            r = v1 * v1 + v2 * v2;
        }
        let fac = (-2.0 * f64::from(r).ln() / f64::from(r)).sqrt() as f32;
        self.gset = v1 * fac;
        v2 * fac
    }
}

/// The stream a `random` call draws from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `drand48` and `uniform`.
    Uniform,
    /// `rand` and `random` (one stream in glibc).
    Rand,
    /// `mrand48`.
    Mrand48,
    /// `normal`, `gaussian` and `rnoise`.
    Normal,
}

/// The stream a `type` option names. `TYPES` holds the options; the call passes one of them.
pub fn source_for(option: &str) -> Source {
    match option {
        "normal" | "gaussian" | "rnoise" => Source::Normal,
        "rand" | "random" => Source::Rand,
        "mrand48" => Source::Mrand48,
        _ => Source::Uniform,
    }
}

/// The stream of a call with no `type`. `rand` and `rnoise` have one of their own; `random` is uniform.
pub fn default_source(name: &str) -> Source {
    match name {
        "rand" => Source::Rand,
        "rnoise" => Source::Normal,
        _ => Source::Uniform,
    }
}

/// The `org` a `create` option names (C `ff_create`: `xyz` is BSQ, `xzy` is BIL, `zxy` is BIP).
pub fn org_named(option: &str) -> Org {
    match option {
        "bil" | "xzy" => Org::Bil,
        "bip" | "zxy" => Org::Bip,
        _ => Org::Bsq,
    }
}

/// The `format` a `create` option names.
pub fn format_named(option: &str) -> Format {
    match option {
        "byte" => Format::Byte,
        "short" => Format::Short,
        "long" => Format::Long,
        "float" => Format::Float,
        "double" => Format::Double,
        _ => Format::Int,
    }
}

/// The arguments of `create` after `parse_args`, with C's defaults.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CreateSpec {
    /// The sizes. C keeps them in `size_t`, and an INT argument is written into their low four bytes,
    /// so a negative one arrives as `2^32` minus its magnitude.
    pub x: u64,
    pub y: u64,
    pub z: u64,
    pub org: Org,
    pub format: Format,
    pub start: f64,
    pub step: f64,
    /// C `init`: when zero, the cube is zero-filled and not counted up.
    pub init: bool,
}

/// C `ff_create`: a zeroed cube, then `start + count * step` in order of `z`, `y`, `x` when `init`.
pub fn create(spec: CreateSpec) -> Result<Var, Refusal> {
    let CreateSpec {
        x,
        y,
        z,
        org,
        format,
        start,
        step,
        init,
    } = spec;
    // The product must fit in `size_t`. A zero dimension makes it zero, which is not an overflow.
    if x != 0 && y != 0 && z != 0 && (x > u64::MAX / y || x * y > u64::MAX / z) {
        return Err(Refusal::Error(format!(
            "create(): dimensions too large: {x}x{y}x{z}\n"
        )));
    }
    let dsize = x.wrapping_mul(y).wrapping_mul(z);
    if x == 0 && y == 0 && z == 0 {
        return Err(Refusal::Error(format!(
            "create(): invalid dimensions: {x}x{y}x{z}\n"
        )));
    }
    let shape = Shape::new(to_usize(x)?, to_usize(y)?, to_usize(z)?);
    let mut data =
        ArrayData::zeroed(format, to_usize(dsize)?).map_err(|_| allocation_error(format, dsize))?;
    if init {
        if step == 0.0 {
            // Element 0 holds `start`, and the rest are copies of it.
            fill(&mut data, start);
        } else if org == Org::Bsq {
            // In BSQ the buffer position is the count itself, so the counted values run in storage order.
            count_in_order(&mut data, start, step);
        } else {
            let mut count: u64 = 0;
            for k in 0..shape.bands() {
                for j in 0..shape.lines() {
                    for i in 0..shape.samples() {
                        let v = count as f64 * step + start;
                        count += 1;
                        set(&mut data, element_index(org, shape, i, j, k)?, v);
                    }
                }
            }
        }
    }
    Ok(Var::Array(Array::new(org, shape, data)?))
}

/// C `ff_replicate` (`clone`): the object tiled `x` by `y` by `z` times, in its own order and format.
/// A string or a text is `replicate_text`, which takes the counts as they are.
pub fn clone(object: &Var, x: i32, y: i32, z: i32) -> Result<Var, Refusal> {
    match object {
        // C `ff_replicate` checks a text or a string before it dispatches: a negative x, or a y of
        // zero or less, is "Bad dimension value" (fix #82).
        Var::Str(_) | Var::Text(_) if x < 0 || y <= 0 => {
            Err(Refusal::Error("Bad dimension value".to_owned()))
        }
        Var::Str(text) => replicate_text(std::slice::from_ref(text), true, x, y),
        Var::Text(text) => replicate_text(text.rows(), false, x, y),
        Var::Array(array) => replicate_array(array, x, y, z),
        Var::Struct(_) => Err(Refusal::Error("Invalid replication object".to_owned())),
    }
}

/// C `replicate_text`. A string with `y` of 1 gives a string. Otherwise the result is a text of
/// `rows * y` lines, each line repeated `x` times.
fn replicate_text(lines: &[Vec<u8>], is_string: bool, x: i32, y: i32) -> Result<Var, Refusal> {
    // The caller has checked x >= 0 and y >= 1 (C `ff_replicate`).
    if is_string && y == 1 {
        let text: &[u8] = lines.first().map_or(&[], Vec::as_slice);
        return Ok(Var::Str(text.repeat(usize::try_from(x).unwrap_or(0))));
    }
    let (x, y) = (x as usize, y as usize);
    let mut out = Vec::with_capacity(lines.len() * y);
    for _ in 0..y {
        for line in lines {
            out.push(line.repeat(x));
        }
    }
    Ok(Var::Text(TextArray::new(out)))
}

/// `replicate_array`: element `(i, j, k)` of the result is element `(i mod sx, j mod sy, k mod sz)`
/// of the object. C's copy loops give this for every case the oracle shows.
fn replicate_array(array: &Array, x: i32, y: i32, z: i32) -> Result<Var, Refusal> {
    if x <= 0 || y <= 0 || z <= 0 {
        return Err(Refusal::Error("Bad dimension value".to_owned()));
    }
    let (x, y, z) = (x as usize, y as usize, z as usize);
    let src = array.shape();
    let out = Shape::new(src.samples() * x, src.lines() * y, src.bands() * z);
    let org = array.org();
    let count = out.element_count()?;
    // For each element of the result, the element of the object it copies.
    let mut from = Vec::new();
    from.try_reserve_exact(count)
        .map_err(|_| Refusal::NotPorted(format!("clone of {count} elements")))?;
    from.resize(count, 0);
    for k in 0..out.bands() {
        for j in 0..out.lines() {
            for i in 0..out.samples() {
                let dst = element_index(org, out, i, j, k)?;
                from[dst] = element_index(
                    org,
                    src,
                    i % src.samples(),
                    j % src.lines(),
                    k % src.bands(),
                )?;
            }
        }
    }
    Ok(Var::Array(Array::new(
        org,
        out,
        gather(array.data(), &from),
    )?))
}

/// The elements of `data` at the positions `from`, in that order.
fn gather(data: &ArrayData, from: &[usize]) -> ArrayData {
    match data {
        ArrayData::Byte(v) => ArrayData::Byte(from.iter().map(|&i| v[i]).collect()),
        ArrayData::Short(v) => ArrayData::Short(from.iter().map(|&i| v[i]).collect()),
        ArrayData::Int(v) => ArrayData::Int(from.iter().map(|&i| v[i]).collect()),
        ArrayData::Long(v) => ArrayData::Long(from.iter().map(|&i| v[i]).collect()),
        ArrayData::Float(v) => ArrayData::Float(from.iter().map(|&i| v[i]).collect()),
        ArrayData::Double(v) => ArrayData::Double(from.iter().map(|&i| v[i]).collect()),
    }
}

/// C `saturate(v, lo, hi)`: `v > lo ? (v < hi ? v : hi) : lo`. NaN takes `lo`.
fn saturate(v: f64, lo: f64, hi: f64) -> f64 {
    if v > lo {
        if v < hi { v } else { hi }
    } else {
        lo
    }
}

/// C's `(long)` of a double that has been saturated to `[LONG_MIN, MAXLONG]`. A value at `2^63`, which
/// is what `MAXLONG` becomes as a double, gives `LONG_MIN` on x86.
fn long_of(v: f64) -> i64 {
    if (-LONG_LIMIT..LONG_LIMIT).contains(&v) {
        v as i64
    } else {
        i64::MIN
    }
}

/// Stores `v` at `index` in the format of `data`, as C `ff_create` does: saturated for an integer
/// format, rounded for a float, and kept for a double.
fn set(data: &mut ArrayData, index: usize, v: f64) {
    match data {
        ArrayData::Byte(d) => d[index] = byte_of(v),
        ArrayData::Short(d) => d[index] = short_of(v),
        ArrayData::Int(d) => d[index] = int_of(v),
        ArrayData::Long(d) => d[index] = long_value_of(v),
        ArrayData::Float(d) => d[index] = v as f32,
        ArrayData::Double(d) => d[index] = v,
    }
}

/// [`set`] at buffer position `p` = count, for every `p`, with `v = count * step + start`: the same
/// conversion as [`set`], with the format matched once rather than per element.
fn count_in_order(data: &mut ArrayData, start: f64, step: f64) {
    let value = |count: usize| count as f64 * step + start;
    match data {
        ArrayData::Byte(d) => {
            for (p, slot) in d.iter_mut().enumerate() {
                *slot = byte_of(value(p));
            }
        }
        ArrayData::Short(d) => {
            for (p, slot) in d.iter_mut().enumerate() {
                *slot = short_of(value(p));
            }
        }
        ArrayData::Int(d) => {
            for (p, slot) in d.iter_mut().enumerate() {
                *slot = int_of(value(p));
            }
        }
        ArrayData::Long(d) => {
            for (p, slot) in d.iter_mut().enumerate() {
                *slot = long_value_of(value(p));
            }
        }
        ArrayData::Float(d) => {
            for (p, slot) in d.iter_mut().enumerate() {
                *slot = value(p) as f32;
            }
        }
        ArrayData::Double(d) => {
            for (p, slot) in d.iter_mut().enumerate() {
                *slot = value(p);
            }
        }
    }
}

/// [`set`] at every index: the value is converted once, and the buffer is filled.
fn fill(data: &mut ArrayData, v: f64) {
    match data {
        ArrayData::Byte(d) => d.fill(byte_of(v)),
        ArrayData::Short(d) => d.fill(short_of(v)),
        ArrayData::Int(d) => d.fill(int_of(v)),
        ArrayData::Long(d) => d.fill(long_value_of(v)),
        ArrayData::Float(d) => d.fill(v as f32),
        ArrayData::Double(d) => d.fill(v),
    }
}

fn byte_of(v: f64) -> u8 {
    saturate(v, 0.0, 255.0) as u8
}

fn short_of(v: f64) -> i16 {
    saturate(v, -32768.0, 32767.0) as i16
}

fn int_of(v: f64) -> i32 {
    saturate(v, -2_147_483_648.0, 2_147_483_647.0) as i32
}

fn long_value_of(v: f64) -> i64 {
    long_of(saturate(v, -LONG_LIMIT, LONG_LIMIT))
}

/// Bytes per element of `format` (C `NBYTES`). `create` takes only the six formats listed here.
fn element_bytes(format: Format) -> u64 {
    match format {
        Format::Byte => 1,
        Format::Short => 2,
        Format::Int | Format::Float => 4,
        _ => 8,
    }
}

/// C's `Unable to allocate` message. C prints the byte count as a signed long, and a count that
/// overflows `size_t` wraps first.
fn allocation_error(format: Format, elements: u64) -> Refusal {
    let bytes = elements.wrapping_mul(element_bytes(format)) as i64;
    Refusal::Error(format!(
        "Unable to allocate {bytes} bytes: Cannot allocate memory"
    ))
}

/// A size as a `usize`. Every size here comes from a `u32` or a product checked against `u64`.
fn to_usize(value: u64) -> Result<usize, Refusal> {
    usize::try_from(value).map_err(|_| Refusal::NotPorted(format!("size {value}")))
}

/// The first element of a numeric array, as C's `extract_*(v, 0)` reads it.
fn first_element(var: &Var) -> Option<Number> {
    let Var::Array(array) = var else {
        return None;
    };
    Some(match array.data() {
        ArrayData::Byte(d) => Number::Integer(i64::from(*d.first()?)),
        ArrayData::Short(d) => Number::Integer(i64::from(*d.first()?)),
        ArrayData::Int(d) => Number::Integer(i64::from(*d.first()?)),
        ArrayData::Long(d) => Number::Integer(*d.first()?),
        ArrayData::Float(d) => Number::Real(f64::from(*d.first()?)),
        ArrayData::Double(d) => Number::Real(*d.first()?),
    })
}

/// C `extract_double(v, 0)`. Zero for an array with no elements.
pub fn first_double(var: &Var) -> f64 {
    first_element(var).map_or(0.0, Number::to_f64)
}

/// C `extract_int(v, 0)`: an integer truncated to 32 bits, or a real through `(int)`.
pub fn first_int(var: &Var) -> i32 {
    match first_element(var) {
        Some(Number::Integer(i)) => i as i32,
        Some(Number::Real(r)) => float_to_int(r),
        None => 0,
    }
}

/// C `ff_random`: `x` by `y` by `z` floats (BSQ) from the stream `source`. A `seed` reseeds the stream
/// first: `srandom` for `rand` and `random`, and `srand48` for the others. `name` is the function's name
/// in the messages.
pub fn random(
    rng: &mut Rng,
    name: &str,
    dims: [i32; 3],
    seed: Option<i32>,
    source: Source,
) -> Result<Var, Refusal> {
    for (value, key) in dims.iter().zip(["x", "y", "z"]) {
        if *value <= 0 {
            return Err(Refusal::Error(format!(
                "{name}(): Invalid value for \"{key}\""
            )));
        }
    }
    let [x, y, z] = dims.map(|value| value as usize);
    let count = x
        .checked_mul(y)
        .and_then(|product| product.checked_mul(z))
        .ok_or_else(|| Refusal::NotPorted(format!("random of {x}x{y}x{z} elements")))?;
    let mut data: Vec<f32> = Vec::new();
    data.try_reserve_exact(count)
        .map_err(|_| allocation_error(Format::Float, count as u64))?;
    if let Some(seed) = seed {
        match source {
            Source::Rand => rng.srandom(seed as u32),
            _ => rng.srand48(i64::from(seed)),
        }
    }
    for _ in 0..count {
        data.push(match source {
            Source::Uniform => rng.drand48() as f32,
            Source::Rand => rng.random() as f32,
            Source::Mrand48 => rng.mrand48() as f32,
            Source::Normal => rng.g_random(),
        });
    }
    Ok(Var::Array(Array::new(
        Org::Bsq,
        Shape::new(x, y, z),
        ArrayData::Float(data),
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(rng: &mut Rng, n: usize) -> Vec<i32> {
        (0..n).map(|_| rng.random()).collect()
    }

    #[test]
    fn srandom_one_is_glibc_s_default_stream() {
        // glibc's `rand()` with seed 1 (the stream C's `random(type=rand, seed=1)` shows).
        let mut rng = Rng::default();
        rng.srandom(1);
        assert_eq!(
            values(&mut rng, 3),
            [1_804_289_383, 846_930_886, 1_681_692_777]
        );
    }

    #[test]
    fn srandom_zero_is_srandom_one() {
        let mut a = Rng::default();
        let mut b = Rng::default();
        a.srandom(0);
        b.srandom(1);
        assert_eq!(values(&mut a, 5), values(&mut b, 5));
    }

    #[test]
    fn a_seed_past_int_range_starts_with_a_negative_word() {
        // The C oracle's `random(seed=-1, type=random)` gives 254925627 as its first value.
        let mut rng = Rng::default();
        rng.srandom(u32::MAX);
        assert_eq!(rng.random(), 254_925_627);
    }

    #[test]
    fn drand48_seven_matches_the_stream_c_shows() {
        let mut rng = Rng::default();
        rng.srand48(7);
        assert_eq!(rng.next48(), 74_997_374_079_233);
        assert_eq!(rng.next48(), 191_975_850_533_752);
    }

    #[test]
    fn mrand48_with_a_negative_seed_is_signed() {
        let mut rng = Rng::default();
        rng.srand48(-5);
        assert_eq!(rng.mrand48(), -786_767_173);
        assert_eq!(rng.mrand48(), 974_741_364);
    }

    #[test]
    fn count_in_order_matches_the_element_setter_in_every_format() {
        for format in [
            Format::Byte,
            Format::Short,
            Format::Int,
            Format::Long,
            Format::Float,
            Format::Double,
        ] {
            for (start, step) in [
                (0.0, 1.0),
                (250.0, 3.0),
                (-7.5, 0.5),
                (1e10, 1e9),
                (-2.0, -1.25),
            ] {
                let mut fast = ArrayData::zeroed(format, 9).expect("allocated");
                count_in_order(&mut fast, start, step);
                let mut slow = ArrayData::zeroed(format, 9).expect("allocated");
                for p in 0..9 {
                    set(&mut slow, p, p as f64 * step + start);
                }
                assert_eq!(fast, slow, "{format:?} start {start} step {step}");
            }
        }
    }

    #[test]
    fn create_saturates_and_counts_in_z_y_x_order() {
        let var = create(CreateSpec {
            x: 2,
            y: 2,
            z: 1,
            org: Org::Bsq,
            format: Format::Byte,
            start: -5.0,
            step: 100.0,
            init: true,
        })
        .expect("created");
        let Var::Array(array) = var else {
            panic!("an array")
        };
        assert_eq!(array.data(), &ArrayData::Byte(vec![0, 95, 195, 255]));
    }

    #[test]
    fn create_long_past_max_gives_long_min() {
        // C `(long)` of `2^63` on x86.
        assert_eq!(long_of(saturate(1e30, -LONG_LIMIT, LONG_LIMIT)), i64::MIN);
        assert_eq!(long_of(-LONG_LIMIT), i64::MIN);
        assert_eq!(long_of(-3.9), -3);
    }

    #[test]
    fn create_rejects_an_empty_shape_but_allows_a_zero_side() {
        let empty = CreateSpec {
            x: 0,
            y: 0,
            z: 0,
            org: Org::Bsq,
            format: Format::Int,
            start: 0.0,
            step: 1.0,
            init: true,
        };
        assert_eq!(
            create(empty),
            Err(Refusal::Error(
                "create(): invalid dimensions: 0x0x0\n".to_owned()
            ))
        );
        let zero_side = CreateSpec {
            x: 0,
            y: 2,
            z: 2,
            ..empty
        };
        assert!(create(zero_side).is_ok());
    }

    #[test]
    fn clone_tiles_in_the_object_order() {
        let base = create(CreateSpec {
            x: 2,
            y: 2,
            z: 1,
            org: Org::Bil,
            format: Format::Int,
            start: 1.0,
            step: 1.0,
            init: true,
        })
        .expect("created");
        let Var::Array(out) = clone(&base, 2, 1, 1).expect("cloned") else {
            panic!("an array")
        };
        assert_eq!(out.shape(), Shape::new(4, 2, 1));
        assert_eq!(out.org(), Org::Bil);
        // Logical rows of the result: 1 2 1 2 / 3 4 3 4.
        assert_eq!(out.element(0, 0, 0).expect("in range"), 1.0);
        assert_eq!(out.element(3, 0, 0).expect("in range"), 2.0);
        assert_eq!(out.element(2, 1, 0).expect("in range"), 3.0);
    }

    #[test]
    fn clone_refuses_a_zero_count_and_takes_text_as_it_is() {
        let scalar = Var::Str(b"abc".to_vec());
        // C `ff_replicate`: a string or text with y of zero or less is "Bad dimension value".
        assert_eq!(
            clone(&scalar, 2, 0, 1),
            Err(Refusal::Error("Bad dimension value".to_owned()))
        );
        assert_eq!(
            clone(&scalar, -1, 1, 1),
            Err(Refusal::Error("Bad dimension value".to_owned()))
        );
        assert_eq!(clone(&scalar, 2, 1, 1), Ok(Var::Str(b"abcabc".to_vec())));
        let one = create(CreateSpec {
            x: 1,
            y: 1,
            z: 1,
            org: Org::Bsq,
            format: Format::Int,
            start: 1.0,
            step: 1.0,
            init: true,
        })
        .expect("created");
        assert_eq!(
            clone(&one, 0, 1, 1),
            Err(Refusal::Error("Bad dimension value".to_owned()))
        );
    }

    #[test]
    fn random_refuses_a_zero_dimension_with_the_function_name() {
        let mut rng = Rng::default();
        assert_eq!(
            random(&mut rng, "rand", [3, -1, 1], None, Source::Rand),
            Err(Refusal::Error("rand(): Invalid value for \"y\"".to_owned()))
        );
    }
}

/// Kani proofs for `create` (PERF2): the value written at each element. The counted fill is proved on
/// a 2 x 2 x 2 cube, one harness per organization (a symbolic organization makes the solver time out),
/// with every format and two start/step pairs. The dimension-overflow refusal is not proved: the
/// symbolic formatting of its message times out (see the port report).
#[cfg(kani)]
mod kani_proofs {
    use super::*;

    /// A counted cube holds `start + count * step` at the element the walk reaches on the `count`-th
    /// step. The walk is C's: z outermost, then y, then x, and each value is converted as `set` does.
    /// BSQ takes the buffer position as the count; the other organizations take the element index.
    fn check_counted_fill(org: Org) {
        for format in [
            Format::Byte,
            Format::Short,
            Format::Int,
            Format::Long,
            Format::Float,
            Format::Double,
        ] {
            for (start, step) in [(-7.5, 0.5), (250.0, 3.0)] {
                let Ok(Var::Array(array)) = create(CreateSpec {
                    x: 2,
                    y: 2,
                    z: 2,
                    org,
                    format,
                    start,
                    step,
                    init: true,
                }) else {
                    panic!("a 2 x 2 x 2 cube is allocated");
                };
                let shape = Shape::new(2, 2, 2);
                assert_eq!(array.shape(), shape);
                assert_eq!(array.org(), org);
                assert_eq!(array.format(), format);

                let mut count = 0usize;
                for k in 0..shape.bands() {
                    for j in 0..shape.lines() {
                        for i in 0..shape.samples() {
                            let v = count as f64 * step + start;
                            count += 1;
                            let mut reference = ArrayData::zeroed(format, 1).expect("one element");
                            set(&mut reference, 0, v);
                            let expected = reference.value_at(0).expect("one element");
                            let got = array.element(i, j, k).expect("inside the cube");
                            assert_eq!(
                                got, expected,
                                "element ({i}, {j}, {k}) of {org:?} {format:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn create_counts_each_value_at_its_walk_position_bsq() {
        check_counted_fill(Org::Bsq);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn create_counts_each_value_at_its_walk_position_bil() {
        check_counted_fill(Org::Bil);
    }

    #[kani::proof]
    #[kani::unwind(10)]
    fn create_counts_each_value_at_its_walk_position_bip() {
        check_counted_fill(Org::Bip);
    }
}
