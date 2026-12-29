//! Names that arrive from outside. A value of these types has passed its check, also when it
//! was deserialised.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// Why a name was refused. The refused text is left out, since it is untrusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NameError {
    #[error("a commit id is exactly 40 lowercase hex characters")]
    CommitId,
    #[error(
        "a script name is 1 to 64 of A-Z, a-z, 0-9, '_' or '-', followed by .txt, and not a \
         Windows device name"
    )]
    ScriptName,
    #[error("a job id is 8 to 32 of a-z or 0-9")]
    JobId,
}

macro_rules! name {
    ($(#[$doc:meta])* $name:ident, $valid:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = NameError;

            fn try_from(text: String) -> Result<Self, NameError> {
                if $valid(&text) {
                    Ok(Self(text))
                } else {
                    Err(NameError::$name)
                }
            }
        }

        impl FromStr for $name {
            type Err = NameError;

            fn from_str(text: &str) -> Result<Self, NameError> {
                Self::try_from(text.to_owned())
            }
        }

        impl From<$name> for String {
            fn from(name: $name) -> String {
                name.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

name!(
    /// A full git commit id.
    CommitId,
    is_commit_id
);
name!(
    /// The file name of a test script, without any directory.
    ScriptName,
    is_script_name
);
name!(
    /// The id of one job. It is also used as a folder name.
    JobId,
    is_job_id
);

fn is_commit_id(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_script_name(text: &str) -> bool {
    text.strip_suffix(".txt").is_some_and(|stem| {
        (1..=64).contains(&stem.len())
            && stem
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            && !is_device_name(stem)
    })
}

/// Windows opens a device for these names, whatever the extension.
fn is_device_name(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
}

fn is_job_id(text: &str) -> bool {
    (8..=32).contains(&text.len())
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check<T: FromStr<Err = NameError>>(accept: &[&str], reject: &[&str]) {
        for text in accept {
            assert!(text.parse::<T>().is_ok(), "refused {text:?}");
        }
        for text in reject {
            assert!(text.parse::<T>().is_err(), "accepted {text:?}");
        }
    }

    #[test]
    fn commit_id() {
        let good = "0123456789abcdef0123456789abcdef01234567";
        check::<CommitId>(
            &[good],
            &[
                "",
                &good[1..],
                &format!("{good}0"),
                &good.to_uppercase(),
                &format!("{good}\n"),
                &format!("{}\0", &good[1..]),
                &format!("{}g", &good[1..]),
                &format!("../{}", &good[3..]),
                &format!("{}/", &good[1..]),
            ],
        );
    }

    #[test]
    fn script_name() {
        let longest = format!("{}.txt", "a".repeat(64));
        check::<ScriptName>(
            &["a.txt", "Demo_1-b.txt", &longest],
            &[
                "",
                ".txt",
                "a",
                "a.TXT",
                "a.exe",
                "a.txt.exe",
                "a.b.txt",
                "..txt",
                "../a.txt",
                r"..\a.txt",
                "dir/a.txt",
                r"dir\a.txt",
                "c:a.txt",
                "a b.txt",
                "a.txt\n",
                "a\0.txt",
                "a.txt\0",
                "\u{e9}.txt",
                &format!("a{longest}"),
            ],
        );
    }

    #[test]
    fn device_names() {
        check::<ScriptName>(
            &[
                "com0.txt",
                "com10.txt",
                "lpt.txt",
                "console.txt",
                "nul_.txt",
            ],
            &[
                "CON.txt", "con.txt", "Prn.txt", "AUX.txt", "nul.txt", "COM1.txt", "com9.txt",
                "LPT1.txt", "lpt9.txt",
            ],
        );
    }

    #[test]
    fn job_id() {
        check::<JobId>(
            &["abcd1234", &"z".repeat(32)],
            &[
                "",
                "abcd123",
                &"z".repeat(33),
                "ABCD1234",
                "abcd-1234",
                "abcd/1234",
                r"abcd\1234",
                "..abcd1234",
                "abcd1234\n",
                "abcd1234\0",
            ],
        );
    }

    #[test]
    fn deserialising_validates() {
        assert!(serde_json::from_str::<ScriptName>(r#""a.txt""#).is_ok());
        assert!(serde_json::from_str::<ScriptName>(r#""../a.txt""#).is_err());
        assert!(serde_json::from_str::<JobId>(r#""..""#).is_err());
        assert!(serde_json::from_str::<CommitId>(r#""HEAD""#).is_err());
    }
}
