//! The Windows calls. `other.rs` has the same interface for other systems.
//!
//! `service.rs` in this folder belongs to the binary, not to this module.

mod file;
mod handle;
mod pipe;

use std::sync::Arc;

pub use file::{clear_readonly, open_untrusted};

use crate::launcher::Launcher;
use crate::log::Log;

/// The client of the launcher's pipe. It connects on first use.
// `other.rs` has none to give, so the shared signature needs the `Option`.
#[allow(clippy::unnecessary_wraps)]
pub fn pipe_launcher(log: &Arc<Log>) -> Option<Arc<dyn Launcher>> {
    Some(Arc::new(pipe::PipeLauncher::new(Arc::clone(log))))
}
