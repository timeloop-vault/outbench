//! Removing what should no longer be there: everything from before a start, after a crash or a
//! kill, and the oldest stored bundles.
//!
//! A link or other reparse point is removed itself and never followed. `fs::remove_dir_all` is
//! documented to do the same.

use std::ffi::OsStr;
use std::fs::{self, DirEntry, FileType};
use std::io;
use std::path::Path;
use std::time::SystemTime;

use crate::config::Config;
use crate::log::{Log, clip};
use crate::platform;

/// How many uploaded bundles are kept.
const MAX_BUNDLES: usize = 4;

/// Removes every job folder, screenshot, bundle and unfinished upload. To be called before
/// anything is served.
pub(crate) fn remove_all(config: &Config, log: &Log) {
    each(&config.jobs_root, log, |path, kind| {
        if kind.is_dir() {
            // The job cannot write to the jobs folder, so this walk by path is safe.
            platform::clear_readonly(path);
            report(log, path, fs::remove_dir_all(path));
        } else if kind.is_symlink() {
            report(log, path, remove_link(path));
        }
    });
    each(&config.scratch_root, log, |path, kind| {
        if kind.is_dir() {
            report(log, path, fs::remove_dir_all(path));
        } else if kind.is_symlink() {
            report(log, path, remove_link(path));
        }
    });
    each(&config.shots_dir, log, |path, kind| {
        if !kind.is_dir() {
            report(log, path, remove_link(path));
        }
    });
    each(&config.bundles_dir, log, |path, kind| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if !kind.is_dir() && (name.starts_with(".upload-") || is_bundle(path)) {
            report(log, path, remove_link(path));
        }
    });
}

/// Deletes the oldest bundles until [`MAX_BUNDLES`] are left. `newest` always stays.
pub(crate) fn cap_bundles(dir: &Path, newest: &Path, log: &Log) {
    let mut others = Vec::new();
    each_entry(dir, log, |entry| {
        let path = entry.path();
        if is_bundle(&path) && path != newest {
            let written = entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            others.push((written, path));
        }
    });
    others.sort();
    let extra = others.len().saturating_sub(MAX_BUNDLES - 1);
    for (_, path) in others.into_iter().take(extra) {
        report(log, &path, fs::remove_file(&path));
    }
}

fn is_bundle(path: &Path) -> bool {
    path.extension() == Some(OsStr::new("bundle"))
}

/// Removes a file or a link. Windows wants a link to a folder removed as a folder.
fn remove_link(path: &Path) -> io::Result<()> {
    fs::remove_file(path).or_else(|error| fs::remove_dir(path).map_err(|_| error))
}

fn each_entry(dir: &Path, log: &Log, mut visit: impl FnMut(&DirEntry)) {
    let cannot = |error: io::Error| {
        log.line(format_args!("cannot list {}: {error}", dir.display()));
    };
    match fs::read_dir(dir) {
        Ok(entries) => {
            for entry in entries {
                match entry {
                    Ok(entry) => visit(&entry),
                    Err(error) => cannot(error),
                }
            }
        }
        Err(error) => cannot(error),
    }
}

/// The type is that of the entry itself, not of what it links to.
fn each(dir: &Path, log: &Log, mut visit: impl FnMut(&Path, FileType)) {
    each_entry(dir, log, |entry| {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) => visit(&path, kind),
            Err(error) => report(log, &path, Err(error)),
        }
    });
}

fn report(log: &Log, path: &Path, removed: io::Result<()>) {
    // Names can come from the job.
    let name = clip(&path.display().to_string());
    match removed {
        Ok(()) => log.line(format_args!("removed {name}")),
        Err(error) => log.line(format_args!("cannot remove {name}: {error}")),
    }
}
