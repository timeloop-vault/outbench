//! The platform calls on systems other than Windows. `win/mod.rs` has the same interface.

use std::fs::{self, File};
use std::io;
use std::path::Path;
use std::sync::Arc;

use crate::launcher::Launcher;
use crate::log::Log;

/// Refuses all but a regular file. The check and the open are two steps, and the job can swap the
/// file in between.
pub fn open_untrusted(path: &Path) -> io::Result<File> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "not a regular file",
        ));
    }
    File::open(path)
}

/// Read-only files do not stop a delete here.
pub fn clear_readonly(_: &Path) {}

/// There is no named pipe here.
pub fn pipe_launcher(_: &Arc<Log>) -> Option<Arc<dyn Launcher>> {
    None
}
