//! Makes a git bundle that holds one commit with its whole history, without writing to the
//! caller's repository.
//!
//! A temporary bare repository borrows the caller's objects through `objects/info/alternates`,
//! gets the one ref a bundle needs, and is deleted afterwards.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, anyhow, ensure};
use proto::CommitId;

/// The ref name inside the bundle.
const BUNDLE_REF: &str = "refs/heads/outbench";

/// Variables that would point git at another repository than the one named.
const GIT_ENV: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
];

/// Runs git in `dir` and returns its stdout without the final newline.
fn git<I, S>(dir: &Path, arguments: I) -> Result<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<OsStr>,
{
    let mut command = Command::new("git");
    command.arg("-C").arg(dir).args(arguments);
    for name in GIT_ENV {
        command.env_remove(name);
    }
    let output = command.output().context("cannot run git")?;
    ensure!(
        output.status.success(),
        "git failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    let mut text = String::from_utf8(output.stdout).context("git output is not UTF-8")?;
    text.truncate(text.trim_end_matches('\n').len());
    Ok(text)
}

/// The full id of the commit `rev` names in `repo`.
pub fn resolve(repo: &Path, rev: &str) -> Result<CommitId> {
    let spec = format!("{rev}^{{commit}}");
    let id = git(repo, ["rev-parse", "--verify", "--end-of-options", &spec])?;
    id.parse().map_err(|error| anyhow!("{error}"))
}

/// The bytes of a v2 bundle of `commit` with no prerequisites.
pub fn create(repo: &Path, commit: &CommitId) -> Result<Vec<u8>> {
    let shallow = git(repo, ["rev-parse", "--is-shallow-repository"])?;
    ensure!(
        shallow == "false",
        "a shallow repository cannot give a full bundle"
    );
    let objects = git(
        repo,
        [
            "rev-parse",
            "--path-format=absolute",
            "--git-path",
            "objects",
        ],
    )?;
    ensure!(
        !objects.contains('\n'),
        "the object folder's path has a newline"
    );

    // Removed with everything in it when dropped, also on an error.
    let work = tempfile::tempdir().context("cannot make a temporary folder")?;
    let bare = work.path().join("bare.git");
    git(
        work.path(),
        [
            "init",
            "--quiet",
            "--bare",
            "--template=",
            "--object-format=sha1",
            "bare.git",
        ],
    )?;
    let info = bare.join("objects").join("info");
    std::fs::create_dir_all(&info)?;
    std::fs::write(info.join("alternates"), format!("{objects}\n"))?;
    git(&bare, ["update-ref", BUNDLE_REF, commit.as_str()])?;
    git(
        &bare,
        [
            "bundle",
            "create",
            "--quiet",
            "--version=2",
            "../commit.bundle",
            BUNDLE_REF,
        ],
    )?;
    std::fs::read(work.path().join("commit.bundle")).context("cannot read the bundle")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(repo: &Path, message: &str) -> CommitId {
        std::fs::write(repo.join("file.txt"), message).unwrap();
        git(repo, ["add", "file.txt"]).unwrap();
        git(
            repo,
            [
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "--quiet",
                "--no-verify",
                "-m",
                message,
            ],
        )
        .unwrap();
        resolve(repo, "HEAD").unwrap()
    }

    /// The header lines, up to the empty line before the pack.
    fn header(bundle: &[u8]) -> Vec<String> {
        bundle
            .split(|&b| b == b'\n')
            .take_while(|line| !line.is_empty())
            .map(|line| String::from_utf8_lossy(line).into_owned())
            .collect()
    }

    #[test]
    fn full_bundle_of_an_older_commit_leaves_the_repository_alone() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(
            &repo,
            ["init", "--quiet", "--template=", "--object-format=sha1"],
        )
        .unwrap();
        let first = commit(&repo, "first");
        let second = commit(&repo, "second");
        commit(&repo, "third");
        let refs = git(&repo, ["for-each-ref"]).unwrap();

        let bundle = create(&repo, &second).unwrap();

        assert_eq!(
            header(&bundle),
            [
                "# v2 git bundle".to_owned(),
                format!("{second} {BUNDLE_REF}"),
            ]
        );
        assert_eq!(git(&repo, ["for-each-ref"]).unwrap(), refs);

        // An empty repository accepts it and has the whole history.
        let other = dir.path().join("other.git");
        std::fs::write(dir.path().join("test.bundle"), &bundle).unwrap();
        git(
            dir.path(),
            [
                "init",
                "--quiet",
                "--bare",
                "--template=",
                "--object-format=sha1",
                "other.git",
            ],
        )
        .unwrap();
        git(&other, ["bundle", "verify", "--quiet", "../test.bundle"]).unwrap();
        git(&other, ["fetch", "--quiet", "../test.bundle", BUNDLE_REF]).unwrap();
        git(&other, ["cat-file", "-e", first.as_str()]).unwrap();
    }

    #[test]
    fn a_revision_is_not_an_option() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), ["init", "--quiet", "--template="]).unwrap();
        assert!(resolve(dir.path(), "--all").is_err());
        assert!(resolve(dir.path(), "HEAD").is_err());
    }
}
