//! `read_log`: the job writes this file, so nothing about it is trusted.

mod common;
#[path = "common/jobs.rs"]
mod jobs;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use common::Env;
use jobs::{Repo, assert_gone, start};
use proto::JobId;
use service::Service;
use service::job::{JobError, StateName};

struct Running {
    env: Env,
    service: Arc<Service>,
    repo: Repo,
    job: JobId,
    log: PathBuf,
}

async fn running() -> Running {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let job = start(&env, &service, &repo).await.job_id;
    let log = env.config.scratch_root.join(job.as_str()).join("game.log");
    Running {
        env,
        service,
        repo,
        job,
        log,
    }
}

#[tokio::test(start_paused = true)]
async fn returns_the_tail_within_the_cap() {
    let run = running().await;
    fs::write(&run.log, b"0123456789").unwrap();
    let tail = run.service.jobs.read_log(Some(4)).await.unwrap();
    assert_eq!((tail.log.as_str(), tail.truncated), ("6789", true));
    assert_eq!(tail.job_id, run.job);
    let all = run.service.jobs.read_log(Some(10)).await.unwrap();
    assert_eq!((all.log.as_str(), all.truncated), ("0123456789", false));
}

#[tokio::test(start_paused = true)]
async fn the_default_is_64_kib_and_the_most_is_1_mib() {
    let run = running().await;
    fs::write(&run.log, vec![b'a'; 2 << 20]).unwrap();
    let default = run.service.jobs.read_log(None).await.unwrap();
    assert_eq!((default.log.len(), default.truncated), (64 << 10, true));
    let most = run.service.jobs.read_log(Some(u64::MAX)).await.unwrap();
    assert!(most.truncated);
    assert!(serde_json::to_string(&most).unwrap().len() <= 1 << 20);
}

#[tokio::test(start_paused = true)]
async fn text_that_grows_as_json_still_fits_in_1_mib() {
    let run = running().await;
    // A control byte takes six bytes as JSON, an invalid byte three as a replacement.
    for byte in [1, 0xff] {
        fs::write(&run.log, vec![byte; 1 << 20]).unwrap();
        let tail = run.service.jobs.read_log(Some(1 << 20)).await.unwrap();
        assert!(tail.truncated);
        assert_ne!(tail.log, "");
        assert!(serde_json::to_string(&tail).unwrap().len() <= 1 << 20);
    }
}

#[tokio::test(start_paused = true)]
async fn invalid_utf8_is_replaced() {
    let run = running().await;
    fs::write(&run.log, b"a\xff\xfeb").unwrap();
    let tail = run.service.jobs.read_log(None).await.unwrap();
    assert_eq!(tail.log, "a\u{fffd}\u{fffd}b");
}

#[tokio::test(start_paused = true)]
async fn a_log_that_is_not_there_is_empty() {
    let run = running().await;
    fs::remove_file(&run.log).unwrap();
    let tail = run.service.jobs.read_log(None).await.unwrap();
    assert_eq!((tail.log.as_str(), tail.truncated), ("", false));
}

#[tokio::test(start_paused = true)]
async fn a_directory_in_place_of_the_log_is_refused() {
    let run = running().await;
    fs::remove_file(&run.log).unwrap();
    fs::create_dir(&run.log).unwrap();
    let refused = run.service.jobs.read_log(None).await;
    assert!(matches!(refused, Err(JobError::File(_))), "{refused:?}");
    assert!(service::job::open_untrusted_log(&run.log).is_err());
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_symlink_in_place_of_the_log_is_refused() {
    let run = running().await;
    fs::remove_file(&run.log).unwrap();
    std::os::unix::fs::symlink(&run.env.config.credential_file, &run.log).unwrap();
    let refused = run.service.jobs.read_log(None).await;
    assert!(matches!(refused, Err(JobError::File(_))), "{refused:?}");
    assert!(service::job::open_untrusted_log(&run.log).is_err());
}

#[tokio::test(start_paused = true)]
async fn after_the_end_it_says_that_the_folder_is_gone() {
    let run = running().await;
    run.service.jobs.stop().await.unwrap();
    assert_gone(&run.env, &run.job, &run.repo.commit);
    let gone = run.service.jobs.read_log(None).await;
    assert!(matches!(gone, Err(JobError::Ended)), "{gone:?}");
}

#[tokio::test(start_paused = true)]
async fn a_stop_runs_while_the_log_is_being_read() {
    // The job can hold its log so that the read blocks. The read must not hold the state
    // lock, so the stop goes ahead while the read is under way, and the read still ends,
    // with the log or empty once the folder is gone.
    let run = running().await;
    fs::write(&run.log, b"0123456789").unwrap();
    let (read, stopped) = tokio::join!(run.service.jobs.read_log(None), run.service.jobs.stop(),);
    assert!(read.is_ok(), "{read:?}");
    assert_eq!(stopped.unwrap().state, StateName::Ended);
}
