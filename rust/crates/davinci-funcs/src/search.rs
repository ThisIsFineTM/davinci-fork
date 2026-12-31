//! `strstr` and `grep`.
//!
//! Ported from: `c/ff_text.c` (`ff_strstr`, `kmp`, `ff_grep`, `minus`). `ff_grep` compiles its
//! pattern with glibc's `regcomp` in the C locale as `REG_EXTENDED`; [`translate_ere`] reads that
//! syntax (glibc `posix/regcomp.c`) and writes the `regex` crate's. A pattern with a
//! back-reference, which `regex` has none of, runs on `fancy-regex`.

use std::fmt::Write as _;

use davinci_core::TextArray;
use fancy_regex::BytesMode;
use regex::bytes::Regex;

/// C `kmp` + 1: where `needle` first starts in `haystack`, counted from 1, or 0 when it does not.
/// An empty needle is never found.
pub fn position(haystack: &[u8], needle: &memchr::memmem::Finder<'_>) -> i32 {
    if needle.needle().is_empty() {
        return 0;
    }
    needle
        .find(haystack)
        .map_or(0, |at| i32::try_from(at + 1).unwrap_or(i32::MAX))
}

/// Why a pattern gives no matcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternError {
    /// `regcomp` refuses it. C does not check, and crashes when there is a row to match.
    Invalid,
    /// `regcomp` takes it and this port cannot.
    NotPorted,
}

/// A compiled `grep` pattern.
pub struct Pattern {
    engine: Engine,
    icase: bool,
}

enum Engine {
    Automaton(Regex),
    /// For back-references only: it backtracks.
    Backtracking(fancy_regex::Regex),
}

impl Pattern {
    pub fn new(pattern: &[u8], icase: bool) -> Result<Self, PatternError> {
        let translated = translate_ere(pattern, icase)?;
        let engine = if translated.backrefs {
            fancy_regex::RegexBuilder::new(&translated.regex)
                .bytes_mode(BytesMode::Ascii)
                .unicode_mode(false)
                .dot_matches_new_line(true)
                .build()
                .map(Engine::Backtracking)
                .map_err(|_| PatternError::NotPorted)?
        } else {
            regex::bytes::RegexBuilder::new(&translated.regex)
                .unicode(false)
                .dot_matches_new_line(true)
                .build()
                .map(Engine::Automaton)
                .map_err(|_| PatternError::NotPorted)?
        };
        Ok(Self { engine, icase })
    }

    /// An error is a back-reference search that passed the backtracking limit.
    pub fn is_match(&self, row: &[u8]) -> Result<bool, PatternError> {
        // glibc `REG_ICASE` matches the lower-cased row against the lower-cased pattern.
        let lower;
        let row = if self.icase {
            lower = row.to_ascii_lowercase();
            &lower
        } else {
            row
        };
        match &self.engine {
            Engine::Automaton(regex) => Ok(regex.is_match(row)),
            Engine::Backtracking(regex) => regex.is_match(row).map_err(|_| PatternError::NotPorted),
        }
    }
}

/// The rows that match and the rows that do not, in order.
#[allow(clippy::type_complexity)]
pub fn partition(
    text: &TextArray,
    pattern: &Pattern,
) -> Result<(Vec<Vec<u8>>, Vec<Vec<u8>>), PatternError> {
    let mut matched = Vec::new();
    let mut others = Vec::new();
    for row in text.rows() {
        if pattern.is_match(row)? {
            matched.push(row.clone());
        } else {
            others.push(row.clone());
        }
    }
    Ok((matched, others))
}

/// The most groups inside one another that are read.
const MAX_NESTING: usize = 100;
/// glibc `RE_DUP_MAX`.
const DUP_MAX: u32 = 0x7fff;

/// A glibc extended regular expression in the syntax of the `regex` and `fancy-regex` crates.
pub struct Translated {
    pub regex: String,
    /// It has a back-reference, so only `fancy-regex` takes it.
    pub backrefs: bool,
}

