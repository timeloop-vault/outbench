//! The command line. The credential is only ever named by the file that holds it.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail, ensure};
use proto::{DEFAULT_PORT, ScriptName};

use crate::reply::MAX_TEXT_BYTES;

pub const USAGE: &str = "usage: ob-client [--url <base>] [--token-file <path>] <subcommand>
  run --repo <path> --commit <rev> --script <name>
  screenshot --out <file.png>
  log [--max-bytes <n>]
  status
  stop
  hold --interval-secs <n>
  raw-unauthorized
--token-file is required by every subcommand except raw-unauthorized";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Run {
        repo: PathBuf,
        rev: String,
        script: ScriptName,
    },
    Screenshot {
        out: PathBuf,
    },
    Log {
        max_bytes: Option<usize>,
    },
    Status,
    Stop,
    Hold {
        interval: Duration,
    },
    RawUnauthorized,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    /// The service's base URL, without a trailing slash.
    pub url: String,
    pub token_file: Option<PathBuf>,
    pub command: Command,
}

/// Flags and their values, in the order given.
struct Flags(Vec<(String, String)>);

impl Flags {
    fn take(&mut self, name: &str) -> Option<String> {
        let index = self.0.iter().position(|(flag, _)| flag == name)?;
        Some(self.0.remove(index).1)
    }

    fn required(&mut self, name: &str) -> Result<String> {
        self.take(name)
            .with_context(|| format!("{name} is required"))
    }
}

pub fn parse(words: impl IntoIterator<Item = String>) -> Result<Args> {
    let mut words = words.into_iter();
    let mut subcommand = None;
    let mut flags = Flags(Vec::new());
    while let Some(word) = words.next() {
        if word.starts_with("--") {
            // `--flag=value` is refused without echoing it: it may hold a secret.
            ensure!(!word.contains('='), "write a flag and its value separately");
            let value = words
                .next()
                .with_context(|| format!("{word} needs a value"))?;
            ensure!(
                flags.0.iter().all(|(flag, _)| *flag != word),
                "{word} given twice"
            );
            flags.0.push((word, value));
        } else {
            ensure!(subcommand.is_none(), "unexpected argument");
            subcommand = Some(word);
        }
    }

    let url = flags
        .take("--url")
        .unwrap_or_else(|| format!("http://127.0.0.1:{DEFAULT_PORT}"));
    let url = url.trim_end_matches('/').to_owned();
    ensure!(
        url.strip_prefix("http://")
            .is_some_and(|rest| !rest.is_empty()),
        "--url must start with http://; the channel is protected by an SSH forward"
    );
    let token_file = flags.take("--token-file").map(PathBuf::from);
    let command = command(&subcommand.context("no subcommand")?, &mut flags)?;
    if let Some((flag, _)) = flags.0.first() {
        bail!("unknown option {flag}");
    }
    ensure!(
        token_file.is_some() || command == Command::RawUnauthorized,
        "--token-file is required"
    );
    Ok(Args {
        url,
        token_file,
        command,
    })
}

fn command(subcommand: &str, flags: &mut Flags) -> Result<Command> {
    Ok(match subcommand {
        "run" => Command::Run {
            repo: flags.required("--repo")?.into(),
            rev: flags.required("--commit")?,
            script: flags
                .required("--script")?
                .parse()
                .map_err(|error| anyhow!("--script: {error}"))?,
        },
        "screenshot" => Command::Screenshot {
            out: flags.required("--out")?.into(),
        },
        "log" => Command::Log {
            max_bytes: flags
                .take("--max-bytes")
                .map(|text| {
                    text.parse()
                        .ok()
                        .filter(|n| (1..=MAX_TEXT_BYTES).contains(n))
                        .with_context(|| format!("--max-bytes is 1 to {MAX_TEXT_BYTES}"))
                })
                .transpose()?,
        },
        "status" => Command::Status,
        "stop" => Command::Stop,
        "hold" => Command::Hold {
            interval: Duration::from_secs(
                flags
                    .required("--interval-secs")?
                    .parse()
                    .ok()
                    .filter(|&n| n > 0)
                    .context("--interval-secs is a whole number above 0")?,
            ),
        },
        "raw-unauthorized" => Command::RawUnauthorized,
        _ => bail!("unknown subcommand"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Result<Args> {
        parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn defaults_and_run() {
        let args = words("--token-file t run --repo r --commit HEAD --script a.txt").unwrap();
        assert_eq!(args.url, "http://127.0.0.1:8765");
        assert_eq!(args.token_file, Some("t".into()));
        assert_eq!(
            args.command,
            Command::Run {
                repo: "r".into(),
                rev: "HEAD".into(),
                script: "a.txt".parse().unwrap(),
            }
        );
    }

    #[test]
    fn other_subcommands() {
        let args =
            words("hold --interval-secs 5 --url http://192.0.2.1:9/ --token-file t").unwrap();
        assert_eq!(args.url, "http://192.0.2.1:9");
        assert_eq!(
            args.command,
            Command::Hold {
                interval: Duration::from_secs(5)
            }
        );
        let log = words("--token-file t log --max-bytes 10").unwrap();
        assert_eq!(
            log.command,
            Command::Log {
                max_bytes: Some(10)
            }
        );
        assert!(words("raw-unauthorized").is_ok());
    }

    #[test]
    fn refused() {
        for line in [
            "",
            "status",
            "--token-file t",
            "--token-file t nothing",
            "--token-file t status extra",
            "--token-file t status --out x",
            "--token-file t status --token-file u",
            "--token-file t --token secret status",
            "--token-file t --url https://example.com status",
            "--token-file t hold --interval-secs 0",
            "--token-file t log --max-bytes 1048577",
            "--token-file t run --repo r --commit HEAD --script ../a.txt",
            "--token-file t screenshot",
            "--token-file",
        ] {
            assert!(words(line).is_err(), "accepted {line:?}");
        }
    }

    #[test]
    fn a_secret_on_the_command_line_is_not_echoed() {
        for line in ["--token=hunter2 status", "--token-file t status hunter2"] {
            let error = format!("{:#}", words(line).unwrap_err());
            assert!(!error.contains("hunter2"), "{error}");
        }
    }
}
