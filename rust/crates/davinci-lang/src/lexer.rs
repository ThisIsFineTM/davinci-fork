//! Tokenizer.
//!
//! To port from: `c/lexer.l`.
//!
//! Each token records its `width`: the bytes from the end of the previous token to the end of this
//! one, so skipped blanks, comments and continuations count. The C lexer adds every match's length
//! to `pp_count` (`YY_USER_ACTION`), and a parse error prints its caret at that count
//! (`yyerror`, `c/globals.c`). `line` is C's `pp_line` at the token: its physical line, 1-based,
//! plus one more for each continuation before it (`c/lexer.l` bumps `pp_line` on a continuation,
//! and `c/main.c` counts each line before it is parsed).

/// Reserved words (`c/lexer.l`). The slice runs `if` and `else`; the others are refused by the parser.
const KEYWORDS: [&str; 11] = [
    "define", "for", "while", "where", "break", "continue", "if", "else", "return", "quit", "help",
];

/// Two-byte operators (`c/lexer.l`).
const TWO_BYTE_OPS: [&str; 15] = [
    "==", "!=", "<=", ">=", "<<", ">>", "-=", "+=", "++", "--", "*=", "/=", "||", "&&", "//",
];

/// One lexical token.
#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    /// A name (C `ID`).
    Ident(String),
    /// A reserved word.
    Keyword(&'static str),
    /// Decimal digits only (C `IVAL`).
    Int(String),
    /// Digits with a `.` or an exponent (C `RVAL`).
    Real(String),
    /// Quoted text with escapes applied (C `STRING`).
    Str(Vec<u8>),
    /// A two-byte operator, e.g. `==`.
    Op(&'static str),
    /// One byte that is not part of a longer token. Unknown bytes come here too, as in C's `.` rule.
    Punct(u8),
    /// A `!` command at the start of a line (C `SHELL`).
    Shell,
    /// A line end (C `'\n'`). It also ends a statement.
    Newline,
    /// End of input.
    Eof,
}

/// A token with its position and width.
#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub width: usize,
    pub line: usize,
}

/// Splits `src` into tokens. The last token is always [`Tok::Eof`].
pub fn lex(src: &[u8]) -> Vec<Token> {
    let mut lexer = Lexer {
        src,
        pos: 0,
        line: 1,
    };
    let mut out = Vec::new();
    loop {
        let start = lexer.pos;
        lexer.skip();
        let line = lexer.line;
        let tok = lexer.token();
        let done = tok == Tok::Eof;
        out.push(Token {
            tok,
            width: lexer.pos - start,
            line,
        });
        if done {
            return out;
        }
    }
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: usize,
}

