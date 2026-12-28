//! ASCII text files: `read_lines` (C `ff_read_lines`, `c/ff_text.c`), the line reader it uses (C
//! `dv_getline`, `c/ff_ascii.c`), and the file name expansion of `dv_locate_file` (C
//! `iom_expand_filename`, `c/iomedley/iomedley.c`).
//!
//! C's `dv_getline` keeps its buffer and its length in statics, so the length a long line raises
//! stays for the lines after it, and a later line is read in chunks of that length. The state lives
//! in a thread-local here, which is what the static is. Memory a buffer grows into is zeroed, as C's
//! `realloc` of a large block is in practice; the bytes a NUL hides are the only ones it matters for.

use std::cell::RefCell;
use std::fs::File;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use davinci_core::TextArray;

/// The length `dv_getline` starts with (C `len = 8192`).
const FIRST_LEN: usize = 8192;

/// The static line buffer of `dv_getline`: its bytes (at least `len + 1` of them) and its `len`.
struct LineBuffer {
    bytes: Vec<u8>,
    len: usize,
}

thread_local! {
    static LINE: RefCell<Option<LineBuffer>> = const { RefCell::new(None) };
}

/// How a `dv_getline` call ends: a line, or C's `-1` (end of file, or a line past `maxlinecount`).
enum Line {
    Text(Vec<u8>),
    End,
}

