//! Expressions: assignment, the binary levels from `concat` down to `mult`, and unary minus.
//!
//! To port from: `c/parser.y` (`expr`, `concat`, `unary_expr`, the operator precedence table).

use super::{ParseError, Parser, Result};
use crate::ast::{BinOp, Expr, Subscript};
use crate::lexer::Tok;

/// The left side of `=`, once it is known to be assignable.
enum Target {
    Name(String),
    Index(String, Vec<Subscript>),
    Where(String, Box<Expr>),
}

impl<'a> Parser<'a> {
    /// `expr: concat | assignment_expr`. Only a plain name may be assigned to.
    pub(super) fn expr(&mut self) -> Result<Expr> {
        self.nested(Self::expr_body)
    }

    fn expr_body(&mut self) -> Result<Expr> {
        let lhs = self.concat()?;
        match self.peek() {
            Tok::Punct(b'=') => {
                // The target is checked before the `=` is consumed, so a bad target is reported at the `=`.
                let target = match lhs {
                    Expr::Name(name) => Target::Name(name),
                    Expr::Index { base, ranges } => Target::Index(self.index_base(*base)?, ranges),
                    Expr::WhereIndex { base, cond } => Target::Where(self.index_base(*base)?, cond),
                    _ => return Err(self.syntax()),
                };
                self.bump();
                let value = Box::new(self.expr()?);
                Ok(match target {
                    Target::Name(name) => Expr::Assign { name, value },
                    Target::Index(name, ranges) => Expr::AssignIndex {
                        name,
                        ranges,
                        value,
                    },
                    Target::Where(name, cond) => Expr::AssignWhere { name, cond, value },
                })
            }
            Tok::Op(op @ ("+=" | "-=" | "*=" | "/=" | "++" | "--")) => {
                let op = *op;
                let Expr::Name(name) = lhs else {
                    return Err(self.assigned_to_non_name(&lhs));
                };
                self.bump();
                let (op, value) = match op {
                    "++" => (BinOp::Add, Expr::Int(1)),
                    "--" => (BinOp::Sub, Expr::Int(1)),
                    _ => {
                        let op = match op {
                            "+=" => BinOp::Add,
                            "-=" => BinOp::Sub,
                            "*=" => BinOp::Mul,
                            _ => BinOp::Div,
                        };
                        (op, self.expr()?)
                    }
                };
                Ok(Expr::Update {
                    name,
                    op,
                    value: Box::new(value),
                })
            }
            _ => Ok(lhs),
        }
    }

    /// The error for a compound assignment whose target is not a plain name. An index is valid C
    /// (`x[1] += 5`) but its compound assignment is not ported; anything else is a syntax error.
    fn assigned_to_non_name(&self, target: &Expr) -> ParseError {
        match target {
            Expr::Index { .. } | Expr::WhereIndex { .. } => {
                ParseError::NotPorted("assignment to an index".into())
            }
            _ => self.syntax(),
        }
    }

    /// The name that an index is taken from. An index of an index (`x[1][2] = 5`) is refused: C
    /// assigns to a copy there and leaves the variable as it was.
    fn index_base(&self, base: Expr) -> Result<String> {
        match base {
            Expr::Name(name) => Ok(name),
            _ => Err(ParseError::NotPorted("assignment to an index".into())),
        }
    }

    /// `concat: logical_OR | concat "//" logical_OR`, left-associative, as `c/parser.y`. It is the
    /// loosest binary level, so `"a"+"b"//"c"` is `("a"+"b")//"c"`.
    pub(super) fn concat(&mut self) -> Result<Expr> {
        let mut lhs = self.logical_or()?;
        while *self.peek() == Tok::Op("//") {
            self.bump();
            let rhs = self.logical_or()?;
            self.count_operator()?;
            lhs = Expr::Concat {
                lhs: Box::new(lhs),
                rhs: Box::new(rhs),
            };
        }
        Ok(lhs)
    }

