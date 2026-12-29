//! Which tree entry names may become a file or directory name, on Windows and elsewhere.

use crate::IntakeError;

pub(crate) fn check(name: &[u8]) -> Result<&str, IntakeError> {
    let name = std::str::from_utf8(name).map_err(|_| IntakeError::NotUtf8)?;
    if name.is_empty() {
        return Err(IntakeError::EmptyName);
    }
    if name == "." || name == ".." {
        return Err(IntakeError::DotName);
    }
    // Separators, the stream and drive separator, and what Windows refuses in a name.
    if name.chars().any(|c| c < ' ' || r#"/\:<>"|?*"#.contains(c)) {
        return Err(IntakeError::BadCharacter);
    }
    if name.ends_with(['.', ' ']) {
        return Err(IntakeError::TrailingDotOrSpace);
    }
    if name.eq_ignore_ascii_case(".git") {
        return Err(IntakeError::DotGit);
    }
    if is_reserved(name) {
        return Err(IntakeError::ReservedName);
    }
    Ok(name)
}

/// A device name, with or without extensions. Windows also ignores spaces before the dot.
fn is_reserved(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end_matches(' ').to_ascii_uppercase();
    match stem.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        _ => stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| {
                matches!(
                    n,
                    "1" | "2"
                        | "3"
                        | "4"
                        | "5"
                        | "6"
                        | "7"
                        | "8"
                        | "9"
                        | "\u{b9}"
                        | "\u{b2}"
                        | "\u{b3}"
                )
            }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for name in [
            "a",
            ".gitignore",
            ".github",
            "git",
            "console.txt",
            "com0",
            "COM10",
            "a b",
            "..a",
        ] {
            assert!(check(name.as_bytes()).is_ok(), "refused {name:?}");
        }
        for name in [
            "",
            ".",
            "..",
            "a/b",
            r"a\b",
            "a:b",
            "a\0b",
            "a\nb",
            "a*",
            "a.",
            "a ",
            "...",
            ".git",
            ".GiT",
            "CON",
            "con",
            "prn.txt",
            "Aux.tar.gz",
            "NUL .txt",
            "COM1",
            "com9.c",
            "LPT1",
            "lpt9",
            "COM\u{b9}",
            "conin$",
        ] {
            assert!(check(name.as_bytes()).is_err(), "accepted {name:?}");
        }
        assert!(matches!(check(b"\xff"), Err(IntakeError::NotUtf8)));
    }
}
