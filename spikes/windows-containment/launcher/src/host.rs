//! What the launcher does with a job. `win::host` does it with real processes.

use proto::{JobId, Response, ScriptName};

/// Handles the requests of the one caller. Free of OS types.
pub trait JobHost {
    fn start(&mut self, job_id: &JobId, script: &ScriptName) -> Response;
    fn stop(&mut self, job_id: &JobId) -> Response;
    fn status(&mut self, job_id: &JobId) -> Response;
    fn screenshot(&mut self, job_id: &JobId) -> Response;
    /// The connection ended, for any reason. An open job must not outlive it.
    fn caller_gone(&mut self);
}

/// A host that can do nothing yet.
#[derive(Debug, Default)]
pub struct StubHost;

impl StubHost {
    fn not_built() -> Response {
        Response::Error {
            message: "not built".to_owned(),
        }
    }
}

impl JobHost for StubHost {
    fn start(&mut self, _job_id: &JobId, _script: &ScriptName) -> Response {
        Self::not_built()
    }

    fn stop(&mut self, _job_id: &JobId) -> Response {
        Self::not_built()
    }

    fn status(&mut self, _job_id: &JobId) -> Response {
        Self::not_built()
    }

    fn screenshot(&mut self, _job_id: &JobId) -> Response {
        Self::not_built()
    }

    fn caller_gone(&mut self) {}
}
