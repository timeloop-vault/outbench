//! What leaves the program: JSON lines on stdout, cleaned text on stderr.

use std::fmt::Write as _;
use std::io::Write as _;

use anyhow::Result;
use serde_json::Value;

/// The longest message shown on stderr, in characters.
const MAX_MESSAGE_CHARS: usize = 2000;

/// Untrusted text made safe for a terminal: control characters escaped, length capped.
pub fn printable(text: &str) -> String {
    let mut clean = String::new();
    for c in text.chars().take(MAX_MESSAGE_CHARS) {
        if c.is_control() && c != '\n' {
            let _ = write!(clean, "{}", c.escape_default());
        } else {
            clean.push(c);
        }
    }
    clean
}

/// One JSON line, with the credential cut out in case the server sent it back.
fn line(value: &Value, secret: Option<&str>) -> (String, bool) {
    let line = value.to_string();
    match secret {
        Some(secret) if line.contains(secret) => (line.replace(secret, "[redacted]"), true),
        _ => (line, false),
    }
}

/// Writes one result line to stdout and flushes it, so that a reader of a pipe sees it now.
pub fn emit(value: &Value, secret: Option<&str>) -> Result<()> {
    let (line, redacted) = line(value, secret);
    if redacted {
        eprintln!("ob-client: the server's reply held the credential; it was redacted");
    }
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "{line}")?;
    stdout.flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleaned() {
        assert_eq!(printable("a\u{1b}[2J\r\nb"), "a\\u{1b}[2J\\r\nb");
        assert_eq!(printable(&"a".repeat(5000)).len(), MAX_MESSAGE_CHARS);

        let value = serde_json::json!({"log": "x fake-secret y"});
        let (text, redacted) = line(&value, Some("fake-secret"));
        assert!(redacted);
        assert_eq!(text, r#"{"log":"x [redacted] y"}"#);
    }
}
