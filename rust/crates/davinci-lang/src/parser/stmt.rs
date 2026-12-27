//! Statements: separators, `if`, and the compound statement `{ ... }`.
//!
//! To port from: `c/parser.y` (`statement`, `if`, compound statement).

use super::{ParseError, Parser, Result};
use crate::ast::Stmt;
use crate::lexer::Tok;

impl<'a> Parser<'a> {
    pub(super) fn statement_body(&mut self) -> Result<Stmt> {
        match self.peek() {
            Tok::Eof => Err(ParseError::End),
            Tok::Newline | Tok::Punct(b';') => {
                self.separator()?;
                Ok(Stmt::Empty)
            }
            Tok::Keyword("if") => self.if_statement(),
            Tok::Keyword("else") => Err(self.syntax()),
            Tok::Keyword(word) => Err(ParseError::NotPorted(format!("{word} statement"))),
            Tok::Punct(b'{') => Err(self.brace()),
            Tok::Shell => Err(ParseError::NotPorted("shell command".into())),
            _ => {
                let expr = self.expr()?;
                self.separator()?;
                Ok(Stmt::Expr(expr))
            }
        }
    }

    /// A statement that starts with `{`. C's grammar reads it as a compound statement `{ statements }`
    /// or as a constructor `{ args }` (`c/parser.y`). The two share a prefix, so the constructor is
    /// committed to by a `,` or by `name =`. Until then a line end or `;` after the first
    /// expression means a compound statement, and the parser starts it over from the `{`.
    fn brace(&mut self) -> ParseError {
        let start = self.pos;
        let mut committed = false;
        match self.constructor(&mut committed) {
            ParseError::Syntax { at }
                if !committed && matches!(self.toks[at].tok, Tok::Newline | Tok::Punct(b';')) =>
            {
                self.pos = start;
                self.compound()
            }
            err => err,
        }
    }

    /// A compound statement `{ statements }`, from its `{`. It runs to the `}`, which is valid C and
    /// not ported, or to the end of input, where C discards it silently.
    fn compound(&mut self) -> ParseError {
        let outer = std::mem::replace(&mut self.in_if_body, false);
        let err = self.compound_body();
        self.in_if_body = outer;
        err
    }

    fn compound_body(&mut self) -> ParseError {
        self.bump();
        loop {
            match self.peek() {
                Tok::Punct(b'}') => {
                    self.bump();
                    return ParseError::NotPorted("compound statement".into());
                }
                Tok::Eof => return ParseError::End,
                _ => {
                    if let Err(err) = self.statement() {
                        return err;
                    }
                }
            }
        }
    }

    /// The body of an `if` or `else`. A body may end at the end of input with no newline. C then
    /// runs the `if` as if the input had one, and a plain statement at the end is still dropped.
    fn if_body(&mut self) -> Result<Stmt> {
        let outer = std::mem::replace(&mut self.in_if_body, true);
        let body = self.statement();
        self.in_if_body = outer;
        body
    }

    fn if_statement(&mut self) -> Result<Stmt> {
        self.bump();
        self.expect(b'(')?;
        let cond = self.expr()?;
        self.expect(b')')?;
        let then = Box::new(self.if_body()?);
        // C reduces an `if` without `else` only when it reads the next token. The `if` runs, and
        // that token starts the next statement, so it is not consumed here. At the end of input
        // the next statement is `End`, after the `if` has run.
        let otherwise = if *self.peek() == Tok::Keyword("else") {
            self.bump();
            Some(Box::new(self.if_body()?))
        } else {
            None
        };
        Ok(Stmt::If {
            cond,
            then,
            otherwise,
        })
    }
}
