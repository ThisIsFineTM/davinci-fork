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

    /// A numeric cube of format `f` is named `want` by `type_name` and reports `f` as its format.
    fn check_array_name(f: Format, want: &str) {
        let v = Var::Array(Array::zeroed(Org::Bsq, Shape::new(1, 1, 1), f).unwrap());
        assert_eq!(v.type_name(), want);
        assert_eq!(v.format(), Some(f));
        // Dropping a `Var` makes CBMC unroll its recursive drop glue; see `structure.rs`.
        std::mem::forget(v);
    }

    /// `ff_format` prints the `FORMAT2STR` name for numeric cubes (`c/ff.c:652`, `c/init.c`).
    /// One harness per storable format, so each string compare is a separate proof.
    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_byte_array_is_byte() {
        check_array_name(Format::Byte, "byte");
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_short_array_is_short() {
        check_array_name(Format::Short, "short");
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_int_array_is_int() {
        check_array_name(Format::Int, "int");
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_float_array_is_float() {
        check_array_name(Format::Float, "float");
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_long_array_is_long() {
        check_array_name(Format::Long, "long");
    }

    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_double_array_is_double() {
        check_array_name(Format::Double, "double");
    }

    /// The non-array values have fixed names and no format (`c/ff.c:652`).
    #[kani::proof]
    #[kani::unwind(8)]
    fn type_name_of_non_array_values_matches_c() {
        let s = Var::Str(vec![]);
        let t = Var::Text(crate::text::TextArray::default());
        let st = Var::Struct(crate::structure::Structure::new());
        assert_eq!(s.type_name(), "STRING");
        assert_eq!(t.type_name(), "TEXT");
        assert_eq!(st.type_name(), "STRUCT");
        assert_eq!(s.format(), None);
        std::mem::forget((s, t, st));
    }
}
