//! Operands: calls on names, primaries, constructors `{ args }`, and parentheses. Unary minus is in
//! `expr.rs`, above this level.
//!
//! To port from: `c/parser.y` (`postfix`, `primary`, `ID_CONSTRUCT`, `args`).

use super::{ParseError, Parser, Result};
use crate::ast::{CallArg, Expr, Subscript};
use crate::lexer::Tok;

impl<'a> Parser<'a> {
    /// Calls on a name and subscripts, applied left to right: `f(1)[2]`, `x[1][2]`. Members and help
    /// are not ported.
    pub(super) fn postfix(&mut self) -> Result<Expr> {
        let mut expr = self.primary()?;
        loop {
            match (self.peek().clone(), expr) {
                (Tok::Punct(b'('), Expr::Name(name)) => {
                    self.bump();
                    let args = self.args()?;
                    expr = Expr::Call { name, args };
                }
                (Tok::Punct(b'['), base) => {
                    self.bump();
                    if *self.peek() == Tok::Keyword("where") {
                        // C `postfix_expr '[' WHERE expr ']' '=' expr`: only an assignment, so nothing
                        // may follow the `]` but the `=`.
                        self.bump();
                        let cond = self.expr()?;
                        self.expect(b']')?;
                        if *self.peek() != Tok::Punct(b'=') {
                            return Err(self.syntax());
                        }
                        return Ok(Expr::WhereIndex {
                            base: Box::new(base),
                            cond: Box::new(cond),
                        });
                    }
                    let ranges = self.subscripts()?;
                    expr = Expr::Index {
                        base: Box::new(base),
                        ranges,
                    };
                }
                (Tok::Punct(b'(' | b'.' | b'@'), _) => {
                    return Err(ParseError::NotPorted(self.peek_text()));
                }
                (_, expr) => return Ok(expr),
            }
        }
    }

    /// The ranges after `[`, through `]`, separated by commas (C `ranges`). `x[]` has one empty range.
    fn subscripts(&mut self) -> Result<Vec<Subscript>> {
        let mut ranges = vec![self.subscript()?];
        while *self.peek() == Tok::Punct(b',') {
            self.bump();
            ranges.push(self.subscript()?);
        }
        self.expect(b']')?;
        Ok(ranges)
    }

    /// One range between commas (C `range2`, `range`). The grammar is `a`, `a:`, `:b`, `a:b`, and
    /// then an optional second colon with a step: `a:b:c`, `a::c`, `::c`, `a:b:` and `a::`.
    fn subscript(&mut self) -> Result<Subscript> {
        if matches!(self.peek(), Tok::Punct(b',' | b']')) {
            return Ok(Subscript::Range { lo: None, hi: None });
        }
        if *self.peek() == Tok::Punct(b':') && *self.peek_second() == Tok::Punct(b':') {
            self.bump();
            self.bump();
            let step = self.expr()?;
            return Ok(Subscript::Stepped {
                lo: None,
                hi: None,
                step: Some(step),
            });
        }
        let (lo, hi) = if *self.peek() == Tok::Punct(b':') {
            self.bump();
            (None, Some(self.expr()?))
        } else {
            let first = self.expr()?;
            if *self.peek() != Tok::Punct(b':') {
                return Ok(Subscript::Single(first));
            }
            self.bump();
            if self.at_range_end() {
                (Some(first), None)
            } else {
                (Some(first), Some(self.expr()?))
            }
        };
        if *self.peek() != Tok::Punct(b':') {
            return Ok(Subscript::Range { lo, hi });
        }
        self.bump();
        let step = if self.at_range_end() {
            None
        } else {
            Some(self.expr()?)
        };
        Ok(Subscript::Stepped { lo, hi, step })
    }

    /// True where a range has no more part: a comma, the closing bracket or another colon.
    fn at_range_end(&self) -> bool {
        matches!(self.peek(), Tok::Punct(b',' | b']' | b':'))
    }

    /// Arguments after `(`, through `)`. A positional argument is a `concat`. A keyword argument is
    /// `id '=' expr` (C `arg`), so its value may be an assignment.
    fn args(&mut self) -> Result<Vec<CallArg>> {
        let mut args = Vec::new();
        if *self.peek() == Tok::Punct(b')') {
            self.bump();
            return Ok(args);
        }
        loop {
            let keyword = match (self.peek(), self.peek_second()) {
                (Tok::Ident(name), Tok::Punct(b'=')) => Some(name.clone()),
                _ => None,
            };
            if let Some(name) = keyword {
                self.bump();
                self.bump();
                let value = self.expr()?;
                args.push(CallArg {
                    name: Some(name),
                    value,
                });
            } else {
                if *self.peek() == Tok::Punct(b'?') {
                    return Err(ParseError::NotPorted("help call".into()));
                }
                let value = self.concat()?;
                args.push(CallArg { name: None, value });
            }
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
