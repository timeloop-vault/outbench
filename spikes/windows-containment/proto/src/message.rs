//! The messages on the pipe: the service sends a request, the launcher answers with one
//! response.

use serde::{Deserialize, Serialize};

use crate::{JobId, ScriptName};

/// Service to launcher. Carries no path, exe name, argument or environment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Start { job_id: JobId, script: ScriptName },
    Stop { job_id: JobId },
    Status { job_id: JobId },
    Screenshot { job_id: JobId },
}

/// Launcher to service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Response {
    Started {
        pid: u32,
    },
    Stopped {
        /// Absent when the exit code could not be read.
        exit_code: Option<u32>,
        job_processes_ended: u32,
        after_job: AfterJob,
    },
    Running {
        active_processes: u32,
    },
    Exited {
        exit_code: u32,
    },
    Shot {
        /// A file in the shots folder.
        file_name: String,
        width: u32,
        height: u32,
    },
    Error {
        message: String,
    },
}

/// What the step after the job found and did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AfterJob {
    pub mode: AfterJobMode,
    /// Processes of the job account that were not there before the job.
    pub leftover: Vec<Process>,
    /// How many processes this step ended.
    pub ended: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AfterJobMode {
    None,
    Sweep,
    Logoff,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Process {
    pub pid: u32,
    pub image: String,
}
