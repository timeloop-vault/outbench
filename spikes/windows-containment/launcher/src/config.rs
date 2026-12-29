//! `launcher.toml`. Unknown fields are refused, and every value is checked at start.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use proto::AfterJobMode;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// The only account allowed to call.
    pub service_account: String,
    pub job_account: String,
    pub jobs_root: PathBuf,
    /// Where each job has a folder that the job account may write.
    pub scratch_root: PathBuf,
    pub shots_dir: PathBuf,
    /// A file name inside a job's checkout.
    pub game_exe: String,
    pub after_job: AfterJobMode,
    /// Must be where only administrators can write.
    pub log_file: PathBuf,
    pub limits: Limits,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub active_processes: u32,
    pub job_memory_bytes: u64,
    /// No CPU cap when absent.
    pub cpu_rate_percent: Option<u32>,
    pub capture_timeout_secs: u32,
    #[serde(default)]
    pub ui_limits: UiLimits,
}

/// When the job gets its UI restrictions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UiLimits {
    /// Before the first process is assigned.
    Before,
    /// After the first process is assigned, while it is still suspended.
    #[default]
    After,
    /// No UI restrictions.
    Off,
}

impl Config {
    /// Reads and checks the file.
    ///
    /// # Errors
    ///
    /// When it cannot be read or [`Config::parse`] refuses it.
    pub fn load(path: &Path) -> Result<Self> {
        let text =
            fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
        Self::parse(&text)
    }

    /// # Errors
    ///
    /// When the text is not the expected TOML or a value is not acceptable.
    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text).context("not a launcher config")?;
        config.check()?;
        Ok(config)
    }

    fn check(&self) -> Result<()> {
        for (field, name) in [
            ("service_account", &self.service_account),
            ("job_account", &self.job_account),
        ] {
            ensure!(
                !name.trim().is_empty() && !name.chars().any(char::is_control),
                "{field} is not an account name"
            );
        }
        ensure!(
            !self.service_account.eq_ignore_ascii_case(&self.job_account),
            "service_account and job_account must differ"
        );
        for (field, path) in [
            ("jobs_root", &self.jobs_root),
            ("scratch_root", &self.scratch_root),
            ("shots_dir", &self.shots_dir),
            ("log_file", &self.log_file),
        ] {
            ensure!(
                is_local_absolute(path),
                "{field} must be an absolute path on a local drive, without '..'"
            );
        }
        ensure!(
            is_exe_name(&self.game_exe),
            "game_exe must be a plain .exe file name"
        );
        let limits = &self.limits;
        ensure!(
            limits.active_processes > 0,
            "active_processes must not be 0"
        );
        ensure!(
            limits.job_memory_bytes > 0,
            "job_memory_bytes must not be 0"
        );
        ensure!(
            limits
                .cpu_rate_percent
                .is_none_or(|p| (1..=100).contains(&p)),
            "cpu_rate_percent must be 1 to 100"
        );
        ensure!(
            (1..=600).contains(&limits.capture_timeout_secs),
            "capture_timeout_secs must be 1 to 600"
        );
        Ok(())
    }
}

/// A Windows path such as `C:\dir`. Checked as text, so that it means the same on every system.
pub(crate) fn is_local_absolute(path: &Path) -> bool {
    let Some(text) = path.to_str() else {
        return false;
    };
    matches!(text.as_bytes(), [drive, b':', b'\\' | b'/', ..] if drive.is_ascii_alphabetic())
        && !text.chars().any(char::is_control)
        && !text[2..].contains(':')
        && text.split(['\\', '/']).all(|part| part != "..")
}

fn is_exe_name(name: &str) -> bool {
    let stem_len = name.len().checked_sub(4);
    stem_len.is_some_and(|len| len > 0)
        && name.to_ascii_lowercase().ends_with(".exe")
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r"
service_account = 'outbench-svc'
job_account = 'job'
jobs_root = 'C:\ProgramData\OutbenchSpike\jobs'
scratch_root = 'C:\ProgramData\OutbenchSpike\scratch'
shots_dir = 'C:\ProgramData\OutbenchSpike\shots'
game_exe = 'game.exe'
after_job = 'sweep'
log_file = 'C:\ProgramData\OutbenchSpike\launcher.log'

[limits]
active_processes = 32
job_memory_bytes = 1073741824
cpu_rate_percent = 50
capture_timeout_secs = 10
ui_limits = 'before'
";

    #[test]
    fn accepts() {
        let config = Config::parse(GOOD).unwrap();
        assert_eq!(config.after_job, AfterJobMode::Sweep);
        assert_eq!(config.limits.cpu_rate_percent, Some(50));
        assert_eq!(config.limits.ui_limits, UiLimits::Before);

        let no_cap = GOOD.replace("cpu_rate_percent = 50\n", "");
        assert_eq!(
            Config::parse(&no_cap).unwrap().limits.cpu_rate_percent,
            None
        );
    }

    #[test]
    fn rejects() {
        for (from, to) in [
            ("job_account = 'job'", "job_account = 'OUTBENCH-SVC'"),
            ("job_account = 'job'", "job_account = ''"),
            ("job_account = 'job'\n", ""),
            ("job_account = 'job'", "job_account = 'job'\nextra = 1"),
            ("active_processes = 32", "active_processes = 32\nextra = 1"),
            ("active_processes = 32", "active_processes = 0"),
            ("job_memory_bytes = 1073741824", "job_memory_bytes = 0"),
            ("cpu_rate_percent = 50", "cpu_rate_percent = 0"),
            ("cpu_rate_percent = 50", "cpu_rate_percent = 101"),
            ("capture_timeout_secs = 10", "capture_timeout_secs = 0"),
            ("'sweep'", "'reboot'"),
            ("'before'", "'later'"),
            ("'game.exe'", r"'..\game.exe'"),
            ("'game.exe'", "'dir/game.exe'"),
            ("'game.exe'", "'c:game.exe'"),
            ("'game.exe'", "'game.bat'"),
            ("'game.exe'", "'.exe'"),
            (r"'C:\ProgramData\OutbenchSpike\jobs'", "'jobs'"),
            (r"'C:\ProgramData\OutbenchSpike\jobs'", r"'\\host\share'"),
            (r"'C:\ProgramData\OutbenchSpike\shots'", r"'C:\a\..\b'"),
            (
                r"'C:\ProgramData\OutbenchSpike\launcher.log'",
                r"'C:\a:stream'",
            ),
        ] {
            let text = GOOD.replace(from, to);
            assert_ne!(text, GOOD, "{from} not found");
            assert!(Config::parse(&text).is_err(), "accepted {to:?}");
        }
    }
}
