//! User-defined functions: the `define` statement, its header and body, and the table of defines.
//!
//! To port from: `c/ufunc.c` (`load_function`, `save_ufunc`, `store_ufunc`, `destroy_ufunc`,
//! `locate_ufunc`, `split_define_line_body`), `c/lexer.l` (the `ufunc` state, which takes the text of
//! a define up to the `}` that closes its first `{`).
//!
//! The parser reads a define into a [`Define`] (C reads the saved text into a `UFUNC`). Storing it
//! and printing its messages happen when the statement runs, which is the point where C saves it.
//! Calling it is in `eval/call.rs`.

use std::rc::Rc;

use crate::ast::Stmt;
use crate::lexer::{Tok, Token};

/// The names C dispatches before user functions (`c/ff.c`, `vfunclist`). A user function of one of
/// these names is stored, but a call still goes to the builtin.
pub const BUILTINS: [&str; 267] = [
    "nop",
    "exit",
    "echo",
    "cos",
    "sin",
    "tan",
    "acos",
    "asin",
    "atan",
    "cosd",
    "sind",
    "tand",
    "acosd",
    "asind",
    "atand",
    "sqrt",
    "log10",
    "log",
    "ln",
    "exp",
    "floor",
    "ceil",
    "abs",
    "round",
    "my_round",
    "pow",
    "isnan",
    "isinf",
    "char",
    "byte",
    "short",
    "int",
    "long",
    "float",
    "double",
    "bil",
    "bsq",
    "bip",
    "dim",
    "format",
    "type",
    "org",
    "order",
    "create",
    "clone",
    "cat",
    "translate",
    "struct",
    "add_struct",
    "get_struct",
    "remove_struct",
    "insert_struct",
    "get_struct_key",
    "source",
    "load",
    "read",
    "load_ir",
    "load_frame",
    "load_vis",
    "load_paci",
    "load_specpr",
    "load_vanilla",
    "load_PDS",
    "load_pds",
    "load_isis3",
    "load_ISIS3",
    "write_isis3",
    "write_ISIS3",
    "load_PDS4",
    "load_pds4",
    "load_fits",
    "write_fits",
    "isis",
    "load_raw",
    "ascii",
    "read_ascii",
    "read_text",
    "read_lines",
    "unpack",
    "pack",
    "save",
    "write",
    "export",
    "filetype",
    "ls",
    "list",
    "save_pds",
    "write_pds",
    "load_csv",
    "string",
    "atoi",
    "atol",
    "atof",
    "atod",
    "delim",
    "issubstring",
    "strlen",
    "strstr",
    "grep",
    "basename",
    "dirname",
    "strsub",
    "rtrim",
    "dump",
    "global",
    "delete",
    "equals",
    "length",
    "hasvalue",
    "HasValue",
    "printf",
    "sprintf",
    "fprintf",
    "syscall",
    "shell",
    "system",
    "fsize",
    "pause",
    "eval",
    "putenv",
    "edit",
    "history",
    "h",
    "image_resize",
    "resize",
    "fork",
    "audit",
    "header",
    "killall",
    "version",
    "rand",
    "random",
    "rnoise",
    "gnoise",
    "cluster",
    "ccount",
    "moment",
    "moments",
    "avg",
    "stddev",
    "sum",
    "min",
    "max",
    "sort",
    "unique",
    "minchan",
    "maxchan",
    "maxpos",
    "minpos",
    "valpos",
    "interp",
    "resample",
    "interp2d",
    "flood_fill",
    "gplot",
    "plot",
    "splot",
    "xplot",
    "vplot",
    "display",
    "fit",
    "ipi",
    "bbr",
    "btemp",
    "atan2",
    "vignette",
    "ifill",
    "jfjll",
    "kfill",
    "contour",
    "rotate",
    "basis",
    "mxm",
    "identity",
    "minvert",
    "eigen",
    "covar",
    "corr",
    "scp",
    "pcs",
    "histogram",
    "hstats",
    "rgb2hsv",
    "hsv2rgb",
    "rgb",
    "ramp",
    "sawtooth",
    "grassfile",
    "entropy",
    "dct",
    "fft",
    "ifft",
    "rfft",
    "irfft",
    "rfft2",
    "irfft2",
    "rfft3",
    "irfft3",
    "self_convolve",
    "convolve",
    "convolve2",
    "convolve3",
    "fncc",
    "pnmcut",
    "pnmcrop",
    "popen",
    "pprint",
    "pplot",
    "ptext",
    "pline",
    "pbox",
    "pzoom",
    "projection",
    "xrt3d",
    "load_module",
    "unload_module",
    "list_modules",
    "insmod",
    "rmmod",
    "lsmod",
    "vis_downshift",
    "vis_upshift",
    "write_isis",
    "shade",
    "shade2",
    "fexists",
    "fremove",
    "contains",
    "geom_ghost",
    "deleted",
    "set_deleted",
    "bindct",
    "binidct",
    "rice",
    "unrice",
    "distance_map",
    "slant",
    "unslant",
    "unslant_shear",
    "chdir",
    "copy",
    "fncc_fft2d",
    "fncc_ifft2d",
    "fncc_cmplx_mul",
    "fncc_fft_conv_real",
    "fncc_write_mat",
    "boxfilter",
    "hstretch",
    "sstretch",
    "coreg",
    "coreg2",
    "gconvolve",
    "warp",
    "window",
    "extract",
    "radial_symmetry",
    "radial_symmetry2",
    "radial_symmetry3",
    "local_max",
    "drawshape",
    "write_isis_cub",
    "load_bin5",
    "load_tdb",
    "cinterp",
    "blend",
    "text",
    "pdshead",
];

