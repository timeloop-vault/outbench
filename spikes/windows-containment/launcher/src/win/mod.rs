//! The Windows parts. All unsafe code of the launcher is in here.

mod account;
mod after_job;
mod caller;
pub mod capture;
mod environment;
mod event;
mod helper;
mod host;
mod job;
mod pipe;
mod process;
mod processes;
pub mod server;
pub mod service;
mod session;

use std::ffi::OsStr;
use std::io;
use std::os::windows::ffi::OsStrExt;

/// A NUL-terminated UTF-16 copy. The callers pass text that holds no NUL.
fn wide(text: &str) -> Vec<u16> {
    OsStr::new(text).encode_wide().chain([0]).collect()
}

/// The error of a failed call, to be taken right after it.
fn last_error() -> io::Error {
    io::Error::last_os_error()
}
