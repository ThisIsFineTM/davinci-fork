//! Operands: unary minus (not ported), calls on names, primaries, constructors `{ args }`, and
//! parentheses.
//!
//! To port from: `c/parser.y` (`unary`, `postfix`, `primary`, `ID_CONSTRUCT`, `args`).

use super::{ParseError, Parser, Result};
use crate::ast::Expr;
use crate::lexer::Tok;

impl<'a> Parser<'a> {
    pub(super) fn unary(&mut self) -> Result<Expr> {
        if *self.peek() == Tok::Punct(b'-') {
            return Err(ParseError::NotPorted("unary minus".into()));
        }
        self.postfix()
    }

    /// Calls on a name. Indexing, members, keyword arguments and help are not ported.
    fn postfix(&mut self) -> Result<Expr> {
        let expr = self.primary()?;
        match (self.peek(), expr) {
            (Tok::Punct(b'('), Expr::Name(name)) => {
                self.bump();
                let args = self.args()?;
                Ok(Expr::Call { name, args })
            }
            (Tok::Punct(b'[' | b'.' | b'(' | b'@'), _) => {
                Err(ParseError::NotPorted(self.peek_text()))
            }
            (_, expr) => Ok(expr),
        }
    }

    /// Arguments after `(`, through `)`. C `args` takes `concat`, so `=` is not allowed here.
    fn args(&mut self) -> Result<Vec<Expr>> {
        let mut args = Vec::new();
        if *self.peek() == Tok::Punct(b')') {
            self.bump();
            return Ok(args);
        }
        loop {
            if matches!(self.peek(), Tok::Ident(_)) && *self.peek_second() == Tok::Punct(b'=') {
                return Err(ParseError::NotPorted("keyword argument".into()));
            }
            if *self.peek() == Tok::Punct(b'?') {
                return Err(ParseError::NotPorted("help call".into()));
            }
            args.push(self.concat()?);
            match self.peek() {
                Tok::Punct(b',') => self.bump(),
                Tok::Punct(b')') => {
                    self.bump();
                    return Ok(args);
                }
                _ => return Err(self.syntax()),
            }
        }
    }

    fn primary(&mut self) -> Result<Expr> {
        self.nested(Self::primary_body)
    }

    fn primary_body(&mut self) -> Result<Expr> {
        let tok = self.peek().clone();
        match tok {
            Tok::Ident(name) => {
                self.bump();
                Ok(Expr::Name(name))
            }
            Tok::Int(text) => {
                self.bump();
                text.parse::<i64>()
                    .map(Expr::Int)
                    .map_err(|_| ParseError::NotPorted("integer literal outside LONG range".into()))
            }
            Tok::Real(text) => {
                self.bump();
                Ok(Expr::Real(text))
            }
            Tok::Str(bytes) => {
                self.bump();
                Ok(Expr::Str(bytes))
            }
            Tok::Punct(b'(') => {
                self.bump();
                let inner = self.expr()?;
                self.expect(b')')?;
                Ok(inner)
            }
            Tok::Punct(b'{') => Err(self.constructor(&mut false)),
            Tok::Punct(b'$' | b'@') => Err(ParseError::NotPorted(self.peek_text())),
            _ => Err(self.syntax()),
        }
    }

    /// `{ args }`, a constructor (C `ID_CONSTRUCT`). Building the value is not ported, so a complete
    /// constructor is `NotPorted`. An unclosed one fails at the token that cannot continue it, as C
    /// reports it. `committed` is set once the reading is settled to be a constructor.
    pub(super) fn constructor(&mut self, committed: &mut bool) -> ParseError {
        self.bump();
        if *self.peek() == Tok::Punct(b'}') {
            self.bump();
            return ParseError::NotPorted("struct constructor".into());
        }
        loop {
            let named =
                matches!(self.peek(), Tok::Ident(_)) && *self.peek_second() == Tok::Punct(b'=');
            let arg = if named {
                *committed = true;
                self.bump();
                self.bump();
                self.expr().map(|_| ())
            } else {
                self.concat().map(|_| ())
            };
            if let Err(err) = arg {
                return err;
            }
            match self.peek() {
                Tok::Punct(b',') => {
                    *committed = true;
                    self.bump();
                }
                Tok::Punct(b'}') => {
                    self.bump();
                    return ParseError::NotPorted("struct constructor".into());
                }
                _ => return self.syntax(),
            }
        }
    }
}
