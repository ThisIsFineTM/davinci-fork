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

/// Exit status of a run in which something was refused as not ported. It replaces the status the
/// script asked for, so a refused construct never looks like a pass. The run keeps going after a
/// refusal, as C keeps going after an error. Scripts may still call `exit(125)` themselves, so the
/// status alone does not prove a refusal; the stderr messages do.
pub const NOT_PORTED_STATUS: i32 = 125;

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
                        None => {
                            interp.refused = true;
                            writeln!(err, "not ported: printing arrays")?;
                        }
                    },
                    Ok(None) => {}
                    Err(Quit(status)) => return Ok(finish(&interp, status)),
                }
            }
            Err(ParseError::End) => return Ok(finish(&interp, 0)),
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
                interp.refused = true;
                writeln!(err, "not ported: {what}")?;
                parser.recover(true);
            }
        }
    }
}

/// The status a run ends with: the script's, unless something was refused.
fn finish(interp: &Interp, status: i32) -> i32 {
    if interp.refused {
        NOT_PORTED_STATUS
    } else {
        status
    }
}

fn write_messages(interp: &mut Interp, err: &mut dyn Write) -> io::Result<()> {
    for message in interp.messages.drain(..) {
        writeln!(err, "{message}")?;
    }
    Ok(())
}
