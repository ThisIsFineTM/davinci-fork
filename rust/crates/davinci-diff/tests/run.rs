//! Running a binary on a script: capture, timeout, and the command-line program.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use davinci_diff::{Status, run};

/// A scratch directory unique to one test, removed when the test starts again.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("davinci-diff-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Write an executable shell script that ignores its arguments, prints `stdout` and `stderr`,
/// and exits with `code`. `body` replaces the default body when given.
fn fake_binary(dir: &Path, name: &str, body: &str) -> PathBuf {
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join(name);
    // A child writes the file. Had this process held it open for writing, a test forking on
    // another thread would inherit that handle, and running the file would fail with "Text file
    // busy" until that fork reached its exec.
    let mut writer = Command::new("sh")
        .args(["-c", "cat > \"$1\"", "sh"])
        .arg(&path)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = writer.stdin.take().unwrap();
    stdin
        .write_all(format!("#!/bin/sh\n{body}\n").as_bytes())
        .unwrap();
    drop(stdin);
    assert!(writer.wait().unwrap().success());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn printing_binary(dir: &Path, name: &str, stdout: &str, stderr: &str, code: i32) -> PathBuf {
    let body = format!(
        "printf '%s' '{}'\nprintf '%s' '{}' >&2\nexit {code}",
        stdout.replace('\'', r"'\''"),
        stderr.replace('\'', r"'\''"),
    );
    fake_binary(dir, name, &body)
}

fn script(dir: &Path) -> PathBuf {
    let path = dir.join("test-assign");
    fs::write(&path, "a=1\nexit(0);\n").unwrap();
    path
}

#[test]
fn run_captures_stdout_stderr_and_exit_status() {
    let dir = scratch("capture");
    let bin = printing_binary(&dir, "davinci", "1\n2\n", "warn\n", 3);
    let result = run(&bin, &script(&dir), Duration::from_secs(10)).unwrap();
    assert_eq!(result.status, Status::Exited(3));
    assert_eq!(result.stdout, b"1\n2\n");
    assert_eq!(result.stderr, b"warn\n");
}

#[test]
fn run_passes_the_script_by_name_from_its_directory() {
    let dir = scratch("argv");
    // Echo the arguments so the test can see how the binary was called.
    let bin = fake_binary(
        &dir,
        "davinci",
        "printf '%s ' \"$@\" \"$(basename \"$PWD\")\"",
    );
    let result = run(&bin, &script(&dir), Duration::from_secs(10)).unwrap();
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.starts_with("-q -f test-assign "), "{text}");
    assert!(
        text.trim_end()
            .ends_with(dir.file_name().unwrap().to_str().unwrap()),
        "{text}"
    );
}

#[test]
fn a_hanging_binary_is_killed_after_the_timeout_and_reported() {
    let dir = scratch("hang");
    let bin = fake_binary(&dir, "davinci", "exec sleep 30");
    let started = Instant::now();
    let result = run(&bin, &script(&dir), Duration::from_secs(1)).unwrap();
    assert_eq!(result.status, Status::TimedOut);
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "took {:?}",
        started.elapsed()
    );
}

/// Whether a process still runs. A zombie has exited, so it does not count.
#[cfg(target_os = "linux")]
fn alive(pid: u32) -> bool {
    match fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => {
            let state = stat
                .rsplit(')')
                .next()
                .unwrap_or("")
                .trim_start()
                .chars()
                .next();
            !matches!(state, Some('Z' | 'X') | None)
        }
        Err(_) => false,
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_timeout_kills_background_grandchildren_too() {
    let dir = scratch("grandchild");
    let bin = fake_binary(
        &dir,
        "davinci",
        "sleep 60 &\necho $! > grandchild.pid\nwait",
    );
    let result = run(&bin, &script(&dir), Duration::from_secs(1)).unwrap();
    assert_eq!(result.status, Status::TimedOut);
    let pid: u32 = fs::read_to_string(dir.join("grandchild.pid"))
        .expect("the binary should have written its grandchild's pid")
        .trim()
        .parse()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        !alive(pid),
        "grandchild {pid} is still running after the timeout"
    );
}

#[test]
fn a_missing_binary_is_an_error_not_a_result() {
    let dir = scratch("missing");
    let result = run(
        &dir.join("no-such-binary"),
        &script(&dir),
        Duration::from_secs(5),
    );
    assert!(result.is_err());
}

fn cli(args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_davinci-diff"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn cli_identical_binaries_exit_zero_with_no_differences() {
    let dir = scratch("cli-same");
    let bin = printing_binary(&dir, "davinci", "1\n2\n", "", 0);
    let s = script(&dir);
    let (code, stdout, stderr) = cli(&[
        "--reference",
        bin.to_str().unwrap(),
        "--candidate",
        bin.to_str().unwrap(),
        s.to_str().unwrap(),
    ]);
    assert_eq!(code, 0, "stdout: {stdout}\nstderr: {stderr}");
    assert!(stdout.contains("no differences"), "{stdout}");
}

#[test]
fn cli_different_binaries_exit_one_and_name_script_and_line() {
    let dir = scratch("cli-diff");
    let c = printing_binary(&dir, "c", "1\n2\n3\n", "", 0);
    let rust = printing_binary(&dir, "rust", "", "not ported\n", 1);
    let s = script(&dir);
    let (code, stdout, _) = cli(&[
        "--reference",
        c.to_str().unwrap(),
        "--candidate",
        rust.to_str().unwrap(),
        s.to_str().unwrap(),
    ]);
    assert_eq!(code, 1, "{stdout}");
    assert!(stdout.contains("test-assign"), "{stdout}");
    assert!(stdout.contains("stdout line 1"), "{stdout}");
    assert!(stdout.contains("exit status"), "{stdout}");
}

#[test]
fn cli_single_flag_uses_five_digits() {
    let dir = scratch("cli-single");
    let c = printing_binary(&dir, "c", "1.00004\n", "", 0);
    let rust = printing_binary(&dir, "rust", "1.0\n", "", 0);
    let s = script(&dir);
    let args = |extra: &[&'static str]| {
        let mut v = vec![
            "--reference",
            c.to_str().unwrap(),
            "--candidate",
            rust.to_str().unwrap(),
        ];
        v.extend_from_slice(extra);
        v.push(s.to_str().unwrap());
        v.into_iter().map(String::from).collect::<Vec<_>>()
    };
    let owned = args(&["--single"]);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    assert_eq!(cli(&refs).0, 0);
    let owned = args(&[]);
    let refs: Vec<&str> = owned.iter().map(String::as_str).collect();
    assert_eq!(cli(&refs).0, 1);
}

#[test]
fn cli_usage_errors_exit_two() {
    let (code, _, stderr) = cli(&[]);
    assert_eq!(code, 2);
    assert!(stderr.contains("usage"), "{stderr}");
}
