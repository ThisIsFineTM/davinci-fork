//! Errors and diagnostics raised by the value type.
//!
//! To port from: `c/error.c` (`parse_error`). The C messages are printed by the
//! caller; this type carries only the condition. The script-visible text is
//! added where the builtin that hits the condition reports it.

use std::fmt;

/// A condition that the value type refuses to construct or index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    /// A dimension given as a signed value is negative.
    NegativeDimension,
    /// The element count (or an index into it) does not fit in `usize`.
    Overflow,
    /// The data length does not equal the element count of the shape.
    DataLength { expected: usize, actual: usize },
    /// An index lies outside the shape. Coordinates are 0-based here.
    IndexOutOfRange { x: usize, y: usize, z: usize },
    /// The allocator refused a buffer of this many elements.
    Allocation { elements: usize },
    /// The feature exists in C but is not ported yet. The payload names it.
    NotPorted(&'static str),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeDimension => write!(f, "negative dimension"),
            Self::Overflow => write!(f, "element count overflows"),
            Self::DataLength { expected, actual } => {
                write!(f, "data has {actual} elements, shape needs {expected}")
            }
            Self::IndexOutOfRange { x, y, z } => {
                write!(f, "index ({x}, {y}, {z}) is outside the array")
            }
            Self::Allocation { elements } => write!(f, "cannot allocate {elements} elements"),
            Self::NotPorted(what) => write!(f, "not ported: {what}"),
        }
    }
}

impl std::error::Error for CoreError {}
