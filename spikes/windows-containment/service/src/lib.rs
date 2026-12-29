//! Spike: the service half. An MCP server over streamable HTTP that takes a bundle, checks one
//! commit out and runs it through a [`launcher::Launcher`] as the one job.

pub mod auth;
pub mod config;
pub mod fake;
pub mod http;
pub mod job;
pub mod launcher;
mod leftovers;
pub mod log;
pub mod tools;
mod upload;

#[cfg(not(windows))]
#[path = "other.rs"]
mod platform;
#[cfg(windows)]
#[path = "win/mod.rs"]
mod platform;

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use crate::auth::Credential;
use crate::config::{Config, LauncherKind};
use crate::fake::FakeLauncher;
use crate::job::Jobs;
use crate::launcher::Launcher;
use crate::log::Log;

/// Why the service could not be set up.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("cannot use {path}")]
    Path {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("the file {0} does not hold one token of printable ASCII")]
    Secret(PathBuf),
    #[error("launcher = \"pipe\" needs Windows")]
    NoPipe,
}

/// Everything the HTTP router needs.
pub struct Service {
    pub config: Arc<Config>,
    pub log: Arc<Log>,
    pub jobs: Arc<Jobs>,
    pub credential: Credential,
    /// A fake key, held only so that there is something in this process to steal. Never used.
    pub forge_key: Vec<u8>,
}

impl Service {
    /// Sets the service up with the launcher the config names.
    ///
    /// # Errors
    ///
    /// As [`Service::with_launcher`].
    pub fn new(config: Config) -> Result<Arc<Self>, SetupError> {
        Self::build(config, |config, log| match config.launcher {
            LauncherKind::Fake => Ok(Arc::new(FakeLauncher::new(
                config.scratch_root.clone(),
                config.shots_dir.clone(),
                config.fake_exit_after_polls,
            ))),
            LauncherKind::Pipe => platform::pipe_launcher(log).ok_or(SetupError::NoPipe),
        })
    }

    /// Reads the secrets, opens the log and makes the folders that are missing.
    ///
    /// # Errors
    ///
    /// When a secret file, the log file or a folder cannot be used.
    pub fn with_launcher(
        config: Config,
        launcher: Arc<dyn Launcher>,
    ) -> Result<Arc<Self>, SetupError> {
        Self::build(config, |_, _| Ok(launcher))
    }

    /// Removes what an earlier run left behind. Call it before serving, and only once it is sure
    /// that no other instance is running.
    pub fn remove_leftovers(&self) {
        leftovers::remove_all(&self.config, &self.log);
    }

    fn build(
        config: Config,
        launcher: impl FnOnce(&Config, &Arc<Log>) -> Result<Arc<dyn Launcher>, SetupError>,
    ) -> Result<Arc<Self>, SetupError> {
        let credential = Credential::new(&secret(&config.credential_file)?);
        let forge_key = secret(&config.forge_key_file)?.into_bytes();
        for dir in [
            &config.bundles_dir,
            &config.jobs_root,
            &config.scratch_root,
            &config.shots_dir,
        ] {
            fs::create_dir_all(dir).map_err(|source| SetupError::Path {
                path: dir.clone(),
                source,
            })?;
        }
        let log = Log::open(&config.log_file).map_err(|source| SetupError::Path {
            path: config.log_file.clone(),
            source,
        })?;
        let log = Arc::new(log);
        let launcher = launcher(&config, &log)?;
        let config = Arc::new(config);
        let jobs = Arc::new(Jobs::new(Arc::clone(&config), launcher, Arc::clone(&log)));
        Ok(Arc::new(Self {
            config,
            log,
            jobs,
            credential,
            forge_key,
        }))
    }
}

/// The trimmed content of a secret file. Errors name the file and never quote it.
fn secret(path: &std::path::Path) -> Result<String, SetupError> {
    let text = fs::read_to_string(path).map_err(|source| SetupError::Path {
        path: path.to_owned(),
        source,
    })?;
    let token = text.trim();
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(SetupError::Secret(path.to_owned()));
    }
    Ok(token.to_owned())
}
