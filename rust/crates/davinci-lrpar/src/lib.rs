//! # Experimental: the davinci grammar in lrlex/lrpar
//!
//! **Not used by the `davinci` binary, and not equivalent to C.** The `davinci` binary still uses
//! the hand-written parser in `davinci_lang`. This crate exists to test what a generated parser
//! does with the grammar of `c/parser.y`, and to record where it differs from C.
//!
//! What it does:
//!
//! - `davinci.l` follows `c/lexer.l`: the same keywords and literal forms, `#` and `/* */`
//!   comments, backslash-newline continuation, and `\r\n` as a line end.
//! - `davinci.y` follows `c/parser.y`: the same rules and the same layering of operators. C
//!   declares no precedence, so the layering is in the rules. Bison reports two shift/reduce
//!   conflicts for `c/parser.y`, the dangling `else` and `id =` in an argument list. The same two
//!   exist here, so `build.rs` sets `error_on_conflicts(false)`.
//! - Each rule builds `davinci_lang`'s syntax tree. Constructs the tree cannot express are
//!   refused with `not ported`, as `davinci_lang` refuses them: loops, compound statements,
//!   `define`, help, `quit`, `break`, `continue`, `return`, indexing, member access, `@`, `$`,
//!   `//`, `*`, `/`, `%`, `^`, shifts, unary minus, `++` and `--`, compound assignment, and keyword
//!   arguments.
//! - lrpar parses the whole buffer before anything runs. Syntax errors and statements are then
//!   merged by position. C parses and runs one statement at a time.
//! - A statement that covers a syntax error is dropped, as C drops the statement it failed in.
//!   lrpar repairs errors by inserting and deleting tokens and then runs actions on the inserted
//!   ones, so statements built from repairs are dropped as well.
//! - `unknown` is a rule that never derives a string. It exists so that a character no rule
//!   matches is an `OTHER` token the parser rejects, as C rejects it. A lexer error would make
//!   lrpar return no tree at all.
//! - Input that is not UTF-8 is an `io::Error` (`InvalidData`). C accepts any bytes.
//!
//! ## Known differences from C
//!
//! `tests/probes.rs` runs each probe and checks the output recorded here. Outputs are standard
//! output with the status left out, since every probe exits 0. `⏎` stands for a newline.
//! `\⏎` is a backslash-newline continuation.
//!
//! | Probe | Script | C output | lrpar output | Cause |
//! |---|---|---|---|---|
//! | p02 | `x=(1⏎+2)⏎y=3` | `*** ^ parse error, line 1` / `*** ^ parse error, line 2` / `3` | `*** ^ parse error, line 0` / `3` | 1 |
//! | p04 | `if (1) a=1 +⏎else b=2` | `*** ^ parse error, line 1` / `*** ^ parse error, line 2` | `*** ^ parse error, line 0` | 1 |
//! | p06 | `a=1 \⏎+ )⏎b=5` | `***         ^ parse error, line 3` / `5` | `***   ^ parse error, line 1` / `5` | 2 |
//! | p12 | `c=1 \⏎  \⏎  + )` | `***               ^ parse error, line 5` | `***     ^ parse error, line 2` | 2 |
//! | p21 | `a = 1 #c⏎\⏎\⏎) +` | `1` / `***     ^ parse error, line 6` | `1` / `*** ^ parse error, line 3` | 2 |
//! | p26 | `a = 3 /* x⏎y */ )⏎q=1` | `***                 ^ parse error, line 2` / `1` | `***      ^ parse error, line 1` / `1` | 2 |
//! | p22 | `if (1)⏎ a=5⏎else a=6⏎a` | `5` / `***    ^ parse error, line 3` / `5` | `5` / `***    ^ parse error, line 2` / `5` | 2 |
//! | p24 | `if (1) a=1⏎` | nothing | `1` | 3 |
//! | p27 | `if (1) a=1⏎)⏎q=2` | `1` / `*** ^ parse error, line 2` / `2` | `1` / `*** ^ parse error, line 1` / `2` | 3 |
//! | p28 | `if (1) a=1⏎+ 2⏎q=2` | `1` / `*** ^ parse error, line 2` / `2` | `1` / `*** ^ parse error, line 1` / `2` | 3 |
//! | p30 | `if (0) a=1⏎)⏎q=2` | `*** ^ parse error, line 2` / `2` | `*** ^ parse error, line 1` / `2` | 3 |
//! | p20 | `a=1⏎!ls⏎b=2` | runs `ls` and prints the directory listing | `1` / `*** ^ parse error, line 1` / `2` | 4 |
//!
//! Causes:
//!
//! 1. **Fewer syntax errors.** After a repair lrpar does not report the next error that C reports
//!    (p02, p04).
//! 2. **Line and column.** C numbers the physical line from 1 and adds one for each
//!    backslash-newline continuation before the token, so p06 reports line 3 and p12 line 5. lrpar
//!    counts the newlines before the token, so it numbers from 0 and does not count continuations.
//!    That is the difference in every probe that reports a line (p01, p06, p12, p21, p22, p26, p27,
//!    p28, p30 and the rest). C's caret counts bytes from the last separator, not from the start of
//!    the line, so p26 has a caret at column 17 and p12 at column 15. lrpar uses the source line and
//!    the column from its start.
//! 3. **`if` at end of input.** C runs `if (c) s` only once it has read the token after `s`. At end
//!    of input the statement is dropped (p24). C keeps the token after an `if` now, so the other
//!    `if` probes differ from lrpar only in the line number (cause 2).
//! 4. **Shell lines.** C reads `!` at the start of a line as a shell command. lrlex has no
//!    line-start anchor, and a rule without one would match `!=`. So `!` is an unknown character
//!    here (p20).
//!
//! ## Not covered
//!
//! `define` bodies: C lexes them in a separate state, and here they are ordinary tokens. Error
//! recovery in general: C's `error separator` rule is not reproduced, only the observable
//! statement dropping above.

