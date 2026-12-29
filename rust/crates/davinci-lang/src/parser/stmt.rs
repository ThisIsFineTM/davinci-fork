//! Statements: separators, `if`, `while`, `for`, `break`, `continue`, and the compound statement
//! `{ ... }`.
//!
//! To port from: `c/parser.y` (`statement`, `if`, `iteration_statement`, `jump_statement`, `expr_stmt`,
//! compound statement).

use super::{ParseError, Parser, Result};
use crate::ast::{Expr, Stmt};
use crate::lexer::{Tok, Token};
use crate::ufunc::{self, Define};

impl<'a> Parser<'a> {
    pub(super) fn statement_body(&mut self) -> Result<Stmt> {
        match self.peek() {
            Tok::Eof => Err(ParseError::End),
            Tok::Newline | Tok::Punct(b';') => {
                self.separator()?;
                Ok(Stmt::Empty)
            }
            Tok::Keyword("if") => self.if_statement(),
            Tok::Keyword("while") => self.while_statement(),
            Tok::Keyword("for") => self.for_statement(),
            Tok::Keyword("break") => self.jump(Stmt::Break),
            Tok::Keyword("continue") => self.jump(Stmt::Continue),
            Tok::Keyword("return") => self.return_statement(),
            Tok::Keyword("define") => self.define_statement(),
            Tok::Keyword("else") => Err(self.syntax()),
            Tok::Keyword(word) => Err(ParseError::NotPorted(format!("{word} statement"))),
            Tok::Punct(b'{') => {
                if self.brace_is_compound()? {
                    self.compound()
                } else {
                    self.expr_statement()
                }
            }
            Tok::Shell => Err(ParseError::NotPorted("shell command".into())),
            _ => self.expr_statement(),
        }
    }

    /// An expression, then its separator, as a statement.
    fn expr_statement(&mut self) -> Result<Stmt> {
        let expr = self.expr()?;
        self.separator()?;
        Ok(Stmt::Expr(expr))
    }

    /// Whether the `{` at the current token starts a compound statement rather than a constructor
    /// `{ args }` (`c/parser.y`). The two share a prefix, so the constructor is committed to by a `,`
    /// or by `name =`. Until then a line end or `;` after the first expression means a compound
    /// statement, and the parser starts it over from the `{`. So does an assignment operator there,
    /// which no argument takes (`{ i += 1; }`, `{ s.a = 1; }`). A keyword cannot start an argument,
    /// so a keyword there (`{ if (...) ...`) means one too. The position is left at the `{`.
    fn brace_is_compound(&mut self) -> Result<bool> {
        let start = self.pos;
        let mut committed = false;
        match self.constructor(&mut committed) {
            Ok(_) => {
                self.pos = start;
                Ok(false)
            }
            Err(ParseError::Syntax { at })
                if !committed
                    && matches!(
                        self.toks[at].tok,
                        Tok::Newline
                            | Tok::Punct(b';' | b'=')
                            | Tok::Op("+=" | "-=" | "*=" | "/=" | "++" | "--")
                            | Tok::Keyword(_)
                    ) =>
            {
                self.pos = start;
                Ok(true)
            }
            Err(err) => Err(err),
        }
    }

    /// A compound statement `{ statements }`, from its `{`. It is one statement, as C reads it: a
    /// syntax error anywhere in it discards all of it. It ends at its `}`; the end of input inside it
    /// discards it silently, as C does.
    fn compound(&mut self) -> Result<Stmt> {
        let outer = std::mem::replace(&mut self.in_if_body, false);
        self.blocks += 1;
        let body = self.compound_body();
        self.blocks -= 1;
        self.in_if_body = outer;
        body
    }

    fn compound_body(&mut self) -> Result<Stmt> {
        self.bump();
        let mut stmts = Vec::new();
        let mut refused = None;
        loop {
            match self.peek() {
                Tok::Punct(b'}') => {
                    self.bump();
                    break;
                }
                Tok::Eof => return Err(ParseError::End),
                _ => match self.statement() {
                    Ok(Stmt::Empty) => {}
                    Ok(stmt) => stmts.push(stmt),
                    // A refused statement is skipped, and the block goes on, so that a later
                    // syntax error still discards the whole block as C does.
                    Err(ParseError::NotPorted(what)) => {
                        refused.get_or_insert(what);
                        self.skip_refused_in_block();
                    }
                    Err(err) => return Err(err),
                },
            }
        }
        match refused {
            Some(what) => Err(ParseError::NotPorted(what)),
            None => Ok(Stmt::Block(stmts)),
        }
    }

