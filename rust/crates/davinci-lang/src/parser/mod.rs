//! Grammar: the parser's state, its token cursor, and the statement entry point.
//!
//! To port from: `c/parser.y`.
//!
//! Recursive descent over the tokens of `lexer.rs`, one statement per call. The C parser is fed
//! one token at a time and accepts one statement at a time (`parse_buffer`, `c/main.c`), so the
//! caller evaluates each statement before the next is parsed. Precedence follows `c/parser.y`.
//! Valid C that this port does not run yet is `NotPorted`; anything C would reject is `Syntax`.
//!
//! The grammar is split by family: `stmt` (statements), `expr` (assignment and the binary levels),
//! `postfix` (unary, calls, primaries and constructors).

mod expr;
mod postfix;
mod stmt;

use crate::ast::Stmt;
use crate::lexer::{Tok, Token};

/// Why a statement could not be parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// Syntax error at token `at`. The caller prints the C message and skips to the separator.
    Syntax { at: usize },
    /// Valid C that this port does not run yet. The payload names it.
    NotPorted(String),
    /// Input ended inside a statement. C discards such a statement without a message.
    End,
}

type Result<T> = std::result::Result<T, ParseError>;

/// Deepest nesting of statements, expressions and primaries that the parser follows. A parenthesis
/// takes two levels (`expr`, then `primary`), so this allows about 500 of them. Input nested deeper
/// is refused as not ported. C's parser fails erratically from a few hundred levels (its output
/// changes from run to run), so there is no C result to match.
pub const MAX_NESTING: usize = 1024;

/// Most operators in one statement. Evaluation recurses once per operator along a chain, so this
/// bounds the stack the interpreter needs. C runs chains of 10000 terms and crashes at 15000.
pub const MAX_OPERATORS: usize = 10_000;

/// Parses a token list one statement at a time.
pub struct Parser<'a> {
    toks: &'a [Token],
    pos: usize,
    /// The first token counted for the parse-error caret. C resets its column counter when a line
    /// end is reduced as a separator (`pp_count = 0` in `c/parser.y`).
    column_start: usize,
    /// Levels of `statement`, `expr` and `primary` currently open.
    nesting: usize,
    /// Operators built so far in the current top-level statement.
    operators: usize,
    /// Set while an `if` or `else` body is parsed, outside any `{ }`. The end of input then ends the
    /// body's last line, as a newline would, so the `if` runs (see `if_statement`).
    in_if_body: bool,
    /// Compound statements and `if`, `while` and `for` bodies open around the current statement. A
    /// `define` is refused inside any of them.
    blocks: usize,
    /// Set while a user function's body is parsed. A `define` is refused there too.
    in_ufunc: bool,
}

impl<'a> Parser<'a> {
    pub fn new(toks: &'a [Token]) -> Self {
        Self {
            toks,
            pos: 0,
            column_start: 0,
            nesting: 0,
            operators: 0,
            in_if_body: false,
            blocks: 0,
            in_ufunc: false,
        }
    }

    /// The first token counted for a parse-error caret.
    pub fn column_start(&self) -> usize {
        self.column_start
    }

    /// Index of the next unread token.
    pub fn index(&self) -> usize {
        self.pos
    }

    /// Parses one statement and consumes its separator.
    pub fn statement(&mut self) -> Result<Stmt> {
        if self.nesting == 0 {
            self.operators = 0;
        }
        self.nested(Self::statement_body)
    }

    /// Runs one level of the grammar, refusing input nested past [`MAX_NESTING`].
    fn nested<T>(&mut self, parse: fn(&mut Self) -> Result<T>) -> Result<T> {
        if self.nesting == MAX_NESTING {
            return Err(ParseError::NotPorted("expression nested too deeply".into()));
        }
        self.nesting += 1;
        let result = parse(self);
        self.nesting -= 1;
        result
    }

    /// Counts one operator node and refuses the statement once it has too many.
    fn count_operator(&mut self) -> Result<()> {
        self.operators += 1;
        if self.operators > MAX_OPERATORS {
            return Err(ParseError::NotPorted(
                "statement with too many operators".into(),
            ));
        }
        Ok(())
    }

    /// Skips to just past the next separator, or to the end of input.
    ///
    /// After a syntax error C discards tokens up to the first separator, wherever it is (yacc's
    /// `error separator`). A construct that is valid C but not ported is skipped whole, so with
    /// `nested` a separator inside parentheses, brackets or braces does not end the skip.
    pub fn recover(&mut self, nested: bool) {
        let mut depth = 0usize;
        loop {
            let tok = self.peek().clone();
            match tok {
                Tok::Eof => return,
                Tok::Punct(b'(' | b'[' | b'{') => depth += 1,
                Tok::Punct(b')' | b']' | b'}') => depth = depth.saturating_sub(1),
                Tok::Newline | Tok::Punct(b';') if depth == 0 || !nested => {
                    self.separator_consumed();
                    return;
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn peek(&self) -> &Tok {
        // The token list always ends with Eof, and `pos` never passes it.
        &self.toks[self.pos.min(self.toks.len() - 1)].tok
    }

    fn peek_second(&self) -> &Tok {
        &self.toks[(self.pos + 1).min(self.toks.len() - 1)].tok
    }

    fn syntax(&self) -> ParseError {
        match self.peek() {
            Tok::Eof => ParseError::End,
            _ => ParseError::Syntax { at: self.pos },
        }
    }

    fn bump(&mut self) {
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<()> {
        if *self.peek() == Tok::Punct(byte) {
            self.bump();
            Ok(())
        } else {
            Err(self.syntax())
        }
    }

    fn separator(&mut self) -> Result<()> {
        match self.peek() {
            Tok::Newline | Tok::Punct(b';') => {
                self.separator_consumed();
                Ok(())
            }
            // The end of input ends the last line of an `if` body, as a newline would.
            Tok::Eof if self.in_if_body => Ok(()),
            _ => Err(self.syntax()),
        }
    }

    /// Consumes a separator. A line end also restarts the caret column.
    fn separator_consumed(&mut self) {
        let line_end = *self.peek() == Tok::Newline;
        self.bump();
        if line_end {
            self.column_start = self.pos;
        }
    }

    /// The spelling of the current token, for "not ported" messages.
    fn peek_text(&self) -> String {
        match self.peek() {
            Tok::Op(op) => (*op).to_string(),
            Tok::Punct(b) => (*b as char).to_string(),
            other => format!("{other:?}"),
        }
    }
}
