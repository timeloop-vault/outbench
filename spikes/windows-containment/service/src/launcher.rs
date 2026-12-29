//! What the service asks of the launcher. One method per [`proto::Request`], one return type per
//! [`proto::Response`].

use proto::{AfterJob, JobId, ScriptName};

#[derive(Debug, Clone, thiserror::Error)]
pub enum LauncherError {
    /// The launcher answered with an error. The text is untrusted.
    #[error("the launcher refused: {0}")]
    Refused(String),
    /// The launcher cannot be reached any more. This ends the job.
    #[error("the launcher is lost: {0}")]
    Lost(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stopped {
    pub exit_code: Option<u32>,
    pub job_processes_ended: u32,
    pub after_job: AfterJob,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Running { active_processes: u32 },
    Exited { exit_code: u32 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shot {
    /// A file in the shots folder.
    pub file_name: String,
    pub width: u32,
    pub height: u32,
}

/// The methods block; the service calls them on a blocking thread. An implementation bounds its
/// own waits, since the job's state is held while a call is out.
pub trait Launcher: Send + Sync + 'static {
    /// Starts the configured program and returns its process id.
    ///
    /// # Errors
    ///
    /// When the launcher refuses or is lost.
    fn start(&self, job_id: &JobId, script: &ScriptName) -> Result<u32, LauncherError>;

    /// Ends the job's processes.
    ///
    /// # Errors
    ///
    /// When the launcher refuses or is lost.
    fn stop(&self, job_id: &JobId) -> Result<Stopped, LauncherError>;

    /// # Errors
    ///
    /// When the launcher refuses or is lost.
    fn status(&self, job_id: &JobId) -> Result<Status, LauncherError>;

    /// Writes a picture of the desktop into the shots folder.
    ///
    /// # Errors
    ///
    /// When the launcher refuses or is lost.
    fn screenshot(&self, job_id: &JobId) -> Result<Shot, LauncherError>;
}
