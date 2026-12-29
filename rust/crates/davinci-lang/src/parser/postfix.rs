//! Operands: calls on names, primaries, constructors `{ args }`, and parentheses. Unary minus is in
//! `expr.rs`, above this level.
//!
//! To port from: `c/parser.y` (`postfix`, `primary`, `ID_CONSTRUCT`, `ID_ARGV`, `args`).

use super::{ParseError, Parser, Result};
use crate::ast::{Argument, CallArg, Expr, Subscript};
use crate::lexer::Tok;

impl<'a> Parser<'a> {
    /// Calls, subscripts and members, applied left to right: `f(1)[2]`, `x[1][2]`, `s.a.b`. A call on a
    /// member and help are not ported.
    pub(super) fn postfix(&mut self) -> Result<Expr> {
        // C's `rhs_postfix_expr` takes `{ args }` and a literal as a whole, so neither a member nor a
        // subscript can follow one directly.
        let brace_first = *self.peek() == Tok::Punct(b'{');
        let parenthesized = *self.peek() == Tok::Punct(b'(');
        let whole = brace_first || matches!(self.peek(), Tok::Int(_) | Tok::Real(_) | Tok::Str(_));
        let mut expr = self.primary()?;
        // `$name` and `$name[expr]` are whole too: nothing can follow them, not even a subscript.
        if matches!(expr, Expr::Argument { .. }) && !parenthesized {
            return Ok(expr);
        }
        loop {
            match (self.peek().clone(), expr) {
                (Tok::Punct(b'('), Expr::Name(name)) => {
                    self.bump();
                    let args = self.args()?;
                    expr = Expr::Call { name, args };
                }
                (Tok::Punct(b'.'), base) if !brace_first => {
                    self.bump();
                    match self.peek().clone() {
                        Tok::Ident(name) => {
                            self.bump();
                            expr = Expr::Member {
                                base: Box::new(base),
                                name,
                            };
                        }
                        Tok::Keyword("help") => return Err(ParseError::NotPorted("help".into())),
                        _ => return Err(self.syntax()),
                    }
                }
                (Tok::Punct(b'['), base) if !whole => {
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
                (Tok::Punct(b'(' | b'@'), _) => {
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
        self.skip_leading_comma();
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

    /// C accepts one comma before the first argument or element: `length(,1)` and `{,a=1}` are the
    /// same as without it. The empty argument the comma stands for is dropped, so only the comma is
    /// skipped. Returns whether there was one. A second comma in a row is a syntax error at it.
    fn skip_leading_comma(&mut self) -> bool {
        if *self.peek() == Tok::Punct(b',') {
            self.bump();
            true
        } else {
            false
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
            Tok::Punct(b'{') => Ok(Expr::Construct(self.constructor(&mut false)?)),
            Tok::Punct(b'$') => self.argument(),
            Tok::Punct(b'@') => Err(ParseError::NotPorted(self.peek_text())),
            _ => Err(self.syntax()),
        }
    }

    /// `'$' id`, `'$' ival`, and either with one `'[' expr ']'` (C `rhs_postfix_expr`).
    fn argument(&mut self) -> Result<Expr> {
        self.bump();
        let argument =
            match self.peek().clone() {
                Tok::Ident(name) => Argument::Name(name),
                // C reads the low four bytes of an integer that needs a `long`.
                Tok::Int(text) => Argument::Number(text.parse::<i64>().map_err(|_| {
                    ParseError::NotPorted("integer literal outside LONG range".into())
                })? as i32),
                _ => return Err(self.syntax()),
            };
        self.bump();
        let subscript = if *self.peek() == Tok::Punct(b'[') {
            self.bump();
            let subscript = self.expr()?;
            self.expect(b']')?;
            Some(Box::new(subscript))
        } else {
            None
        };
        Ok(Expr::Argument {
            argument,
            subscript,
        })
    }

    /// `{ args }`, a constructor (C `ID_CONSTRUCT`), from its `{` through its `}`. Its arguments are
    /// read as a call's are, except that a name is `name = expr` only. An unclosed one fails at the
    /// token that cannot continue it, as C reports it. `committed` is set once the reading is settled
    /// to be a constructor, by a `,` or by `name =`.
    pub(super) fn constructor(&mut self, committed: &mut bool) -> Result<Vec<CallArg>> {
        self.bump();
        let mut args = Vec::new();
        if *self.peek() == Tok::Punct(b'}') {
            self.bump();
            return Ok(args);
        }
        if self.skip_leading_comma() {
            *committed = true;
        }
        loop {
            let keyword = match (self.peek(), self.peek_second()) {
                (Tok::Ident(name), Tok::Punct(b'=')) => Some(name.clone()),
                _ => None,
            };
            if let Some(name) = keyword {
                *committed = true;
                self.bump();
                self.bump();
                let value = self.expr()?;
                args.push(CallArg {
                    name: Some(name),
                    value,
                });
            } else {
                let value = self.concat()?;
                args.push(CallArg { name: None, value });
            }
            match self.peek() {
                Tok::Punct(b',') => {
                    *committed = true;
                    self.bump();
                }
                Tok::Punct(b'}') => {
                    self.bump();
                    return Ok(args);
                }
                _ => return Err(self.syntax()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ast::Expr;
    use crate::lexer::lex;
    use crate::parser::{ParseError, Parser};

    #[test]
    fn a_member_is_read_left_to_right_and_nests() {
        // C `postfix_expr '.' id`: `s.a.b` is `(s.a).b`.
        let toks = lex(b"s.a.b;");
        let Ok(crate::ast::Stmt::Expr(Expr::Member { base, name })) =
            Parser::new(&toks).statement()
        else {
            panic!("a member expression");
        };
        assert_eq!(name, "b");
        assert!(matches!(*base, Expr::Member { ref name, .. } if name == "a"));
    }

    #[test]
    fn a_member_cannot_follow_a_constructor_or_be_assigned() {
        // C `rhs_postfix_expr` takes `{ args }` whole, so `{a=1}.a` is a syntax error at the `.`.
        let toks = lex(b"{a=1}.a;");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Err(ParseError::Syntax { .. })
        ));
        // C's `ID_DEREF` target: `s.a = 1` and `s.a += 1` parse as member assignments.
        let toks = lex(b"s.a=1;");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(crate::ast::Stmt::Expr(Expr::AssignMember { .. }))
        ));
        let toks = lex(b"s.a+=1;");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(crate::ast::Stmt::Expr(Expr::UpdateMember { .. }))
        ));
    }
}
