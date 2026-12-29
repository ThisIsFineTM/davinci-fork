//! Length, sum, average and sort.
//!
//! To port from: `c/ff.c` (`v_length`, `ff_length`), `c/ff_avg.c` (`ff_avg2`, for `sum` and `avg`),
//! `c/ff_sort.c` (`ff_sort`, `quicksort`, `reorgByIndex`, `check_sort_objects`), `c/pp_math.c`
//! (`extract_float`), `c/rpos.c` (the reduction's position map). `HasValue` (`c/symbol.c`) is in
//! `davinci-lang`, where the evaluator knows which values are unset.
//!
//! Not ported, and refused by the caller: `stddev` and the `both=` struct of `avg` (`ff_avg2` builds
//! the struct for `avg` and `stddev`; `sum` ignores `both=`, as C does). `sort` keeps the order of
//! `long` keys with C's `cmp_long`, and places a cube with all three axes longer than one by flat
//! position, as C's `reorgByIndex` does after the fix for `sort(create(2,3,4))`.

use davinci_core::{
    Array, ArrayData, CoreError, Org, Shape, TextArray, Var, element_coordinates, element_index,
};

/// The options of `axis=` for `sum` and `avg`, in C's order (`ff_avg2`).
pub const AXES: &[&str] = &[
    "x", "y", "z", "xy", "yx", "xz", "zx", "yz", "zy", "xyz", "xzy", "yxz", "yzx", "zxy", "zyx",
];

/// C `v_length` (`c/ff.c`): what `length()` counts. A structure counts its fields, a text its
/// lines, a string its bytes up to a NUL (C `strlen`), and a numeric cube its elements.
pub fn length(var: &Var) -> usize {
    match var {
        Var::Array(array) => array.data().len(),
        Var::Str(bytes) => bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len()),
        Var::Text(text) => text.len(),
        Var::Struct(structure) => structure.len(),
    }
}

/// The axes a reduction sums over: C `XAXIS`, `YAXIS` and `ZAXIS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Axes {
    pub x: bool,
    pub y: bool,
    pub z: bool,
}

impl Axes {
    /// Every axis: what `sum` and `avg` reduce when no `axis=` is given.
    pub const ALL: Self = Self {
        x: true,
        y: true,
        z: true,
    };

    /// The axes an `axis=` option names. C looks for each letter in the option, either case.
    pub fn named(option: &str) -> Self {
        Self {
            x: option.contains(['x', 'X']),
            y: option.contains(['y', 'Y']),
            z: option.contains(['z', 'Z']),
        }
    }
}

/// Which reduction `ff_avg2` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    Sum,
    Avg,
}

/// One element as C's `extract_float` reads it: converted to `float`, then widened to double by the
/// caller. Summing a double array this way is why C's sums are only float-accurate.
fn element_as_float(data: &ArrayData, i: usize) -> f32 {
    match data {
        ArrayData::Byte(v) => f32::from(v[i]),
        ArrayData::Short(v) => f32::from(v[i]),
        ArrayData::Int(v) => v[i] as f32,
        ArrayData::Long(v) => v[i] as f32,
        ArrayData::Float(v) => v[i],
        ArrayData::Double(v) => v[i] as f32,
    }
}

/// The first element as C's `extract_float(v, 0)`. `None` for an empty array.
pub fn first_float(array: &Array) -> Option<f32> {
    let data = array.data();
    (!data.is_empty()).then(|| element_as_float(data, 0))
}

