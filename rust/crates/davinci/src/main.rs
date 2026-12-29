//! The `davinci` command line program.
//!
//! To port from: `c/main.c`. Only `-q` and `-f FILE` are ported, alone or together (`-qf FILE`).
//! `-q` (quick start, no startup file) has nothing to skip yet, so it is accepted and ignored. Other
//! options are reported as not ported. The words after the options are the script's arguments.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufWriter, IsTerminal, Read, Write};
use std::os::unix::ffi::OsStringExt;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use davinci_lang::{Environment, Setup};

fn main() -> ExitCode {
    let options = match Options::read(std::env::args_os().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("davinci: {message}");
            return ExitCode::from(2);
        }
    };
    let refused_option = !options.refused.is_empty();
    for option in &options.refused {
        eprintln!("not ported: option {option}");
    }
    let script = options.script;

    let source = match &script {
        Some(path) => fs::read(path),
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
                script.unwrap_or_default().to_string_lossy()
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

    let temporary = TemporaryDirectory::create();
    let mut env = Environment::default();
    env.put(b"DV_OS", b"linux");
    if let Ok(path) = std::env::current_exe() {
        env.put(b"DV_EXEPATH", &path.into_os_string().into_vec());
    }
    env.put(b"TMPDIR", &temporary.0.clone().into_os_string().into_vec());
    let setup = Setup {
        arguments: options.arguments,
        env,
    };

    // Evaluation recurses along operator chains and nesting, so it runs on a stack sized for the
    // largest input the parser accepts (`davinci_lang::MAX_OPERATORS`). The stack is switched, not
    // taken by a second thread: once a process has one, glibc's malloc locks, and scripts that
    // allocate much run almost twice as slow. If the stack cannot be made, the script runs on this
    // one.
    let mut setup = Some(setup);
    let mut started = false;
    let mut run = || run_script(&source, setup.take().unwrap_or_default());
    // `stacker` panics when the stack is refused. That panic is not reported; the script's are.
    let mut hook = Some(panic::take_hook());
    panic::set_hook(Box::new(|_| {}));
    let status = panic::catch_unwind(AssertUnwindSafe(|| {
        stacker::grow(INTERPRETER_STACK_BYTES, || {
            started = true;
            if let Some(hook) = hook.take() {
                panic::set_hook(hook);
            }
            run()
        })
    }));
    if let Some(hook) = hook {
        panic::set_hook(hook);
    }
    let status = match status {
        Ok(status) => status,
        // The stack was refused before the script ran.
        Err(_) if !started => run(),
        Err(_) => Err(io::Error::other("the interpreter panicked")),
    };
    drop(temporary);
    match status {
        // The OS keeps the low 8 bits of an exit status, as C's `exit` does.
        // A refused option also makes the status nonzero, whatever the script does.
        Ok(_) if refused_option => ExitCode::from(davinci_lang::NOT_PORTED_STATUS as u8),
        Ok(code) => ExitCode::from(code as u8),
        Err(_) => ExitCode::FAILURE,
    }
}

/// The command line, as C's `main` reads it.
#[derive(Default)]
struct Options {
    script: Option<OsString>,
    /// Options that are not ported, as they were written.
    refused: Vec<String>,
    arguments: Vec<Vec<u8>>,
}

impl Options {
    /// Words that start with a `-` are options, up to `--` or the first word that is none. A word of
    /// more than two characters that starts with `--` is an argument. An option word holds one or more
    /// letters, and C ignores the letters it does not know.
    fn read(mut words: impl Iterator<Item = OsString>) -> Result<Self, &'static str> {
        let mut options = Self::default();
        while let Some(word) = words.next() {
            let bytes = word.clone().into_vec();
            if !bytes.starts_with(b"-") || (bytes.len() > 2 && bytes[1] == b'-') {
                options.arguments.push(bytes);
                break;
            }
            if bytes == b"--" {
                break;
            }
            for letter in &bytes[1..] {
                match letter {
                    b'f' => match words.next() {
                        Some(file) => options.script = Some(file),
                        None => return Err("-f needs a file name"),
                    },
                    b'w' | b'l' | b'e' | b'v' | b'i' | b'H' | b'V' | b'h' => {
                        options.refused.push(word.to_string_lossy().into_owned());
                        break;
                    }
                    _ => {}
                }
            }
        }
        options.arguments.extend(words.map(OsString::into_vec));
        Ok(options)
    }
}

/// The run's own directory for temporary files, `$TMPDIR/dv_PID`. As in C, the script finds it as
/// `$TMPDIR`, and it is removed at the end of the run.
struct TemporaryDirectory(PathBuf);

impl TemporaryDirectory {
    fn create() -> Self {
        let parent = std::env::var_os("TMPDIR").unwrap_or_else(|| "/tmp".into());
        let path = Path::new(&parent).join(format!("dv_{}", std::process::id()));
        // C goes on without the directory when it cannot be made.
        let _ = fs::create_dir(&path);
        Self(path)
    }
}

impl Drop for TemporaryDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Runs a script, writing its values and messages to the standard streams. Returns its status.
fn run_script(source: &[u8], setup: Setup) -> io::Result<i32> {
    let mut stdout = io::stdout().lock();
    let mut err = io::stderr().lock();
    // A terminal gets each line as it ends, as C's stdio gives it. Anything else is buffered.
    if stdout.is_terminal() {
        return davinci_lang::run_with(source, setup, &mut stdout, &mut err);
    }
    let mut out = BufWriter::new(stdout);
    let status = davinci_lang::run_with(source, setup, &mut out, &mut err);
    out.flush().and(status)
}

/// Stack for the interpreter. Address space is reserved, not committed, so this costs little.
const INTERPRETER_STACK_BYTES: usize = 256 << 20;
