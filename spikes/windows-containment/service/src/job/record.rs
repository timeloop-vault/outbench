//! What `status` and `stop` report.

use proto::{AfterJob, CommitId, JobId};
use serde::Serialize;
use tokio::time::Instant;

use super::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum StateName {
    Idle,
    Running,
    Ended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EndReason {
    Stop,
    LeaseExpired,
    TimeLimit,
    GameExited,
    LauncherLost,
    StartFailed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NotDeleted {
    pub path: String,
    pub error: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Cleanup {
    pub not_deleted: Vec<NotDeleted>,
}

/// How the last job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EndRecord {
    pub job_id: JobId,
    pub commit: CommitId,
    pub end_reason: EndReason,
    pub exit_code: Option<u32>,
    pub job_processes_ended: Option<u32>,
    pub after_job: Option<AfterJob>,
    /// Set when the launcher could not be told to stop.
    pub launcher_error: Option<String>,
    pub cleanup: Cleanup,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub state: StateName,
    pub job_id: Option<JobId>,
    pub commit: Option<CommitId>,
    pub end_reason: Option<EndReason>,
    pub exit_code: Option<u32>,
    pub lease_secs_left: Option<u64>,
    pub limit_secs_left: Option<u64>,
    pub job_processes_ended: Option<u32>,
    pub after_job: Option<AfterJob>,
    pub launcher_error: Option<String>,
    pub cleanup: Option<Cleanup>,
}

fn secs_left(deadline: Instant) -> u64 {
    deadline.saturating_duration_since(Instant::now()).as_secs()
}

pub(super) fn report(state: &State) -> Report {
    let mut report = Report {
        state: StateName::Idle,
        job_id: None,
        commit: None,
        end_reason: None,
        exit_code: None,
        lease_secs_left: None,
        limit_secs_left: None,
        job_processes_ended: None,
        after_job: None,
        launcher_error: None,
        cleanup: None,
    };
    let head = match state {
        State::Idle => return report,
        State::Ended(record) => {
            report.state = StateName::Ended;
            report.job_id = Some(record.job_id.clone());
            report.commit = Some(record.commit.clone());
            report.end_reason = Some(record.end_reason);
            report.exit_code = record.exit_code;
            report.job_processes_ended = record.job_processes_ended;
            report.after_job.clone_from(&record.after_job);
            report.launcher_error.clone_from(&record.launcher_error);
            report.cleanup = Some(record.cleanup.clone());
            return report;
        }
        State::Starting(head) => head,
        State::Running(live) => {
            report.lease_secs_left = Some(secs_left(live.lease_at));
            &live.head
        }
    };
    report.state = StateName::Running;
    report.job_id = Some(head.id.clone());
    report.commit = Some(head.commit.clone());
    report.limit_secs_left = Some(secs_left(head.limit_at));
    report
}