/// The first `n` bytes of `bytes` up to a NUL, as a C string is read.
fn c_str(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

/// C `fgets(buf + offset, n, fp)`: stores at most `n - 1` bytes, through a newline, and a NUL after
/// them. `false` when nothing was read, which C reports as NULL; a read error does the same.
fn fgets(reader: &mut impl BufRead, buf: &mut [u8], offset: usize, n: usize) -> bool {
    let mut count = 0;
    while count + 1 < n {
        let byte = match reader.fill_buf() {
            Ok(available) if !available.is_empty() => available[0],
            _ => break,
        };
        reader.consume(1);
        buf[offset + count] = byte;
        count += 1;
        if byte == b'\n' {
            break;
        }
    }
    if count == 0 {
        return false;
    }
    buf[offset + count] = 0;
    true
}

/// C `dv_getline`. A line is read in chunks that grow: when a chunk holds no newline or carriage
/// return (C's `strchr`, which stops at a NUL), the buffer doubles and more is read. Once the new
/// length is past `max_line`, C prints two messages and gives `-1`. A negative limit is a huge
/// unsigned value in C, so it never trips.
fn dv_getline(
    state: &mut LineBuffer,
    reader: &mut impl BufRead,
    max_line: i64,
    messages: &mut Vec<String>,
) -> Line {
    if !fgets(reader, &mut state.bytes, 0, state.len) {
        return Line::End;
    }
    while !c_str(&state.bytes)
        .iter()
        .any(|&b| b == b'\n' || b == b'\r')
    {
        let old = state.len;
        state.bytes.resize(old * 2 + 1, 0);
        if !fgets(reader, &mut state.bytes, old - 1, old) {
            break;
        }
        state.len = old * 2 - 1;
        if max_line >= 0 && state.len as i64 > max_line {
            messages.push(format!("Line is at {max_line}"));
            messages.push("Increase the maxlinecount parameter to read the file".to_owned());
            return Line::End;
        }
    }
    Line::Text(c_str(&state.bytes).to_vec())
}

/// The row `ff_read_lines` keeps for a line of `raw` bytes (a C string of length `rlen`). A `\n` in
/// the last byte is cut; a `\r` in the byte before the last ends the row there, as C sets a NUL
/// at `rlen - 2`.
fn row(raw: &[u8]) -> Vec<u8> {
    let rlen = raw.len();
    let mut end = rlen;
    if rlen >= 1 && raw[rlen - 1] == b'\n' {
        end = rlen - 1;
    }
    if rlen >= 2 && raw[rlen - 2] == b'\r' {
        end = rlen - 2;
    }
    raw[..end].to_vec()
}

/// C `ff_read_lines` once the file is open: every line of `path` as a row of a text, read with
/// `maxlinecount` as C reads it. Messages `dv_getline` prints go to `messages`, in order. An error
/// is returned when the file cannot be opened, which C reports after the name is located.
pub fn read_lines(path: &Path, max_line: i64, messages: &mut Vec<String>) -> io::Result<TextArray> {
    let mut reader = BufReader::new(File::open(path)?);
    let mut rows = Vec::new();
    LINE.with(|cell| {
        let mut slot = cell.borrow_mut();
        let state = slot.get_or_insert_with(|| LineBuffer {
            bytes: vec![0; FIRST_LEN + 1],
            len: FIRST_LEN,
        });
        while let Line::Text(raw) = dv_getline(state, &mut reader, max_line, messages) {
            rows.push(row(&raw));
        }
    });
    Ok(TextArray::new(rows))
}

/// Why a file name could not be expanded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExpandError {
    /// C prints this and gives NULL: an unknown environment variable.
    Message(String),
    /// A form C reads from the password file or a remote location. Not ported.
    NotPorted(&'static str),
}

/// The end of a run of letters, digits and `_` from `start` (C `isalnum(c) || c == '_'`).
fn name_end(name: &[u8], start: usize) -> usize {
    let run = name[start.min(name.len())..]
        .iter()
        .take_while(|&&b| b.is_ascii_alphanumeric() || b == b'_')
        .count();
    start + run
}

/// C `iom_expand_filename`: `$NAME` is the value of the environment variable `lookup` finds, and a
/// `~` at the start is `$HOME`. The name ends at its first NUL. A `~user` is not ported.
pub fn expand_filename(
    name: &[u8],
    lookup: impl Fn(&[u8]) -> Option<Vec<u8>>,
) -> Result<Vec<u8>, ExpandError> {
    let name = c_str(name);
    let mut out = Vec::with_capacity(name.len());
    let mut p = 0;
    while p < name.len() {
        match name[p] {
            b'$' => {
                let q = name_end(name, p + 1);
                let var = &name[p + 1..q];
                let Some(value) = lookup(var) else {
                    return Err(ExpandError::Message(format!(
                        "error: unknown environment variable: {}",
                        String::from_utf8_lossy(var)
                    )));
                };
                out.extend_from_slice(&value);
                p = q;
            }
            b'~' if p == 0 => {
                let q = name_end(name, p + 1);
                if q != p + 1 {
                    return Err(ExpandError::NotPorted("~user in a file name"));
                }
                let Some(home) = lookup(b"HOME") else {
                    return Err(ExpandError::NotPorted("~ with no HOME"));
                };
                out.extend_from_slice(&home);
                p = q;
            }
            byte => {
                out.push(byte);
                p += 1;
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// The lines `read_lines` gives for `input`, read with a fresh line state.
    fn lines(input: &[u8], max: i64) -> (Vec<Vec<u8>>, Vec<String>) {
        let mut reader = Cursor::new(input.to_vec());
        let mut state = LineBuffer {
            bytes: vec![0; FIRST_LEN + 1],
            len: FIRST_LEN,
        };
        let mut messages = Vec::new();
        let mut rows = Vec::new();
        while let Line::Text(raw) = dv_getline(&mut state, &mut reader, max, &mut messages) {
            rows.push(row(&raw));
        }
        (rows, messages)
    }

    #[test]
    fn crlf_and_missing_final_newline() {
        let (rows, messages) = lines(b"line one\nline two\r\n\nlast", 1_000_000);
        assert_eq!(
            rows,
            vec![
                b"line one".to_vec(),
                b"line two".to_vec(),
                b"".to_vec(),
                b"last".to_vec()
            ]
        );
        assert!(messages.is_empty());
    }

    #[test]
    fn a_nul_ends_the_line_as_strchr_does() {
        // C reads "ab\0cd\n" and finds no newline in the C string "ab", so it grows and reads on,
        // and the second line is never reached (probed on the C binary).
        let (rows, _) = lines(b"ab\0cd\nxy\n", 1_000_000);
        assert_eq!(rows, vec![b"ab".to_vec()]);
    }

    #[test]
    fn a_line_past_the_limit_stops_the_read_with_two_messages() {
        let mut input = vec![b'x'; 9000];
        input.extend_from_slice(b"\nshort\n");
        let (rows, messages) = lines(&input, 100);
        assert!(rows.is_empty());
        assert_eq!(
            messages,
            vec![
                "Line is at 100".to_owned(),
                "Increase the maxlinecount parameter to read the file".to_owned()
            ]
        );
    }

    #[test]
    fn a_long_line_within_the_limit_reads_whole() {
        let mut input = vec![b'x'; 9000];
        input.extend_from_slice(b"\nshort\n");
        let (rows, messages) = lines(&input, 1_000_000);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].len(), 9000);
        assert_eq!(rows[1], b"short".to_vec());
        assert!(messages.is_empty());
    }

    #[test]
    fn a_carriage_return_before_the_last_byte_ends_the_row() {
        assert_eq!(row(b"abc\rX"), b"abc".to_vec());
        assert_eq!(row(b"abc\r"), b"abc\r".to_vec());
        assert_eq!(row(b"\n"), b"".to_vec());
    }

    #[test]
    fn names_expand_variables_and_home() {
        let env = |k: &[u8]| match k {
            b"DIR" => Some(b"/data".to_vec()),
            b"HOME" => Some(b"/home/u".to_vec()),
            _ => None,
        };
        assert_eq!(
            expand_filename(b"$DIR/x.txt", env),
            Ok(b"/data/x.txt".to_vec())
        );
        assert_eq!(
            expand_filename(b"~/x.txt", env),
            Ok(b"/home/u/x.txt".to_vec())
        );
        assert_eq!(
            expand_filename(b"$NOPE/x", env),
            Err(ExpandError::Message(
                "error: unknown environment variable: NOPE".to_owned()
            ))
        );
        assert_eq!(expand_filename(b"a~b", env), Ok(b"a~b".to_vec()));
        assert!(matches!(
            expand_filename(b"~root/x", env),
            Err(ExpandError::NotPorted(_))
        ));
    }
}
