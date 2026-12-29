//! One line per event in the log file, with a UTC timestamp. The wall clock is used for the
//! timestamp only, never for a decision.
//!
//! Never pass a secret, a header or a request body here. Text from a caller, a bundle or the job
//! goes through [`clip`].

use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

/// The most characters of foreign text in one log field.
const MAX_FOREIGN_CHARS: usize = 200;

pub struct Log(Mutex<File>);

impl Log {
    /// # Errors
    ///
    /// When the file cannot be opened for appending.
    pub fn open(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self(Mutex::new(file)))
    }

    pub fn line(&self, event: fmt::Arguments<'_>) {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        let line = format!("{} {event}\n", utc(seconds));
        let mut file = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        // There is nowhere better to report a log that cannot be written.
        if let Err(error) = file.write_all(line.as_bytes()) {
            eprintln!("ob-service: cannot write the log: {error}");
        }
    }
}

/// Foreign text, cut to a fixed length and escaped, so that it cannot forge a log line.
#[must_use]
pub fn clip(text: &str) -> String {
    let short: String = text.chars().take(MAX_FOREIGN_CHARS).collect();
    format!("{short:?}")
}

/// `YYYY-MM-DDThh:mm:ssZ` for seconds since 1970.
fn utc(seconds: u64) -> String {
    let (days, of_day) = (seconds / 86_400, seconds % 86_400);
    // Howard Hinnant's civil-from-days, for dates from 1970 on. Years start in March here.
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z % 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}
