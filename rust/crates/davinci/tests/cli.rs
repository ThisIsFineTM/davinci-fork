//! End-to-end checks of the `davinci` binary.
//!
//! Expected values were observed from the C binary built from `c/` with `c/build.sh`, by running
//! each script as `davinci -q -f <script>`. Nothing here was read from the Rust code.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn davinci(script: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_davinci"))
        .args(["-q", "-f"])
        .arg(script)
        .output()
        .expect("run davinci")
}

/// The acceptance script, shared with the C oracle.
fn test_assign() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../dv_tests/basic/test-assign")
}

/// Writes a script under the test's temporary directory and returns its path.
fn script(name: &str, text: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, text).expect("write script");
    path
}

#[test]
fn test_assign_matches_c() {
    let out = davinci(&test_assign());
    assert_eq!(out.stdout, b"1\t\n2\t\n\"abc\"\n1\t\n2\t\n3\t\n");
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn failing_condition_exits_one() {
    // test-assign with e=d+2, so the condition's e==2 is false and exit(1) runs.
    let path = script(
        "failing-condition",
        "a=1\nb=2\nc=\"abc\"\nd=1;e=d+2;f=g=e+1;\n\
         if (a==1 && b==2 && c==\"abc\" && d==1 && e==2 && f==3 && g==3) exit(0);\nexit(1);\n",
    );
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n2\t\n\"abc\"\n1\t\n3\t\n4\t\n");
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(1));
}

#[test]
fn parse_error_prints_the_c_caret_line_and_carries_on() {
    // C: "***" then 5 spaces (pp_count = bytes read up to the bad token), "^ parse error, line 0".
    let path = script("parse-error", "x=1 2\ny=3\ny\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***     ^ parse error, line 0\n3\t\n3\t\n".as_slice()
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn parse_error_line_counts_continuations_like_c() {
    // C: the line is the newlines before the token plus one per `\`-newline continuation, so `)`
    // on the second physical line after one continuation is line 2.
    let path = script("parse-error-continuation", "x=1 \\\n+ )\ny=3\ny\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***         ^ parse error, line 2\n3\t\n3\t\n".as_slice()
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn an_unclosed_brace_is_a_parse_error_and_the_next_line_runs() {
    // C: `{` followed by a name starts a `{ args }` constructor, and a newline before the `}` is a
    // parse error at that newline (line 0, column 12). The error skips the newline, so `b=5` runs.
    let path = script("unclosed-brace", "if (1) {a=1\nb=5\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***            ^ parse error, line 0\n5\t\n".as_slice()
    );
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn an_unclosed_brace_without_an_assignment_is_a_compound_statement() {
    // C: `{ x` followed by a line end is read as a compound statement, not a constructor, so no
    // parse error is printed. The compound runs to the end of input and is dropped silently.
    let path = script("unclosed-compound", "x=1\n{ x\nb=7\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n".as_slice());
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn constructs_outside_the_slice_are_not_ported() {
    let path = script("not-ported", "for (i=0;i<2;i++) x=i\nx=1\nx\n");
    let out = davinci(&path);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not ported"),
        "stderr: {:?}",
        out.stderr
    );
    assert_eq!(out.stdout, b"1\t\n1\t\n".as_slice());
}

#[test]
fn exit_status_is_the_argument() {
    let path = script("exit-status", "x=1\nexit(7)\nx=2\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n".as_slice());
    assert_eq!(out.status.code(), Some(7));
}

#[test]
fn an_if_without_else_reads_one_more_token_and_drops_it() {
    // C: the token after the `if` is read to decide on `else`, then dropped. Here `y` is dropped,
    // so `=2` is a parse error at column 2 on line 1.
    let path = script("if-lookahead", "if (1) x=1\ny=2\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n***  ^ parse error, line 1\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn an_if_at_end_of_input_never_runs() {
    let path = script("if-at-eof", "if (1) exit(4)\n");
    let out = davinci(&path);
    assert!(out.stdout.is_empty());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn integer_literals_above_int_are_long() {
    let path = script("long-literal", "exit(4294967300)\n");
    let out = davinci(&path);
    assert_eq!(out.status.code(), Some(4));
}
