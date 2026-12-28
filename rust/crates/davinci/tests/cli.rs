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
    // C: "***" then 5 spaces (pp_count = bytes read up to the bad token), "^ parse error, line 1".
    let path = script("parse-error", "x=1 2\ny=3\ny\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***     ^ parse error, line 1\n3\t\n3\t\n".as_slice()
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn parse_error_line_counts_continuations_like_c() {
    // C: the line is the physical line (1-based) plus one per `\`-newline continuation before the
    // token, so `)` on physical line 2 after one continuation is line 3.
    let path = script("parse-error-continuation", "x=1 \\\n+ )\ny=3\ny\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***         ^ parse error, line 3\n3\t\n3\t\n".as_slice()
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn an_unclosed_brace_is_a_parse_error_and_the_next_line_runs() {
    // C: `{` followed by a name starts a `{ args }` constructor, and a newline before the `}` is a
    // parse error at that newline (line 1, column 12). The error skips the newline, so `b=5` runs.
    let path = script("unclosed-brace", "if (1) {a=1\nb=5\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***            ^ parse error, line 1\n5\t\n".as_slice()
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
fn an_if_without_else_keeps_the_token_after_it() {
    // C: the token after the `if` is read to decide on `else`, and it starts the next statement.
    let path = script("if-lookahead", "if (1) x=1\ny=2\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n2\t\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn an_if_at_end_of_input_runs() {
    // C: the input's end is read as the token after the `if`, so the `if` runs and exits 4.
    let path = script("if-at-eof", "if (1) exit(4)\n");
    let out = davinci(&path);
    assert!(out.stdout.is_empty());
    assert_eq!(out.status.code(), Some(4));
}

#[test]
fn an_if_with_no_newline_at_end_of_input_runs() {
    // C: the last line is ended as if by a newline, then the `if` runs. The else branch too.
    let path = script("if-no-newline-at-eof", "if (1) a=1");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n".as_slice());
    assert_eq!(out.status.code(), Some(0));

    let path = script("if-else-no-newline-at-eof", "if (0) a=1\nelse q=2");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"2\t\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_plain_statement_with_no_newline_at_end_of_input_runs() {
    // C with the newline: `a=1` prints its value. With no newline the same.
    let path = script("plain-no-newline-at-eof", "a=1");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n".as_slice());
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_last_line_with_no_newline_runs_as_with_one() {
    // C: `q` as the last line, with no newline, is evaluated and reports an unknown variable.
    let path = script("last-no-newline", "a=1\nq");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n".as_slice());
    assert_eq!(out.stderr, b"Unable to find variable: q\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_cr_at_the_end_of_input_with_no_newline_is_a_cr_lf_pair() {
    // C: "q\r" with no newline runs as "q\r\n" does, so the CR is not a parse error.
    let path = script("cr-no-newline", "q\r");
    let out = davinci(&path);
    assert_eq!(out.stderr, b"Unable to find variable: q\n".as_slice());
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn exit_as_the_last_line_with_no_newline_exits() {
    // C: `exit(4)` with no newline exits 4, as with one.
    let path = script("exit-no-newline", "exit(4)");
    let out = davinci(&path);
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert_eq!(out.status.code(), Some(4));
}

#[test]
fn an_incomplete_expression_at_end_of_input_reports_a_parse_error() {
    // C: `x=1 +` with no newline reports the parse error that the newline gives, at the caret column
    // C computes (the 9th byte). Same for an `if` whose body is incomplete.
    for (name, text, expected) in [
        (
            "incomplete-expr",
            "x=1 +",
            "***      ^ parse error, line 1\n",
        ),
        (
            "if-incomplete-expr",
            "if (1) a=1 +",
            "***             ^ parse error, line 1\n",
        ),
        (
            "if-open-brace",
            "if (1) {a=1",
            "***            ^ parse error, line 1\n",
        ),
    ] {
        let path = script(name, text);
        let out = davinci(&path);
        assert_eq!(out.stdout, expected.as_bytes(), "{name} stdout");
        assert!(out.stderr.is_empty(), "{name} stderr: {:?}", out.stderr);
        assert_eq!(out.status.code(), Some(0), "{name}");
    }
}

#[test]
fn an_if_with_no_body_at_end_of_input_stays_silent() {
    // C: `if (1)` with nothing after it prints nothing, with or without a newline.
    let path = script("if-no-body", "if (1)");
    let out = davinci(&path);
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_nested_if_at_end_of_input_runs() {
    // C: the inner `if` reads the newline, the outer `if` sees end of input and still runs.
    let path = script("nested-if-at-eof", "if (1) if (1) 7;\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"7\t\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn integer_literals_above_int_are_long() {
    let path = script("long-literal", "exit(4294967300)\n");
    let out = davinci(&path);
    assert_eq!(out.status.code(), Some(4));
}

#[test]
fn a_left_operand_name_is_read_when_the_operation_runs() {
    // C reads `a` after the right operand has run, so the assignment `a=5` inside it is seen: 5-5.
    let path = script("late-name-read", "a=1\nb=a-(a=5)\nb\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n0\t\n0\t\n".as_slice());
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_left_operand_string_is_read_when_the_operation_runs() {
    let path = script("late-string-read", "s=\"x\"\nt=s+(s=\"y\")\nt\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"\"x\"\n\"yy\"\n\"yy\"\n".as_slice());
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn byte_results_saturate_at_zero_and_255() {
    // C: `saturate_byte` clamps the difference to 0..=255, so 0-1 is 0, where a wrap gives 255.
    let path = script("byte-saturates", "x=(1==0)-(1==1)\nx\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"0\t\n0\t\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn int_results_wrap_at_the_int_limit() {
    // C: int arithmetic wraps. Only bytes and shorts saturate.
    let path = script("int-wraps", "x=2147483647\ny=x+1\ny\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"2147483647\t\n-2147483648\t\n-2147483648\t\n".as_slice()
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn an_unset_name_in_if_takes_the_then_branch() {
    // C: `is_zero` on an unset name is false, so the then-branch runs. No message is printed.
    let path = script("unset-if", "if (y) exit(3);\nexit(4);\n");
    let out = davinci(&path);
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(3));
}

#[test]
fn a_failed_right_operand_ends_the_operation_without_a_message_for_the_left() {
    // C: the right operand fails first, so `pp_math` returns before it looks at the unset `y`.
    let path = script("failed-right", "b=y-(1+z)\nb\n");
    let out = davinci(&path);
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert_eq!(
        out.stderr,
        b"error: Variable not found: z\nUnable to find variable: b\n".as_slice()
    );
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn deep_parentheses_are_refused_without_a_crash() {
    // C gives parse errors or nothing at this depth, and the result changes from run to run, so
    // there is no C output to match. The port refuses it: a not-ported status, and no signal.
    let text = format!("x={}1{};\nexit(0)\n", "(".repeat(1500), ")".repeat(1500));
    let out = davinci(&script("deep-parens", &text));
    assert_eq!(out.status.code(), Some(125), "status: {:?}", out.status);
    assert!(
        String::from_utf8_lossy(&out.stderr).contains("not ported"),
        "stderr: {:?}",
        out.stderr
    );
}

#[test]
fn long_sums_do_not_crash() {
    // C runs 10000 terms and segfaults at 15000. The port must end with a status, not a signal.
    let text = format!("x={}1;\nx\n", "1+".repeat(20000));
    let out = davinci(&script("long-sum", &text));
    assert!(
        out.status.code().is_some(),
        "killed by signal: {:?}",
        out.status
    );
}

#[test]
fn a_chain_of_ifs_reads_one_token_past_it_in_all() {
    // C reads the token after an `if` without `else` once, for the whole chain. With eight levels a
    // read per level would drop past `exit(6);` and the statement would be lost.
    let text = format!("{}exit(6);\nexit(7);\n", "if (1) ".repeat(8));
    let out = davinci(&script("if-chain-8", &text));
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert_eq!(out.status.code(), Some(6));
}

#[test]
fn a_chain_of_two_ifs_keeps_the_token_after_it() {
    // C: `if (1) if (1) x=1` reads `y` and keeps it for the next statement.
    let path = script("if-chain-lookahead", "if (1) if (1) x=1\ny=2\ny\n");
    let out = davinci(&path);
    assert_eq!(out.stdout, b"1\t\n2\t\n2\t\n".as_slice());
    assert!(out.stderr.is_empty(), "stderr: {:?}", out.stderr);
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_block_on_one_line_at_top_level_is_a_parse_error() {
    // Ruled 2026-12-27: match C. C reads `{ y=3;` as a struct constructor, so the line is a parse
    // error, printed twice, and `y` is never set. See divergences.md, "Ambiguous behaviors", A.
    let path = script("one-line-block", "if (1) { y=3; }\ny\n");
    let out = davinci(&path);
    assert_eq!(
        out.stdout,
        b"***             ^ parse error, line 1\n***               ^ parse error, line 1\n"
            .as_slice()
    );
    assert_eq!(out.stderr, b"Unable to find variable: y\n".as_slice());
    assert_eq!(out.status.code(), Some(0));
}

#[test]
fn a_missing_script_file_is_reported_and_exits_zero() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-such-script");
    let mut child = Command::new(env!("CARGO_BIN_EXE_davinci"))
        .args(["-q", "-f"])
        .arg(&path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run davinci");
    // C does not read standard input when -f names a file it cannot open.
    std::io::Write::write_all(&mut child.stdin.take().expect("stdin"), b"z=7\nz\n").ok();
    let out = child.wait_with_output().expect("davinci output");
    let expected = format!("error: Could not source file: {}\n", path.display());
    assert_eq!(String::from_utf8_lossy(&out.stderr), expected);
    assert!(out.stdout.is_empty(), "stdout: {:?}", out.stdout);
    assert_eq!(out.status.code(), Some(0));
}
