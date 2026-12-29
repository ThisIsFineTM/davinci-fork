//! The davinci scripting language: lexer, parser, evaluator.
//!
//! [`run`] is the driver. It is the Rust counterpart of `parse_buffer` and the statement loop in
//! `c/main.c`: each statement is parsed, run and printed before the next one is read, and a
//! statement that fails is skipped while the script carries on.

use std::borrow::Cow;
use std::io::{self, Write};

pub use davinci_funcs::system::Environment;

use crate::eval::{Interp, Quit};
use crate::lexer::Token;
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

/// The script as C reads it. A last line with no newline is given one, so that it runs and lexes as
/// the same line with one does: `process_streams` in `c/main.c` does this for each input (C1). An
/// empty script, or one that already ends in a newline, is returned as it is.
fn with_final_newline(source: &[u8]) -> Cow<'_, [u8]> {
    match source.last() {
        Some(&last) if last != b'\n' => {
            let mut owned = source.to_vec();
            owned.push(b'\n');
            Cow::Owned(owned)
        }
        _ => Cow::Borrowed(source),
    }
}

/// Runs a script. Values and parse errors go to `out`; error messages go to `err`, each as it
/// occurs. Returns the exit status: 0, or the argument of the first `exit(n)` that runs. A failed
/// write to either stream ends the run with that error.
pub fn run(source: &[u8], out: &mut dyn Write, err: &mut dyn Write) -> io::Result<i32> {
    run_with(source, Setup::default(), out, err)
}

/// What a script finds when it starts, besides its text.
#[derive(Debug, Default)]
pub struct Setup {
    /// The words of the command line after its options: `$1`, `$2` and so on at the top level.
    pub arguments: Vec<Vec<u8>>,
    /// Environment variables set on top of those of the process.
    pub env: Environment,
}

/// [`run`], for a script started with `setup`.
pub fn run_with(
    source: &[u8],
    setup: Setup,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> io::Result<i32> {
    let source = with_final_newline(source);
    let toks = lex(&source);
    let mut parser = Parser::new(&toks);
    let mut interp = Interp::streaming(out, err);
    interp.env = setup.env;
    interp.set_arguments(setup.arguments);
    loop {
        match parser.statement() {
            Ok(stmt) => {
                let result = interp.stmt(&stmt);
                interp.check_io()?;
                match result {
                    Ok(Some(value)) => {
                        interp.print_value(&value);
                        interp.check_io()?;
                    }
                    Ok(None) => {}
                    Err(Quit(status)) => return Ok(finish(&interp, status)),
                }
            }
            Err(ParseError::End) => return Ok(finish(&interp, 0)),
            Err(ParseError::Syntax { at }) => {
                let message = syntax_message(&toks, parser.column_start(), at);
                interp.print(format!("{message}\n").as_bytes());
                interp.check_io()?;
                parser.recover(false);
            }
            Err(ParseError::NotPorted(what)) => {
                interp.refused = true;
                interp.message(format!("not ported: {what}"));
                interp.check_io()?;
                parser.recover(true);
            }
        }
    }
}

/// The parse error C's `yyerror` prints for the token at `at`: "***" then the column in spaces, then
/// "^ parse error, line N". The column counts the widths of the tokens from `column_start`.
pub(crate) fn syntax_message(toks: &[Token], column_start: usize, at: usize) -> String {
    let column: usize = toks[column_start..=at].iter().map(|t| t.width).sum();
    format!(
        "***{}^ parse error, line {}",
        " ".repeat(column.max(1)),
        toks[at].line
    )
}

/// The status a run ends with: the script's, unless something was refused.
fn finish(interp: &Interp, status: i32) -> i32 {
    if interp.refused {
        NOT_PORTED_STATUS
    } else {
        status
    }
}

/// Kani proofs of the shipped code. Run with `cargo kani -p davinci-lang`.
#[cfg(kani)]
mod verification {
    use super::with_final_newline;

    /// Every script of up to 8 bytes, with any byte values. The result is the script, plus one
    /// newline when the script is not empty and does not already end in one. A second pass
    /// changes nothing.
    #[kani::proof]
    #[kani::unwind(11)]
    fn final_newline_is_added_once_and_only_when_missing() {
        let len: usize = kani::any();
        kani::assume(len <= 8);
        let buf: [u8; 8] = kani::any();
        let src = &buf[..len];

        let out = with_final_newline(src);
        let out: &[u8] = &out;

        if len == 0 {
            assert!(out.is_empty());
        } else if src[len - 1] == b'\n' {
            assert!(out == src);
        } else {
            assert!(out.len() == len + 1);
            assert!(out[..len] == *src);
            assert!(out[len] == b'\n');
        }
        assert!(with_final_newline(out).as_ref() == out);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Write};
    use std::sync::mpsc;
    use std::time::Duration;

    use super::{run, with_final_newline};

    /// Sends each write down a channel. Its second write fails, so a run that keeps going after a
    /// failed write stops there.
    struct Lines {
        sent: mpsc::Sender<String>,
        writes: usize,
    }

    impl Write for Lines {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.writes += 1;
            if self.writes > 1 {
                return Err(io::Error::other("stderr is closed"));
            }
            let _ = self.sent.send(String::from_utf8_lossy(buf).into_owned());
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Every pass of this loop fails, and the loop never ends. C prints each message as it occurs,
    /// so the first one reaches stderr while the loop still runs. Messages held until the statement
    /// ends never arrive here, and the receive times out. The run is on its own thread so that the
    /// timeout can fail the test.
    #[test]
    fn a_loop_writes_each_message_as_it_occurs() {
        let (sent, first) = mpsc::channel();
        let (done, outcome) = mpsc::channel();
        std::thread::spawn(move || {
            let mut err = Lines { sent, writes: 0 };
            let mut out = Vec::new();
            let result = run(b"i=0\nwhile(i<1) zz+1\n", &mut out, &mut err);
            let _ = done.send(result.is_err());
        });
        let message = first
            .recv_timeout(Duration::from_secs(2))
            .expect("a message is written while the loop runs");
        assert_eq!(message, "error: Variable not found: zz\n");
        let stopped_on_write_error = outcome
            .recv_timeout(Duration::from_secs(10))
            .expect("the run ends after the failed write");
        assert!(stopped_on_write_error);
    }

    /// The same property as the Kani proof, checked on every input of up to 3 bytes drawn from
    /// NUL, `a`, CR and LF. This runs when Kani is not available.
    #[test]
    fn final_newline_on_every_small_input() {
        let alphabet = [0u8, b'a', b'\r', b'\n'];
        for len in 0..=3u32 {
            for code in 0..alphabet.len().pow(len) {
                let src: Vec<u8> = (0..len)
                    .map(|i| alphabet[(code / alphabet.len().pow(i)) % alphabet.len()])
                    .collect();
                let out = with_final_newline(&src);
                let out: &[u8] = &out;
                let expected: Vec<u8> = match src.last() {
                    None => Vec::new(),
                    Some(b'\n') => src.clone(),
                    Some(_) => [src.as_slice(), b"\n"].concat(),
                };
                assert_eq!(out, expected.as_slice(), "input {src:?}");
                assert_eq!(with_final_newline(out).as_ref(), out, "input {src:?}");
            }
        }
    }
}