use std::io::{self, Write};

use davinci_lang::eval::{Interp, Quit};
use davinci_lang::{NOT_PORTED_STATUS, print};
use lrpar::{Lexer, NonStreamingLexer};

lrlex::lrlex_mod!("davinci.l");
lrpar::lrpar_mod!("davinci.y");

/// Runs a script the way `davinci_lang::run` does, with the grammar generated by lrpar.
pub fn run(source: &[u8], out: &mut dyn Write, err: &mut dyn Write) -> io::Result<i32> {
    let text =
        std::str::from_utf8(source).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let lexerdef = davinci_l::lexerdef();
    let lexer = lexerdef.lexer(text);

    // Separator tokens (`;` and line ends) and characters no rule matches. lrpar skips the latter
    // while parsing, so they are collected here as faults of their own.
    let mut separators = Vec::new();
    let mut faults: Vec<Fault> = Vec::new();
    for lexeme in lexer.iter() {
        match lexeme {
            Ok(l) => {
                let span = lrpar::Lexeme::span(&l);
                if matches!(lexer.span_str(span), ";" | "\n" | "\r\n") {
                    separators.push(span.start());
                }
            }
            Err(e) => {
                let at = lrpar::LexError::span(&e).start();
                let width = text
                    .get(at..)
                    .and_then(|t| t.chars().next())
                    .map_or(1, char::len_utf8);
                faults.push(Fault {
                    at,
                    end: at + width,
                    message: true,
                });
            }
        }
    }

    let (tree, errors) = davinci_y::parse(&lexer);
    for error in &errors {
        if let lrpar::LexParseError::ParseError(e) = error {
            let span = lrpar::Lexeme::span(e.lexeme());
            // lrpar reports end of input as an empty lexeme. C drops an unfinished statement
            // there without a message.
            faults.push(Fault {
                at: span.start(),
                end: span.end(),
                message: span.end() > span.start(),
            });
        }
    }

    // C discards the statement it failed in: the tokens from after the previous separator up to
    // the next one. Items that touch that range are dropped, and so are the statements lrpar
    // built out of its repairs.
    let regions: Vec<(usize, usize)> = faults
        .iter()
        .map(|fault| {
            let before = separators
                .iter()
                .rev()
                .find(|&&s| s < fault.at)
                .map_or(0, |s| s + 1);
            let after = separators
                .iter()
                .find(|&&s| s >= fault.at)
                .copied()
                .unwrap_or(text.len());
            (before, after)
        })
        .collect();
    let items = match tree {
        Some(davinci_y::Node::Items(items)) => items,
        _ => Vec::new(),
    };
    let items: Vec<_> = items
        .into_iter()
        .filter(|item| !regions.iter().any(|&(a, b)| item.pos <= b && a < item.end))
        .collect();

    let mut messages: Vec<(usize, usize)> = faults
        .iter()
        .filter(|f| f.message)
        .map(|f| (f.at, f.end))
        .collect();
    messages.sort_unstable();
    let mut items = items.into_iter().peekable();
    let mut messages = messages.into_iter().peekable();
    let mut interp = Interp::new();
    loop {
        let next_message = messages.peek().copied();
        let next_item = items.peek().map(|item| item.pos);
        match (next_message, next_item) {
            (None, None) => break,
            (Some((start, end)), item) if item.is_none_or(|pos| start <= pos) => {
                messages.next();
                writeln!(out, "{}", syntax_message(text, start, end))?;
            }
            _ => {
                let item = items.next().expect("an item is peeked");
                match item.stmt {
                    Ok(stmt) => {
                        let result = interp.stmt(&stmt);
                        for message in interp.messages.drain(..) {
                            writeln!(err, "{message}")?;
                        }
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
                    Err(what) => {
                        interp.refused = true;
                        writeln!(err, "not ported: {what}")?;
                    }
                }
            }
        }
    }
    Ok(finish(&interp, 0))
}

/// A place where the input fails to parse. `message` is false at end of input.
struct Fault {
    at: usize,
    end: usize,
    message: bool,
}

/// The C caret line: `***`, spaces up to the end of the offending token on its line, `^`.
fn syntax_message(text: &str, start: usize, end: usize) -> String {
    let before = text.get(..start).unwrap_or_default();
    let line = before.matches('\n').count();
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = end.saturating_sub(line_start);
    format!("***{}^ parse error, line {line}", " ".repeat(column.max(1)))
}

/// The status a run ends with: the script's, unless something was refused.
fn finish(interp: &Interp, status: i32) -> i32 {
    if interp.refused {
        NOT_PORTED_STATUS
    } else {
        status
    }
}