/// C `ff_avg2` for `sum` and `avg`, with `both=` and `stddev` left out. The elements are summed in
/// storage order, each as a float (`extract_float`) and accumulated in double. `ignore` drops every
/// element equal to it, compared in double. The result is a double cube of the same organization,
/// with each reduced axis one long. `avg` divides by the count of the kept elements, or gives 0.
pub fn reduce(
    array: &Array,
    axes: Axes,
    kind: Reduction,
    ignore: Option<f64>,
) -> Result<Array, CoreError> {
    let org = array.org();
    let shape = array.shape();
    let out = Shape::new(
        if axes.x { 1 } else { shape.samples() },
        if axes.y { 1 } else { shape.lines() },
        if axes.z { 1 } else { shape.bands() },
    );
    let len = out.element_count()?;
    let mut sums = vec![0.0_f64; len];
    let mut counts = vec![0_usize; len];
    // The elements are visited in storage order, which is the order C adds them in. Walking the
    // storage axes as nested loops gives each element's output index without dividing: a reduced
    // axis adds nothing to it, and a kept axis adds its index times the output's stride on that axis.
    let order = davinci_core::array::storage_order(org, shape);
    let reduced = order.map(|(k, _)| match k {
        0 => axes.x,
        1 => axes.y,
        _ => axes.z,
    });
    let mut out_sizes = [1_usize; 3];
    for p in 0..3 {
        if !reduced[p] {
            out_sizes[p] = order[p].1;
        }
    }
    let strides = [1, out_sizes[0], out_sizes[0] * out_sizes[1]];
    let step = [0, 1, 2].map(|p| if reduced[p] { 0 } else { strides[p] });
    let sweep = Sweep {
        n0: order[0].1,
        n1: order[1].1,
        n2: order[2].1,
        step,
        ignore,
    };
    match array.data() {
        ArrayData::Byte(v) => sweep.run(v, &mut sums, &mut counts, f32::from),
        ArrayData::Short(v) => sweep.run(v, &mut sums, &mut counts, f32::from),
        ArrayData::Int(v) => sweep.run(v, &mut sums, &mut counts, |x: i32| x as f32),
        ArrayData::Long(v) => sweep.run(v, &mut sums, &mut counts, |x: i64| x as f32),
        ArrayData::Float(v) => sweep.run(v, &mut sums, &mut counts, |x: f32| x),
        ArrayData::Double(v) => sweep.run(v, &mut sums, &mut counts, |x: f64| x as f32),
    }
    if kind == Reduction::Avg {
        for (sum, count) in sums.iter_mut().zip(&counts) {
            *sum = if *count > 0 {
                *sum / *count as f64
            } else {
                0.0
            };
        }
    }
    Array::new(org, out, ArrayData::Double(sums))
}

/// The walk of a cube's storage for [`reduce`]: `n0`, `n1` and `n2` are the sizes of the storage axes,
/// fastest first, and `step` is what each storage index adds to the output index.
struct Sweep {
    n0: usize,
    n1: usize,
    n2: usize,
    step: [usize; 3],
    ignore: Option<f64>,
}

impl Sweep {
    /// Adds every element of `values` into its output element, in storage order. `to_f32` is C's
    /// `extract_float` for the element's format; the sum itself is in double.
    fn run<T: Copy>(
        &self,
        values: &[T],
        sums: &mut [f64],
        counts: &mut [usize],
        to_f32: impl Fn(T) -> f32,
    ) {
        let [s0, s1, s2] = self.step;
        for a2 in 0..self.n2 {
            for a1 in 0..self.n1 {
                let base = a1 * s1 + a2 * s2;
                let row = &values[(a1 + self.n1 * a2) * self.n0..][..self.n0];
                if s0 == 0 {
                    // Every element of the row goes to one output element. Its running sum is kept in
                    // a register, which adds in the same order as updating it in place.
                    let mut acc = sums[base];
                    let mut kept = counts[base];
                    for &v in row {
                        let x = f64::from(to_f32(v));
                        if self.ignore.is_some_and(|g| g == x) {
                            continue;
                        }
                        acc += x;
                        kept += 1;
                    }
                    sums[base] = acc;
                    counts[base] = kept;
                } else {
                    for (a0, &v) in row.iter().enumerate() {
                        let x = f64::from(to_f32(v));
                        if self.ignore.is_some_and(|g| g == x) {
                            continue;
                        }
                        let j = base + a0 * s0;
                        sums[j] += x;
                        counts[j] += 1;
                    }
                }
            }
        }
    }
}