    /// Skips the rest of a refused statement inside a block: to just past its separator, or to the
    /// `}` that closes the block, which is left unread. Brackets nest, as in [`Parser::recover`].
    fn skip_refused_in_block(&mut self) {
        let mut depth = 0usize;
        loop {
            match self.peek() {
                Tok::Eof => return,
                Tok::Punct(b'(' | b'[' | b'{') => depth += 1,
                Tok::Punct(b')' | b']') => depth = depth.saturating_sub(1),
                Tok::Punct(b'}') if depth == 0 => return,
                Tok::Punct(b'}') => depth -= 1,
                Tok::Newline | Tok::Punct(b';') if depth == 0 => {
                    self.separator_consumed();
                    return;
                }
                _ => {}
            }
            self.bump();
        }
    }

    /// The body of an `if`, `else`, `while` or `for`. A body may end at the end of input with no
    /// newline. C then runs the statement as if the input had one, and a plain statement at the end is
    /// still dropped.
    fn if_body(&mut self) -> Result<Stmt> {
        let outer = std::mem::replace(&mut self.in_if_body, true);
        self.blocks += 1;
        let body = self.statement();
        self.blocks -= 1;
        self.in_if_body = outer;
        body
    }

    /// `return expr separator` (C `jump_statement`).
    fn return_statement(&mut self) -> Result<Stmt> {
        self.bump();
        let expr = self.expr()?;
        self.separator()?;
        Ok(Stmt::Return(expr))
    }

    /// `define name(args) { ... }` (C `ufunc` lexer state and `load_function`). The text runs from
    /// `define` to the `}` that closes the first `{`, or to the end of input when there is no such
    /// brace, which swallows the rest of the input as C does. The define is read here, so its name,
    /// header and body are known when it runs; storing it and printing its messages happen then.
    /// C's lexer returns a line end after the `}`, so the statement ends there.
    fn define_statement(&mut self) -> Result<Stmt> {
        let start = self.pos;
        let end = self.define_end(start);
        let closed = self.toks[end].tok == Tok::Punct(b'}');
        let stop = if closed { end + 1 } else { end };
        let text: Vec<Tok> = self.toks[start..stop]
            .iter()
            .map(|t| t.tok.clone())
            .collect();
        let header = ufunc::parse_header(&self.toks[start + 1..stop]);
        let mut define = Define {
            name: header.name.clone(),
            text,
            name_error: header.name_error.clone(),
            header_messages: header.messages.clone(),
            body_messages: Vec::new(),
            params: header.params.clone(),
            min_args: header.min_args,
            max_args: header.max_args,
            body: None,
            body_refused: None,
            refused: None,
        };
        if self.blocks > 0 || self.in_ufunc {
            define.refused = Some("define inside another statement".into());
        } else if header.name.is_empty() {
            // C lists the functions here, on stdout.
            define.refused = Some("listing the user functions".into());
        } else if let (None, Some(body)) = (&header.name_error, header.body_start) {
            self.parse_body(&mut define, &self.toks[start + 1 + body..stop]);
        }
        self.pos = stop;
        self.column_start = self.pos;
        Ok(Stmt::Define(Box::new(define)))
    }

    /// The index of the `}` that closes the first `{` at or after `start`, or of the end of input.
    fn define_end(&self, start: usize) -> usize {
        let eof = self.toks.len() - 1;
        let Some(open) = (start..eof).find(|&i| self.toks[i].tok == Tok::Punct(b'{')) else {
            return eof;
        };
        let mut depth = 0usize;
        for (i, token) in self.toks.iter().enumerate().take(eof).skip(open) {
            match token.tok {
                Tok::Punct(b'{') => depth += 1,
                Tok::Punct(b'}') => {
                    depth -= 1;
                    if depth == 0 {
                        return i;
                    }
                }
                _ => {}
            }
        }
        eof
    }

    /// Parses a define's body (C `load_function`, body loop). The body is split as C splits it, then
    /// read statement by statement. The last statement read is the body, and a syntax error leaves
    /// none (C's error recovery). A syntax error is printed (to stdout, in C) and the parse goes on
    /// from the next line. A refused statement refuses the
    /// body, which is reported when the function is called.
    fn parse_body(&self, define: &mut Define, body: &[Token]) {
        let mut toks = ufunc::split_body(body);
        let line = toks.last().map_or(0, |t| t.line);
        toks.push(Token {
            tok: Tok::Eof,
            width: 0,
            line,
        });
        let mut parser = Parser::new(&toks);
        parser.in_ufunc = true;
        let mut last = None;
        loop {
            match parser.statement() {
                Ok(Stmt::Empty) => {}
                Ok(stmt) => last = Some(stmt),
                Err(ParseError::End) => break,
                Err(ParseError::Syntax { at }) => {
                    // C's `start: error separator` ends the recovered statement with no tree.
                    last = None;
                    define.body_messages.push(crate::syntax_message(
                        &toks,
                        parser.column_start(),
                        at,
                    ));
                    parser.recover(false);
                }
                Err(ParseError::NotPorted(what)) => {
                    define.body_refused.get_or_insert(what);
                    parser.recover(true);
                }
            }
        }
        define.body = last;
    }

