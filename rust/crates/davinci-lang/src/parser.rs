//! Grammar.
//!
//! To port from: `c/parser.y`.
//!
//! Recursive descent over the tokens of `lexer.rs`, one statement per call. The C parser is fed
//! one token at a time and accepts one statement at a time (`parse_buffer`, `c/main.c`), so the
//! caller evaluates each statement before the next is parsed. Precedence follows `c/parser.y`.
//! Valid C that this port does not run yet is `NotPorted`; anything C would reject is `Syntax`.

use crate::ast::{BinOp, Expr, Stmt};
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
    /// Set when an `if` without `else` has read the token after it, as the enclosing `if` checks.
    read_ahead: bool,
}

impl<'a> Parser<'a> {
    pub fn new(toks: &'a [Token]) -> Self {
        Self {
            toks,
            pos: 0,
            column_start: 0,
            nesting: 0,
            operators: 0,
            read_ahead: false,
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

    fn statement_body(&mut self) -> Result<Stmt> {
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

    /// `{ args }`, a constructor (C `ID_CONSTRUCT`). Building the value is not ported, so a complete
    /// constructor is `NotPorted`. An unclosed one fails at the token that cannot continue it, as C
    /// reports it. `committed` is set once the reading is settled to be a constructor.
    fn constructor(&mut self, committed: &mut bool) -> ParseError {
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

    /// A compound statement `{ statements }`, from its `{`. It runs to the `}`, which is valid C and
    /// not ported, or to the end of input, where C discards it silently.
    fn compound(&mut self) -> ParseError {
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

    fn if_statement(&mut self) -> Result<Stmt> {
        self.bump();
        self.expect(b'(')?;
        let cond = self.expr()?;
        self.expect(b')')?;
        self.read_ahead = false;
        let then = Box::new(self.statement()?);
        // An `if` without `else` in the then-branch has already read the token after it. C reads
        // that token once for the whole chain of `if`s, so this `if` does not read another.
        let then_read_ahead = std::mem::take(&mut self.read_ahead);
        let otherwise = if *self.peek() == Tok::Keyword("else") {
            self.bump();
            Some(Box::new(self.statement()?))
        } else {
            // C reduces an `if` without `else` only when it reads the next token. At the end of
            // input it never runs. Otherwise that token is read and dropped, and the `if` runs.
            if !then_read_ahead && *self.peek() == Tok::Eof {
                return Err(ParseError::End);
            }
            if !then_read_ahead {
                self.bump();
            }
            self.read_ahead = true;
            None
        };
        Ok(Stmt::If {
            cond,
            then,
            otherwise,
        })
    }

    /// `expr: concat | assignment_expr`. Only a plain name may be assigned to.
    fn expr(&mut self) -> Result<Expr> {
        self.nested(Self::expr_body)
    }

    fn expr_body(&mut self) -> Result<Expr> {
        let lhs = self.concat()?;
        match self.peek() {
            Tok::Punct(b'=') => {
                let Expr::Name(name) = lhs else {
                    return Err(self.syntax());
                };
                self.bump();
                let value = Box::new(self.expr()?);
                Ok(Expr::Assign { name, value })
            }
            Tok::Op("+=" | "-=" | "*=" | "/=" | "++" | "--") => {
                Err(ParseError::NotPorted("compound assignment".into()))
            }
            _ => Ok(lhs),
        }
    }

    /// `concat: logical_OR | concat "//" logical_OR`. The concatenation operator is not ported.
    fn concat(&mut self) -> Result<Expr> {
        let expr = self.binary(Self::logical_and, &[(Tok::Op("||"), BinOp::Or)])?;
        if *self.peek() == Tok::Op("//") {
            return Err(ParseError::NotPorted("operator //".into()));
        }
        Ok(expr)
    }

    fn logical_and(&mut self) -> Result<Expr> {
        self.binary(Self::equality, &[(Tok::Op("&&"), BinOp::And)])
    }

    fn equality(&mut self) -> Result<Expr> {
        self.binary(
            Self::relation,
            &[(Tok::Op("=="), BinOp::Eq), (Tok::Op("!="), BinOp::Ne)],
        )
    }

    fn relation(&mut self) -> Result<Expr> {
        self.binary(
            Self::additive,
            &[
                (Tok::Punct(b'<'), BinOp::Lt),
                (Tok::Punct(b'>'), BinOp::Gt),
                (Tok::Op("<="), BinOp::Le),
                (Tok::Op(">="), BinOp::Ge),
            ],
        )
    }

    /// `additive: mult | additive '+' mult | additive '-' mult`. Multiplication, division,
    /// modulus, power and shifts are not ported, so they stop here with `NotPorted`.
    fn additive(&mut self) -> Result<Expr> {
        let mut lhs = self.unary()?;
        loop {
            let op = match self.peek() {
                Tok::Punct(b'+') => BinOp::Add,
                Tok::Punct(b'-') => BinOp::Sub,
                Tok::Punct(b'*' | b'/' | b'%' | b'^') | Tok::Op("<<" | ">>") => {
                    return Err(ParseError::NotPorted(format!(
                        "operator {}",
                        self.peek_text()
                    )));
                }
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.unary()?;
            self.count_operator()?;
            lhs = binary_node(op, lhs, rhs);
        }
    }

    /// Left-associative level: `operand (op operand)*`, where `op` is one of `ops`.
    fn binary(
        &mut self,
        operand: fn(&mut Self) -> Result<Expr>,
        ops: &[(Tok, BinOp)],
    ) -> Result<Expr> {
        let mut lhs = operand(self)?;
        while let Some(&(_, op)) = ops.iter().find(|(tok, _)| tok == self.peek()) {
            self.bump();
            let rhs = operand(self)?;
            self.count_operator()?;
            lhs = binary_node(op, lhs, rhs);
        }
        Ok(lhs)
    }

    fn unary(&mut self) -> Result<Expr> {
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

    /// The spelling of the current token, for "not ported" messages.
    fn peek_text(&self) -> String {
        match self.peek() {
            Tok::Op(op) => (*op).to_string(),
            Tok::Punct(b) => (*b as char).to_string(),
            other => format!("{other:?}"),
        }
    }
}

fn binary_node(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    Expr::Binary {
        op,
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
    }
}