/// Why `sort` gives no result (C's `NULL`), or a case the port does not do yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SortError {
    /// C `check_sort_objects`: the object and `by` do not match in shape.
    Dimensions,
    /// C: the object, or the values sorted by, are neither a numeric cube nor a text.
    ObjectType,
    /// A case the port does not do; the reason says what C does.
    NotPorted(&'static str),
}

/// C `ff_sort`: the object in sorted order. With `by`, the order is that of the values of `by`;
/// otherwise it is that of the object's own values. A `descend` above zero reverses the order, ties
/// included. Ties keep the order C's quicksort leaves them in.
pub fn sort(object: &Var, by: Option<&Var>, descend: f32) -> Result<Var, SortError> {
    if let Some(by) = by {
        check_objects(object, by)?;
    }
    let sorted_by = by.unwrap_or(object);
    let order = match sorted_by {
        Var::Array(keys) => numeric_order(keys, descend)?,
        Var::Text(rows) => text_order(rows, descend),
        _ => return Err(SortError::ObjectType),
    };
    match object {
        Var::Array(array) => {
            let index = dims(by.unwrap_or(object)).ok_or(SortError::ObjectType)?;
            let data = reorg_by_index(array, index, &order)?;
            Ok(Var::Array(
                Array::new(array.org(), array.shape(), data).map_err(|_| {
                    SortError::NotPorted("sort: result does not fit the object's shape")
                })?,
            ))
        }
        Var::Text(text) => {
            let rows = text.rows();
            let sorted = order
                .iter()
                .map(|&j| rows.get(j).cloned())
                .collect::<Option<Vec<_>>>()
                .ok_or(SortError::NotPorted("sort: text index out of range"))?;
            Ok(Var::Text(TextArray::new(sorted)))
        }
        _ => Err(SortError::ObjectType),
    }
}

/// C `check_sort_objects`: each axis of `by` is either the object's or one long, and `by` is not a
/// single element. A text counts as one sample by its lines by one band; anything else as no axes.
fn check_objects(object: &Var, by: &Var) -> Result<(), SortError> {
    let (ox, oy, oz) = dims_or_zero(object);
    let (bx, by_, bz) = dims_or_zero(by);
    let mismatch = (bx != ox && bx != 1)
        || (by_ != oy && by_ != 1)
        || (bz != oz && bz != 1)
        || bx.saturating_mul(by_).saturating_mul(bz) == 1;
    if mismatch {
        Err(SortError::Dimensions)
    } else {
        Ok(())
    }
}

/// The shape C's `GetX`, `GetY` and `GetZ` read from a value, or zeros for a value that is neither
/// a numeric cube nor a text.
fn dims_or_zero(var: &Var) -> (usize, usize, usize) {
    dims(var).map_or((0, 0, 0), |shape| {
        (shape.samples(), shape.lines(), shape.bands())
    })
}

/// The shape of a numeric cube, or of a text as one sample by its lines by one band.
fn dims(var: &Var) -> Option<Shape> {
    match var {
        Var::Array(array) => Some(array.shape()),
        Var::Text(text) => Some(Shape::new(1, text.len(), 1)),
        _ => None,
    }
}