/// Whether `name` is a C builtin (see [`BUILTINS`]).
pub fn is_builtin(name: &str) -> bool {
    BUILTINS.contains(&name)
}

/// A user function, read from a `define` (C `UFUNC`).
#[derive(Debug, Clone, PartialEq)]
pub struct Define {
    /// The name (C `f->name`).
    pub name: String,
    /// The define's text as tokens, `define` included, for the identical-redefinition check (C
    /// `f->text`). C compares the characters; tokens ignore comments and spacing.
    pub text: Vec<Tok>,
    /// The error that stops the define before anything is stored, as printed (C `load_function`
    /// returns NULL). It is checked before the identical-redefinition check.
    pub name_error: Option<String>,
    /// Messages from reading the header, printed to stderr when the define is stored.
    pub header_messages: Vec<String>,
    /// Messages from parsing the body, printed to stdout when the define is stored.
    pub body_messages: Vec<String>,
    /// The parameters, in order (C `f->args`). Only keywords bind them.
    pub params: Vec<String>,
    /// The fewest positional arguments, or `-1` for none (C `min_args`). `0` when the header has no
    /// argument list, as C's zeroed structure has.
    pub min_args: i64,
    /// The most positional arguments, or `-1` for none (C `max_args`).
    pub max_args: i64,
    /// The body (C `f->tree`): the last statement the body parsed. `None` means a call returns
    /// nothing.
    pub body: Option<Stmt>,
    /// A reason the body cannot run, reported when the function is called (not ported).
    pub body_refused: Option<String>,
    /// A reason this define cannot be stored, reported when it runs (not ported).
    pub refused: Option<String>,
}

/// The result of reading a define's header (C `load_function` up to the body).
#[derive(Debug, Default, PartialEq)]
pub struct Header {
    /// The name, empty when the define has none.
    pub name: String,
    pub name_error: Option<String>,
    pub messages: Vec<String>,
    pub params: Vec<String>,
    pub min_args: i64,
    pub max_args: i64,
    /// Where the body starts, as an index into the tokens given to [`parse_header`]. `None` when
    /// the header ends the define.
    pub body_start: Option<usize>,
}