    /// `while (cond) body`. The body is one statement, read as an if body, so the input may end right
    /// after it (C runs it, as with `for`). A body on the line after the `)` is an empty statement (C
    /// reads the line end as the body), so the loop has no body and the statement after it runs on its own.
    fn while_statement(&mut self) -> Result<Stmt> {
        self.bump();
        self.expect(b'(')?;
        let cond = self.expr()?;
        self.expect(b')')?;
        let body = Box::new(self.if_body()?);
        Ok(Stmt::While { cond, body })
    }

    /// `for (init; cond; step) body` (C `iteration_statement`). `init` and `cond` are `expr_stmt`s, and
    /// `step` is a bare expression that the header may leave out. The body is read as an if body, so
    /// the input may end right after it, as C reads it.
    fn for_statement(&mut self) -> Result<Stmt> {
        self.bump();
        self.expect(b'(')?;
        let init = self.expr_stmt()?;
        let cond = self.expr_stmt()?;
        let step = match self.peek() {
            Tok::Punct(b')') => None,
            _ => Some(self.expr()?),
        };
        self.expect(b')')?;
        let body = Box::new(self.if_body()?);
        Ok(Stmt::For {
            init,
            cond,
            step,
            body,
        })
    }

    /// C `expr_stmt`: a separator alone (no expression), or an expression and the separator after it.
    fn expr_stmt(&mut self) -> Result<Option<Expr>> {
        if matches!(self.peek(), Tok::Newline | Tok::Punct(b';')) {
            self.separator()?;
            return Ok(None);
        }
        let expr = self.expr()?;
        self.separator()?;
        Ok(Some(expr))
    }

    /// `break` or `continue`, with the separator that ends it (C `jump_statement`).
    fn jump(&mut self, stmt: Stmt) -> Result<Stmt> {
        self.bump();
        self.separator()?;
        Ok(stmt)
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

#[cfg(test)]
mod tests {
    use crate::ast::{Expr, Stmt};
    use crate::lexer::lex;
    use crate::parser::{ParseError, Parser};

    #[test]
    fn a_block_over_lines_is_one_statement() {
        let toks = lex(b"{\n a=1\n\n b\n}\n");
        let Ok(Stmt::Block(stmts)) = Parser::new(&toks).statement() else {
            panic!("not a block");
        };
        assert_eq!(stmts.len(), 2);
        assert!(matches!(stmts[0], Stmt::Expr(Expr::Assign { .. })));
    }

    #[test]
    fn a_name_assignment_after_a_brace_is_a_constructor_not_a_block() {
        // The `;` after a constructor's field is a syntax error, as C reads it (divergences, A).
        let toks = lex(b"{ a=1; }\n");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Err(ParseError::Syntax { .. })
        ));
        let toks = lex(b"{ a=1 }\n");
        let Ok(Stmt::Expr(Expr::Construct(args))) = Parser::new(&toks).statement() else {
            panic!("not a constructor");
        };
        assert_eq!(args.len(), 1);
        assert_eq!(args[0].name.as_deref(), Some("a"));
    }

    #[test]
    fn a_leading_comma_in_a_constructor_is_dropped() {
        // C reads `{,a=1}` as `{a=1}`: the comma commits to a constructor and the empty element is gone.
        let toks = lex(b"{,a=1}\n");
        let Ok(Stmt::Expr(Expr::Construct(args))) = Parser::new(&toks).statement() else {
            panic!("not a constructor");
        };
        assert_eq!(args.len(), 1);
        assert_eq!(args[0].name.as_deref(), Some("a"));
    }

