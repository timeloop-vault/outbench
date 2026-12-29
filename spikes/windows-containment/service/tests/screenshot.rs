//! `screenshot`: the picture is taken over from the shots folder and deleted there.

mod common;
#[path = "common/jobs.rs"]
mod jobs;
#[path = "common/names.rs"]
mod names;

use std::fmt::Write as _;
use std::fs;
use std::sync::Arc;

use common::Env;
use jobs::{Repo, assert_gone, start};
use names::names;
use proto::{JobId, ScriptName};
use service::Service;
use service::job::JobError;
use service::launcher::{Launcher, LauncherError, Shot, Status, Stopped};
use sha2::{Digest as _, Sha256};

fn hex_sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            write!(hex, "{byte:02x}").unwrap();
            hex
        })
}

#[tokio::test(start_paused = true)]
async fn returns_the_png_with_its_digest_and_deletes_the_file() {
    let env = Env::new();
    let service = env.service();
    let repo = Repo::new();
    let job = start(&env, &service, &repo).await.job_id;
    for _ in 0..2 {
        let shot = service.jobs.screenshot().await.unwrap();
        assert!(shot.png.starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(shot.png.ends_with(b"IEND\xae\x42\x60\x82"));
        assert_eq!(shot.sha256, hex_sha256(&shot.png));
        assert_eq!((shot.width, shot.height), (1, 1));
        assert_eq!(names(&env.config.shots_dir), [""; 0]);
    }
    service.jobs.stop().await.unwrap();
    assert_gone(&env, &job, &repo.commit);
    let gone = service.jobs.screenshot().await;
    assert!(matches!(gone, Err(JobError::Ended)), "{gone:?}");
}

/// A launcher that names a file of the test's choice as the screenshot.
struct Names(String);

impl Launcher for Names {
    fn start(&self, _: &JobId, _: &ScriptName) -> Result<u32, LauncherError> {
        Ok(1)
    }

    fn stop(&self, _: &JobId) -> Result<Stopped, LauncherError> {
        Err(LauncherError::Refused("nothing to stop".into()))
    }

    fn status(&self, _: &JobId) -> Result<Status, LauncherError> {
        Ok(Status::Running {
            active_processes: 1,
        })
    }

    fn screenshot(&self, _: &JobId) -> Result<Shot, LauncherError> {
        Ok(Shot {
            file_name: self.0.clone(),
            width: 1,
            height: 1,
        })
    }
}

async fn naming(env: &Env, name: &str) -> (Arc<Service>, Repo) {
    let launcher = Arc::new(Names(name.to_owned()));
    let service = Service::with_launcher(env.config.clone(), launcher).unwrap();
    let repo = Repo::new();
    start(env, &service, &repo).await;
    (service, repo)
}

#[tokio::test(start_paused = true)]
async fn a_file_name_that_leaves_the_shots_folder_is_refused() {
    let env = Env::new();
    let outside = env.config.shots_dir.with_file_name("outside.png");
    fs::write(&outside, b"not a shot").unwrap();
    for name in ["../outside.png", outside.to_str().unwrap()] {
        let (service, _repo) = naming(&env, name).await;
        let refused = service.jobs.screenshot().await;
        assert!(matches!(refused, Err(JobError::File(_))), "{refused:?}");
        assert_eq!(fs::read(&outside).unwrap(), b"not a shot");
        service.jobs.stop().await.unwrap();
    }
}

#[cfg(unix)]
#[tokio::test(start_paused = true)]
async fn a_symlink_as_a_shot_is_refused_and_only_the_link_removed() {
    let env = Env::new();
    let (service, _repo) = naming(&env, "shot.png").await;
    let link = env.config.shots_dir.join("shot.png");
    std::os::unix::fs::symlink(&env.config.credential_file, link).unwrap();
    let refused = service.jobs.screenshot().await;
    assert!(matches!(refused, Err(JobError::File(_))), "{refused:?}");
    assert_eq!(names(&env.config.shots_dir), [""; 0]);
    assert!(env.config.credential_file.is_file());
}
