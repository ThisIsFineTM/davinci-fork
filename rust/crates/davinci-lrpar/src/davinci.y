%start start
%actiontype Node
%token WHILE CONTINUE BREAK RETURN FOR WHERE
%token IF ELSE
%token IVAL RVAL STRING
%token ID
%token DEC_OP INC_OP INCSET_OP DECSET_OP MULSET_OP DIVSET_OP
%token LT_OP GT_OP GE_OP LE_OP EQ_OP NE_OP
%token AND_OP OR_OP CAT_OP LSHIFT_OP RSHIFT_OP
%token QUIT HELP
%token FUNC_DEF
%token NL
%token OTHER
%%
start
    : items                             { $1 }
    ;

items
    :                                   { Node::Items(Vec::new()) }
    | items item                        { append_item($1, $2) }
    ;

item
    : statement                         { Node::Items(vec![Item { pos: $span.start(), end: $span.end(), stmt: st($1) }]) }
    ;

statement
    : expr_stmt                         { $1 }
    | selection_statement               { $1 }
    | jump_statement                    { $1 }
    | compound_statement                { refuse_stmt("compound statement") }
    | iteration_statement               { $1 }
    | command_statement                 { refuse_stmt("help statement") }
    | QUIT                              { refuse_stmt("quit statement") }
    | FUNC_DEF separator                { refuse_stmt("define statement") }
    | FUNC_DEF id '(' args ')' compound_statement
                                        { refuse_stmt("define statement") }
    ;

command_statement
    : help_statement separator          { Node::Sep }
    ;

help_statement
    : HELP                              { Node::Sep }
    | HELP id                           { Node::Sep }
    | HELP string                       { Node::Sep }
    | '?'                               { Node::Sep }
    | '?' id                            { Node::Sep }
    ;

expr_stmt
    : separator                         { Node::Stmt(Ok(Stmt::Empty)) }
    | expr separator                    { Node::Stmt(e($1).map(Stmt::Expr)) }
    ;

compound_statement
    : '{' statement_list '}'            { Node::Sep }
    ;

statement_list
    : statement                         { Node::Sep }
    | statement_list statement          { Node::Sep }
    ;

selection_statement
    : IF '(' expr ')' statement ELSE statement
                                        { Node::Stmt(if_stmt(e($3), st($5), Some(st($7)))) }
    | IF '(' expr ')' statement         { Node::Stmt(if_stmt(e($3), st($5), None)) }
    ;

separator
    : ';'                               { Node::Sep }
    | NL                                { Node::Sep }
    ;

iteration_statement
    : WHILE '(' expr ')' statement      { refuse_stmt("while statement") }
    | FOR '(' expr_stmt expr_stmt expr ')' statement
                                        { refuse_stmt("for statement") }
    | FOR '(' expr_stmt expr_stmt ')' statement
                                        { refuse_stmt("for statement") }
    ;

jump_statement
    : CONTINUE separator                { refuse_stmt("continue statement") }
    | BREAK separator                   { refuse_stmt("break statement") }
    | RETURN expr separator             { refuse_stmt("return statement") }
    ;

args
    :                                   { Node::Args(Ok(Vec::new())) }
    | arg                               { $1 }
    | args ',' arg                      { Node::Args(join_args($1, $3)) }
    ;

arg
    : concat                            { Node::Args(e($1).map(|x| vec![x])) }
    | id '=' expr                       { refuse_args("keyword argument") }
    ;

ranges
    : range2                            { Node::Sep }
    | ranges ',' range2                 { Node::Sep }
    ;

range2
    :                                   { Node::Sep }
    | expr                              { Node::Sep }
    | ':' ':' expr                      { Node::Sep }
    | range                             { Node::Sep }
    | range ':'                         { Node::Sep }
    | range ':' expr                    { Node::Sep }
    ;

range
    : ':' expr                          { Node::Sep }
    | expr ':'                          { Node::Sep }
    | expr ':' expr                     { Node::Sep }
    ;

expr
    : concat                            { $1 }
    | assignment_expr                   { $1 }
    ;

assignment_expr
    : postfix_expr '=' expr             { assign($1, $3) }
    | postfix_expr INC_OP               { refuse_expr("compound assignment") }
    | postfix_expr DEC_OP               { refuse_expr("compound assignment") }
    | postfix_expr INCSET_OP expr       { refuse_expr("compound assignment") }
    | postfix_expr DECSET_OP expr       { refuse_expr("compound assignment") }
    | postfix_expr MULSET_OP expr       { refuse_expr("compound assignment") }
    | postfix_expr DIVSET_OP expr       { refuse_expr("compound assignment") }
    | postfix_expr '[' WHERE expr ']' '=' expr
                                        { refuse_expr("where assignment") }
    ;

