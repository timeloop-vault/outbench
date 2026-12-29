//! Fixtures made with the local `git`, which these tests require.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use intake::{Checkout, IntakeError, Limits, checkout_bundle};
use tempfile::TempDir;

/// Text long enough that a small change to it is stored as a delta.
pub fn long_text() -> String {
    let mut text = String::new();
    for line in 0..2000 {
        writeln!(text, "line {line}").unwrap();
    }
    text
}

/// A temporary directory with a source repository, bundles and work directories.
pub struct Fixture {
    root: TempDir,
}

impl Fixture {
    pub fn new() -> Self {
        let fixture = Self {
            root: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir(fixture.source()).unwrap();
        fixture.git(&["init", "--quiet", "--initial-branch=main"]);
        fixture
    }

    pub fn source(&self) -> PathBuf {
        self.root.path().join("source")
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    /// Runs git in the source repository, away from the user's configuration.
    pub fn git_raw(&self, args: &[&str], stdin: &[u8]) -> Vec<u8> {
        let mut child = Command::new("git")
            .args(args)
            .current_dir(self.source())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.path("no-config"))
            .env("GIT_AUTHOR_NAME", "test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("these tests need git on PATH");
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    pub fn git(&self, args: &[&str]) -> String {
        String::from_utf8(self.git_raw(args, b""))
            .unwrap()
            .trim_end()
            .to_owned()
    }

    pub fn write(&self, name: &str, content: &[u8]) {
        let path = self.source().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }

    pub fn commit_all(&self) -> String {
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "--message=change"]);
        self.git(&["rev-parse", "HEAD"])
    }

    pub fn bundle(&self, name: &str, revisions: &[&str]) -> PathBuf {
        let path = self.path(name);
        let mut args = vec!["bundle", "create", "--quiet", path.to_str().unwrap()];
        args.extend(revisions);
        self.git(&args);
        path
    }

    /// A bundle put together by hand, around a pack made with `git pack-objects`.
    pub fn hand_bundle(&self, commit: &str, pack_args: &[&str], stdin: &str) -> PathBuf {
        let mut bytes = format!("# v2 git bundle\n{commit} refs/heads/main\n\n").into_bytes();
        let mut args = vec!["pack-objects", "--stdout", "--quiet"];
        args.extend(pack_args);
        bytes.extend(self.git_raw(&args, stdin.as_bytes()));
        let path = self.path("hand.bundle");
        std::fs::write(&path, bytes).unwrap();
        path
    }

    /// Runs intake into a new work directory, which is returned too.
    pub fn intake(
        &self,
        bundle: &Path,
        commit: &str,
        limits: &Limits,
    ) -> (Result<Checkout, IntakeError>, TempDir) {
        let work = tempfile::tempdir_in(self.root.path()).unwrap();
        let result = checkout_bundle(bundle, &commit.parse().unwrap(), work.path(), limits);
        (result, work)
    }
}