    /// `logical_OR: logical_AND | logical_OR "||" logical_AND`.
    fn logical_or(&mut self) -> Result<Expr> {
        self.binary(Self::logical_and, &[(Tok::Op("||"), BinOp::Or)])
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

    /// `additive: mult | additive '+' mult | additive '-' mult`. Shifts are not ported, so they stop
    /// here with `NotPorted`.
    fn additive(&mut self) -> Result<Expr> {
        let mut lhs = self.mult()?;
        loop {
            let op = match self.peek() {
                Tok::Punct(b'+') => BinOp::Add,
                Tok::Punct(b'-') => BinOp::Sub,
                Tok::Op("<<" | ">>") => {
                    return Err(ParseError::NotPorted(format!(
                        "operator {}",
                        self.peek_text()
                    )));
                }
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.mult()?;
            self.count_operator()?;
            lhs = binary_node(op, lhs, rhs);
        }
    }

    /// `mult: power | mult '*' power | mult '/' power | mult '%' power`.
    fn mult(&mut self) -> Result<Expr> {
        let mut lhs = self.power()?;
        loop {
            let op = match self.peek() {
                Tok::Punct(b'*') => BinOp::Mul,
                Tok::Punct(b'/') => BinOp::Div,
                Tok::Punct(b'%') => BinOp::Mod,
                _ => return Ok(lhs),
            };
            self.bump();
            let rhs = self.power()?;
            self.count_operator()?;
            lhs = binary_node(op, lhs, rhs);
        }
    }

    /// `power: unary | power '^' unary`, as `c/parser.y`. Left-associative, so `2^3^2` is `(2^3)^2`.
    /// The right operand is a unary expression, so `2^-1` is valid and `-2^2` is `(-2)^2`.
    fn power(&mut self) -> Result<Expr> {
        let mut lhs = self.unary()?;
        while *self.peek() == Tok::Punct(b'^') {
            self.bump();
            let rhs = self.unary()?;
            self.count_operator()?;
            lhs = binary_node(BinOp::Pow, lhs, rhs);
        }
        Ok(lhs)
    }

    /// `unary: postfix | '-' unary`. Runs one level of the grammar, like the other levels.
    pub(super) fn unary(&mut self) -> Result<Expr> {
        self.nested(Self::unary_body)
    }

    fn unary_body(&mut self) -> Result<Expr> {
        if *self.peek() != Tok::Punct(b'-') {
            return self.postfix();
        }
        self.bump();
        let operand = self.unary()?;
        self.count_operator()?;
        Ok(Expr::Neg(Box::new(operand)))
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
}

fn binary_node(op: BinOp, lhs: Expr, rhs: Expr) -> Expr {
    Expr::Binary {
        op,
        lhs: Box::new(lhs),
        rhs: Box::new(rhs),
    }
}

/// Kani proofs of the multiplicative and power levels. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod kani_proofs {
    use crate::ast::{BinOp, Expr};
    use crate::lexer::{Tok, Token};
    use crate::parser::Parser;

    fn token(tok: Tok) -> Token {
        Token {
            tok,
            width: 1,
            line: 1,
        }
    }

    fn two() -> Expr {
        Expr::Int(2)
    }

    /// One of `* / % ^`, as its token and its node.
    fn any_operator() -> (Tok, BinOp) {
        match kani::any::<u8>() % 4 {
            0 => (Tok::Punct(b'*'), BinOp::Mul),
            1 => (Tok::Punct(b'/'), BinOp::Div),
            2 => (Tok::Punct(b'%'), BinOp::Mod),
            _ => (Tok::Punct(b'^'), BinOp::Pow),
        }
    }

    /// The operator at `index` in `* / % ^`, as its token and its node.
    fn operator(index: usize) -> (Tok, BinOp) {
        match index {
            0 => (Tok::Punct(b'*'), BinOp::Mul),
            1 => (Tok::Punct(b'/'), BinOp::Div),
            2 => (Tok::Punct(b'%'), BinOp::Mod),
            _ => (Tok::Punct(b'^'), BinOp::Pow),
        }
    }

    /// `2 op1 2 op2 2` parses as C's grammar gives it. `^` binds tighter than `* / %`, and each
    /// level is left-associative. So `^` then `^` is `(2^2)^2`, `*` then `^` is `2*(2^2)`, and any
    /// other pair is `(2 op1 2) op2 2`. Checked on all sixteen pairs of operators, so no operator
    /// is symbolic.
    #[kani::proof]
    #[kani::unwind(12)]
    fn mult_and_power_follow_c_precedence_and_associativity() {
        for first in 0..4 {
            for second in 0..4 {
                let (t1, op1) = operator(first);
                let (t2, op2) = operator(second);
                let toks = vec![
                    token(Tok::Int("2".to_string())),
                    token(t1),
                    token(Tok::Int("2".to_string())),
                    token(t2),
                    token(Tok::Int("2".to_string())),
                    token(Tok::Eof),
                ];
                let mut parser = Parser::new(&toks);
                let got = parser.mult();
                let expected = if op1 != BinOp::Pow && op2 == BinOp::Pow {
                    Expr::Binary {
                        op: op1,
                        lhs: Box::new(two()),
                        rhs: Box::new(Expr::Binary {
                            op: BinOp::Pow,
                            lhs: Box::new(two()),
                            rhs: Box::new(two()),
                        }),
                    }
                } else {
                    Expr::Binary {
                        op: op2,
                        lhs: Box::new(Expr::Binary {
                            op: op1,
                            lhs: Box::new(two()),
                            rhs: Box::new(two()),
                        }),
                        rhs: Box::new(two()),
                    }
                };
                assert!(got == Ok(expected));
            }
        }
    }

    /// `power` does not take a multiplicative operator: `2 * 2` leaves `*` for the caller.
    #[kani::proof]
    #[kani::unwind(8)]
    fn power_stops_before_a_multiplicative_operator() {
        let toks = vec![
            token(Tok::Int("2".to_string())),
            token(Tok::Punct(b'*')),
            token(Tok::Int("2".to_string())),
            token(Tok::Eof),
        ];
        let mut parser = Parser::new(&toks);
        assert!(parser.power() == Ok(two()));
    }
}
