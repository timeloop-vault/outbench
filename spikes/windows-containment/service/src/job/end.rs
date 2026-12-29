//! Ending a job, and the task that notices when one has to end.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use proto::JobId;
use tokio::time::Instant;

use super::{Cleanup, EndReason, EndRecord, Jobs, NotDeleted, State, bundle_path};
use crate::launcher::{Status, Stopped};
use crate::log::clip;
use crate::platform;

const POLL: Duration = Duration::from_secs(1);

impl Jobs {
    /// Ends a running job whose time limit or lease has run out.
    pub(super) async fn end_if_due(&self, state: &mut State) {
        let State::Running(live) = state else {
            return;
        };
        let now = Instant::now();
        let reason = if now >= live.head.limit_at {
            EndReason::TimeLimit
        } else if now >= live.lease_at {
            EndReason::LeaseExpired
        } else {
            return;
        };
        self.end(state, reason, None).await;
    }

    /// The one end path: stop, delete, record. Does nothing when no job is open.
    pub(super) async fn end(&self, state: &mut State, reason: EndReason, exit_code: Option<u32>) {
        let (head, launched) = match std::mem::replace(state, State::Idle) {
            State::Running(live) => (live.head, true),
            // A checkout that failed or a start that was refused.
            State::Starting(head) => (head, false),
            other => {
                *state = other;
                return;
            }
        };
        let id = head.id.clone();
        // After a refused start the launcher is told too, in case it got half way.
        let stopped = {
            let id = id.clone();
            self.launch(move |launcher| launcher.stop(&id)).await
        };
        let (stopped, launcher_error) = match stopped {
            Ok(stopped) => (Some(stopped), None),
            // A job that never started is one the launcher may well not know.
            Err(error) => (None, launched.then(|| error.to_string())),
        };
        let cleanup = self.delete(&id, &head.commit).await;
        let (stop_code, job_processes_ended, after_job) = match stopped {
            Some(Stopped {
                exit_code,
                job_processes_ended,
                after_job,
            }) => (exit_code, Some(job_processes_ended), Some(after_job)),
            None => (None, None, None),
        };
        let exit_code = exit_code.or(stop_code);
        self.log.line(format_args!(
            "job {id}: ended, {reason:?}, exit code {exit_code:?}"
        ));
        if let Some(error) = &launcher_error {
            self.log
                .line(format_args!("job {id}: stop failed: {}", clip(error)));
        }
        if let Some(after) = &after_job {
            self.log.line(format_args!(
                "job {id}: after job {:?}, {} left over, {} ended",
                after.mode,
                after.leftover.len(),
                after.ended
            ));
            for process in &after.leftover {
                self.log.line(format_args!(
                    "job {id}: left over pid {}, {}",
                    process.pid,
                    clip(&process.image)
                ));
            }
        }
        for left in &cleanup.not_deleted {
            self.log.line(format_args!(
                "job {id}: not deleted {}: {}",
                clip(&left.path),
                clip(&left.error)
            ));
        }
        *state = State::Ended(Box::new(EndRecord {
            job_id: head.id,
            commit: head.commit,
            end_reason: reason,
            exit_code,
            job_processes_ended,
            after_job,
            launcher_error,
            cleanup,
        }));
    }

    async fn delete(&self, id: &JobId, commit: &proto::CommitId) -> Cleanup {
        let work = self.config.jobs_root.join(id.as_str());
        let scratch = self.config.scratch_root.join(id.as_str());
        let bundle = bundle_path(&self.config.bundles_dir, commit);
        tokio::task::spawn_blocking(move || {
            let mut cleanup = Cleanup::default();
            // The unpacked pack files can be read-only. The job cannot write to this folder.
            platform::clear_readonly(&work);
            for folder in [work, scratch] {
                // The job can turn its folder into a link to elsewhere. `remove_dir_all`
                // removes a link or other reparse point itself and never follows it, so
                // the target's contents are left alone. See the note in `leftovers.rs`.
                note(&mut cleanup, &folder, fs::remove_dir_all(&folder));
            }
            note(&mut cleanup, &bundle, fs::remove_file(&bundle));
            cleanup
        })
        .await
        .unwrap_or_else(|_| Cleanup {
            not_deleted: vec![NotDeleted {
                path: "unknown".into(),
                error: "the cleanup panicked".into(),
            }],
        })
    }

    /// Watches one job until it is no longer the running one.
    pub(super) async fn supervise(self: Arc<Self>, id: JobId) {
        let mut poll_at = Instant::now() + POLL;
        loop {
            let wake = {
                let state = self.state.lock().await;
                match &*state {
                    State::Running(live) if live.head.id == id => {
                        poll_at.min(live.lease_at).min(live.head.limit_at)
                    }
                    _ => return,
                }
            };
            tokio::time::sleep_until(wake).await;

            let mut state = self.state.lock().await;
            if !matches!(&*state, State::Running(live) if live.head.id == id) {
                return;
            }
            self.end_if_due(&mut state).await;
            if !matches!(*state, State::Running(_)) {
                return;
            }
            if Instant::now() < poll_at {
                continue;
            }
            poll_at = Instant::now() + POLL;
            let status = {
                let id = id.clone();
                self.launch(move |launcher| launcher.status(&id)).await
            };
            match status {
                Ok(Status::Running { .. }) => {}
                Ok(Status::Exited { exit_code }) => {
                    self.end(&mut state, EndReason::GameExited, Some(exit_code))
                        .await;
                }
                Err(error) => {
                    self.log.line(format_args!(
                        "job {id}: status failed: {}",
                        clip(&error.to_string())
                    ));
                    self.end(&mut state, EndReason::LauncherLost, None).await;
                }
            }
        }
    }
}

/// Records a removal that failed. What is already gone is not a failure.
fn note(cleanup: &mut Cleanup, path: &Path, result: io::Result<()>) {
    match result {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            cleanup.not_deleted.push(NotDeleted {
                path: path.display().to_string(),
                error: error.to_string(),
            });
        }
        _ => {}
    }
}