impl Lexer<'_> {
    fn at(&self, offset: usize) -> Option<u8> {
        self.src.get(self.pos + offset).copied()
    }

    /// Skips blanks, `#` comments, `/* */` comments and `\`-newline continuations.
    fn skip(&mut self) {
        loop {
            match (self.at(0), self.at(1)) {
                (Some(b' ' | b'\t' | 0x1a), _) => self.pos += 1,
                (Some(b'#'), _) => {
                    while self.at(0).is_some_and(|c| c != b'\n') {
                        self.pos += 1;
                    }
                }
                (Some(b'\\'), Some(b'\n')) => {
                    self.pos += 2;
                    self.continuation();
                }
                (Some(b'\\'), Some(b'\r')) if self.at(2) == Some(b'\n') => {
                    self.pos += 3;
                    self.continuation();
                }
                (Some(b'/'), Some(b'*')) => self.block_comment(),
                _ => return,
            }
        }
    }

    /// A `\`-newline. It is a line end, and C counts a continuation once more on top of it.
    fn continuation(&mut self) {
        self.line += 2;
    }

    /// Skips a `/* */` comment. An unterminated one runs to the end of input.
    fn block_comment(&mut self) {
        self.pos += 2;
        while let Some(c) = self.at(0) {
            if c == b'*' && self.at(1) == Some(b'/') {
                self.pos += 2;
                return;
            }
            if c == b'\n' {
                self.line += 1;
            }
            self.pos += 1;
        }
    }

    fn token(&mut self) -> Tok {
        let Some(c) = self.at(0) else {
            return Tok::Eof;
        };
        let at_line_start = self.pos == 0 || self.src[self.pos - 1] == b'\n';
        match c {
            b'\n' => {
                self.pos += 1;
                self.line += 1;
                Tok::Newline
            }
            b'\r' if self.at(1) == Some(b'\n') => {
                self.pos += 2;
                self.line += 1;
                Tok::Newline
            }
            b'!' if at_line_start => match self.src[self.pos..].iter().position(|&b| b == b'\n') {
                Some(offset) => {
                    self.pos += offset + 1;
                    self.line += 1;
                    Tok::Shell
                }
                None => self.punct(c),
            },
            b'0'..=b'9' => self.number(),
            b'.' if self.at(1).is_some_and(|d| d.is_ascii_digit()) => self.number(),
            b'a'..=b'z' | b'A'..=b'Z' | b'_' => self.word(),
            b'"' | b'\'' => self.string(c),
            _ => self.operator(c),
        }
    }

    fn digits(&mut self) {
        while self.at(0).is_some_and(|d| d.is_ascii_digit()) {
            self.pos += 1;
        }
    }

    /// `[0-9]+` (IVAL) or a real: `[0-9]+\.[0-9]*`, `[0-9]*\.[0-9]+`, either with an optional exponent.
    fn number(&mut self) -> Tok {
        let start = self.pos;
        let mut real = false;
        self.digits();
        if self.at(0) == Some(b'.') {
            real = true;
            self.pos += 1;
            self.digits();
        }
        if matches!(self.at(0), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(self.at(1), Some(b'+' | b'-')));
            if self.at(1 + sign).is_some_and(|d| d.is_ascii_digit()) {
                real = true;
                self.pos += 1 + sign;
                self.digits();
            }
        }
        let text = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
        if real {
            Tok::Real(text)
        } else {
            Tok::Int(text)
        }
    }

    fn word(&mut self) -> Tok {
        let start = self.pos;
        while self
            .at(0)
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_')
        {
            self.pos += 1;
        }
        let word = &self.src[start..self.pos];
        match KEYWORDS.iter().find(|k| k.as_bytes() == word) {
            Some(keyword) => Tok::Keyword(keyword),
            None => Tok::Ident(String::from_utf8_lossy(word).into_owned()),
        }
    }

    /// A quoted string with `\` escapes. Without a closing quote on the line, the quote is a
    /// single-byte token, as in C.
    fn string(&mut self, quote: u8) -> Tok {
        let mut i = self.pos + 1;
        let mut text = Vec::new();
        loop {
            match self.src.get(i).copied() {
                None | Some(b'\n' | b'\r') => return self.punct(quote),
                Some(c) if c == quote => {
                    self.pos = i + 1;
                    return Tok::Str(text);
                }
                Some(b'\\') => match self.src.get(i + 1).copied() {
                    None | Some(b'\n') => return self.punct(quote),
                    Some(escaped) => {
                        text.push(match escaped {
                            b't' => b'\t',
                            b'n' => b'\n',
                            other => other,
                        });
                        i += 2;
                    }
                },
                Some(c) => {
                    text.push(c);
                    i += 1;
                }
            }
        }
    }

    fn operator(&mut self, c: u8) -> Tok {
        if let Some(op) = TWO_BYTE_OPS
            .iter()
            .find(|op| op.as_bytes() == [c, self.at(1).unwrap_or(0)])
        {
            self.pos += 2;
            return Tok::Op(op);
        }
        self.punct(c)
    }

    fn punct(&mut self, c: u8) -> Tok {
        self.pos += 1;
        Tok::Punct(c)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn toks(src: &str) -> Vec<Tok> {
        lex(src.as_bytes()).into_iter().map(|t| t.tok).collect()
    }

    #[test]
    fn assignment_and_operators() {
        assert_eq!(
            toks("x==1&&y"),
            [
                Tok::Ident("x".into()),
                Tok::Op("=="),
                Tok::Int("1".into()),
                Tok::Op("&&"),
                Tok::Ident("y".into()),
                Tok::Eof
            ]
        );
    }

    #[test]
    fn keywords_only_match_whole_words() {
        assert_eq!(toks("if iffy")[0], Tok::Keyword("if"));
        assert_eq!(toks("if iffy")[1], Tok::Ident("iffy".into()));
    }

    #[test]
    fn numbers_and_reals() {
        assert_eq!(toks("1.5 2e3 .5 1e")[0], Tok::Real("1.5".into()));
        assert_eq!(toks("1.5 2e3 .5 1e")[1], Tok::Real("2e3".into()));
        assert_eq!(toks("1.5 2e3 .5 1e")[2], Tok::Real(".5".into()));
        assert_eq!(toks("1.5 2e3 .5 1e")[3], Tok::Int("1".into()));
    }

    #[test]
    fn strings_unescape_and_an_unclosed_quote_is_a_byte() {
        assert_eq!(toks(r#""a\tb\"c""#)[0], Tok::Str(b"a\tb\"c".to_vec()));
        assert_eq!(toks("\"abc")[0], Tok::Punct(b'"'));
    }

    #[test]
    fn width_counts_skipped_blanks_and_comments() {
        // The newline's width covers " #note" and the newline itself.
        let tokens = lex(b"x=1 #note\n");
        let widths: Vec<usize> = tokens.iter().map(|t| t.width).collect();
        assert_eq!(widths, [1, 1, 1, 7, 0]);
    }

    #[test]
    fn continuation_joins_lines_and_counts_the_line() {
        // Tokens: x = 3 + 1 NEWLINE y EOF. `+` is on physical line 2 with one continuation before
        // it, so C's line is 3; `y` is on physical line 3 with one continuation, so 4.
        let tokens = lex(b"x=3 \\\n+1\ny");
        assert_eq!(tokens[3].tok, Tok::Punct(b'+'));
        assert_eq!(tokens[3].line, 3);
        assert_eq!(tokens[6].line, 4);
    }
}
