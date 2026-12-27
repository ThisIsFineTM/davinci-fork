//! The `davinci` command line program.
//!
//! To port from: `c/main.c`. Only `-q` and `-f FILE` are ported. `-q` (quick start, no startup
//! file) has nothing to skip yet, so it is accepted and ignored. Other options are reported as not
//! ported.

use std::io::{self, BufWriter, Read, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let mut script: Option<String> = None;
    let mut refused_option = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-q" => {}
            "-f" => match args.next() {
                Some(file) => script = Some(file),
                None => {
                    eprintln!("davinci: -f needs a file name");
                    return ExitCode::from(2);
                }
            },
            other => {
                eprintln!("not ported: option {other}");
                refused_option = true;
            }
        }
    }

    let source = match &script {
        Some(path) => std::fs::read(path),
        None => {
            let mut bytes = Vec::new();
            io::stdin().read_to_end(&mut bytes).map(|_| bytes)
        }
    };
    let source = match source {
        Ok(bytes) => bytes,
        Err(err) => {
            eprintln!(
                "davinci: cannot read {}: {err}",
                script.as_deref().unwrap_or("stdin")
            );
            return ExitCode::FAILURE;
        }
    };

    let stdout = io::stdout();
    let mut out = BufWriter::new(stdout.lock());
    let mut err = io::stderr().lock();
    let status = davinci_lang::run(&source, &mut out, &mut err);
    if out.flush().is_err() {
        return ExitCode::FAILURE;
    }
    match status {
        // The OS keeps the low 8 bits of an exit status, as C's `exit` does.
        // A refused option also makes the status nonzero, whatever the script does.
        Ok(_) if refused_option => ExitCode::from(davinci_lang::NOT_PORTED_STATUS as u8),
        Ok(code) => ExitCode::from(code as u8),
        Err(_) => ExitCode::FAILURE,
    }
}