/// A glibc extended regular expression as a pattern that matches the same rows.
/// With `icase` the result is for lower-cased rows.
pub fn translate_ere(pattern: &[u8], icase: bool) -> Result<Translated, PatternError> {
    let mut parser = Parser {
        src: pattern,
        at: 0,
        icase,
        groups: 0,
        closed: 0,
        backref: false,
        repeated_group: false,
    };
    let regex = parser.alternation(0)?;
    // What a repeated group captured differs between glibc and `fancy-regex`.
    if parser.backref && parser.repeated_group {
        return Err(PatternError::NotPorted);
    }
    Ok(Translated {
        regex,
        backrefs: parser.backref,
    })
}

struct Parser<'a> {
    src: &'a [u8],
    at: usize,
    icase: bool,
    /// Groups opened so far, which numbers them.
    groups: u32,
    /// Bit `n` is set when group `n` is closed, so `\n` may refer to it.
    closed: u32,
    backref: bool,
    /// A repetition applies to a group or to something that holds one.
    repeated_group: bool,
}

fn literal(out: &mut String, b: u8) {
    if b.is_ascii_alphanumeric() {
        out.push(char::from(b));
    } else {
        // Writing to a `String` cannot fail.
        let _ = write!(out, "\\x{b:02x}");
    }
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.peek_at(0)
    }

    /// A pattern byte as glibc reads it: lower-cased under `REG_ICASE`.
    fn peek_at(&self, ahead: usize) -> Option<u8> {
        let b = *self.src.get(self.at + ahead)?;
        Some(if self.icase {
            b.to_ascii_lowercase()
        } else {
            b
        })
    }

    fn next(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.at += 1;
        Some(b)
    }

    /// glibc `parse_reg_exp`: branches separated by `|`, up to the end or the `)` of a group.
    fn alternation(&mut self, depth: usize) -> Result<String, PatternError> {
        let mut out = String::new();
        loop {
            match self.peek() {
                None => return Ok(out),
                Some(b')') if depth > 0 => return Ok(out),
                Some(b'|') => {
                    self.at += 1;
                    out.push('|');
                }
                Some(_) => self.expression(depth, &mut out)?,
            }
        }
    }

    /// glibc `parse_expression`: one atom and the repetitions after it.
    fn expression(&mut self, depth: usize, out: &mut String) -> Result<(), PatternError> {
        let mut atom = String::new();
        let groups_before = self.groups;
        match self.next().ok_or(PatternError::Invalid)? {
            // An anchor takes no repetition: one after it starts the next expression, and is
            // refused there.
            b'^' => {
                out.push_str("\\A");
                return Ok(());
            }
            b'$' => {
                out.push_str("\\z");
                return Ok(());
            }
            b'*' | b'+' | b'?' | b'{' => return Err(PatternError::Invalid),
            b'.' => atom.push('.'),
            b'[' => self.bracket(&mut atom)?,
            b'(' => {
                if depth >= MAX_NESTING {
                    return Err(PatternError::NotPorted);
                }
                self.groups = self.groups.saturating_add(1);
                let group = self.groups;
                let inner = self.alternation(depth + 1)?;
                if self.next() != Some(b')') {
                    return Err(PatternError::Invalid);
                }
                if group <= 9 {
                    self.closed |= 1 << group;
                }
                atom = format!("({inner})");
            }
            b'\\' => {
                // The escaped byte is read as written, also under `REG_ICASE`.
                let c = *self.src.get(self.at).ok_or(PatternError::Invalid)?;
                self.at += 1;
                let anchor = match c {
                    b'<' => Some("\\b{start}"),
                    b'>' => Some("\\b{end}"),
                    b'b' => Some("\\b"),
                    b'B' => Some("\\B"),
                    b'`' => Some("\\A"),
                    b'\'' => Some("\\z"),
                    _ => None,
                };
                if let Some(anchor) = anchor {
                    out.push_str(anchor);
                    return Ok(());
                }
                match c {
                    b'w' => atom.push_str("[0-9A-Za-z_]"),
                    b'W' => atom.push_str("[^0-9A-Za-z_]"),
                    b's' => atom.push_str("[\\x09-\\x0d\\x20]"),
                    b'S' => atom.push_str("[^\\x09-\\x0d\\x20]"),
                    b'1'..=b'9' => {
                        if self.closed & (1 << (c - b'0')) == 0 {
                            return Err(PatternError::Invalid);
                        }
                        self.backref = true;
                        // Grouped, so that a digit after it is not read as part of the number.
                        let _ = write!(atom, "(?:\\{})", char::from(c));
                    }
                    _ => literal(&mut atom, c),
                }
            }
            other => literal(&mut atom, other),
        }
        while let Some(op @ (b'*' | b'+' | b'?' | b'{')) = self.peek() {
            self.at += 1;
            self.repeated_group |= self.groups > groups_before;
            let op = match op {
                b'{' => self.interval()?,
                _ => char::from(op).to_string(),
            };
            atom = format!("(?:{atom}){op}");
        }
        out.push_str(&atom);
        Ok(())
    }

    /// One number of an interval and the `,` or `}` that ends it (glibc `parse_number`). The flag
    /// is true for `}`.
    fn number(&mut self) -> Result<(Option<u32>, bool), PatternError> {
        let mut value = None;
        loop {
            match self.next().ok_or(PatternError::Invalid)? {
                b'}' => return Ok((value, true)),
                b',' => return Ok((value, false)),
                b'\\' if self.peek() == Some(b',') => {
                    self.at += 1;
                    return Ok((value, false));
                }
                d @ b'0'..=b'9' => {
                    let so_far = value.unwrap_or(0);
                    value = Some((so_far * 10 + u32::from(d - b'0')).min(DUP_MAX + 1));
                }
                _ => return Err(PatternError::Invalid),
            }
        }
    }

    /// The `{m}`, `{m,}`, `{,n}` or `{m,n}` after its `{`.
    fn interval(&mut self) -> Result<String, PatternError> {
        let (start, mut closed) = self.number()?;
        let (start, end) = match start {
            Some(start) if closed => (start, Some(start)),
            // `{}` is refused; `{,n}` starts at 0.
            None if closed => return Err(PatternError::Invalid),
            start => {
                let (end, brace) = self.number()?;
                closed = brace;
                (start.unwrap_or(0), end)
            }
        };
        if !closed || end.is_some_and(|end| start > end) || end.unwrap_or(start) > DUP_MAX {
            return Err(PatternError::Invalid);
        }
        Ok(match end {
            Some(end) => format!("{{{start},{end}}}"),
            None => format!("{{{start},}}"),
        })
    }

    /// glibc `parse_bracket_exp`, after its `[`. A backslash is an ordinary byte here.
    fn bracket(&mut self, out: &mut String) -> Result<(), PatternError> {
        let mut set = [false; 256];
        let negated = self.peek() == Some(b'^');
        if negated {
            self.at += 1;
        }
        let mut first = true;
        loop {
            // The first element may be `]` or `-`.
            let start = self.element(first)?;
            first = false;
            let next = self.peek().ok_or(PatternError::Invalid)?;
            match start {
                Element::Class(members) => {
                    for b in 0..=u8::MAX {
                        if members(&b) {
                            let b = if self.icase {
                                b.to_ascii_lowercase()
                            } else {
                                b
                            };
                            set[usize::from(b)] = true;
                        }
                    }
                }
                Element::Equivalent(b) => set[usize::from(b)] = true,
                Element::Byte(low) => {
                    if next == b'-' && self.peek_at(1) != Some(b']') {
                        self.at += 1;
                        let Element::Byte(high) = self.element(true)? else {
                            return Err(PatternError::Invalid);
                        };
                        if low > high {
                            return Err(PatternError::Invalid);
                        }
                        set[usize::from(low)..=usize::from(high)].fill(true);
                    } else {
                        set[usize::from(low)] = true;
                    }
                }
            }
            if self.peek().ok_or(PatternError::Invalid)? == b']' {
                self.at += 1;
                break;
            }
        }
        out.push('[');
        let start = out.len();
        for b in 0..=u8::MAX {
            if set[usize::from(b)] != negated {
                let _ = write!(out, "\\x{b:02x}");
            }
        }
        if out.len() == start {
            out.push_str("^\\x00-\\xff");
        }
        out.push(']');
        Ok(())
    }

    fn element(&mut self, hyphen_allowed: bool) -> Result<Element, PatternError> {
        let b = self.next().ok_or(PatternError::Invalid)?;
        if b == b'['
            && let Some(kind @ (b':' | b'.' | b'=')) = self.peek()
        {
            self.at += 1;
            return self.symbol(kind);
        }
        if b == b'-' && !hyphen_allowed && self.peek() != Some(b']') {
            return Err(PatternError::Invalid);
        }
        Ok(Element::Byte(b))
    }

    /// `[:class:]`, `[.c.]` or `[=c=]`, after the `[` and the `kind` byte.
    fn symbol(&mut self, kind: u8) -> Result<Element, PatternError> {
        let start = self.at;
        loop {
            let b = *self.src.get(self.at).ok_or(PatternError::Invalid)?;
            if b == kind && self.src.get(self.at + 1) == Some(&b']') && self.at > start {
                break;
            }
            self.at += 1;
        }
        let name = &self.src[start..self.at];
        self.at += 2;
        if kind != b':' {
            let &[b] = name else {
                return Err(PatternError::Invalid);
            };
            let b = if self.icase {
                b.to_ascii_lowercase()
            } else {
                b
            };
            return Ok(if kind == b'.' {
                Element::Byte(b)
            } else {
                Element::Equivalent(b)
            });
        }
        let members: fn(&u8) -> bool = match name {
            b"upper" | b"lower" if self.icase => u8::is_ascii_alphabetic,
            b"upper" => u8::is_ascii_uppercase,
            b"lower" => u8::is_ascii_lowercase,
            b"alpha" => u8::is_ascii_alphabetic,
            b"digit" => u8::is_ascii_digit,
            b"alnum" => u8::is_ascii_alphanumeric,
            b"xdigit" => u8::is_ascii_hexdigit,
            b"punct" => u8::is_ascii_punctuation,
            b"graph" => u8::is_ascii_graphic,
            b"cntrl" => u8::is_ascii_control,
            b"print" => |b| (0x20..0x7f).contains(b),
            b"blank" => |b| matches!(b, b' ' | b'\t'),
            b"space" => |b| matches!(b, b' ' | 0x09..=0x0d),
            _ => return Err(PatternError::Invalid),
        };
        Ok(Element::Class(members))
    }
}

