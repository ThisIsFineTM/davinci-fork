//! Filesystem, sourcing, help and session functions, and the process functions.
//!
//! To port from: `c/ff_filesystem.c`, `c/ff_source.c`, `c/ff_header.c`, `c/ff_pause.c`, `c/ff_meta.c`, `c/ff_version.c`, `c/help.c`, `c/system.c`, `c/ff_extract.c`, `c/ff_loadvan.c`.
//!
//! The process functions are in `c/ff.c`: `ff_system` ([`system`]), `ff_syscall` ([`syscall`], also
//! `shell`) and `ff_putenv` ([`putenv`]). `dv_getline` (`c/ff_ascii.c`) is the line reader of
//! `syscall`.
//!
//! C's `putenv` changes the process environment. `std::env::set_var` is `unsafe` in edition 2024 and
//! the workspace denies `unsafe`, so the variables live in an [`Environment`] that the interpreter
//! owns and hands to each child process. A script sees the same results, since only the children
//! read the environment.

use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command, ExitStatus, Stdio};

use davinci_core::TextArray;

/// Variables set by `putenv`. A name set again keeps its place, as it does in C's environment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Environment {
    vars: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Environment {
    /// The value of `name` as C's `getenv` gives it: a `putenv` value, else the process environment.
    pub fn get(&self, name: &[u8]) -> Option<Vec<u8>> {
        match self.vars.iter().find(|(key, _)| key.as_slice() == name) {
            Some((_, value)) => Some(value.clone()),
            None => std::env::var_os(OsStr::from_bytes(name))
                .map(|value| value.as_os_str().as_bytes().to_vec()),
        }
    }

    /// C `ff_putenv`: `sprintf(buf, "%s=%s", name, val)` then `putenv(strdup(buf))`. The name ends
    /// at the first `=`, so `putenv("A=B", "c")` sets `A` to `B=c`. Each part ends at a NUL byte, as
    /// `%s` does.
    pub fn put(&mut self, name: &[u8], value: &[u8]) {
        let mut entry = c_str(name).to_vec();
        entry.push(b'=');
        entry.extend_from_slice(c_str(value));
        let split = entry.iter().position(|&b| b == b'=').unwrap_or(entry.len());
        let key = entry[..split].to_vec();
        let val = entry.get(split + 1..).unwrap_or_default().to_vec();
        match self.vars.iter_mut().find(|(k, _)| *k == key) {
            Some(slot) => slot.1 = val,
            None => self.vars.push((key, val)),
        }
    }

    /// Adds the variables to a child process. An empty name cannot be passed on, so it is skipped.
    fn apply(&self, command: &mut Command) {
        for (key, val) in &self.vars {
            if !key.is_empty() {
                command.env(OsStr::from_bytes(key), OsStr::from_bytes(val));
            }
        }
    }
}

/// The part of a C string before its first NUL byte.
fn c_str(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|&b| b == 0) {
        Some(end) => &bytes[..end],
        None => bytes,
    }
}

/// `sh -c COMMAND`, as C's `system()` and `popen()` run it, with the variables of `env` added.
fn shell(command: &[u8], env: &Environment) -> Command {
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(OsStr::from_bytes(c_str(command)));
    env.apply(&mut cmd);
    cmd
}

/// The value C's `system()` returns for a finished child: the wait status. An exit gives the status
/// in the high byte, and a signal gives the signal number.
fn wait_status(status: &ExitStatus) -> i32 {
    match status.code() {
        Some(code) => (code & 0xff) << 8,
        None => status.signal().unwrap_or(0),
    }
}

/// C `ff_system`: runs `command` with `sh -c`, inheriting the standard streams, and returns its wait
/// status. A command that cannot start gives -1, as `system()` does.
pub fn system(command: &[u8], env: &Environment) -> i32 {
    match shell(command, env).status() {
        Ok(status) => wait_status(&status),
        Err(_) => -1,
    }
}

/// C `ff_putenv`: stores the variable. C returns NULL, so there is no value.
pub fn putenv(env: &mut Environment, name: &[u8], value: &[u8]) {
    env.put(name, value);
}

/// C `dv_getline` (`c/ff_ascii.c`): one line of `reader`, with the line's end included, or `None`
/// at the end of input or when the line is too long for `max_line`. `len` is the buffer size, which
/// doubles as a line grows.
///
/// Read in the order C reads: `fgets` fills the buffer of `len` bytes, and while the line has no
/// `\n` and no `\r` the next `len - 1` bytes are read after it. A line ends at a `\r` as well,
/// because the check is on the text read so far.
///
/// On an over-long line C prints two lines to stderr and returns -1, which ends the read. The
/// messages are returned in `messages` for the caller to print.
fn dv_getline<R: BufRead>(
    reader: &mut R,
    max_line: i64,
    len: &mut usize,
    messages: &mut Vec<String>,
) -> io::Result<Option<Vec<u8>>> {
    let Some(mut line) = fgets(reader, *len)? else {
        return Ok(None);
    };
    while !line.contains(&b'\n') && !line.contains(&b'\r') {
        let Some(more) = fgets(reader, *len)? else {
            break;
        };
        line.extend_from_slice(&more);
        *len = *len * 2 - 1;
        if i64::try_from(*len).is_ok_and(|len| len > max_line) {
            messages.push(format!("Line is at {max_line}"));
            messages.push("Increase the maxlinecount parameter to read the file".to_string());
            return Ok(None);
        }
    }
    Ok(Some(line))
}

