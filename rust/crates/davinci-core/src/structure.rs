//! Ordered, named structures.
//!
//! To port from: `c/ff_struct.c` (`new_struct`, `add_struct` at line 117, `free_struct`),
//! and `c/darray.h` (`Narray`: an ordered array plus an AVL tree keyed by name).

use crate::var::Var;

/// One element of a structure. A name is optional, as in C, where `create_struct` can
/// leave a field without a key (`c/ff_struct.c:402`).
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: Option<Vec<u8>>,
    pub value: Var,
}

/// Ordered fields. Names are unique when present.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Structure {
    fields: Vec<Field>,
}

impl Structure {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn fields(&self) -> &[Field] {
        &self.fields
    }

    /// The value of the named field.
    pub fn get(&self, name: &[u8]) -> Option<&Var> {
        self.fields
            .iter()
            .find(|f| f.name.as_deref() == Some(name))
            .map(|f| &f.value)
    }

    /// Sets a named field. If the name exists, its value is replaced in place, so the
    /// position is kept, and the old value is returned. Otherwise the field is appended.
    /// C: `add_struct` replaces through `Narray_replace` at the same index.
    pub fn set(&mut self, name: &[u8], value: Var) -> Option<Var> {
        if let Some(field) = self
            .fields
            .iter_mut()
            .find(|f| f.name.as_deref() == Some(name))
        {
            return Some(std::mem::replace(&mut field.value, value));
        }
        self.fields.push(Field {
            name: Some(name.to_vec()),
            value,
        });
        None
    }

    /// Appends a field with no name.
    pub fn push_unnamed(&mut self, value: Var) {
        self.fields.push(Field { name: None, value });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::array::Array;
    use crate::array::{ArrayData, Org, Shape};

    fn int(v: i32) -> Var {
        Var::Array(Array::new(Org::Bsq, Shape::new(1, 1, 1), ArrayData::Int(vec![v])).unwrap())
    }

    // C probe: s = {a=5, b=6}; s.a = 9 -> fields a=9, b=6 in that order.
    #[test]
    fn replacing_a_field_keeps_its_position() {
        let mut s = Structure::new();
        assert_eq!(s.set(b"a", int(5)), None);
        assert_eq!(s.set(b"b", int(6)), None);
        assert_eq!(s.set(b"a", int(9)), Some(int(5)));
        let names: Vec<_> = s.fields().iter().map(|f| f.name.clone()).collect();
        assert_eq!(names, vec![Some(b"a".to_vec()), Some(b"b".to_vec())]);
        assert_eq!(s.get(b"a"), Some(&int(9)));
    }

    // C probe: s = {a=1, b=2, a=3} -> 2 elements, a=3 in the first position.
    #[test]
    fn duplicate_name_in_a_literal_replaces_in_place() {
        let mut s = Structure::new();
        s.set(b"a", int(1));
        s.set(b"b", int(2));
        s.set(b"a", int(3));
        assert_eq!(s.len(), 2);
        assert_eq!(s.fields()[0].name.as_deref(), Some(&b"a"[..]));
        assert_eq!(s.get(b"a"), Some(&int(3)));
    }

    #[test]
    fn unnamed_fields_are_allowed_and_never_match_a_name() {
        let mut s = Structure::new();
        s.push_unnamed(int(7));
        assert_eq!(s.len(), 1);
        assert_eq!(s.get(b""), None);
    }
}
