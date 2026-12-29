//! `service.toml`.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The longest lease or job limit that can be configured: one day.
const MAX_SECS: u64 = 24 * 60 * 60;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read {path}")]
    Read {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("not a valid config")]
    Parse(#[from] toml::de::Error),
    #[error("listen must be a loopback address")]
    NotLoopback,
    #[error("lease_secs and job_limit_secs are 1 to {MAX_SECS}")]
    Seconds,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LauncherKind {
    Pipe,
    Fake,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_listen")]
    pub listen: SocketAddr,
    pub credential_file: PathBuf,
    pub forge_key_file: PathBuf,
    pub bundles_dir: PathBuf,
    pub jobs_root: PathBuf,
    pub scratch_root: PathBuf,
    pub shots_dir: PathBuf,
    #[serde(default = "default_lease_secs")]
    pub lease_secs: u64,
    #[serde(default = "default_job_limit_secs")]
    pub job_limit_secs: u64,
    #[serde(default = "default_max_bundle_bytes")]
    pub max_bundle_bytes: u64,
    pub launcher: LauncherKind,
    /// Fake launcher only: the game exits on this status poll.
    #[serde(default)]
    pub fake_exit_after_polls: Option<u32>,
    pub log_file: PathBuf,
}

fn default_listen() -> SocketAddr {
    (Ipv4Addr::LOCALHOST, proto::DEFAULT_PORT).into()
}

fn default_lease_secs() -> u64 {
    60
}

fn default_job_limit_secs() -> u64 {
    600
}

fn default_max_bundle_bytes() -> u64 {
    64 << 20
}

impl Config {
    /// # Errors
    ///
    /// When the file cannot be read or [`Config::parse`] refuses it.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text)
    }

    /// # Errors
    ///
    /// On unknown or missing fields, a listen address that is not loopback, or a time out of
    /// range.
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text)?;
        if !config.listen.ip().is_loopback() {
            return Err(ConfigError::NotLoopback);
        }
        let range = 1..=MAX_SECS;
        if !range.contains(&config.lease_secs) || !range.contains(&config.job_limit_secs) {
            return Err(ConfigError::Seconds);
        }
        Ok(config)
    }
}