/// C `fgets(buf, size, fp)`: reads at most `size - 1` bytes, and stops after a `\n`. `None` when
/// nothing could be read.
fn fgets<R: BufRead>(reader: &mut R, size: usize) -> io::Result<Option<Vec<u8>>> {
    let mut out = Vec::new();
    while out.len() + 1 < size {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            break;
        }
        let take = avail.len().min(size - 1 - out.len());
        let (used, done) = match avail[..take].iter().position(|&b| b == b'\n') {
            Some(at) => (at + 1, true),
            None => (take, false),
        };
        out.extend_from_slice(&avail[..used]);
        reader.consume(used);
        if done {
            break;
        }
    }
    Ok(if out.is_empty() { None } else { Some(out) })
}

/// C `ff_syscall`: runs `command` with `sh -c` and returns its output as lines, without the
/// newline at the end of each. The standard error stream is inherited. `max_line` is C's
/// `maxlinecount`; a value of 0 or less means 1000000.
///
/// `None` (C NULL) when the command cannot be started or prints nothing. `messages` gets the text
/// C prints to stderr for an over-long line.
pub fn syscall(
    command: &[u8],
    max_line: i64,
    env: &Environment,
    messages: &mut Vec<String>,
) -> Option<TextArray> {
    let max_line = if max_line <= 0 { 1_000_000 } else { max_line };
    let mut cmd = shell(command, env);
    cmd.stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    let mut child: Child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let mut reader = BufReader::new(stdout);

    let mut rows = Vec::new();
    let mut len = 8192;
    while let Ok(Some(raw)) = dv_getline(&mut reader, max_line, &mut len, messages) {
        // C's `strlen` and `strdup` stop at a NUL byte, and the newline is removed only when the
        // line still ends in one.
        let text = c_str(&raw);
        let text = text.strip_suffix(b"\n").unwrap_or(text);
        rows.push(text.to_vec());
    }
    drop(reader);
    // `pclose` waits for the child. Its status is not used.
    let _ = child.wait();
    if rows.is_empty() {
        None
    } else {
        Some(TextArray::new(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_returns_the_wait_status() {
        let env = Environment::default();
        assert_eq!(system(b"exit 3", &env), 768);
        assert_eq!(system(b"exit 300", &env), 44 << 8);
        assert_eq!(system(b"kill -9 $$", &env), 9);
        assert_eq!(system(b"true", &env), 0);
    }

    #[test]
    fn putenv_reaches_the_children() {
        let mut env = Environment::default();
        putenv(&mut env, b"DV_B1_UNIT", b"hello");
        assert_eq!(system(b"[ x$DV_B1_UNIT = xhello ]", &env), 0);
        putenv(&mut env, b"DV_B1_UNIT", b"again");
        assert_eq!(system(b"[ x$DV_B1_UNIT = xagain ]", &env), 0);
    }

    #[test]
    fn putenv_splits_the_name_at_the_first_equals() {
        // C builds "A=B=c" and putenv reads the name as `A`.
        let mut env = Environment::default();
        env.put(b"A=B", b"c");
        assert_eq!(env.vars, vec![(b"A".to_vec(), b"B=c".to_vec())]);
    }

    #[test]
    fn syscall_returns_lines_without_their_newlines() {
        let mut messages = Vec::new();
        let env = Environment::default();
        let out = syscall(b"printf 'a\nb\n'", 0, &env, &mut messages).expect("output");
        assert_eq!(out.rows(), [b"a".to_vec(), b"b".to_vec()]);
        assert!(messages.is_empty());
    }

    #[test]
    fn syscall_without_output_is_none() {
        let mut messages = Vec::new();
        let env = Environment::default();
        assert_eq!(syscall(b"true", 0, &env, &mut messages), None);
    }

    #[test]
    fn fgets_stops_after_a_newline_or_at_the_size() {
        let mut input: &[u8] = b"ab\ncdef";
        assert_eq!(fgets(&mut input, 8).unwrap(), Some(b"ab\n".to_vec()));
        assert_eq!(fgets(&mut input, 3).unwrap(), Some(b"cd".to_vec()));
        assert_eq!(fgets(&mut input, 8).unwrap(), Some(b"ef".to_vec()));
        assert_eq!(fgets(&mut input, 8).unwrap(), None);
    }
}