enum Element {
    Byte(u8),
    Equivalent(u8),
    Class(fn(&u8) -> bool),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(pattern: &str, row: &str) -> bool {
        Pattern::new(pattern.as_bytes(), false)
            .unwrap_or_else(|e| panic!("{pattern}: {e:?}"))
            .is_match(row.as_bytes())
            .unwrap_or_else(|e| panic!("{pattern}: {e:?}"))
    }

    #[test]
    fn reads_the_glibc_extended_syntax() {
        assert!(matches("[\\]", "a\\b"));
        assert!(matches("\\d", "d"));
        assert!(!matches("\\d", "1"));
        assert!(matches("^a+?$", ""));
        assert!(matches("a)", "a)"));
        assert!(matches("a{,2}b", "b"));
        assert!(matches("[]x]y", "]y"));
        assert!(matches("[a&&b]", "&"));
        assert!(matches("[^[:alnum:]]", "."));
        assert!(matches("(a)\\1", "aa"));
        assert!(matches("(a)\\11", "aa1"));
        assert!(!matches("(.)\\1", "ab"));
        for pattern in ["(a)+\\1", "((a)b)*\\2", "(){2}a\\1"] {
            assert!(
                matches!(
                    translate_ere(pattern.as_bytes(), false),
                    Err(PatternError::NotPorted)
                ),
                "{pattern}"
            );
        }
    }

    #[test]
    fn refuses_what_regcomp_refuses() {
        for pattern in [
            "(",
            "[a",
            "*a",
            "a{",
            "^*",
            "a|*b",
            "a{2,1}",
            "[z-a]",
            "[[:foo:]]",
            "a{40000}",
            "[]",
            "\\1",
            "a{x}",
            "\\",
        ] {
            assert!(
                matches!(
                    translate_ere(pattern.as_bytes(), false),
                    Err(PatternError::Invalid)
                ),
                "{pattern}"
            );
        }
    }
}
