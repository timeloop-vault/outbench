//! What ends a job without a call for it. The clock is paused: time passes only when a test
//! advances it, or when everything waits for a timer.

mod common;
#[path = "common/jobs.rs"]
mod jobs;

use std::sync::Arc;
use std::time::Duration;

use common::Env;
use jobs::{Repo, assert_gone, start};
use proto::{JobId, ScriptName};
use service::Service;
use service::fake::FakeLauncher;
use service::job::{EndReason, StateName};
use service::launcher::{Launcher, LauncherError, Shot, Status, Stopped};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{Instant, advance};

/// The fake launcher, which tells the test when it is told to stop.
struct Watched {
    fake: FakeLauncher,
    lost: bool,
    stopped: UnboundedSender<JobId>,
}

impl Launcher for Watched {
    fn start(&self, job: &JobId, script: &ScriptName) -> Result<u32, LauncherError> {
        self.fake.start(job, script)
    }

    fn stop(&self, job: &JobId) -> Result<Stopped, LauncherError> {
        let stopped = self.fake.stop(job);
        // The test may have gone on without listening.
        let _ = self.stopped.send(job.clone());
        stopped
    }

    fn status(&self, job: &JobId) -> Result<Status, LauncherError> {
        if self.lost {
            return Err(LauncherError::Lost("gone".into()));
        }
        self.fake.status(job)
    }

    fn screenshot(&self, job: &JobId) -> Result<Shot, LauncherError> {
        self.fake.screenshot(job)
    }
}

fn watched(
    env: &Env,
    exit_after_polls: Option<u32>,
    lost: bool,
) -> (Arc<Service>, UnboundedReceiver<JobId>) {
    let (stopped, receiver) = unbounded_channel();
    let fake = FakeLauncher::new(
        env.config.scratch_root.clone(),
        env.config.shots_dir.clone(),
        exit_after_polls,
    );
    let launcher = Watched {
        fake,
        lost,
        stopped,
    };
    let service = Service::with_launcher(env.config.clone(), Arc::new(launcher)).unwrap();
    (service, receiver)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

#[tokio::test(start_paused = true)]
async fn a_job_that_nobody_asks_about_ends_when_the_lease_runs_out() {
    let env = Env::new();
    let (service, mut stopped) = watched(&env, None, false);
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;
    let from = Instant::now();

    advance(secs(env.config.lease_secs - 1)).await;
    assert!(stopped.try_recv().is_err());
    advance(secs(1)).await;
    // No call is made: the service has to notice by itself.
    assert_eq!(stopped.recv().await, Some(started.job_id.clone()));
    assert!(from.elapsed() >= secs(env.config.lease_secs));

    let report = service.jobs.status().await;
    assert_eq!(report.state, StateName::Ended);
    assert_eq!(report.end_reason, Some(EndReason::LeaseExpired));
    assert_gone(&env, &started.job_id, &repo.commit);
    assert_eq!(service.jobs.status().await, report);
}

#[tokio::test(start_paused = true)]
async fn each_tool_call_renews_the_lease() {
    let env = Env::new();
    let (service, mut stopped) = watched(&env, None, false);
    let repo = Repo::new();
    start(&env, &service, &repo).await;
    let almost = secs(env.config.lease_secs - 1);

    advance(almost).await;
    assert_eq!(service.jobs.status().await.state, StateName::Running);
    advance(almost).await;
    service.jobs.read_log(None).await.unwrap();
    advance(almost).await;
    service.jobs.screenshot().await.unwrap();
    advance(almost).await;
    assert_eq!(service.jobs.status().await.state, StateName::Running);
    assert!(stopped.try_recv().is_err());
}

#[tokio::test(start_paused = true)]
async fn a_call_after_the_lease_ran_out_does_not_revive_the_job() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    start(&env, &service, &repo).await;
    advance(secs(env.config.lease_secs)).await;
    let report = service.jobs.status().await;
    assert_eq!(report.end_reason, Some(EndReason::LeaseExpired));
}

#[tokio::test(start_paused = true)]
async fn the_time_limit_ends_a_job_that_is_still_asked_about() {
    let mut env = Env::new();
    env.config.job_limit_secs = 150;
    let (service, mut stopped) = watched(&env, None, false);
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;
    let from = Instant::now();

    for _ in 0..2 {
        advance(secs(50)).await;
        assert_eq!(service.jobs.status().await.state, StateName::Running);
    }
    advance(secs(49)).await;
    assert_eq!(service.jobs.status().await.state, StateName::Running);
    assert!(stopped.try_recv().is_err());
    advance(secs(1)).await;
    let report = service.jobs.status().await;
    assert_eq!(report.end_reason, Some(EndReason::TimeLimit));
    assert!(from.elapsed() >= secs(150));
    assert_gone(&env, &started.job_id, &repo.commit);
}

#[tokio::test(start_paused = true)]
async fn an_exit_of_the_game_ends_the_job_with_its_code() {
    let env = Env::new();
    let (service, mut stopped) = watched(&env, Some(3), false);
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;

    assert_eq!(stopped.recv().await, Some(started.job_id.clone()));
    let report = service.jobs.status().await;
    assert_eq!(report.end_reason, Some(EndReason::GameExited));
    assert_eq!(report.exit_code, Some(7));
    assert_gone(&env, &started.job_id, &repo.commit);
}

#[tokio::test(start_paused = true)]
async fn a_lost_launcher_ends_the_job() {
    let env = Env::new();
    let (service, mut stopped) = watched(&env, None, true);
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;

    assert_eq!(stopped.recv().await, Some(started.job_id.clone()));
    let report = service.jobs.status().await;
    assert_eq!(report.end_reason, Some(EndReason::LauncherLost));
    assert_gone(&env, &started.job_id, &repo.commit);
}
