//! Parity rules applied to captured output. Expectations follow AGENTS.md "Parity rules":
//! floating-point values agree to 12 significant digits (double) or 5 (single); integers,
//! strings, error text and exit status match exactly.

use davinci_diff::{Difference, Precision, Run, Status, Stream, compare, describe};

fn ok(stdout: &str) -> Run {
    Run {
        status: Status::Exited(0),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

fn with_stderr(stderr: &str) -> Run {
    Run {
        status: Status::Exited(0),
        stdout: Vec::new(),
        stderr: stderr.as_bytes().to_vec(),
    }
}

fn diffs(reference: &Run, candidate: &Run, precision: Precision) -> Vec<Difference> {
    compare(reference, candidate, precision)
}

#[test]
fn identical_output_has_no_difference() {
    let run = ok("1\n2\n\"abc\"\n3\n");
    assert!(diffs(&run, &run.clone(), Precision::Double).is_empty());
}

#[test]
fn precision_values_are_12_and_5_significant_digits() {
    assert_eq!(Precision::Double.digits(), 12);
    assert_eq!(Precision::Single.digits(), 5);
}

#[test]
fn double_accepts_a_difference_past_the_12th_digit() {
    // Differs at the 14th significant digit: inside the 12-digit limit.
    let d = diffs(&ok("1.0\n"), &ok("1.00000000000005\n"), Precision::Double);
    assert!(d.is_empty(), "unexpected differences: {d:?}");
}

#[test]
fn double_rejects_a_difference_within_the_12_digits() {
    // Differs at the 11th significant digit: outside the 12-digit limit.
    let d = diffs(&ok("1.0\n"), &ok("1.0000000001\n"), Precision::Double);
    assert_eq!(d.len(), 1, "expected one difference: {d:?}");
    assert!(matches!(&d[0], Difference::Line { line: 1, .. }));
}

#[test]
fn single_accepts_a_difference_past_the_5th_digit() {
    // Differs by 0.4 of a unit in the 5th significant digit: inside the 5-digit limit.
    let d = diffs(&ok("1.0\n"), &ok("1.00004\n"), Precision::Single);
    assert!(d.is_empty(), "unexpected differences: {d:?}");
}

#[test]
fn single_rejects_a_difference_within_the_5_digits() {
    // Differs at the 4th significant digit: outside the 5-digit limit.
    let d = diffs(&ok("1.0\n"), &ok("1.0005\n"), Precision::Single);
    assert_eq!(d.len(), 1, "expected one difference: {d:?}");
}

#[test]
fn the_precision_flag_decides_the_same_pair_both_ways() {
    let reference = ok("1.0\n");
    let candidate = ok("1.00004\n");
    assert!(diffs(&reference, &candidate, Precision::Single).is_empty());
    assert_eq!(diffs(&reference, &candidate, Precision::Double).len(), 1);
}

#[test]
fn integers_must_match_exactly() {
    let d = diffs(&ok("3\n"), &ok("4\n"), Precision::Double);
    assert!(matches!(&d[..], [Difference::Line { line: 1, .. }]));
    // Large integers are not rounded: the last digit still counts.
    let d = diffs(
        &ok("1000000000000001\n"),
        &ok("1000000000000002\n"),
        Precision::Double,
    );
    assert_eq!(d.len(), 1);
}

#[test]
fn leading_nine_uses_half_a_unit_of_the_last_digit() {
    // 9.0 has its 12th digit in the units place: half a unit is 5e-12.
    assert!(diffs(&ok("9.0\n"), &ok("9.000000000004\n"), Precision::Double).is_empty());
    assert_eq!(
        diffs(&ok("9.0\n"), &ok("9.000000000006\n"), Precision::Double).len(),
        1
    );
    assert_eq!(
        diffs(&ok("9.0\n"), &ok("9.00000000009\n"), Precision::Double).len(),
        1
    );
}

#[test]
fn leading_one_uses_half_a_unit_of_the_last_digit() {
    assert!(diffs(&ok("1.0\n"), &ok("1.000000000004\n"), Precision::Double).is_empty());
    assert_eq!(
        diffs(&ok("1.0\n"), &ok("1.000000000006\n"), Precision::Double).len(),
        1
    );
}

#[test]
fn single_leading_nine_and_one_sit_on_either_side_of_the_boundary() {
    assert!(diffs(&ok("9.0\n"), &ok("9.00004\n"), Precision::Single).is_empty());
    assert_eq!(
        diffs(&ok("9.0\n"), &ok("9.00006\n"), Precision::Single).len(),
        1
    );
    assert!(diffs(&ok("1.0\n"), &ok("1.00004\n"), Precision::Single).is_empty());
    assert_eq!(
        diffs(&ok("1.0\n"), &ok("1.00006\n"), Precision::Single).len(),
        1
    );
}

#[test]
fn equal_values_with_different_spelling_are_differences() {
    assert_eq!(
        diffs(&ok("-0.0\n"), &ok("0.0\n"), Precision::Double).len(),
        1
    );
    assert_eq!(
        diffs(&ok("+1.5\n"), &ok("1.5\n"), Precision::Double).len(),
        1
    );
    assert_eq!(
        diffs(&ok("1.50\n"), &ok("1.5\n"), Precision::Double).len(),
        1
    );
}

#[test]
fn overflowing_floats_are_not_tolerant() {
    assert_eq!(
        diffs(&ok("1e400\n"), &ok("2e400\n"), Precision::Double).len(),
        1
    );
    assert!(diffs(&ok("1e400\n"), &ok("1e400\n"), Precision::Double).is_empty());
}

#[test]
fn numbers_inside_double_quotes_compare_exactly() {
    // Inside quotes the text is a string, so the tolerance does not apply.
    assert_eq!(
        diffs(
            &ok("\"1.0\"\n"),
            &ok("\"1.00000000000001\"\n"),
            Precision::Double
        )
        .len(),
        1
    );
    // The same numbers outside quotes agree to 12 digits.
    assert!(diffs(&ok("1.0\n"), &ok("1.00000000000001\n"), Precision::Double).is_empty());
}

#[test]
fn an_escaped_quote_does_not_end_a_string() {
    assert_eq!(
        diffs(
            &ok("\"x\\\"1.0\"\n"),
            &ok("\"x\\\"1.00000000000001\"\n"),
            Precision::Double
        )
        .len(),
        1
    );
}

#[test]
fn a_float_and_an_integer_spelling_are_different() {
    let d = diffs(&ok("1.0\n"), &ok("1\n"), Precision::Double);
    assert_eq!(d.len(), 1);
}

#[test]
fn strings_must_match_exactly() {
    let d = diffs(&ok("\"abc\"\n"), &ok("\"abd\"\n"), Precision::Double);
    assert_eq!(d.len(), 1);
}

#[test]
fn error_text_on_stderr_must_match_exactly() {
    let d = diffs(
        &with_stderr("error: bad index\n"),
        &with_stderr("error: bad index.\n"),
        Precision::Double,
    );
    assert!(matches!(
        &d[..],
        [Difference::Line {
            stream: Stream::Stderr,
            line: 1,
            ..
        }]
    ));
}

#[test]
fn exit_status_is_compared() {
    let reference = Run {
        status: Status::Exited(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let candidate = Run {
        status: Status::Exited(1),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let d = diffs(&reference, &candidate, Precision::Double);
    assert!(matches!(&d[..], [Difference::Status { .. }]));
}

#[test]
fn a_signal_is_a_difference_from_a_clean_exit() {
    let reference = Run {
        status: Status::Exited(0),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let candidate = Run {
        status: Status::Signaled(11),
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    assert_eq!(diffs(&reference, &candidate, Precision::Double).len(), 1);
}

#[test]
fn a_timeout_is_always_reported_even_when_both_sides_time_out() {
    let timed_out = Run {
        status: Status::TimedOut,
        stdout: Vec::new(),
        stderr: Vec::new(),
    };
    let d = diffs(&timed_out, &timed_out.clone(), Precision::Double);
    assert!(matches!(&d[..], [Difference::Status { .. }]));
}

#[test]
fn a_missing_line_is_a_difference() {
    let d = diffs(&ok("1\n2\n3\n"), &ok("1\n2\n"), Precision::Double);
    // Line 3 is "3" on the reference and empty on the candidate; line 4 is the reference's
    // final newline, which the candidate does not have.
    assert!(matches!(
        &d[0],
        Difference::Line { line: 3, reference: Some(r), candidate: Some(c), .. } if r == "3" && c.is_empty()
    ));
}

#[test]
fn a_missing_final_newline_is_a_difference() {
    let d = diffs(&ok("1\n2\n"), &ok("1\n2"), Precision::Double);
    assert!(matches!(
        &d[..],
        [Difference::Line {
            line: 3,
            candidate: None,
            ..
        }]
    ));
}

#[test]
fn describe_names_the_script_and_the_line() {
    let d = diffs(&ok("1\n2\n3\n"), &ok("1\n2\n4\n"), Precision::Double);
    let text = describe("test-assign", &d[0]);
    assert!(text.contains("test-assign"), "{text}");
    assert!(text.contains("stdout line 3"), "{text}");
}
