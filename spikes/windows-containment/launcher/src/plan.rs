//! What to start for a job: every path and the command line, from the config and the two
//! validated names. Text only, so that it means the same on every system.

use std::path::Path;

use proto::{JobId, ScriptName};

use crate::config::Config;

#[derive(Debug)]
pub struct Plan {
    pub exe: String,
    pub working_dir: String,
    pub command_line: String,
}

#[must_use]
pub fn plan(config: &Config, job_id: &JobId, script: &ScriptName) -> Plan {
    let working_dir = join(&config.jobs_root, &[job_id.as_str(), "checkout"]);
    let exe = format!(r"{working_dir}\{}", config.game_exe);
    let log = join(&config.scratch_root, &[job_id.as_str(), "game.log"]);
    // The first argument has its own parsing rule: quotes only, no escapes. A Windows path
    // holds no quote.
    let mut command_line = format!("\"{exe}\"");
    for argument in [
        "--script",
        &format!(r"scripts\{script}"),
        "--log",
        log.as_str(),
    ] {
        command_line.push(' ');
        command_line.push_str(&quote(argument));
    }
    Plan {
        exe,
        working_dir,
        command_line,
    }
}

pub(crate) fn join(root: &Path, parts: &[&str]) -> String {
    // The config accepted the root as UTF-8 text, so nothing is lost here.
    let root = root.display().to_string();
    let mut path = root.trim_end_matches(['\\', '/']).to_owned();
    for part in parts {
        path.push('\\');
        path.push_str(part);
    }
    path
}

