//! The interpreter value type (`Var`).
//!
//! To port from: `c/parser.h` (`struct _var`, lines 141-157),
//! `c/ff_text.c` (`newString`, `newText`), `c/ff_struct.c` (`new_struct`, `add_struct`),
//! `c/ff.c` (`newVal`), `c/symbol.c` (`free_var`).
//!
//! Only runtime values are here. The C union also holds parse-tree nodes, ranges, keyword
//! arguments, module handles and function pointers. Those belong to `davinci-lang` and the
//! function crates. Names are bound by the symbol table, not stored on the value.

use crate::array::{Array, Format};
use crate::structure::Structure;
use crate::text::TextArray;

/// A script value.
#[derive(Debug, Clone, PartialEq)]
pub enum Var {
    /// A numeric cube (C `ID_VAL`).
    Array(Array),
    /// A byte string (C `ID_STRING`). Bytes, not UTF-8: files can hold any bytes.
    Str(Vec<u8>),
    /// A one-dimensional array of strings (C `ID_TEXT`).
    Text(TextArray),
    /// An ordered set of named values (C `ID_STRUCT`).
    Struct(Structure),
}

impl Var {
    /// The name `format()` prints for this value (C `ff_format`, `c/ff.c:652`).
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Array(a) => a.format().name().unwrap_or("undef"),
            Self::Str(_) => "STRING",
            Self::Text(_) => "TEXT",
            Self::Struct(_) => "STRUCT",
        }
    }

    /// The element format, if this is a numeric cube.
    pub fn format(&self) -> Option<Format> {
        match self {
            Self::Array(a) => Some(a.format()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::{ArrayData, Org, Shape};

    #[test]
    fn type_names_match_format_builtin() {
        let a = Array::zeroed(Org::Bsq, Shape::new(1, 1, 1), Format::Float).unwrap();
        assert_eq!(Var::Array(a).type_name(), "float");
        assert_eq!(Var::Str(b"x".to_vec()).type_name(), "STRING");
        assert_eq!(Var::Text(TextArray::default()).type_name(), "TEXT");
        assert_eq!(Var::Struct(Structure::new()).type_name(), "STRUCT");
    }

    #[test]
    fn only_arrays_have_a_format() {
        let a = Array::new(Org::Bip, Shape::new(2, 1, 1), ArrayData::Short(vec![1, 2])).unwrap();
        assert_eq!(Var::Array(a).format(), Some(Format::Short));
        assert_eq!(Var::Str(vec![]).format(), None);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;
    use crate::array::{Org, Shape};

    /// `ff_format` prints the `FORMAT2STR` name for numeric cubes (`c/ff.c:652`, `c/init.c`).
    /// Only the storable formats can be an array here, so the unported ones cannot reach it.
    #[kani::proof]
    #[kani::unwind(12)]
    fn type_name_and_format_match_the_c_names() {
        let code: u8 = kani::any::<u8>() % 6;
        let (f, want) = match code {
            0 => (Format::Byte, "byte"),
            1 => (Format::Short, "short"),
            2 => (Format::Int, "int"),
            3 => (Format::Float, "float"),
            4 => (Format::Long, "long"),
            _ => (Format::Double, "double"),
        };
        let v = Var::Array(Array::zeroed(Org::Bsq, Shape::new(1, 1, 1), f).unwrap());
        assert_eq!(v.type_name(), want);
        assert_eq!(v.format(), Some(f));

        assert_eq!(Var::Str(vec![]).type_name(), "STRING");
        assert_eq!(
            Var::Text(crate::text::TextArray::default()).type_name(),
            "TEXT"
        );
        assert_eq!(
            Var::Struct(crate::structure::Structure::new()).type_name(),
            "STRUCT"
        );
        assert_eq!(Var::Str(vec![]).format(), None);
    }
}
