//! The bundle header: the signature line, ref lines and an empty line, then the pack.

use std::io::{BufRead, Read};

use crate::{IntakeError, Limits};

/// Reads the header and leaves `reader` at the first byte of the pack. Ref names are not used.
pub(crate) fn read(reader: &mut impl BufRead, limits: &Limits) -> Result<(), IntakeError> {
    let mut reader = reader.take(limits.max_header_bytes);
    let mut line = Vec::new();

    let complete = read_line(&mut reader, &mut line)?;
    match line.as_slice() {
        b"# v2 git bundle" if complete => {}
        other if complete && other.starts_with(b"# v") && other.ends_with(b" git bundle") => {
            return Err(IntakeError::UnsupportedVersion);
        }
        _ => return Err(IntakeError::NotABundle),
    }

    let mut refs = 0;
    loop {
        if !read_line(&mut reader, &mut line)? {
            return Err(if reader.limit() == 0 {
                IntakeError::HeaderTooLarge
            } else {
                IntakeError::MalformedHeader
            });
        }
        match line.first() {
            None => return Ok(()),
            Some(b'@') => return Err(IntakeError::Capability),
            Some(b'-') => return Err(IntakeError::Prerequisite),
            Some(_) if is_ref_line(&line) => {}
            Some(_) => return Err(IntakeError::MalformedHeader),
        }
        if refs == limits.max_refs {
            return Err(IntakeError::TooManyRefs);
        }
        refs += 1;
    }
}

/// Puts the next line into `line` without its newline. Returns whether there was a newline.
fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>) -> Result<bool, IntakeError> {
    line.clear();
    reader.read_until(b'\n', line)?;
    Ok(line.pop_if(|b| *b == b'\n').is_some())
}

/// A SHA-1 id, a space and a name.
fn is_ref_line(line: &[u8]) -> bool {
    line.split_at_checked(40).is_some_and(|(id, rest)| {
        id.iter().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && rest.len() > 1
            && rest[0] == b' '
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(header: &str) -> Result<(), IntakeError> {
        let limits = Limits {
            max_header_bytes: 200,
            max_refs: 2,
            ..Limits::default()
        };
        read(&mut header.as_bytes(), &limits)
    }

    #[test]
    fn headers() {
        let id = "0123456789abcdef0123456789abcdef01234567";
        let v2 = "# v2 git bundle\n";
        let line = format!("{id} refs/heads/main\n");
        assert!(parse(&format!("{v2}{line}\nPACK")).is_ok());

        let refused = |text: String, expected: &str| {
            let error = parse(&text).expect_err(&text);
            assert_eq!(format!("{error:?}"), expected, "{text:?}");
        };
        refused(String::new(), "NotABundle");
        refused("PACK\0\0\0\x02".into(), "NotABundle");
        refused("# v2 git bundle".into(), "NotABundle");
        refused("# v3 git bundle\n\n".into(), "UnsupportedVersion");
        refused(format!("{v2}@object-format=sha256\n\n"), "Capability");
        refused(format!("{v2}-{id} subject\n{line}\n"), "Prerequisite");
        refused(format!("{v2}garbage\n\n"), "MalformedHeader");
        refused(format!("{v2}{id}{} x\n\n", &id[..24]), "MalformedHeader");
        refused(format!("{v2}{id} \n\n"), "MalformedHeader");
        refused(format!("{v2}{line}"), "MalformedHeader");
        refused(format!("{v2}{line}{line}{line}\n"), "TooManyRefs");
        refused(
            format!("{v2}{id} {}\n\n", "a".repeat(300)),
            "HeaderTooLarge",
        );
    }
}
