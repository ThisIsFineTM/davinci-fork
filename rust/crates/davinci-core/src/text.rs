//! One-dimensional arrays of strings.
//!
//! To port from: `c/parser.h` (`struct _text`, lines 135-138), `c/ff_text.c`
//! (`newText`, `ff_create_text`), and `free_var` in `c/symbol.c` (`ID_TEXT`).

use std::rc::Rc;

/// A list of byte strings. C keeps the row count and the `char **` separately (`Row`, `text`).
/// Here the count is the length of the list, so the two cannot disagree. A clone shares the rows, so
/// reading a variable does not copy them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextArray {
    rows: Rc<Vec<Vec<u8>>>,
}

impl TextArray {
    pub fn new(rows: Vec<Vec<u8>>) -> Self {
        Self {
            rows: Rc::new(rows),
        }
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub fn row(&self, i: usize) -> Option<&[u8]> {
        self.rows.get(i).map(Vec::as_slice)
    }

    pub fn rows(&self) -> &[Vec<u8>] {
        &self.rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn row_count_is_the_list_length() {
        let t = TextArray::new(vec![b"a".to_vec(), b"".to_vec()]);
        assert_eq!(t.len(), 2);
        assert_eq!(t.row(1), Some(&b""[..]));
        assert_eq!(t.row(2), None);
    }

    #[test]
    fn rows_need_not_be_utf8() {
        let t = TextArray::new(vec![vec![0xff, 0xfe]]);
        assert_eq!(t.row(0), Some(&[0xff, 0xfe][..]));
    }
}

#[cfg(kani)]
mod kani_proofs {
    use super::*;

    /// Two rows of any byte each. The row count is the list length, and `row(i)` is row `i`
    /// for `i < count` and `None` after. C keeps `Row` and `text` apart (`c/parser.h:135-138`).
    #[kani::proof]
    fn row_indexes_the_list_and_count_is_its_length() {
        let (r0, r1): (u8, u8) = (kani::any(), kani::any());
        let t = TextArray::new(vec![vec![r0], vec![r1]]);
        assert_eq!(t.len(), 2);
        assert_eq!(t.is_empty(), false);
        let i: usize = kani::any();
        match i {
            0 => assert_eq!(t.row(i), Some(&[r0][..])),
            1 => assert_eq!(t.row(i), Some(&[r1][..])),
            _ => assert_eq!(t.row(i), None),
        }
    }
}
