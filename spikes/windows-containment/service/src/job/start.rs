//! `run_game`: accept the job, check the commit out, start it.

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use intake::Limits;
use proto::{CommitId, JobId, ScriptName};
use tokio::time::Instant;

use super::{EndReason, Head, JobError, Jobs, Live, State, bundle_path, random_id};
use crate::log::clip;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Started {
    pub job_id: JobId,
    /// The commit that intake checked out and verified.
    pub commit: CommitId,
}

impl Jobs {
    /// Runs the script of an uploaded commit as the one job.
    ///
    /// Dropping this future half way leaves the job in the starting state: run it on a task of
    /// its own.
    ///
    /// # Errors
    ///
    /// When a job is open, the bundle is missing or refused, or the launcher cannot start.
    pub async fn run_game(
        self: &Arc<Self>,
        commit: CommitId,
        script: ScriptName,
    ) -> Result<Started, JobError> {
        let id = self.accept(&commit).await?;
        let checked = self.check_out(&id, &commit).await;

        let mut state = self.state.lock().await;
        let commit = match checked {
            Ok(commit) => commit,
            Err(reason) => {
                self.log
                    .line(format_args!("job {id}: bundle refused: {}", clip(&reason)));
                self.end(&mut state, EndReason::StartFailed, None).await;
                return Err(JobError::Bundle(reason));
            }
        };
        let started = {
            let (id, script) = (id.clone(), script.clone());
            self.launch(move |launcher| launcher.start(&id, &script))
                .await
        };
        let pid = match started {
            Ok(pid) => pid,
            Err(error) => {
                let reason = error.to_string();
                self.log
                    .line(format_args!("job {id}: start failed: {}", clip(&reason)));
                self.end(&mut state, EndReason::StartFailed, None).await;
                return Err(JobError::StartFailed(reason));
            }
        };
        // Only this function leaves the starting state, so it is still the one found here.
        if let State::Starting(mut head) = std::mem::replace(&mut *state, State::Idle) {
            head.commit = commit.clone();
            *state = State::Running(Live {
                head,
                lease_at: Instant::now() + self.lease(),
            });
        }
        self.log.line(format_args!(
            "job {id}: started commit {commit}, script {script}, pid {pid}"
        ));
        tokio::spawn(Arc::clone(self).supervise(id.clone()));
        Ok(Started { job_id: id, commit })
    }

    /// Takes the job slot.
    async fn accept(&self, commit: &CommitId) -> Result<JobId, JobError> {
        let mut state = self.enter().await;
        if matches!(*state, State::Starting(_) | State::Running(_)) {
            return Err(JobError::Busy);
        }
        if !bundle_path(&self.config.bundles_dir, commit).is_file() {
            return Err(JobError::NoBundle);
        }
        let id: JobId = random_id()
            .ok()
            .and_then(|text| text.parse().ok())
            .ok_or_else(|| JobError::StartFailed("no random job id".into()))?;
        *state = State::Starting(Head {
            id: id.clone(),
            commit: commit.clone(),
            limit_at: Instant::now() + Duration::from_secs(self.config.job_limit_secs),
        });
        self.log
            .line(format_args!("job {id}: accepted commit {commit}"));
        Ok(id)
    }

    /// Makes the job's two folders and fills the first. The error is the reason for the caller.
    async fn check_out(&self, id: &JobId, commit: &CommitId) -> Result<CommitId, String> {
        let work = self.config.jobs_root.join(id.as_str());
        let scratch = self.config.scratch_root.join(id.as_str());
        let bundle = bundle_path(&self.config.bundles_dir, commit);
        let limits = Limits {
            max_bundle_bytes: self.config.max_bundle_bytes,
            ..Limits::default()
        };
        let commit = commit.clone();
        tokio::task::spawn_blocking(move || {
            for dir in [&work, &scratch] {
                fs::create_dir(dir).map_err(|error| format!("cannot make a folder: {error}"))?;
            }
            intake::checkout_bundle(&bundle, &commit, &work, &limits)
                .map(|checkout| checkout.commit)
                .map_err(|error| error.to_string())
        })
        .await
        .unwrap_or_else(|_| Err("the checkout panicked".into()))
    }
}
