//! One-dimensional arrays of strings.
//!
//! To port from: `c/parser.h` (`struct _text`, lines 135-138), `c/ff_text.c`
//! (`newText`, `ff_create_text`), and `free_var` in `c/symbol.c` (`ID_TEXT`).

/// A list of byte strings. C keeps the row count and the `char **` separately (`Row`, `text`).
/// Here the count is the length of the list, so the two cannot disagree.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextArray {
    rows: Vec<Vec<u8>>,
}

impl TextArray {
    pub fn new(rows: Vec<Vec<u8>>) -> Self {
        Self { rows }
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
