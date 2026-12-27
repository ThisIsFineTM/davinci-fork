//! Differential runner: runs one davinci script on a reference and a candidate binary, and
//! reports every place their observable behavior differs under the parity rules in AGENTS.md.
//!
//! The reference is the C binary built from `c/`, which is the oracle. Floating-point numbers
//! agree when they match to `Precision::digits()` significant digits. Integers, strings, error
//! text, line structure and exit status must match exactly. Nothing here reads the Rust
//! implementation under test.
//!
//! To port from: none. This is test tooling, not part of the port.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How many significant digits two floating-point values must agree to.
///
/// Text output does not record whether a number was single or double precision, so the caller
/// chooses one precision for the whole run. The default is double.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Precision {
    /// 12 significant digits, the double-precision rule.
    Double,
    /// 5 significant digits, the single-precision rule.
    Single,
}

impl Precision {
    /// The number of significant digits that must agree.
    pub fn digits(self) -> i32 {
        match self {
            Precision::Double => 12,
            Precision::Single => 5,
        }
    }
}

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// The process exited with this code.
    Exited(i32),
    /// The process was killed by this signal.
    Signaled(i32),
    /// The process ran past the timeout and was killed by the runner.
    TimedOut,
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Status::Exited(code) => write!(f, "exited {code}"),
            Status::Signaled(sig) => write!(f, "killed by signal {sig}"),
            Status::TimedOut => write!(f, "timed out"),
        }
    }
}

/// The observable result of running one binary on one script.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub status: Status,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Which output stream a line came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

impl fmt::Display for Stream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stream::Stdout => f.write_str("stdout"),
            Stream::Stderr => f.write_str("stderr"),
        }
    }
}

/// One observed difference between the reference and the candidate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Difference {
    /// The exit status, a signal, or a timeout differs.
    Status {
        reference: Status,
        candidate: Status,
    },
    /// A line of output differs. `line` counts from 1. A side with no such line is `None`.
    Line {
        stream: Stream,
        line: usize,
        reference: Option<String>,
        candidate: Option<String>,
    },
}

/// Compare two runs under the parity rules. An empty result means no difference.
pub fn compare(reference: &Run, candidate: &Run, precision: Precision) -> Vec<Difference> {
    let digits = precision.digits();
    if reference.status == Status::TimedOut || candidate.status == Status::TimedOut {
        // Partial output from a killed run says nothing about parity, so report the timeout only.
        if reference.status != candidate.status || reference.status == Status::TimedOut {
            return vec![Difference::Status {
                reference: reference.status,
                candidate: candidate.status,
            }];
        }
    }
    let mut out = Vec::new();
    if reference.status != candidate.status {
        out.push(Difference::Status {
            reference: reference.status,
            candidate: candidate.status,
        });
    }
    compare_stream(
        Stream::Stdout,
        &reference.stdout,
        &candidate.stdout,
        digits,
        &mut out,
    );
    compare_stream(
        Stream::Stderr,
        &reference.stderr,
        &candidate.stderr,
        digits,
        &mut out,
    );
    out
}