    #[test]
    fn a_constructor_is_an_operand_so_operators_may_follow_it() {
        let toks = lex(b"{a=1}+1\n");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(Stmt::Expr(Expr::Binary { .. }))
        ));
    }

    #[test]
    fn a_constructor_closed_on_its_line_is_not_a_compound_statement() {
        let toks = lex(b"if (1) {}\n");
        let Ok(Stmt::If { then, .. }) = Parser::new(&toks).statement() else {
            panic!("not an if");
        };
        assert!(matches!(*then, Stmt::Expr(Expr::Construct(ref args)) if args.is_empty()));
    }

    #[test]
    fn an_assignment_operator_after_a_brace_starts_a_block() {
        for src in [
            "{ i += 1; }\n",
            "{ i++; }\n",
            "{ s.a = 1; }\n",
            "{ x[1] = 1; }\n",
        ] {
            let toks = lex(src.as_bytes());
            assert!(
                matches!(Parser::new(&toks).statement(), Ok(Stmt::Block(_))),
                "{src}"
            );
        }
    }

    #[test]
    fn a_keyword_after_a_brace_starts_a_block() {
        let toks = lex(b"{ if (0) x=1; }\n");
        let Ok(Stmt::Block(stmts)) = Parser::new(&toks).statement() else {
            panic!("not a block");
        };
        assert!(matches!(stmts[0], Stmt::If { .. }));
    }

    #[test]
    fn while_takes_a_single_statement_or_a_block_as_its_body() {
        let toks = lex(b"while (i<3) i++\n");
        let Ok(Stmt::While { body, .. }) = Parser::new(&toks).statement() else {
            panic!("not a while");
        };
        assert!(matches!(*body, Stmt::Expr(Expr::Update { .. })));

        let toks = lex(b"while (i<3) {\n i++\n}\n");
        let Ok(Stmt::While { body, .. }) = Parser::new(&toks).statement() else {
            panic!("not a while");
        };
        assert!(matches!(*body, Stmt::Block(_)));
    }

    #[test]
    fn for_reads_its_three_parts_and_its_body() {
        let toks = lex(b"for(i=0;i<3;i++) c++\n");
        let Ok(Stmt::For {
            init,
            cond,
            step,
            body,
        }) = Parser::new(&toks).statement()
        else {
            panic!("not a for");
        };
        assert!(matches!(init, Some(Expr::Assign { .. })));
        assert!(matches!(cond, Some(Expr::Binary { .. })));
        assert!(matches!(step, Some(Expr::Update { .. })));
        assert!(matches!(*body, Stmt::Expr(Expr::Update { .. })));
    }

    #[test]
    fn for_parts_may_be_left_out() {
        let toks = lex(b"for(;;) break\n");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(Stmt::For {
                init: None,
                cond: None,
                step: None,
                ..
            })
        ));
        let toks = lex(b"for(i=0;i<2;) {\n i++\n}\n");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(Stmt::For {
                init: Some(_),
                cond: Some(_),
                step: None,
                ..
            })
        ));
    }

    #[test]
    fn for_body_on_the_next_line_is_empty() {
        let toks = lex(b"for(i=0;i<2;i++)\n i++\n");
        let mut parser = Parser::new(&toks);
        let Ok(Stmt::For { body, .. }) = parser.statement() else {
            panic!("not a for");
        };
        assert_eq!(*body, Stmt::Empty);
        assert!(matches!(parser.statement(), Ok(Stmt::Expr(_))));
    }

    #[test]
    fn for_header_needs_its_separators_and_parens() {
        let cases: [&[u8]; 3] = [
            b"for(i=0 i<3;i++) c\n",
            b"for(i=0;i<3;i++;) c\n",
            b"for i=0;i<3;i++ c\n",
        ];
        for src in cases {
            let toks = lex(src);
            assert!(
                matches!(
                    Parser::new(&toks).statement(),
                    Err(ParseError::Syntax { .. })
                ),
                "{src:?}"
            );
        }
    }

    #[test]
    fn for_body_may_end_at_the_end_of_input() {
        let toks = lex(b"for(i=0;i<2;i++) c");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(Stmt::For { .. })
        ));
    }

    #[test]
    fn a_while_body_may_end_at_the_end_of_input() {
        let toks = lex(b"while(i<2) i++");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Ok(Stmt::While { .. })
        ));
    }

    #[test]
    fn a_line_end_after_the_condition_is_an_empty_body() {
        let toks = lex(b"while (i<3)\n i++\n");
        let mut parser = Parser::new(&toks);
        let Ok(Stmt::While { body, .. }) = parser.statement() else {
            panic!("not a while");
        };
        assert_eq!(*body, Stmt::Empty);
        assert!(matches!(parser.statement(), Ok(Stmt::Expr(_))));
    }

    #[test]
    fn break_and_continue_need_a_separator() {
        let toks = lex(b"break }\n");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Err(ParseError::Syntax { .. })
        ));
        let toks = lex(b"continue\n");
        assert_eq!(Parser::new(&toks).statement(), Ok(Stmt::Continue));
    }

    #[test]
    fn a_syntax_error_inside_a_block_is_an_error_for_the_whole_block() {
        let toks = lex(b"{\n a=1\n b=\n c=1\n}\n");
        assert!(matches!(
            Parser::new(&toks).statement(),
            Err(ParseError::Syntax { .. })
        ));
    }
}
