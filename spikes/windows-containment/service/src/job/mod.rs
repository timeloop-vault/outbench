//! The one job: none, being checked out, running, or ended.
//!
//! One async lock holds the state, and also stays held while the launcher is called and while a
//! job is ended. So two callers cannot end a job twice. It is not held during the checkout, nor
//! while the job's log is read: the job can hold that log in a way that blocks the read, and a
//! blocked read must hold up its own call only, never the service.

mod end;
mod files;
mod record;
mod start;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use proto::{CommitId, JobId};
use tokio::sync::{Mutex, MutexGuard};
use tokio::time::Instant;

use crate::config::Config;
use crate::launcher::{Launcher, LauncherError};
use crate::log::Log;

pub use files::{LogTail, Screenshot, open_untrusted_log};
pub use record::{Cleanup, EndReason, EndRecord, NotDeleted, Report, StateName};
pub use start::Started;

/// Why a call got no result. The message goes to the caller.
#[derive(Debug, thiserror::Error)]
pub enum JobError {
    #[error("there is no job")]
    NoJob,
    #[error("a job is already open")]
    Busy,
    #[error("the job is still starting")]
    Starting,
    #[error("the job has ended and its folder is deleted")]
    Ended,
    #[error("no bundle was uploaded for this commit")]
    NoBundle,
    #[error("the bundle was refused: {0}")]
    Bundle(String),
    #[error("the job could not be started: {0}")]
    StartFailed(String),
    #[error(transparent)]
    Launcher(#[from] LauncherError),
    #[error("{0}")]
    File(&'static str),
}

/// What is known of a job from the moment it is accepted.
struct Head {
    id: JobId,
    commit: CommitId,
    limit_at: Instant,
}

struct Live {
    head: Head,
    lease_at: Instant,
}

enum State {
    Idle,
    Starting(Head),
    Running(Live),
    Ended(Box<EndRecord>),
}

pub struct Jobs {
    config: Arc<Config>,
    launcher: Arc<dyn Launcher>,
    log: Arc<Log>,
    state: Mutex<State>,
}

/// Where the upload of a commit's bundle is kept.
#[must_use]
pub fn bundle_path(bundles_dir: &Path, commit: &CommitId) -> PathBuf {
    bundles_dir.join(format!("{commit}.bundle"))
}

/// 32 random lower-case hex characters.
pub(crate) fn random_id() -> std::io::Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(files::hex(&bytes))
}

impl Jobs {
    #[must_use]
    pub fn new(config: Arc<Config>, launcher: Arc<dyn Launcher>, log: Arc<Log>) -> Self {
        Self {
            config,
            launcher,
            log,
            state: Mutex::new(State::Idle),
        }
    }

    fn lease(&self) -> Duration {
        Duration::from_secs(self.config.lease_secs)
    }

    /// The state for one call: a job whose time is up is ended first, so that a late call
    /// cannot revive it, and then the lease is renewed.
    async fn enter(&self) -> MutexGuard<'_, State> {
        let mut state = self.state.lock().await;
        self.end_if_due(&mut state).await;
        if let State::Running(live) = &mut *state {
            live.lease_at = Instant::now() + self.lease();
        }
        state
    }

    /// Runs one blocking launcher call.
    async fn launch<T: Send + 'static>(
        &self,
        call: impl FnOnce(&dyn Launcher) -> Result<T, LauncherError> + Send + 'static,
    ) -> Result<T, LauncherError> {
        let launcher = Arc::clone(&self.launcher);
        tokio::task::spawn_blocking(move || call(launcher.as_ref()))
            .await
            .unwrap_or_else(|_| Err(LauncherError::Lost("the call panicked".into())))
    }

    pub async fn status(&self) -> Report {
        let state = self.enter().await;
        record::report(&state)
    }

    /// Ends the running job. For a job that has already ended, returns how it ended.
    ///
    /// # Errors
    ///
    /// When there is no job, or it is still being checked out.
    pub async fn stop(&self) -> Result<Report, JobError> {
        let mut state = self.enter().await;
        match &*state {
            State::Idle => return Err(JobError::NoJob),
            State::Starting(_) => return Err(JobError::Starting),
            State::Running(_) => self.end(&mut state, EndReason::Stop, None).await,
            State::Ended(_) => {}
        }
        Ok(record::report(&state))
    }
}