/// Reads a define's header from the tokens after the `define` keyword, up to and including the `}`
/// that closes the body (C `load_function`). The arguments are words separated by spaces and
/// commas; a trailing number gives the limits, the last one `min_args` and the one before it
/// `max_args` (`min` then `max`). A header error stops the header and gives no body.
pub fn parse_header(toks: &[Token]) -> Header {
    let mut h = Header::default();
    let mut i = skip_newlines(toks, 0);
    let name = match toks.get(i).map(|t| &t.tok) {
        Some(Tok::Ident(word) | Tok::Int(word)) => alnum_prefix(word),
        Some(Tok::Keyword(word)) => alnum_prefix(word),
        Some(Tok::Real(text)) => alnum_prefix(text),
        _ => "",
    };
    h.name = name.to_string();
    if name.is_empty() {
        return h;
    }
    i += 1;
    if !starts_alpha_or_underscore(name) {
        h.name_error = Some(format!(
            "error: Function name must begin with a letter: {name}"
        ));
        return h;
    }
    i = skip_newlines(toks, i);
    if !matches!(toks.get(i).map(|t| &t.tok), Some(Tok::Punct(b'('))) {
        h.messages
            .push(format!("error: loading function {name}, no args."));
        return h;
    }
    // C's `args` scan: letters, digits, underscores, spaces and commas, up to `)`.
    let mut words: Vec<String> = Vec::new();
    let mut j = i + 1;
    let closed = loop {
        match toks.get(j).map(|t| &t.tok) {
            Some(Tok::Punct(b')')) => break true,
            Some(Tok::Ident(word) | Tok::Int(word)) => words.push(word.clone()),
            Some(Tok::Keyword(word)) => words.push((*word).to_string()),
            Some(Tok::Newline | Tok::Punct(b',')) => {}
            _ => break false,
        }
        j += 1;
    };
    if !closed {
        h.messages
            .push(format!("error: function {name}, bad args."));
        return h;
    }
    h.min_args = -1;
    h.max_args = -1;
    if let Some(last) = words.last().filter(|w| is_numeric(w)) {
        h.min_args = atoi(last);
        words.pop();
        if let Some(prev) = words.last().filter(|w| is_numeric(w)) {
            h.max_args = h.min_args;
            h.min_args = atoi(prev);
            words.pop();
        }
    }
    if h.max_args != -1 && h.min_args > h.max_args {
        // C prints this one without the "error:" prefix, and its text ends in a newline of its own.
        h.messages.push("min_args > max_args.\n".to_string());
        h.params = words;
        return h;
    }
    let illegal = words.iter().find(|w| !starts_alpha(w)).cloned();
    h.params = words;
    if let Some(word) = illegal {
        h.messages
            .push(format!("error: Illegal argument name: {word}"));
        return h;
    }
    h.body_start = Some(j + 1);
    h
}

/// The start of `toks` past any line ends (C skips white space before the next token).
fn skip_newlines(toks: &[Token], mut i: usize) -> usize {
    while matches!(toks.get(i).map(|t| &t.tok), Some(Tok::Newline)) {
        i += 1;
    }
    i
}

/// The leading run of letters, digits and underscores (C's name scan).
fn alnum_prefix(text: &str) -> &str {
    let end = text
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(text.len());
    &text[..end]
}

fn starts_alpha(word: &str) -> bool {
    word.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
}

fn starts_alpha_or_underscore(word: &str) -> bool {
    starts_alpha(word) || word.starts_with('_')
}

/// C's `strspn(word, "0123456789")` test: the word starts with a digit.
fn is_numeric(word: &str) -> bool {
    word.as_bytes().first().is_some_and(u8::is_ascii_digit)
}

/// C `atoi` on a word that starts with digits: the leading digits, saturated at the largest value.
fn atoi(word: &str) -> i64 {
    let digits = word
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(word.len());
    word[..digits].parse().unwrap_or(i64::MAX)
}

/// The body tokens with the line breaks C's `split_define_line_body` adds: one after an opening
/// `{` that is followed by text on its line, and one before the closing `}` that shares its line
/// with text. Without them `{ y=3; z=4; }` on one line reads as a constructor. The body is left as
/// it is unless it starts with `{` and ends with `}`. Each line number is one more than the file's,
/// as C reports body errors (its `pp_line` is one ahead).
pub fn split_body(body: &[Token]) -> Vec<Token> {
    let mut out: Vec<Token> = body
        .iter()
        .map(|t| Token {
            line: t.line + 1,
            ..t.clone()
        })
        .collect();
    let last = body.len().wrapping_sub(1);
    let starts_block = matches!(body.first().map(|t| &t.tok), Some(Tok::Punct(b'{')));
    if !starts_block || body.len() < 2 || body[last].tok != Tok::Punct(b'}') {
        return out;
    }
    let do_open = !matches!(body[1].tok, Tok::Newline | Tok::Punct(b'}'));
    let line_start = body[..last]
        .iter()
        .rposition(|t| t.tok == Tok::Newline)
        .map_or(0, |p| p + 1);
    let seg_start = line_start.max(1);
    let do_close = body[seg_start..last].iter().any(|t| t.tok != Tok::Newline);
    if !do_open && !do_close {
        return out;
    }
    out.clear();
    for (k, tok) in body.iter().enumerate() {
        let line = tok.line + 1;
        if do_close && k == last {
            out.push(newline_at(line));
        }
        out.push(Token {
            line,
            ..tok.clone()
        });
        if do_open && k == 0 {
            out.push(newline_at(line));
        }
    }
    out
}

