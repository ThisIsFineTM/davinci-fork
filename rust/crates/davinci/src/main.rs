//! The `davinci` command line program.
//!
//! To port from: `c/main.c`. Only `-q` and `-f FILE` are ported. `-q` (quick start, no startup
//! file) has nothing to skip yet, so it is accepted and ignored. Other options are reported as not
//! ported.

use std::io::{self, BufWriter, IsTerminal, Read, Write};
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
        // As `push_input_file` in `c/ff_source.c`: the file is reported and skipped, standard input
        // is not read, and the run succeeds. C's `DV_SCRIPT_FILES` search is not ported.
        Err(_) if script.is_some() => {
            eprintln!(
                "error: Could not source file: {}",
                script.as_deref().unwrap_or_default()
            );
            if refused_option {
                return ExitCode::from(davinci_lang::NOT_PORTED_STATUS as u8);
            }
            return ExitCode::SUCCESS;
        }
        Err(err) => {
            eprintln!("davinci: cannot read stdin: {err}");
            return ExitCode::FAILURE;
        }
    };

    // Evaluation recurses along operator chains and nesting, so it runs on a thread with a stack
    // sized for the largest input the parser accepts (`davinci_lang::MAX_OPERATORS`). If that thread
    // cannot be made, the script runs on this one.
    let status = std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .stack_size(INTERPRETER_STACK_BYTES)
            .spawn_scoped(scope, || run_script(&source));
        match worker {
            Ok(handle) => handle
                .join()
                .unwrap_or_else(|_| Err(io::Error::other("the interpreter thread panicked"))),
            Err(_) => run_script(&source),
        }
    });
    match status {
        // The OS keeps the low 8 bits of an exit status, as C's `exit` does.
        // A refused option also makes the status nonzero, whatever the script does.
        Ok(_) if refused_option => ExitCode::from(davinci_lang::NOT_PORTED_STATUS as u8),
        Ok(code) => ExitCode::from(code as u8),
        Err(_) => ExitCode::FAILURE,
    }
}

/// Runs a script, writing its values and messages to the standard streams. Returns its status.
fn run_script(source: &[u8]) -> io::Result<i32> {
    let mut stdout = io::stdout().lock();
    let mut err = io::stderr().lock();
    // A terminal gets each line as it ends, as C's stdio gives it. Anything else is buffered.
    if stdout.is_terminal() {
        return davinci_lang::run(source, &mut stdout, &mut err);
    }
    let mut out = BufWriter::new(stdout);
    let status = davinci_lang::run(source, &mut out, &mut err);
    out.flush().and(status)
}

/// Stack for the interpreter thread. Address space is reserved, not committed, so this costs little.
const INTERPRETER_STACK_BYTES: usize = 256 << 20;
