//! The `davinci` program.
//!
//! To port from: `c/main.c`, `c/init.c`.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("davinci: the Rust rewrite is not implemented yet; use the C build in c/");
    ExitCode::FAILURE
}
