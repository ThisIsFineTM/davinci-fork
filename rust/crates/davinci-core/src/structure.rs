//! Ordered, named structures.
//!
//! To port from: `c/ff_struct.c` (`new_struct`, `add_struct` at line 117, `free_struct`),
//! and `c/darray.h` (`Narray`: an ordered array plus an AVL tree keyed by name).

use crate::array::AxisRange;
use crate::var::Var;

/// What a range picks from a structure (C `varray_subset`, `c/ff_struct.c`).
#[derive(Debug, Clone, PartialEq)]
pub enum Picked {
    /// The range holds one position: the element itself. C hands out the element, not a copy, so a
    /// write through it changes the structure.
    Element(Var),
    /// The range holds several positions: a new structure of copies, with their names.
    Slice(Structure),
}

/// The zero-based first position, step and count that `range` takes from `len` elements. `None` where
/// C refuses it. C: `fixup` (`c/array.c`): a low bound or step of 0 is 1, a high bound of 0 is `len`.
fn element_range(len: usize, range: AxisRange) -> Option<(usize, usize, usize)> {
    let len = i64::try_from(len).ok()?;
    let lo = if range.lo == 0 { 1 } else { range.lo };
    let hi = if range.hi == 0 { len } else { range.hi };
    let step = if range.step == 0 { 1 } else { range.step };
    if lo < 0 || hi < 0 || step < 0 || lo > hi || hi > len {
        return None;
    }
    let count = (hi - lo) / step + 1;
    Some((
        usize::try_from(lo - 1).ok()?,
        usize::try_from(step).ok()?,
        usize::try_from(count).ok()?,
    ))
}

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

    /// The elements that `range` picks by position, or `None` where C refuses the range.
    pub fn subset(&self, range: AxisRange) -> Option<Picked> {
        let (first, step, count) = element_range(self.fields.len(), range)?;
        let mut picked = self.fields.get(first..)?.iter().step_by(step);
        Some(if count == 1 {
            Picked::Element(picked.next()?.value.clone())
        } else {
            Picked::Slice(Self {
                fields: picked.take(count).cloned().collect(),
            })
        })
    }

    /// The value of the named field.
    pub fn get(&self, name: &[u8]) -> Option<&Var> {
        self.fields
            .iter()
            .find(|f| f.name.as_deref() == Some(name))
            .map(|f| &f.value)
    }

    /// The value of the named field, to change in place. C `find_struct` gives the element pointer, and
    /// a write through it changes the element.
    pub fn get_mut(&mut self, name: &[u8]) -> Option<&mut Var> {
        self.fields
            .iter_mut()
            .find(|f| f.name.as_deref() == Some(name))
            .map(|f| &mut f.value)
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

    // C `find_struct`: the element is changed through its pointer, and its position is kept.
    #[test]
    fn a_field_changed_in_place_keeps_its_position() {
        let mut s = Structure::new();
        s.set(b"a", int(5));
        s.set(b"b", int(6));
        *s.get_mut(b"a").unwrap() = int(9);
        assert_eq!(s.get(b"a"), Some(&int(9)));
        assert_eq!(s.fields()[0].name.as_deref(), Some(&b"a"[..]));
        assert_eq!(s.get_mut(b"z"), None);
    }

    #[test]
    fn a_range_of_one_position_gives_the_element_and_a_wider_one_a_structure() {
        let mut s = Structure::new();
        s.set(b"a", int(1));
        s.push_unnamed(int(2));
        s.set(b"c", int(3));
        let range = |lo, hi, step| AxisRange { lo, hi, step };
        assert_eq!(s.subset(range(2, 2, 0)), Some(Picked::Element(int(2))));
        // A step past the high bound leaves one position.
        assert_eq!(s.subset(range(1, 2, 5)), Some(Picked::Element(int(1))));
        let Some(Picked::Slice(two)) = s.subset(range(0, 0, 2)) else {
            panic!("a slice");
        };
        assert_eq!(two.fields(), [s.fields[0].clone(), s.fields[2].clone()]);
        for bad in [
            range(4, 4, 0),
            range(-1, 0, 0),
            range(2, 1, 0),
            range(1, 2, -1),
        ] {
            assert_eq!(s.subset(bad), None, "{bad:?}");
        }
        assert_eq!(Structure::new().subset(range(0, 0, 0)), None);
    }

    #[test]
    fn unnamed_fields_are_allowed_and_never_match_a_name() {
        let mut s = Structure::new();
        s.push_unnamed(int(7));
        assert_eq!(s.len(), 1);
        assert_eq!(s.get(b""), None);
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    const NAMES: [&[u8]; 3] = [b"a", b"b", b"c"];

    /// The one byte a harness stores in a `Var::Str`.
    fn byte(v: &Var) -> u8 {
        match v {
            Var::Str(s) => s[0],
            _ => unreachable!(),
        }
    }

    /// A structure with the fields `pre` in order, each holding a concrete byte. The names in
    /// `pre` are distinct, so the fixture is what `set` would leave. It is built directly, not by
    /// calling `set`, which made CBMC too slow with two fields.
    fn build(pre: &[&[u8]]) -> Structure {
        let mut fields = Vec::new();
        for (i, name) in pre.iter().enumerate() {
            fields.push(Field {
                name: Some(name.to_vec()),
                value: Var::Str(vec![i as u8 + 1]),
            });
        }
        Structure { fields }
    }

    /// Fields `pre` set beforehand (names and values concrete), then one more `set` of name `n`
    /// with any byte. Replacing keeps the position and returns the old value. Appending adds one
    /// field. Other names are untouched. C: `add_struct`, which replaces through `Narray_replace`.
    ///
    /// The names are concrete: every name case is its own harness below (replace the first or
    /// second field, or append). With symbolic names CBMC did not finish in five minutes.
    fn check_set(pre: &[&[u8]], n: &[u8]) {
        let mut s = build(pre);
        // Rebuilt, not cloned: a derived `clone` over the recursive `Var` did not finish in CBMC.
        let before = build(pre);
        let b: u8 = kani::any();
        let ret = s.set(n, Var::Str(vec![b]));

        assert!(s.get(n).map(byte) == Some(b));
        if before.get(n).is_some() {
            assert!(ret.as_ref().map(byte) == before.get(n).map(byte));
            assert!(s.len() == before.len());
        } else {
            assert!(ret.is_none());
            assert!(s.len() == before.len() + 1);
        }
        for i in 0..before.len() {
            assert!(s.fields()[i].name.as_deref() == before.fields()[i].name.as_deref());
        }
        for m in NAMES {
            if m != n {
                assert!(s.get(m).map(byte) == before.get(m).map(byte));
            }
        }
        // Dropping a `Structure` makes CBMC unroll the recursive drop glue of `Var`, which took
        // more than five minutes. The harness leaks instead; `set` itself never drops anything.
        std::mem::forget(s);
        std::mem::forget(before);
        std::mem::forget(ret);
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn set_into_empty_structure_appends() {
        check_set(&[], b"a");
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn set_replaces_the_only_field() {
        check_set(&[b"a"], b"a");
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn set_appends_after_one_field() {
        check_set(&[b"a"], b"b");
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn set_replaces_the_first_of_two_fields() {
        check_set(&[b"a", b"b"], b"a");
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn set_replaces_the_second_of_two_fields() {
        check_set(&[b"a", b"b"], b"b");
    }

    #[kani::proof]
    #[kani::unwind(4)]
    fn set_appends_after_two_fields() {
        check_set(&[b"a", b"b"], b"c");
    }

    /// An unnamed field never matches a name, not even the empty name.
    #[kani::proof]
    #[kani::unwind(2)]
    fn push_unnamed_never_matches_a_name() {
        let mut s = Structure::new();
        s.push_unnamed(Var::Str(vec![]));
        assert!(s.len() == 1);
        assert!(s.fields()[0].name.is_none());
        assert!(s.get(b"").is_none());
    }
}