/// One argument after the first, quoted for the rules of the Microsoft C runtime and
/// `CommandLineToArgvW`: backslashes are literal except in front of a quote.
pub(crate) fn quote(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '\n', '\u{b}', '"']) {
        return argument.to_owned();
    }
    let mut quoted = String::from("\"");
    let mut backslashes = 0;
    for c in argument.chars() {
        if c == '\\' {
            backslashes += 1;
        } else {
            if c == '"' {
                // Double the run before the quote, and one more for the quote itself.
                quoted.extend(std::iter::repeat_n('\\', backslashes + 1));
            }
            backslashes = 0;
        }
        quoted.push(c);
    }
    // Double a run at the end, so that it does not escape the closing quote.
    quoted.extend(std::iter::repeat_n('\\', backslashes));
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "abcd1234";

    fn plan_in(jobs_root: &str, scratch_root: &str, id: &str, script: &str) -> Plan {
        let config = Config::parse(&format!(
            r"
service_account = 'outbench-svc'
job_account = 'job'
jobs_root = '{jobs_root}'
scratch_root = '{scratch_root}'
shots_dir = 'C:\spike\shots'
game_exe = 'game.exe'
after_job = 'sweep'
log_file = 'C:\spike\launcher.log'

[limits]
active_processes = 32
job_memory_bytes = 1073741824
capture_timeout_secs = 10
"
        ))
        .unwrap();
        plan(&config, &id.parse().unwrap(), &script.parse().unwrap())
    }

    /// Splits what follows the program name by the `CommandLineToArgvW` rules: `2n` backslashes
    /// and a quote are `n` backslashes and a delimiter, `2n + 1` are `n` backslashes and a quote,
    /// other backslashes are literal. Doubled quotes are left out, since nothing here makes them.
    fn split(line: &str) -> Vec<String> {
        let mut arguments = Vec::new();
        let mut current: Option<String> = None;
        let (mut quoted, mut backslashes) = (false, 0);
        for c in line.chars() {
            if c == '\\' {
                backslashes += 1;
                current.get_or_insert_default();
                continue;
            }
            if c == '"' {
                let argument = current.get_or_insert_default();
                argument.extend(std::iter::repeat_n('\\', backslashes / 2));
                if backslashes % 2 == 1 {
                    argument.push('"');
                } else {
                    quoted = !quoted;
                }
            } else {
                if let Some(argument) = current.as_mut() {
                    argument.extend(std::iter::repeat_n('\\', backslashes));
                }
                if !quoted && (c == ' ' || c == '\t') {
                    arguments.extend(current.take());
                } else {
                    current.get_or_insert_default().push(c);
                }
            }
            backslashes = 0;
        }
        if let Some(argument) = current.as_mut() {
            argument.extend(std::iter::repeat_n('\\', backslashes));
        }
        arguments.extend(current);
        arguments
    }

    #[test]
    fn normal_job() {
        let plan = plan_in(r"C:\spike\jobs", r"C:\spike\scratch", ID, "demo.txt");
        assert_eq!(plan.working_dir, r"C:\spike\jobs\abcd1234\checkout");
        assert_eq!(plan.exe, r"C:\spike\jobs\abcd1234\checkout\game.exe");
        assert_eq!(
            plan.command_line,
            r#""C:\spike\jobs\abcd1234\checkout\game.exe" --script scripts\demo.txt --log C:\spike\scratch\abcd1234\game.log"#
        );
    }

    #[test]
    fn roots_with_spaces_are_quoted() {
        let plan = plan_in(r"C:\my jobs", r"C:\my scratch", ID, "demo.txt");
        assert_eq!(
            plan.command_line,
            r#""C:\my jobs\abcd1234\checkout\game.exe" --script scripts\demo.txt --log "C:\my scratch\abcd1234\game.log""#
        );
    }

    #[test]
    fn trailing_separators_of_a_root_are_dropped() {
        for root in [r"C:\jobs\", "C:\\jobs/", r"C:\jobs\\"] {
            assert_eq!(join(Path::new(root), &["a", "b"]), r"C:\jobs\a\b");
        }
        assert_eq!(join(Path::new(r"C:\"), &["a"]), r"C:\a");
    }

    #[test]
    fn edge_names_add_no_argument_and_stay_in_the_job_folder() {
        // The types admit no separator, quote, space or dot besides the extension. What is left
        // to try: the longest values, and a script name that looks like an option.
        let id = "9".repeat(32);
        let longest = format!("{}.txt", "a".repeat(64));
        for script in [longest.as_str(), "--log.txt", "-.txt", "_.txt"] {
            let plan = plan_in(r"C:\my jobs", r"C:\my scratch", &id, script);
            assert_eq!(
                split(&plan.command_line),
                [
                    format!(r"C:\my jobs\{id}\checkout\game.exe"),
                    "--script".to_owned(),
                    format!(r"scripts\{script}"),
                    "--log".to_owned(),
                    format!(r"C:\my scratch\{id}\game.log"),
                ]
            );
            assert_eq!(plan.working_dir, format!(r"C:\my jobs\{id}\checkout"));
        }
    }

    #[test]
    fn quoting() {
        for (argument, quoted) in [
            ("plain", "plain"),
            (r"C:\dir\", r"C:\dir\"),
            ("", r#""""#),
            ("a b", r#""a b""#),
            ("a\tb", "\"a\tb\""),
            ("a\nb", "\"a\nb\""),
            ("a\u{b}b", "\"a\u{b}b\""),
            (r"a\b c", r#""a\b c""#),
            (r"C:\my dir\", r#""C:\my dir\\""#),
            (r"a b\\", r#""a b\\\\""#),
            (r#"a"b"#, r#""a\"b""#),
            (r#"a\"b"#, r#""a\\\"b""#),
            (r#"a\\"b"#, r#""a\\\\\"b""#),
            (r#"a\""#, r#""a\\\"""#),
        ] {
            assert_eq!(quote(argument), quoted, "for {argument:?}");
        }
    }

    #[test]
    fn quoted_arguments_split_back_into_one() {
        for argument in [
            "",
            "a b",
            r"C:\my dir\",
            r#"" --script evil"#,
            r#"a\" b"#,
            r#"\\" \"#,
        ] {
            let line = format!("{} next", quote(argument));
            assert_eq!(split(&line), [argument, "next"], "for {argument:?}");
        }
    }
}
