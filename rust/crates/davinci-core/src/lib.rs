//! Values, arrays and errors shared by every crate.
//!
//! The module map and the evidence for each choice are in `docs/porting/value-type.md`.

pub mod array;
pub mod error;
pub mod structure;
pub mod text;
pub mod var;

pub use array::{
    Array, ArrayData, AxisRange, Format, Org, Replace, Shape, broadcast_shape, element_coordinates,
    element_index, extract, subset_positions,
};
pub use error::CoreError;
pub use structure::{Picked, Structure};
pub use text::TextArray;
pub use var::Var;