/// Positions in the sorted order of the keys of a numeric cube, after C's quicksort and the descend
/// flip. The keys are read in BSQ order (C converts a non-BSQ sort variable to BSQ first), so the
/// positions are BSQ positions of the cube's own coordinates.
fn numeric_order(keys: &Array, descend: f32) -> Result<Vec<usize>, SortError> {
    let (org, shape, data) = (keys.org(), keys.shape(), keys.data());
    let n = data.len();
    let mut order: Vec<usize> = (0..n).collect();
    if n == 0 {
        return Ok(order);
    }
    let positions = (0..n)
        .map(|k| {
            let (x, y, z) = element_coordinates(Org::Bsq, shape, k);
            element_index(org, shape, x, y, z)
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| SortError::NotPorted("sort: key position out of range"))?;
    match data {
        ArrayData::Byte(v) => {
            let mut k: Vec<u8> = positions.iter().map(|&p| v[p]).collect();
            quicksort(&mut k, &mut order, cmp_ord);
        }
        ArrayData::Short(v) => {
            let mut k: Vec<i16> = positions.iter().map(|&p| v[p]).collect();
            quicksort(&mut k, &mut order, cmp_ord);
        }
        ArrayData::Int(v) => {
            let mut k: Vec<i32> = positions.iter().map(|&p| v[p]).collect();
            quicksort(&mut k, &mut order, cmp_ord);
        }
        ArrayData::Float(v) => {
            let mut k: Vec<f32> = positions.iter().map(|&p| v[p]).collect();
            quicksort(&mut k, &mut order, cmp_ord);
        }
        ArrayData::Double(v) => {
            let mut k: Vec<f64> = positions.iter().map(|&p| v[p]).collect();
            quicksort(&mut k, &mut order, cmp_ord);
        }
        ArrayData::Long(v) => {
            let mut k: Vec<i64> = positions.iter().map(|&p| v[p]).collect();
            quicksort(&mut k, &mut order, cmp_ord);
        }
    }
    flip_if_descending(&mut order, descend);
    Ok(order)
}

/// Positions in the sorted order of the lines of a text: C's `strcmp` order, then the descend flip.
fn text_order(rows: &TextArray, descend: f32) -> Vec<usize> {
    let mut keys: Vec<&[u8]> = rows.rows().iter().map(Vec::as_slice).collect();
    let mut order: Vec<usize> = (0..keys.len()).collect();
    quicksort(&mut keys, &mut order, cmp_str);
    flip_if_descending(&mut order, descend);
    order
}

/// C's `if (descend > 0)` flip: the first half and the second half of the order swap ends.
fn flip_if_descending(order: &mut [usize], descend: f32) {
    if descend > 0.0 {
        let n = order.len();
        for i in 0..n / 2 {
            order.swap(i, n - i - 1);
        }
    }
}

/// C's `cmp_byte`, `cmp_int` and the others: -1, 0 or 1, with two values that are not ordered
/// (a NaN) comparing equal.
fn cmp_ord<T: PartialOrd>(a: &T, b: &T) -> i32 {
    if a > b {
        1
    } else if a < b {
        -1
    } else {
        0
    }
}

/// C's `cmp_string`: `strcmp` of two strings, which end at their first NUL.
fn cmp_str(a: &&[u8], b: &&[u8]) -> i32 {
    let until_nul = |s: &[u8]| s.iter().position(|&c| c == 0).unwrap_or(s.len());
    let (a, b) = (&a[..until_nul(a)], &b[..until_nul(b)]);
    match a.cmp(b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// C `ff_sort`'s quicksort, adapted from Kernighan and Ritchie. It swaps the keys and the order
/// together, so the order records where each key came from. The partitions are disjoint, so the
/// explicit stack below gives the same result as C's recursion.
fn quicksort<T>(keys: &mut [T], order: &mut [usize], cmp: fn(&T, &T) -> i32) {
    fn swap_pair<T>(keys: &mut [T], order: &mut [usize], i: isize, j: isize) {
        let (i, j) = (i as usize, j as usize);
        keys.swap(i, j);
        order.swap(i, j);
    }
    let mut pending: Vec<(isize, isize)> = vec![(0, keys.len() as isize - 1)];
    while let Some((left, right)) = pending.pop() {
        if left > right {
            continue;
        }
        swap_pair(keys, order, left, (left + right) / 2);
        let mut last = left;
        for i in left + 1..=right {
            if cmp(&keys[i as usize], &keys[left as usize]) < 0 {
                last += 1;
                swap_pair(keys, order, last, i);
            }
        }
        swap_pair(keys, order, left, last);
        pending.push((left, last - 1));
        pending.push((last + 1, right));
    }
}

/// C `reorgByIndex`: the object's elements placed by the sort order. The index shape says which
/// axes the order runs along (an axis one long is kept in place). The writes are C's, in C's order,
/// so a position no write reaches stays zero.
fn reorg_by_index(
    object: &Array,
    index: Shape,
    sort_list: &[usize],
) -> Result<ArrayData, SortError> {
    let (org, shape) = (object.org(), object.shape());
    let (x, y, z) = (shape.samples(), shape.lines(), shape.bands());
    let (ix, iy, iz) = (index.samples(), index.lines(), index.bands());
    let (do_x, do_y, do_z) = (ix <= 1, iy <= 1, iz <= 1);
    if (!do_x && x != ix) || (!do_y && y != iy) || (!do_z && z != iz) {
        return Err(SortError::NotPorted(
            "sort: C's reorgByIndex gives NULL for these shapes",
        ));
    }
    let data = object.data();
    let dsize = data.len();
    if dsize == 0 {
        return Ok(gather(data, &[]));
    }
    let at = |a: usize, b: usize, c: usize| {
        element_index(org, shape, a, b, c)
            .map_err(|_| SortError::NotPorted("sort: position out of range"))
    };
    let mut from_of: Vec<Option<usize>> = vec![None; dsize];
    let mut put = |to: usize, from: usize| from_of[to] = Some(from);
    if do_x && do_y {
        for (k, &s) in sort_list.iter().enumerate() {
            for i in 0..x {
                for j in 0..y {
                    put(at(i, j, k)?, at(i, j, s)?);
                }
            }
        }
    } else if do_x && do_z {
        for (j, &s) in sort_list.iter().enumerate() {
            for i in 0..x {
                for k in 0..z {
                    put(at(i, j, k)?, at(i, s, k)?);
                }
            }
        }
    } else if do_y && do_z {
        for (i, &s) in sort_list.iter().enumerate() {
            for j in 0..y {
                for k in 0..z {
                    put(at(i, j, k)?, at(s, j, k)?);
                }
            }
        }
    } else if do_x {
        for (cntr, &s) in sort_list.iter().enumerate() {
            for i in 0..x {
                put(at(i, cntr % y, cntr / y)?, at(i, s % y, s / y)?);
            }
        }
    } else if do_y {
        for (cntr, &s) in sort_list.iter().enumerate() {
            for j in 0..y {
                put(at(cntr % x, j, cntr / x)?, at(s % x, j, s / x)?);
            }
        }
    } else if do_z {
        for (cntr, &s) in sort_list.iter().enumerate() {
            for k in 0..z {
                put(at(cntr % x, cntr / x, k)?, at(s % x, s / x, k)?);
            }
        }
    } else {
        // No axis is contiguous, so the index has the object's shape and `sort_list` holds flat
        // positions. C copies one element at a time (`reorgByIndex`, after the fix for #85).
        for (cntr, &s) in sort_list.iter().enumerate() {
            put(cntr, s);
        }
    }
    Ok(gather(data, &from_of))
}

/// The elements of `data` at the positions `from` gives, zero where it gives none (C `calloc`).
fn gather(data: &ArrayData, from: &[Option<usize>]) -> ArrayData {
    fn pick<T: Copy + Default>(values: &[T], from: &[Option<usize>]) -> Vec<T> {
        from.iter()
            .map(|slot| slot.map_or_else(T::default, |i| values[i]))
            .collect()
    }
    match data {
        ArrayData::Byte(v) => ArrayData::Byte(pick(v, from)),
        ArrayData::Short(v) => ArrayData::Short(pick(v, from)),
        ArrayData::Int(v) => ArrayData::Int(pick(v, from)),
        ArrayData::Long(v) => ArrayData::Long(pick(v, from)),
        ArrayData::Float(v) => ArrayData::Float(pick(v, from)),
        ArrayData::Double(v) => ArrayData::Double(pick(v, from)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(rows: &[&str]) -> Var {
        Var::Text(TextArray::new(
            rows.iter().map(|r| r.as_bytes().to_vec()).collect(),
        ))
    }

    fn rows_of(var: &Var) -> Vec<String> {
        match var {
            Var::Text(t) => t
                .rows()
                .iter()
                .map(|r| String::from_utf8_lossy(r).into_owned())
                .collect(),
            other => panic!("expected a text, got {other:?}"),
        }
    }

    // Expected values are C's output: `sort(cat("b1","a1","b2","a2","b3","a3",axis=y),
    // by=cat("1","1","2","2","1","1",axis=y))`, with and without `descend=1`.
    #[test]
    fn text_sorted_by_text_keeps_quicksort_tie_order() {
        let object = text(&["b1", "a1", "b2", "a2", "b3", "a3"]);
        let by = text(&["1", "1", "2", "2", "1", "1"]);
        let asc = sort(&object, Some(&by), 0.0).unwrap();
        assert_eq!(rows_of(&asc), ["a1", "b1", "a3", "b3", "b2", "a2"]);
        let dsc = sort(&object, Some(&by), 1.0).unwrap();
        assert_eq!(rows_of(&dsc), ["a2", "b2", "b3", "a3", "b1", "a1"]);
    }

    // C: `sort(cat("c","a","b",axis=y), by=cat("q","r","s",axis=y), descend=1)` gives b a c.
    #[test]
    fn text_sorted_by_ascending_keys_then_flipped() {
        let object = text(&["c", "a", "b"]);
        let by = text(&["q", "r", "s"]);
        let dsc = sort(&object, Some(&by), 1.0).unwrap();
        assert_eq!(rows_of(&dsc), ["b", "a", "c"]);
    }

    #[test]
    fn long_keys_sort_ascending() {
        let long = Array::new(
            Org::Bsq,
            Shape::new(3, 1, 1),
            ArrayData::Long(vec![2, 1, 3]),
        )
        .unwrap();
        let sorted = sort(&Var::Array(long), None, 0.0).unwrap();
        let Var::Array(sorted) = sorted else {
            panic!("an array");
        };
        assert_eq!(sorted.data(), &ArrayData::Long(vec![1, 2, 3]));
    }

    // C: sorting 23..0 by its own values gives 0..23 in the same shape (flat positions).
    #[test]
    fn three_dimensional_cube_sorts_by_flat_position() {
        let values: Vec<i32> = (0..24).rev().collect();
        let cube = Array::new(Org::Bsq, Shape::new(2, 3, 4), ArrayData::Int(values)).unwrap();
        let sorted = sort(&Var::Array(cube), None, 0.0).unwrap();
        let Var::Array(sorted) = sorted else {
            panic!("an array");
        };
        assert_eq!(sorted.data(), &ArrayData::Int((0..24).collect()));
    }

    #[test]
    fn length_counts_as_c_does() {
        assert_eq!(length(&Var::Str(b"four\0x".to_vec())), 4);
        assert_eq!(length(&text(&["a", "b"])), 2);
    }

    /// `reduce` sums each set of axes as the elements at each output index, in every organization.
    #[test]
    fn reduce_sums_every_axis_set_in_every_org() {
        let shape = Shape::new(3, 4, 5);
        for org in [Org::Bsq, Org::Bil, Org::Bip] {
            let mut data = vec![0i32; shape.element_count().unwrap()];
            for z in 0..5 {
                for y in 0..4 {
                    for x in 0..3 {
                        data[element_index(org, shape, x, y, z).unwrap()] =
                            (1 + x + 10 * y + 100 * z) as i32;
                    }
                }
            }
            let array = Array::new(org, shape, ArrayData::Int(data)).unwrap();
            for bits in 0..8u8 {
                let axes = Axes {
                    x: bits & 1 != 0,
                    y: bits & 2 != 0,
                    z: bits & 4 != 0,
                };
                let got = reduce(&array, axes, Reduction::Sum, None).unwrap();
                let out = got.shape();
                for oz in 0..out.bands() {
                    for oy in 0..out.lines() {
                        for ox in 0..out.samples() {
                            let mut want = 0.0;
                            for z in 0..5 {
                                for y in 0..4 {
                                    for x in 0..3 {
                                        let keep = (axes.x || x == ox)
                                            && (axes.y || y == oy)
                                            && (axes.z || z == oz);
                                        if keep {
                                            want += (1 + x + 10 * y + 100 * z) as f64;
                                        }
                                    }
                                }
                            }
                            assert_eq!(
                                got.element(ox, oy, oz).unwrap(),
                                want,
                                "{org:?} axes {bits} at {ox},{oy},{oz}"
                            );
                        }
                    }
                }
            }
        }
    }
}
