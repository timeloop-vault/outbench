//! Command line: `sample-game --script <path> --log <path>`.

use std::ffi::OsString;
use std::path::PathBuf;

/// The parsed command line.
#[derive(Debug, PartialEq, Eq)]
pub struct Args {
    pub script: PathBuf,
    pub log: PathBuf,
}

/// Parses the arguments after the program name. Both options are required, each once.
///
/// Returns `None` for anything else.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Option<Args> {
    let mut args = args.into_iter();
    let mut script = None;
    let mut log = None;
    while let Some(name) = args.next() {
        let slot = match name.to_str()? {
            "--script" => &mut script,
            "--log" => &mut log,
            _ => return None,
        };
        if slot.replace(PathBuf::from(args.next()?)).is_some() {
            return None;
        }
    }
    Some(Args {
        script: script?,
        log: log?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_strs(args: &[&str]) -> Option<Args> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn takes_both_options_in_any_order() {
        let args = parse_strs(&["--log", "l", "--script", "s"]).unwrap();
        assert_eq!(args.script, PathBuf::from("s"));
        assert_eq!(args.log, PathBuf::from("l"));
    }

    #[test]
    fn rejects_missing_unknown_and_repeated() {
        assert_eq!(parse_strs(&["--script", "s"]), None);
        assert_eq!(parse_strs(&["--script", "s", "--log"]), None);
        assert_eq!(parse_strs(&["--script", "s", "--log", "l", "x"]), None);
        assert_eq!(parse_strs(&["--log", "a", "--log", "b"]), None);
    }
}
