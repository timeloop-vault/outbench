//! Real bundles made with the local `git`, which these tests require, and running jobs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use proto::{CommitId, JobId};
use service::Service;
use service::job::{Started, bundle_path};
use tempfile::TempDir;

use crate::common::Env;

/// A source repository with two commits of a `scripts/smoke.txt`; `commit` is the second.
pub struct Repo {
    root: TempDir,
    pub commit: CommitId,
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(root.join("source"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", root.join("no-config"))
        .env("GIT_AUTHOR_NAME", "test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("these tests need git on PATH");
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .trim_end()
        .to_owned()
}

fn commit_file(root: &Path, content: &str) -> CommitId {
    let scripts = root.join("source").join("scripts");
    fs::create_dir_all(&scripts).unwrap();
    fs::write(scripts.join("smoke.txt"), content).unwrap();
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "--message=change"]);
    git(root, &["rev-parse", "HEAD"]).parse().unwrap()
}

impl Repo {
    pub fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("source")).unwrap();
        git(root.path(), &["init", "--quiet", "--initial-branch=main"]);
        commit_file(root.path(), "wait 1\n");
        let commit = commit_file(root.path(), "wait 2\n");
        Self { root, commit }
    }

    /// Puts a bundle of `revisions` where an upload of `commit` would put it.
    pub fn install(&self, env: &Env, commit: &CommitId, revisions: &str) -> PathBuf {
        let made = self.root.path().join("made.bundle");
        git(
            self.root.path(),
            &[
                "bundle",
                "create",
                "--quiet",
                made.to_str().unwrap(),
                revisions,
            ],
        );
        let to = bundle_path(&env.config.bundles_dir, commit);
        fs::copy(made, &to).unwrap();
        to
    }
}

/// Uploads the repository's commit and runs it.
pub async fn start(env: &Env, service: &Arc<Service>, repo: &Repo) -> Started {
    repo.install(env, &repo.commit, "main");
    service
        .jobs
        .run_game(repo.commit.clone(), "smoke.txt".parse().unwrap())
        .await
        .unwrap()
}

/// The job folder, the scratch folder and the bundle are no longer there.
pub fn assert_gone(env: &Env, job: &JobId, commit: &CommitId) {
    for path in [
        env.config.jobs_root.join(job.as_str()),
        env.config.scratch_root.join(job.as_str()),
        bundle_path(&env.config.bundles_dir, commit),
    ] {
        assert!(!path.exists(), "still there: {}", path.display());
    }
}
