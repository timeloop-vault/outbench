//! One line per event, with a UTC timestamp.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

/// The most characters of an untrusted text that reach the log.
const MAX_UNTRUSTED: usize = 200;

pub struct Log {
    out: Mutex<Box<dyn Write + Send>>,
}

impl Log {
    /// Appends to the file, creating it when missing.
    ///
    /// # Errors
    ///
    /// When the file cannot be opened.
    pub fn append(path: &Path) -> io::Result<Self> {
        let file = OpenOptions::new().append(true).create(true).open(path)?;
        Ok(Self::to(Box::new(file)))
    }

    #[must_use]
    pub fn to(out: Box<dyn Write + Send>) -> Self {
        Self {
            out: Mutex::new(out),
        }
    }

    #[must_use]
    pub fn discard() -> Self {
        Self::to(Box::new(io::sink()))
    }

    /// Writes one event. `event` holds no untrusted text unless it went through [`untrusted`].
    pub fn line(&self, event: &str) {
        let since_epoch = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let line = format!("{} {event}\n", utc(since_epoch));
        // A log that cannot be written must not stop the launcher, so failures are dropped.
        if let Ok(mut out) = self.out.lock() {
            let _ = out.write_all(line.as_bytes()).and_then(|()| out.flush());
        }
    }
}

/// Escapes and truncates text from the pipe or another account, so it cannot forge log lines.
#[must_use]
pub fn untrusted(text: &str) -> String {
    // Cut before escaping to bound the work, and again since escaping makes text longer.
    let head: String = text.chars().take(MAX_UNTRUSTED).collect();
    format!("{head:?}").chars().take(MAX_UNTRUSTED).collect()
}

/// Seconds since 1970 as `YYYY-MM-DDThh:mm:ssZ`, by Howard Hinnant's `civil_from_days`.
fn utc(seconds: u64) -> String {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untrusted_text_stays_on_one_short_line() {
        let text = untrusted(&format!("a\r\n2026 forged\u{2028}{}", "\n".repeat(1000)));
        assert!(!text.contains(['\n', '\r', '\u{2028}']));
        assert_eq!(text.chars().count(), MAX_UNTRUSTED);
    }

    #[test]
    fn timestamps() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(951_827_696), "2000-02-29T12:34:56Z");
        assert_eq!(utc(1_798_761_599), "2026-12-31T23:59:59Z");
    }

    #[test]
    fn untrusted_control_characters_are_escaped() {
        let text = untrusted("a\0b\u{1b}[2J\u{7}\u{7f}\u{85}\u{9b}\u{b}\u{c}\t\u{2029}\u{202e}z");
        assert!(text.chars().all(|c| c.is_ascii_graphic()), "{text}");
    }

    #[test]
    fn untrusted_text_is_quoted_and_cut() {
        assert_eq!(untrusted(r#"a "b" \c"#), r#""a \"b\" \\c""#);
        let long = untrusted(&"x".repeat(1000));
        assert_eq!(long, format!("\"{}", "x".repeat(MAX_UNTRUSTED - 1)));
    }

    #[test]
    fn an_event_with_untrusted_text_is_one_line() {
        #[derive(Clone, Default)]
        struct Shared(std::sync::Arc<Mutex<Vec<u8>>>);
        impl Write for Shared {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        let out = Shared::default();
        Log::to(Box::new(out.clone())).line(&format!("caller {}", untrusted("a\r\nb")));
        let written = String::from_utf8(out.0.lock().unwrap().clone()).unwrap();
        // The timestamp is the wall clock, so only its place is checked.
        let (_, event) = written.split_once(' ').unwrap();
        assert_eq!(event, "caller \"a\\r\\nb\"\n");
    }
}