fn newline_at(line: usize) -> Token {
    Token {
        tok: Tok::Newline,
        width: 0,
        line,
    }
}

/// The defines in force, in the order C keeps them. A name is in the table once.
#[derive(Debug, Default)]
pub struct Ufuncs {
    list: Vec<Rc<Define>>,
}

impl Ufuncs {
    /// The define of `name` (C `locate_ufunc`).
    pub fn locate(&self, name: &str) -> Option<Rc<Define>> {
        self.list.iter().find(|f| f.name == name).cloned()
    }

    /// Removes the define of `name` and tells whether there was one (C `destroy_ufunc`). The last
    /// one takes its place, as in C.
    pub fn destroy(&mut self, name: &str) -> bool {
        match self.list.iter().position(|f| f.name == name) {
            Some(i) => {
                self.list.swap_remove(i);
                true
            }
            None => false,
        }
    }

    /// Adds a define (C `store_ufunc`).
    pub fn store(&mut self, define: Rc<Define>) {
        self.list.push(define);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    /// The header of a define, read from the tokens after its `define` keyword.
    fn header(src: &str) -> Header {
        let toks = lex(src.as_bytes());
        parse_header(&toks[1..])
    }

    #[test]
    fn trailing_numbers_are_the_limits() {
        let h = header("define f(a,b,1,3){ x }");
        assert_eq!(h.params, ["a", "b"]);
        assert_eq!((h.min_args, h.max_args), (1, 3));
        assert!(h.messages.is_empty() && h.body_start.is_some());

        let h = header("define f(a,2){ x }");
        assert_eq!(h.params, ["a"]);
        assert_eq!((h.min_args, h.max_args), (2, -1));
    }

    #[test]
    fn header_errors_match_the_c_text_and_give_no_body() {
        let h = header("define f(a,3,1){ x }");
        assert_eq!(h.messages, ["min_args > max_args.\n"]);
        assert_eq!(h.body_start, None);

        let h = header("define f(_a){ x }");
        assert_eq!(h.messages, ["error: Illegal argument name: _a"]);
        assert_eq!(h.body_start, None);

        let h = header("define f a{ x }");
        assert_eq!(h.messages, ["error: loading function f, no args."]);
        assert_eq!((h.min_args, h.max_args), (0, 0));

        let h = header("define f(a-b){ x }");
        assert_eq!(h.messages, ["error: function f, bad args."]);
    }

    #[test]
    fn a_name_that_does_not_start_with_a_letter_is_not_stored() {
        let h = header("define 9(a){ x }");
        assert_eq!(
            h.name_error.as_deref(),
            Some("error: Function name must begin with a letter: 9")
        );
        assert!(header("define (a){ x }").name.is_empty());
    }

    #[test]
    fn a_one_line_block_gets_the_line_breaks_c_adds() {
        let toks = lex(b"{ y=3; z=4; }\n");
        let body = &toks[..toks.len() - 2];
        let split = split_body(body);
        assert_eq!(split[1].tok, Tok::Newline);
        assert_eq!(split[split.len() - 2].tok, Tok::Newline);
        assert_eq!(split[split.len() - 1].tok, Tok::Punct(b'}'));
    }

    #[test]
    fn a_block_already_on_its_lines_and_an_empty_block_are_left_alone() {
        let toks = lex(b"{\n y=3\n}\n");
        let body = &toks[..toks.len() - 1];
        assert_eq!(split_body(body).len(), body.len());

        let toks = lex(b"{}\n");
        let body = &toks[..toks.len() - 2];
        assert_eq!(split_body(body).len(), body.len());
    }

    #[test]
    fn the_table_stores_replaces_and_destroys_by_name() {
        let mut table = Ufuncs::default();
        let define = |name: &str| {
            Rc::new(Define {
                name: name.to_string(),
                text: Vec::new(),
                name_error: None,
                header_messages: Vec::new(),
                body_messages: Vec::new(),
                params: Vec::new(),
                min_args: -1,
                max_args: -1,
                body: None,
                body_refused: None,
                refused: None,
            })
        };
        table.store(define("f"));
        table.store(define("g"));
        assert!(table.locate("f").is_some());
        assert!(table.destroy("f"));
        assert!(table.locate("f").is_none());
        assert!(!table.destroy("f"));
        assert!(table.locate("g").is_some());
    }
}