concat
    : logical_OR                        { $1 }
    | concat CAT_OP logical_OR          { refuse_expr("operator //") }
    ;

logical_OR
    : logical_AND                       { $1 }
    | logical_OR OR_OP logical_AND      { bin(BinOp::Or, $1, $3) }
    ;

logical_AND
    : equality_expr                     { $1 }
    | logical_AND AND_OP equality_expr  { bin(BinOp::And, $1, $3) }
    ;

equality_expr
    : relation_expr                     { $1 }
    | equality_expr EQ_OP relation_expr { bin(BinOp::Eq, $1, $3) }
    | equality_expr NE_OP relation_expr { bin(BinOp::Ne, $1, $3) }
    ;

relation_expr
    : shift_expr                        { $1 }
    | relation_expr LT_OP additive_expr { bin(BinOp::Lt, $1, $3) }
    | relation_expr GT_OP additive_expr { bin(BinOp::Gt, $1, $3) }
    | relation_expr LE_OP additive_expr { bin(BinOp::Le, $1, $3) }
    | relation_expr GE_OP additive_expr { bin(BinOp::Ge, $1, $3) }
    ;

shift_expr
    : additive_expr                     { $1 }
    | additive_expr LSHIFT_OP mult_expr { refuse_expr("operator <<") }
    | additive_expr RSHIFT_OP mult_expr { refuse_expr("operator >>") }
    ;

additive_expr
    : mult_expr                         { $1 }
    | additive_expr '+' mult_expr       { bin(BinOp::Add, $1, $3) }
    | additive_expr '-' mult_expr       { bin(BinOp::Sub, $1, $3) }
    ;

mult_expr
    : power_expr                        { $1 }
    | mult_expr '*' power_expr          { refuse_expr("operator *") }
    | mult_expr '/' power_expr          { refuse_expr("operator /") }
    | mult_expr '%' power_expr          { refuse_expr("operator %") }
    ;

power_expr
    : unary_expr                        { $1 }
    | power_expr '^' unary_expr         { refuse_expr("operator ^") }
    ;

unary_expr
    : rhs_postfix_expr                  { $1 }
    | '-' unary_expr                    { refuse_expr("unary minus") }
    ;

id
    : ID                                { Node::Ident(match &$1 { Ok(l) | Err(l) => $lexer.span_str(l.span()).to_string() }) }
    ;

ival
    : IVAL                              { int_literal(match &$1 { Ok(l) | Err(l) => $lexer.span_str(l.span()) }) }
    ;

rval
    : RVAL                              { Node::Expr(Ok(Expr::Real(match &$1 { Ok(l) | Err(l) => $lexer.span_str(l.span()).to_string() }))) }
    ;

string
    : STRING                            { Node::Expr(Ok(Expr::Str(match &$1 { Ok(l) | Err(l) => unquote($lexer.span_str(l.span())) }))) }
    ;

primary_expr
    : id                                { name_expr($1) }
    | '(' expr ')'                      { $2 }
    | unknown                           { refuse_expr("unknown character") }
    ;

// A character no rule matches. lrlex reports it as an OTHER token. `unknown` never derives a
// string, so the parser cannot accept OTHER: it is a syntax error, as in C.
unknown
    : unknown OTHER                     { Node::Sep }
    ;

postfix_expr
    : primary_expr                      { $1 }
    | postfix_expr '[' ranges ']'       { refuse_expr("array element") }
    | postfix_expr '.' id               { refuse_expr("member access") }
    | postfix_expr '(' args ')'         { call($1, $3) }
    | '@' id '(' arg ')'                { refuse_expr("parallel call") }
    | '@' '(' arg ')'                   { refuse_expr("parallel call") }
    | postfix_expr '(' '?' ')'          { refuse_expr("help call") }
    | postfix_expr '.' HELP             { refuse_expr("help call") }
    ;

rhs_postfix_expr
    : ival                              { $1 }
    | rval                              { $1 }
    | string                            { $1 }
    | postfix_expr                      { $1 }
    | '$' id                            { refuse_expr("dollar reference") }
    | '$' id '[' expr ']'               { refuse_expr("dollar reference") }
    | '$' ival                          { refuse_expr("dollar reference") }
    | '$' ival '[' expr ']'             { refuse_expr("dollar reference") }
    | '{' args '}'                      { refuse_expr("brace construct") }
    ;

%%

use davinci_lang::ast::{BinOp, CallArg, Expr, Stmt};

