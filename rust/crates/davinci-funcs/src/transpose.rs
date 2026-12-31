//! `translate`: two axes of a cube swapped.
//!
//! Ported from: `c/array.c` (`ff_translate`).

use davinci_core::array::storage_order;
use davinci_core::{Array, ArrayData, Shape};

/// The cube with axis `from` and axis `to` (0 is x, 1 is y, 2 is z) exchanged, in the input's
/// organization and format. With `flip` the input is first reversed along `from`. `None` only for
/// an axis above 2.
pub fn translate(array: &Array, from: usize, to: usize, flip: bool) -> Option<Array> {
    let shape = array.shape();
    let mut script = [shape.samples(), shape.lines(), shape.bands()];
    let stored = storage_order(array.org(), shape);
    let from_at = stored.iter().position(|&(axis, _)| axis == from)?;
    let to_at = stored.iter().position(|&(axis, _)| axis == to)?;
    script.swap(from, to);

    let sizes = stored.map(|(_, size)| size);
    let mut out_sizes = sizes;
    out_sizes.swap(from_at, to_at);
    let out_strides = [1, out_sizes[0], out_sizes[0] * out_sizes[1]];
    // How far one step along each stored input axis moves in the output.
    let mut steps = out_strides;
    steps.swap(from_at, to_at);

    let plan = Plan {
        sizes,
        steps,
        flipped: flip.then_some(from_at),
    };
    let data = match array.data() {
        ArrayData::Byte(v) => ArrayData::Byte(plan.scatter(v)),
        ArrayData::Short(v) => ArrayData::Short(plan.scatter(v)),
        ArrayData::Int(v) => ArrayData::Int(plan.scatter(v)),
        ArrayData::Long(v) => ArrayData::Long(plan.scatter(v)),
        ArrayData::Float(v) => ArrayData::Float(plan.scatter(v)),
        ArrayData::Double(v) => ArrayData::Double(plan.scatter(v)),
    };
    let [x, y, z] = script;
    Array::new(array.org(), Shape::new(x, y, z), data).ok()
}

/// Where each element of the input goes, in stored order.
struct Plan {
    sizes: [usize; 3],
    steps: [usize; 3],
    /// The stored input axis that is read backwards.
    flipped: Option<usize>,
}

impl Plan {
    fn scatter<T: Copy + Default>(&self, src: &[T]) -> Vec<T> {
        let [n0, n1, n2] = self.sizes;
        let offset = |axis: usize, i: usize| {
            let i = if self.flipped == Some(axis) {
                self.sizes[axis] - 1 - i
            } else {
                i
            };
            i * self.steps[axis]
        };
        let mut out = vec![T::default(); src.len()];
        let mut next = src.iter();
        for k in 0..n2 {
            for j in 0..n1 {
                let row = offset(2, k) + offset(1, j);
                for (i, &value) in (0..n0).zip(&mut next) {
                    out[row + offset(0, i)] = value;
                }
            }
        }
        out
    }
}
