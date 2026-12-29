//! A clone of an array must not copy its elements: `x = create(...)` held two copies.

use davinci_core::array::{Array, Format, Org, Shape};

#[test]
fn a_clone_shares_the_elements() {
    let shape = Shape::new(4, 3, 2);
    let a = Array::zeroed(Org::Bsq, shape, Format::Int).unwrap();
    let b = a.clone();
    assert!(std::ptr::eq(a.data(), b.data()));
}
