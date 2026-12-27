//! The davinci scripting language: lexer, parser, evaluator.
//!
//! [`run`] is the driver. It is the Rust counterpart of `parse_buffer` and the statement loop in
//! `c/main.c`: each statement is parsed, run and printed before the next one is read, and a
//! statement that fails is skipped while the script carries on.

use std::io::{self, Write};

use crate::eval::{Interp, Quit};
use crate::lexer::lex;
use crate::parser::{ParseError, Parser};

pub mod ast;
pub mod eval;
pub mod lexer;
pub mod parser;
pub mod print;
pub mod scope;
pub mod ufunc;

/// Runs a script. Values and parse errors go to `out`; error messages go to `err`.
/// Returns the exit status: 0, or the argument of the first `exit(n)` that runs.
pub fn run(source: &[u8], out: &mut dyn Write, err: &mut dyn Write) -> io::Result<i32> {
    let toks = lex(source);
    let mut parser = Parser::new(&toks);
    let mut interp = Interp::new();
    loop {
        match parser.statement() {
            Ok(stmt) => {
                let result = interp.stmt(&stmt);
                write_messages(&mut interp, err)?;
                match result {
                    Ok(Some(value)) => match print::format_value(&value) {
                        Some(bytes) => out.write_all(&bytes)?,
                        None => writeln!(err, "not ported: printing arrays")?,
                    },
                    Ok(None) => {}
                    Err(Quit(status)) => return Ok(status),
                }
            }
            Err(ParseError::End) => return Ok(0),
            Err(ParseError::Syntax { at }) => {
                // `yyerror`: "***" then the column in spaces, then "^ parse error, line N".
                let column: usize = toks[parser.column_start()..=at]
                    .iter()
                    .map(|t| t.width)
                    .sum();
                writeln!(
                    out,
                    "***{}^ parse error, line {}",
                    " ".repeat(column.max(1)),
                    toks[at].line
                )?;
                parser.recover(false);
            }
            Err(ParseError::NotPorted(what)) => {
                writeln!(err, "not ported: {what}")?;
                parser.recover(true);
            }
        }
    }
}

fn write_messages(interp: &mut Interp, err: &mut dyn Write) -> io::Result<()> {
    for message in interp.messages.drain(..) {
        writeln!(err, "{message}")?;
    }
    Ok(())
}