/// A parse-tree value. Every rule of the grammar returns one of these.
pub enum Node {
    /// An identifier, before it is known whether it is a variable or a keyword argument.
    Ident(String),
    /// An expression, or the reason it is not ported.
    Expr(Result<Expr, String>),
    /// Call arguments, or the reason they are not ported.
    Args(Result<Vec<Expr>, String>),
    /// A statement, or the reason it is not ported.
    Stmt(Result<Stmt, String>),
    /// The statements of the buffer, in order.
    Items(Vec<Item>),
    /// A separator or other construct with no value.
    Sep,
}

/// One top-level statement, with the byte range it covers.
pub struct Item {
    pub pos: usize,
    pub end: usize,
    pub stmt: Result<Stmt, String>,
}

fn e(n: Node) -> Result<Expr, String> {
    match n {
        Node::Expr(r) => r,
        Node::Ident(name) => Ok(Expr::Name(name)),
        _ => Err("syntax".to_string()),
    }
}

fn st(n: Node) -> Result<Stmt, String> {
    match n {
        Node::Stmt(r) => r,
        _ => Err("syntax".to_string()),
    }
}

fn append_item(items: Node, item: Node) -> Node {
    let mut all = match items {
        Node::Items(v) => v,
        _ => Vec::new(),
    };
    if let Node::Items(more) = item {
        all.extend(more);
    }
    Node::Items(all)
}

fn refuse_stmt(what: &str) -> Node {
    Node::Stmt(Err(what.to_string()))
}

fn refuse_expr(what: &str) -> Node {
    Node::Expr(Err(what.to_string()))
}

fn refuse_args(what: &str) -> Node {
    Node::Args(Err(what.to_string()))
}

fn bin(op: BinOp, lhs: Node, rhs: Node) -> Node {
    Node::Expr(bin_expr(op, e(lhs), e(rhs)))
}

fn bin_expr(
    op: BinOp,
    lhs: Result<Expr, String>,
    rhs: Result<Expr, String>,
) -> Result<Expr, String> {
    Ok(Expr::Binary {
        op,
        lhs: Box::new(lhs?),
        rhs: Box::new(rhs?),
    })
}

fn assign(target: Node, value: Node) -> Node {
    Node::Expr(assign_expr(e(target), e(value)))
}

fn assign_expr(
    target: Result<Expr, String>,
    value: Result<Expr, String>,
) -> Result<Expr, String> {
    match target? {
        Expr::Name(name) => Ok(Expr::Assign {
            name,
            value: Box::new(value?),
        }),
        _ => Err("assignment to a non-name".to_string()),
    }
}

fn call(target: Node, args: Node) -> Node {
    let args = match args {
        Node::Args(r) => r,
        _ => Err("syntax".to_string()),
    };
    Node::Expr(match e(target) {
        Ok(Expr::Name(name)) => args.map(|args| Expr::Call {
            name,
            // This grammar takes positional arguments only, as before `CallArg` (W10).
            args: args
                .into_iter()
                .map(|value| CallArg { name: None, value })
                .collect(),
        }),
        Ok(_) => Err("call of a non-name".to_string()),
        Err(what) => Err(what),
    })
}

fn join_args(list: Node, more: Node) -> Result<Vec<Expr>, String> {
    let mut all = match list {
        Node::Args(r) => r?,
        _ => return Err("syntax".to_string()),
    };
    match more {
        Node::Args(r) => all.extend(r?),
        _ => return Err("syntax".to_string()),
    }
    Ok(all)
}

fn if_stmt(
    cond: Result<Expr, String>,
    then: Result<Stmt, String>,
    otherwise: Option<Result<Stmt, String>>,
) -> Result<Stmt, String> {
    let otherwise = match otherwise {
        Some(r) => Some(Box::new(r?)),
        None => None,
    };
    Ok(Stmt::If {
        cond: cond?,
        then: Box::new(then?),
        otherwise,
    })
}

fn name_expr(n: Node) -> Node {
    match n {
        Node::Ident(name) => Node::Expr(Ok(Expr::Name(name))),
        _ => Node::Expr(Err("syntax".to_string())),
    }
}

fn int_literal(text: &str) -> Node {
    Node::Expr(
        text.parse::<i64>()
            .map(Expr::Int)
            .map_err(|_| "integer literal outside LONG range".to_string()),
    )
}

/// Strips the quotes from a string token and unescapes it the way `davinci_lang`'s lexer does.
fn unquote(token: &str) -> Vec<u8> {
    let bytes = token.as_bytes();
    let inner = bytes.get(1..bytes.len().saturating_sub(1)).unwrap_or(&[]);
    let mut out = Vec::with_capacity(inner.len());
    let mut i = 0;
    while i < inner.len() {
        if inner[i] == b'\\' && i + 1 < inner.len() {
            out.push(match inner[i + 1] {
                b't' => b'\t',
                b'n' => b'\n',
                other => other,
            });
            i += 2;
        } else {
            out.push(inner[i]);
            i += 1;
        }
    }
    out
}
