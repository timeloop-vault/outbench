//! Accepting, running and stopping the one job, and what is refused.

mod common;
#[path = "common/jobs.rs"]
mod jobs;
#[path = "common/names.rs"]
mod names;

use std::sync::Arc;

use common::Env;
use jobs::{Repo, assert_gone, start};
use names::names;
use proto::{CommitId, JobId, ScriptName};
use service::Service;
use service::job::{EndReason, JobError, StateName};
use service::launcher::{Launcher, LauncherError, Shot, Status, Stopped};

fn script() -> ScriptName {
    "smoke.txt".parse().unwrap()
}

fn assert_no_folders(env: &Env) {
    assert_eq!(names(&env.config.jobs_root), [""; 0]);
    assert_eq!(names(&env.config.scratch_root), [""; 0]);
}

#[tokio::test(start_paused = true)]
async fn there_is_no_job_at_first() {
    let env = Env::new();
    let service = env.service();
    assert_eq!(service.jobs.status().await.state, StateName::Idle);
    assert!(matches!(service.jobs.stop().await, Err(JobError::NoJob)));
    assert!(matches!(
        service.jobs.read_log(None).await,
        Err(JobError::NoJob)
    ));
    assert!(matches!(
        service.jobs.screenshot().await,
        Err(JobError::NoJob)
    ));
}

#[tokio::test(start_paused = true)]
async fn run_game_without_an_upload_is_refused() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let refused = service.jobs.run_game(repo.commit.clone(), script()).await;
    assert!(matches!(refused, Err(JobError::NoBundle)), "{refused:?}");
    assert_eq!(service.jobs.status().await.state, StateName::Idle);
    assert_no_folders(&env);
}

#[tokio::test(start_paused = true)]
async fn a_good_run_reports_the_verified_commit() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;
    assert_eq!(started.commit, repo.commit);

    let report = service.jobs.status().await;
    assert_eq!(report.state, StateName::Running);
    assert_eq!(report.job_id, Some(started.job_id.clone()));
    assert_eq!(report.commit, Some(repo.commit.clone()));
    assert_eq!(report.end_reason, None);
    assert_eq!(report.lease_secs_left, Some(env.config.lease_secs));
    assert!(env.config.jobs_root.join(started.job_id.as_str()).is_dir());
}

#[tokio::test(start_paused = true)]
async fn a_second_run_is_refused_while_a_job_is_open() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    repo.install(&env, &repo.commit, "main");
    let run = || service.jobs.run_game(repo.commit.clone(), script());

    // Both at once: one gets the slot, whichever it is.
    let (first, second) = tokio::join!(run(), run());
    let (ran, refused) = if first.is_ok() {
        (first, second)
    } else {
        (second, first)
    };
    let ran = ran.unwrap();
    assert!(matches!(refused, Err(JobError::Busy)), "{refused:?}");
    assert!(matches!(run().await, Err(JobError::Busy)));
    assert_eq!(names(&env.config.jobs_root), [ran.job_id.to_string()]);
    assert_eq!(service.jobs.status().await.job_id, Some(ran.job_id));
}

#[tokio::test(start_paused = true)]
async fn stop_ends_the_job_deletes_it_and_keeps_the_record() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;

    let report = service.jobs.stop().await.unwrap();
    assert_eq!(report.state, StateName::Ended);
    assert_eq!(report.end_reason, Some(EndReason::Stop));
    assert_eq!(report.exit_code, None);
    assert_eq!(report.job_processes_ended, Some(1));
    assert_eq!(report.launcher_error, None);
    assert_eq!(report.cleanup.as_ref().unwrap().not_deleted, []);
    assert_gone(&env, &started.job_id, &repo.commit);

    assert_eq!(service.jobs.status().await, report);
    assert_eq!(service.jobs.stop().await.unwrap(), report);

    // The slot is free again.
    let next = start(&env, &service, &repo).await;
    assert_ne!(next.job_id, started.job_id);
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_job_scratch_turned_into_a_link_is_removed_itself() {
    use std::fs;
    use std::os::unix::fs::symlink;

    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let started = start(&env, &service, &repo).await;

    // The job turns its scratch folder into a link to a folder of its own, with contents.
    let scratch = env.config.scratch_root.join(started.job_id.as_str());
    let target = env.config.shots_dir.with_file_name("target");
    fs::create_dir(&target).unwrap();
    let kept = target.join("kept");
    fs::write(&kept, b"keep me").unwrap();
    fs::remove_dir_all(&scratch).unwrap();
    symlink(&target, &scratch).unwrap();

    let report = service.jobs.stop().await.unwrap();
    assert_eq!(report.state, StateName::Ended);
    assert_eq!(report.cleanup.as_ref().unwrap().not_deleted, []);

    // The link is removed itself; the target and its contents are left alone.
    assert!(
        fs::symlink_metadata(&scratch).is_err(),
        "the link is still there"
    );
    assert_eq!(fs::read(&kept).unwrap(), b"keep me");
    assert_gone(&env, &started.job_id, &repo.commit);
}

async fn assert_refused_bundle(env: &Env, service: &Arc<Service>, commit: &CommitId) {
    let refused = service.jobs.run_game(commit.clone(), script()).await;
    assert!(matches!(refused, Err(JobError::Bundle(_))), "{refused:?}");
    let report = service.jobs.status().await;
    assert_eq!(report.state, StateName::Ended);
    assert_eq!(report.end_reason, Some(EndReason::StartFailed));
    assert_eq!(report.commit.as_ref(), Some(commit));
    assert_eq!(report.launcher_error, None);
    assert_gone(env, report.job_id.as_ref().unwrap(), commit);
    assert_no_folders(env);
}

#[tokio::test(start_paused = true)]
async fn a_bundle_with_a_prerequisite_is_refused_and_leaves_nothing() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    repo.install(&env, &repo.commit, "main~1..main");
    assert_refused_bundle(&env, &service, &repo.commit).await;
}

#[tokio::test(start_paused = true)]
async fn a_commit_that_is_not_in_the_bundle_is_refused_and_leaves_nothing() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let absent: CommitId = "1".repeat(40).parse().unwrap();
    repo.install(&env, &absent, "main");
    assert_refused_bundle(&env, &service, &absent).await;
}

/// A launcher that starts nothing and does not know the job afterwards.
struct RefusesStart;

impl Launcher for RefusesStart {
    fn start(&self, _: &JobId, _: &ScriptName) -> Result<u32, LauncherError> {
        Err(LauncherError::Refused("not today".into()))
    }

    fn stop(&self, _: &JobId) -> Result<Stopped, LauncherError> {
        Err(LauncherError::Refused("no such job".into()))
    }

    fn status(&self, _: &JobId) -> Result<Status, LauncherError> {
        unreachable!("no job runs")
    }

    fn screenshot(&self, _: &JobId) -> Result<Shot, LauncherError> {
        unreachable!("no job runs")
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_start_leaves_nothing_and_a_record() {
    let env = Env::new();
    let service = Service::with_launcher(env.config.clone(), Arc::new(RefusesStart)).unwrap();
    let repo = Repo::new();
    repo.install(&env, &repo.commit, "main");
    let refused = service.jobs.run_game(repo.commit.clone(), script()).await;
    assert!(
        matches!(refused, Err(JobError::StartFailed(_))),
        "{refused:?}"
    );
    let report = service.jobs.status().await;
    assert_eq!(report.end_reason, Some(EndReason::StartFailed));
    assert_gone(&env, report.job_id.as_ref().unwrap(), &repo.commit);
    assert_no_folders(&env);
}
