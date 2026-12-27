//! The `davinci-diff` program: runs davinci scripts on a reference and a candidate binary and
//! reports where they differ.
//!
//! Usage: `davinci-diff --reference <BIN> --candidate <BIN> [--single] [--timeout SECS] <SCRIPT>...`
//!
//! Exit status: 0 when every script matches, 1 when any difference is found, 2 on a usage error or
//! when a binary or script cannot be run.
//!
//! To port from: none. This is test tooling, not part of the port.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use davinci_diff::{Precision, compare, describe, run};

const USAGE: &str = "usage: davinci-diff --reference <BIN> --candidate <BIN> [--single] [--timeout SECS] <SCRIPT>...";
const DEFAULT_TIMEOUT_SECS: u64 = 60;

struct Options {
    reference: PathBuf,
    candidate: PathBuf,
    precision: Precision,
    timeout: Duration,
    scripts: Vec<PathBuf>,
}

fn main() -> ExitCode {
    match parse(std::env::args().skip(1)) {
        Ok(options) => check(&options),
        Err(message) => {
            eprintln!("davinci-diff: {message}\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn parse(args: impl Iterator<Item = String>) -> Result<Options, String> {
    let mut reference = None;
    let mut candidate = None;
    let mut precision = Precision::Double;
    let mut timeout = Duration::from_secs(DEFAULT_TIMEOUT_SECS);
    let mut scripts = Vec::new();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--reference" => reference = Some(PathBuf::from(value("--reference", args.next())?)),
            "--candidate" => candidate = Some(PathBuf::from(value("--candidate", args.next())?)),
            "--single" => precision = Precision::Single,
            "--timeout" => {
                let text = value("--timeout", args.next())?;
                let secs: u64 = text.parse().ok().filter(|&s| s > 0).ok_or_else(|| {
                    format!("--timeout needs a positive whole number of seconds, not {text:?}")
                })?;
                timeout = Duration::from_secs(secs);
            }
            flag if flag.starts_with("--") => return Err(format!("unknown option {flag}")),
            _ => scripts.push(PathBuf::from(arg)),
        }
    }
    if scripts.is_empty() {
        return Err("no scripts given".to_string());
    }
    Ok(Options {
        reference: reference.ok_or("--reference is required")?,
        candidate: candidate.ok_or("--candidate is required")?,
        precision,
        timeout,
        scripts,
    })
}

fn value(flag: &str, next: Option<String>) -> Result<String, String> {
    next.ok_or_else(|| format!("{flag} needs a value"))
}

fn check(options: &Options) -> ExitCode {
    let mut with_differences = 0;
    for script in &options.scripts {
        let label = script
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| script.display().to_string());
        let reference = match run(&options.reference, script, options.timeout) {
            Ok(run) => run,
            Err(err) => return cannot_run(&options.reference, err),
        };
        let candidate = match run(&options.candidate, script, options.timeout) {
            Ok(run) => run,
            Err(err) => return cannot_run(&options.candidate, err),
        };
        let differences = compare(&reference, &candidate, options.precision);
        if differences.is_empty() {
            println!("{label}: no differences");
        } else {
            with_differences += 1;
            for difference in &differences {
                println!("{}", describe(&label, difference));
            }
        }
    }
    println!(
        "checked {} script(s), {} with differences",
        options.scripts.len(),
        with_differences
    );
    if with_differences == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}

fn cannot_run(binary: &std::path::Path, err: std::io::Error) -> ExitCode {
    eprintln!("davinci-diff: cannot run {}: {err}", binary.display());
    ExitCode::from(2)
}
