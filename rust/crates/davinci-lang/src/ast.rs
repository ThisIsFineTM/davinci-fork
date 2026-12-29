//! Syntax tree.
//!
//! To port from: `c/parser.h` (`_tagnode`, the `ID_*` node types), `c/p.c` (`p_mknod`).
//! The C tree mixes nodes and values. Here statements and expressions are separate types, and
//! literals are plain values until evaluation.

use crate::ufunc::Define;

/// A statement, as one `start` production of `c/parser.y` accepts it.
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    /// A bare separator (`;` or a line end). Nothing to run.
    Empty,
    /// An expression followed by a separator. Its value is printed (C `ID_LINE`).
    Expr(Expr),
    /// `if (cond) then [else otherwise]` (C `ID_IF`, `ID_ELSE`).
    If {
        cond: Expr,
        then: Box<Stmt>,
        otherwise: Option<Box<Stmt>>,
    },
    /// `{ statements }` (C `compound_statement`). Empty statements are left out. The block's value is
    /// the value of its last statement (C keeps only the last value of a statement list).
    Block(Vec<Stmt>),
    /// `while (cond) body` (C `ID_WHILE`). The condition runs before each pass. The loop has no value.
    While { cond: Expr, body: Box<Stmt> },
    /// `for (init; cond; step) body` (C `ID_LIST` of `init` and `ID_WHILE(cond, ID_FOR(body, step))`).
    /// `init` runs once and its value is dropped. A missing `cond` loops until a `break`. The `step`
    /// runs after the body, also after a `continue`, and not after a `break`. The loop has no value.
    For {
        init: Option<Expr>,
        cond: Option<Expr>,
        step: Option<Expr>,
        body: Box<Stmt>,
    },
    /// `break` (C `ID_BREAK`): leaves the innermost loop.
    Break,
    /// `continue` (C `ID_CONT`): goes on with the innermost loop's condition.
    Continue,
    /// `return(expr)` (C `ID_RETURN`): ends the running user function with the value of `expr`, or
    /// with nothing when `expr` has no value.
    Return(Expr),
    /// `define name(args) { ... }` (C `save_ufunc`). Storing it happens when the statement runs.
    Define(Box<Define>),
}

/// What follows a `$` (C `ID_ARGV`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Argument {
    /// `$n`: an argument of the running function. `$0` is their count.
    Number(i32),
    /// `$argc`, `$argv`, or the name of an environment variable.
    Name(String),
}

