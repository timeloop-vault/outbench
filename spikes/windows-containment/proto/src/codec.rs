//! One message is one line of JSON.

use std::io::{self, BufRead, Read};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The longest line accepted or produced, in bytes, not counting the newline.
pub const MAX_LINE_LEN: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    #[error("line is longer than {MAX_LINE_LEN} bytes")]
    TooLong,
    #[error("stream ended in the middle of a line")]
    Truncated,
    #[error("more than one line")]
    NotOneLine,
    #[error("not a valid message")]
    Json(#[from] serde_json::Error),
    #[error("read failed")]
    Io(#[from] io::Error),
}

/// Encodes a message as one line, newline included.
///
/// # Errors
///
/// When the message cannot be serialised or its line would be too long.
pub fn encode<T: Serialize>(message: &T) -> Result<Vec<u8>, CodecError> {
    // JSON escapes control characters in strings, so the only newline is the one added here.
    let mut line = serde_json::to_vec(message)?;
    if line.len() > MAX_LINE_LEN {
        return Err(CodecError::TooLong);
    }
    line.push(b'\n');
    Ok(line)
}

/// Decodes one line, with or without its newline.
///
/// # Errors
///
/// When the line is too long, holds a second line or is not a valid message.
pub fn decode<T: DeserializeOwned>(line: &[u8]) -> Result<T, CodecError> {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    if line.len() > MAX_LINE_LEN {
        return Err(CodecError::TooLong);
    }
    if line.contains(&b'\n') {
        return Err(CodecError::NotOneLine);
    }
    Ok(serde_json::from_slice(line)?)
}

/// Reads the next message without ever buffering more than one line of the allowed length.
/// Returns `None` when the stream ends between lines. After an error the stream is not at a
/// line boundary any more, so drop the connection.
///
/// # Errors
///
/// When reading fails, the stream ends inside a line, or [`decode`] refuses the line.
pub fn read<T: DeserializeOwned>(reader: &mut impl BufRead) -> Result<Option<T>, CodecError> {
    let mut line = Vec::new();
    // One byte for the newline.
    let limit = MAX_LINE_LEN as u64 + 1;
    reader.take(limit).read_until(b'\n', &mut line)?;
    if line.is_empty() {
        return Ok(None);
    }
    if !line.ends_with(b"\n") {
        return Err(if line.len() > MAX_LINE_LEN {
            CodecError::TooLong
        } else {
            CodecError::Truncated
        });
    }
    decode(&line).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AfterJob, AfterJobMode, Process, Request, Response};

    fn stopped() -> Response {
        Response::Stopped {
            exit_code: Some(1),
            job_processes_ended: 2,
            after_job: AfterJob {
                mode: AfterJobMode::Sweep,
                leftover: vec![Process {
                    pid: 7,
                    image: "odd\nname.exe".into(),
                }],
                ended: 1,
            },
        }
    }

    #[test]
    fn round_trip() {
        let request = Request::Start {
            job_id: "abcd1234".parse().unwrap(),
            script: "demo.txt".parse().unwrap(),
        };
        let mut stream = encode(&request).unwrap();
        stream.extend(encode(&request).unwrap());
        let mut reader = stream.as_slice();
        for _ in 0..2 {
            assert_eq!(read(&mut reader).unwrap(), Some(request.clone()));
        }
        assert_eq!(read::<Request>(&mut reader).unwrap(), None);

        let line = encode(&stopped()).unwrap();
        assert_eq!(line.iter().position(|&b| b == b'\n'), Some(line.len() - 1));
        assert!(String::from_utf8_lossy(&line).contains(r#""mode":"sweep""#));
        assert_eq!(decode::<Response>(&line).unwrap(), stopped());
    }

    #[test]
    fn over_long_line() {
        let long = Response::Error {
            message: "a".repeat(MAX_LINE_LEN),
        };
        assert!(matches!(encode(&long), Err(CodecError::TooLong)));

        let line = vec![b' '; MAX_LINE_LEN + 1];
        assert!(matches!(
            decode::<Response>(&line),
            Err(CodecError::TooLong)
        ));
        let endless = vec![b' '; 3 * MAX_LINE_LEN];
        assert!(matches!(
            read::<Response>(&mut endless.as_slice()),
            Err(CodecError::TooLong)
        ));
    }

    #[test]
    fn refused_lines() {
        let two = b"{\"type\":\"exited\",\n\"exit_code\":0}\n";
        assert!(matches!(
            decode::<Response>(two),
            Err(CodecError::NotOneLine)
        ));
        assert!(matches!(
            read::<Response>(&mut &b"{"[..]),
            Err(CodecError::Truncated)
        ));
        for line in [
            r#"{"type":"run","job_id":"abcd1234"}"#,
            r#"{"type":"stop","job_id":"../etc"}"#,
            r#"{"type":"stop","job_id":"abcd1234","path":"x"}"#,
        ] {
            let result = decode::<Request>(line.as_bytes());
            assert!(matches!(result, Err(CodecError::Json(_))), "{line}");
        }
    }
}
