//! A tiny GDI window game driven by a test script.

// No console window next to the game window.
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

#[cfg(windows)]
mod win;

#[cfg(windows)]
fn main() -> ExitCode {
    use game::session::{EXIT_BAD_INPUT, Session};

    let Some(args) = game::args::parse(std::env::args_os().skip(1)) else {
        eprintln!("usage: sample-game --script <path> --log <path>");
        return ExitCode::from(EXIT_BAD_INPUT);
    };
    match Session::open(&args) {
        Ok(session) => ExitCode::from(win::run(session)),
        Err(code) => ExitCode::from(code),
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("Windows only");
    ExitCode::FAILURE
}