/// An expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    /// An integer literal (C `ID_IVAL`). It is `int` if it fits, else `long` (`make_sym`).
    Int(i64),
    /// A real literal, kept as written (C `ID_RVAL`). Evaluating it is not ported yet.
    Real(String),
    /// A string literal (C `ID_STRING`).
    Str(Vec<u8>),
    /// A variable (C `ID_ID`).
    Name(String),
    /// `name = value` (C `ID_SET`). The target is always a plain name in this slice.
    Assign { name: String, value: Box<Expr> },
    /// `name OP= value`, `name++` and `name--` (C `ID_INC`, `ID_DEC`, `ID_MULSET`, `ID_DIVSET`). It means
    /// `name = name OP value`; `++` and `--` use the value `1` with `Add` and `Sub`. The op is one of
    /// `Add`, `Sub`, `Mul` and `Div`.
    Update {
        name: String,
        op: BinOp,
        value: Box<Expr>,
    },
    /// `$n`, `$NAME` and `$argv[subscript]` (C `ID_ARGV`). Any name parses with a subscript, and only
    /// `$argv` evaluates with one.
    Argument {
        argument: Argument,
        subscript: Option<Box<Expr>>,
    },
    /// Unary minus (C `ID_UMINUS`).
    Neg(Box<Expr>),
    /// A binary operator (C `ID_OR` ... `ID_SUB`).
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    /// Concatenation `lhs // rhs` (C `ID_CAT`). Not a [`BinOp`]: its operands are read differently, and
    /// a NULL operand gives the other one.
    Concat { lhs: Box<Expr>, rhs: Box<Expr> },
    /// `name(args)` (C `ID_FUNCT`). Only builtins that are ported can run.
    Call { name: String, args: Vec<CallArg> },
    /// `{ args }`: a struct constructor (C `ID_CONSTRUCT`, `create_struct`). Each argument is a field in
    /// order, unnamed or `name=value`. `{ }` has no arguments.
    Construct(Vec<CallArg>),
    /// `base[ranges]` (C `ID_ARRAY`): a subset of a numeric cube, string, text or structure. Assigning to
    /// an index is [`Expr::AssignIndex`].
    Index {
        base: Box<Expr>,
        ranges: Vec<Subscript>,
    },
    /// `base.name` (C `ID_DEREF`): the element `name` of a structure. Reading is ported; assigning to it is
    /// [`Expr::AssignMember`] and [`Expr::UpdateMember`].
    Member { base: Box<Expr>, name: String },
    /// `base.name = value` (C `ID_SET` of `ID_DEREF`). The base is any postfix expression. A base that is
    /// a name, or a member of one, is written in place; any other base is written to a copy, as C does.
    AssignMember {
        base: Box<Expr>,
        name: String,
        value: Box<Expr>,
    },
    /// `base.name OP= value`, `base.name++` and `base.name--` (C `ID_INC`, `ID_DEC`, `ID_MULSET`,
    /// `ID_DIVSET` of `ID_DEREF`). It reads the element, does `OP` as `pp_math` does, and stores the result.
    UpdateMember {
        base: Box<Expr>,
        name: String,
        op: BinOp,
        value: Box<Expr>,
    },
    /// `base[ranges] = value` (C `ID_SET` of `ID_ARRAY`). The base is a name or a member of one
    /// (`s.m[1] = v`), which C writes in place. An index of an index is refused by the parser.
    AssignIndex {
        base: Box<Expr>,
        ranges: Vec<Subscript>,
        value: Box<Expr>,
    },
    /// `base[ranges] OP= value`, `base[ranges]++` and `base[ranges]--` (C `ID_INC` and friends of
    /// `ID_ARRAY`). The base is as for `AssignIndex`. C reads the base and the ranges twice.
    UpdateIndex {
        base: Box<Expr>,
        ranges: Vec<Subscript>,
        op: BinOp,
        value: Box<Expr>,
    },
    /// `base[where(cond)] = value` (C `ID_SET` of `ID_WHERE`). The base is as for `AssignIndex`.
    AssignWhere {
        base: Box<Expr>,
        cond: Box<Expr>,
        value: Box<Expr>,
    },
    /// `base[where cond]` as the left side of `=`, before the parser has seen the `=` (C `ID_WHERE`).
    /// The parser turns it into [`Expr::AssignWhere`] and never leaves one anywhere else.
    WhereIndex { base: Box<Expr>, cond: Box<Expr> },
}

/// One axis of an index, between commas (C `range2`).
#[derive(Debug, Clone, PartialEq)]
pub enum Subscript {
    /// A single expression, `x[e]` (C `ID_RANGE` with the same node on both sides). C evaluates it
    /// twice, once for each bound, so side effects in it happen twice.
    Single(Expr),
    /// `lo:hi`, `lo:`, `:hi` or nothing (C `ID_RANGE`). An absent bound is the default.
    Range { lo: Option<Expr>, hi: Option<Expr> },
    /// `lo:hi:step`, `lo::step`, `::step`, `lo:hi:` and `lo::` (C `ID_RSTEP`). The bounds are as in
    /// [`Subscript::Range`]; the step is absent when there is none.
    Stepped {
        lo: Option<Expr>,
        hi: Option<Expr>,
        step: Option<Expr>,
    },
}

/// One argument of a call: positional, or `name=value` (C `ID_ARG`, with or without `id '='`).
#[derive(Debug, Clone, PartialEq)]
pub struct CallArg {
    /// The keyword, as written. `None` for a positional argument.
    pub name: Option<String>,
    pub value: Expr,
}

/// The binary operators this slice runs. The grammar's others are refused by the parser.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Pow,
}

impl BinOp {
    /// The relational operators, whose result is a `byte` (C `is_relop`, `c/pp_math.c`).
    pub const fn is_relop(self) -> bool {
        matches!(
            self,
            Self::Or | Self::And | Self::Eq | Self::Ne | Self::Lt | Self::Gt | Self::Le | Self::Ge
        )
    }
}
