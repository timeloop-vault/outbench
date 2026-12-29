//! The calls that read a file for the caller: the job's log and a screenshot.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;

use proto::JobId;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

use super::{EndReason, JobError, Jobs, State};
use crate::launcher::{LauncherError, Shot};
use crate::log::clip;
use crate::platform;

/// What `read_log` returns when the caller names no size.
const DEFAULT_LOG_BYTES: u64 = 64 << 10;
/// The most `read_log` returns.
const MAX_LOG_BYTES: u64 = 1 << 20;
/// The most the log text may take once written as JSON, so that the whole reply stays within
/// 1 MiB, which is what the test client accepts.
const MAX_LOG_JSON_BYTES: usize = (1 << 20) - 1024;
/// The largest screenshot taken over from the shots folder.
const MAX_SHOT_BYTES: u64 = 64 << 20;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogTail {
    pub job_id: JobId,
    /// Untrusted: the job can write what it likes.
    pub log: String,
    /// Whether the start of the file is left out.
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screenshot {
    pub png: Vec<u8>,
    /// Lower-case hex of the SHA-256 of `png`.
    pub sha256: String,
    pub width: u32,
    pub height: u32,
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut hex, byte| {
        // Writing to a String cannot fail.
        let _ = write!(hex, "{byte:02x}");
        hex
    })
}

/// Opens a file that someone else could have put there. Refuses all but a regular file.
///
/// On Windows the decision is made on the open handles, and reparse points are not followed. On
/// other systems the check and the open are two steps.
///
/// # Errors
///
/// When the path is missing, is not a regular file or cannot be opened.
pub fn open_untrusted_log(path: &Path) -> io::Result<File> {
    platform::open_untrusted(path)
}

/// The last `max` bytes, and whether anything before them was left out.
fn tail(path: &Path, max: u64) -> io::Result<(Vec<u8>, bool)> {
    let mut file = open_untrusted_log(path)?;
    let start = file.metadata()?.len().saturating_sub(max);
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take(max).read_to_end(&mut bytes)?;
    Ok((bytes, start > 0))
}

/// Cuts the front off until the text, escaped as JSON, fits `budget`.
fn fit(text: &str, budget: usize) -> &str {
    let mut size = 0;
    for (index, c) in text.char_indices().rev() {
        size += match c {
            '"' | '\\' | '\n' | '\r' | '\t' | '\u{8}' | '\u{c}' => 2,
            '\0'..='\u{1f}' => 6,
            _ => c.len_utf8(),
        };
        if size > budget {
            return &text[index + c.len_utf8()..];
        }
    }
    text
}

/// A file name without any folder part, ending in `.png`.
fn is_shot_name(name: &str) -> bool {
    name.strip_suffix(".png").is_some_and(|stem| {
        !stem.is_empty()
            && name.len() <= 128
            && !name.starts_with('.')
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
    })
}

/// Reads a screenshot and deletes it, whether or not it was accepted.
fn take_shot(path: &Path) -> (io::Result<Vec<u8>>, io::Result<()>) {
    let read = open_untrusted_log(path).and_then(|file| {
        let mut bytes = Vec::new();
        file.take(MAX_SHOT_BYTES + 1).read_to_end(&mut bytes)?;
        Ok(bytes)
    });
    (read, fs::remove_file(path))
}

impl Jobs {
    /// The end of the job's log.
    ///
    /// # Errors
    ///
    /// When no job is running or the log cannot be read.
    pub async fn read_log(&self, max_bytes: Option<u64>) -> Result<LogTail, JobError> {
        let id = {
            let state = self.enter().await;
            match &*state {
                State::Idle => return Err(JobError::NoJob),
                State::Starting(_) => return Err(JobError::Starting),
                State::Ended(_) => return Err(JobError::Ended),
                State::Running(live) => live.head.id.clone(),
            }
        };
        // The job can hold its own log so that this read blocks. The state lock is dropped
        // above, so a blocked read holds up this call only, and never the rest of the service.
        let path = self.config.scratch_root.join(id.as_str()).join("game.log");
        let max = max_bytes.unwrap_or(DEFAULT_LOG_BYTES).min(MAX_LOG_BYTES);
        let read = tokio::task::spawn_blocking(move || tail(&path, max))
            .await
            .map_err(|_| JobError::File("cannot read the log"))?;
        let (bytes, mut truncated) = match read {
            Ok(read) => read,
            // The game has not written yet.
            Err(error) if error.kind() == io::ErrorKind::NotFound => (Vec::new(), false),
            Err(error) => {
                self.log
                    .line(format_args!("job {id}: cannot read the log: {error}"));
                return Err(JobError::File("cannot read the log"));
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let log = fit(&text, MAX_LOG_JSON_BYTES);
        truncated |= log.len() < text.len();
        Ok(LogTail {
            job_id: id,
            log: log.to_owned(),
            truncated,
        })
    }

    /// One picture of the desktop.
    ///
    /// # Errors
    ///
    /// When no job is running, the launcher fails or its file is not acceptable.
    pub async fn screenshot(&self) -> Result<Screenshot, JobError> {
        let mut state = self.enter().await;
        let id = match &*state {
            State::Idle => return Err(JobError::NoJob),
            State::Starting(_) => return Err(JobError::Starting),
            State::Ended(_) => return Err(JobError::Ended),
            State::Running(live) => live.head.id.clone(),
        };
        let shot = {
            let id = id.clone();
            self.launch(move |launcher| launcher.screenshot(&id)).await
        };
        let Shot {
            file_name,
            width,
            height,
        } = match shot {
            Ok(shot) => shot,
            Err(error) => {
                self.log.line(format_args!(
                    "job {id}: screenshot failed: {}",
                    clip(&error.to_string())
                ));
                if matches!(error, LauncherError::Lost(_)) {
                    self.end(&mut state, EndReason::LauncherLost, None).await;
                }
                return Err(error.into());
            }
        };
        if !is_shot_name(&file_name) {
            self.log.line(format_args!(
                "job {id}: refused screenshot name {}",
                clip(&file_name)
            ));
            return Err(JobError::File("the screenshot has a bad file name"));
        }
        let path = self.config.shots_dir.join(&file_name);
        let (read, removed) = tokio::task::spawn_blocking(move || take_shot(&path))
            .await
            .map_err(|_| JobError::File("cannot read the screenshot"))?;
        if let Err(error) = removed {
            self.log.line(format_args!(
                "job {id}: cannot delete a screenshot: {error}"
            ));
        }
        let png = read.map_err(|error| {
            self.log
                .line(format_args!("job {id}: cannot read a screenshot: {error}"));
            JobError::File("cannot read the screenshot")
        })?;
        if png.len() as u64 > MAX_SHOT_BYTES {
            return Err(JobError::File("the screenshot is too large"));
        }
        Ok(Screenshot {
            sha256: hex(&Sha256::digest(&png)),
            png,
            width,
            height,
        })
    }
}