fn compare_stream(stream: Stream, a: &[u8], b: &[u8], digits: i32, out: &mut Vec<Difference>) {
    let lines_a: Vec<&[u8]> = a.split(|&c| c == b'\n').collect();
    let lines_b: Vec<&[u8]> = b.split(|&c| c == b'\n').collect();
    for index in 0..lines_a.len().max(lines_b.len()) {
        let x = lines_a.get(index).copied();
        let y = lines_b.get(index).copied();
        let agree = match (x, y) {
            (Some(x), Some(y)) => lines_agree(x, y, digits),
            _ => false,
        };
        if !agree {
            out.push(Difference::Line {
                stream,
                line: index + 1,
                reference: x.map(lossy),
                candidate: y.map(lossy),
            });
        }
    }
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// One line of text, split into literal text and floating-point numbers.
enum Piece<'a> {
    Text(&'a [u8]),
    Number { text: &'a [u8], value: f64 },
}

/// Two lines agree when they have the same pieces: identical text, and numbers that agree.
fn lines_agree(a: &[u8], b: &[u8], digits: i32) -> bool {
    let pa = pieces(a);
    let pb = pieces(b);
    pa.len() == pb.len()
        && pa.iter().zip(&pb).all(|pair| match pair {
            (Piece::Text(x), Piece::Text(y)) => x == y,
            (Piece::Number { text: x, value: v }, Piece::Number { text: y, value: w }) => {
                x == y || numbers_agree(*v, *w, digits)
            }
            _ => false,
        })
}

/// Split a line into alternating text and floating-point numbers. Integers stay in the text,
/// so they are compared exactly. A float is a number with a decimal point or an exponent.
fn pieces(line: &[u8]) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut text_start = 0;
    let mut i = 0;
    while i < line.len() {
        if starts_number(line, i)
            && let Some(end) = float_end(line, i)
            && let Ok(value) = std::str::from_utf8(&line[i..end])
                .unwrap_or("")
                .parse::<f64>()
        {
            out.push(Piece::Text(&line[text_start..i]));
            out.push(Piece::Number {
                text: &line[i..end],
                value,
            });
            text_start = end;
            i = end;
            continue;
        }
        i += 1;
    }
    out.push(Piece::Text(&line[text_start..]));
    out
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn starts_number(line: &[u8], i: usize) -> bool {
    if i > 0 && is_word(line[i - 1]) {
        return false;
    }
    let at = |k: usize| line.get(k).copied().unwrap_or(0);
    match line[i] {
        b'0'..=b'9' => true,
        b'.' => at(i + 1).is_ascii_digit(),
        b'+' | b'-' => {
            at(i + 1).is_ascii_digit() || (at(i + 1) == b'.' && at(i + 2).is_ascii_digit())
        }
        _ => false,
    }
}

/// The end of a float starting at `start`, or `None` when the text there is not a float.
fn float_end(line: &[u8], start: usize) -> Option<usize> {
    let at = |k: usize| line.get(k).copied();
    let digits_from = |mut k: usize| {
        while at(k).is_some_and(|b| b.is_ascii_digit()) {
            k += 1;
        }
        k
    };
    let mut j = start;
    if matches!(at(j), Some(b'+' | b'-')) {
        j += 1;
    }
    let int_start = j;
    j = digits_from(j);
    let int_len = j - int_start;
    let mut frac_len = 0;
    let mut has_point = false;
    if at(j) == Some(b'.') {
        let frac_end = digits_from(j + 1);
        frac_len = frac_end - (j + 1);
        if int_len + frac_len > 0 {
            has_point = true;
            j = frac_end;
        }
    }
    if int_len + frac_len == 0 {
        return None;
    }
    let mut has_exponent = false;
    if matches!(at(j), Some(b'e' | b'E')) {
        let mut k = j + 1;
        if matches!(at(k), Some(b'+' | b'-')) {
            k += 1;
        }
        let exp_digits_start = k;
        let exp_end = digits_from(k);
        if exp_end > exp_digits_start {
            has_exponent = true;
            j = exp_end;
        }
    }
    (has_point || has_exponent).then_some(j)
}

/// Two floats agree when they match to `digits` significant digits, measured relative to the
/// larger magnitude.
fn numbers_agree(a: f64, b: f64, digits: i32) -> bool {
    if a == b {
        return true;
    }
    if !a.is_finite() || !b.is_finite() {
        return false;
    }
    let scale = a.abs().max(b.abs());
    (a - b).abs() <= scale * 10f64.powi(1 - digits)
}

/// Describe one difference as a single line that names the script.
pub fn describe(script: &str, difference: &Difference) -> String {
    match difference {
        Difference::Status {
            reference,
            candidate,
        } => format!("{script}: exit status: reference {reference}, candidate {candidate}"),
        Difference::Line {
            stream,
            line,
            reference,
            candidate,
        } => format!(
            "{script}: {stream} line {line}: reference {}, candidate {}",
            show_line(reference),
            show_line(candidate),
        ),
    }
}

fn show_line(line: &Option<String>) -> String {
    match line {
        Some(text) => format!("{text:?}"),
        None => "no line".to_string(),
    }
}

static SCRATCH_COUNT: AtomicUsize = AtomicUsize::new(0);

/// A directory for captured output, removed on drop.
struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let n = SCRATCH_COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("davinci-diff-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir)?;
        Ok(Scratch(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Run `binary` on `script` the way the test drivers do: `binary -q -f <script>`, from the
/// script's own directory. Output goes to files, so a killed process cannot leave a reader
/// blocked. A run that outlives `timeout` is killed and reported as `Status::TimedOut`.
///
/// An error means the run could not start: a missing binary or script, or no scratch space.
pub fn run(binary: &Path, script: &Path, timeout: Duration) -> io::Result<Run> {
    let binary = fs::canonicalize(binary)?;
    let script = fs::canonicalize(script)?;
    let dir = script
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "script has no directory"))?;
    let name = script
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "script has no file name"))?;

    let scratch = Scratch::new()?;
    let stdout_path = scratch.0.join("stdout");
    let stderr_path = scratch.0.join("stderr");
    let mut child = Command::new(&binary)
        .current_dir(dir)
        .arg("-q")
        .arg("-f")
        .arg(name)
        .stdin(Stdio::null())
        .stdout(Stdio::from(File::create(&stdout_path)?))
        .stderr(Stdio::from(File::create(&stderr_path)?))
        .spawn()?;

    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status_of(status);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break Status::TimedOut;
        }
        thread::sleep(Duration::from_millis(5));
    };
    Ok(Run {
        status,
        stdout: fs::read(&stdout_path)?,
        stderr: fs::read(&stderr_path)?,
    })
}

#[cfg(unix)]
fn status_of(status: ExitStatus) -> Status {
    use std::os::unix::process::ExitStatusExt;
    match status.code() {
        Some(code) => Status::Exited(code),
        None => Status::Signaled(status.signal().unwrap_or(0)),
    }
}

#[cfg(not(unix))]
fn status_of(status: ExitStatus) -> Status {
    Status::Exited(status.code().unwrap_or(-1))
}
