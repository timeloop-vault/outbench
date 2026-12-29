mod common;

use std::io::Write;
use std::path::{Path, PathBuf};

use common::{Fixture, long_text};
use intake::{IntakeError, Limits};

macro_rules! assert_refused {
    ($error:expr, $variant:pat) => {{
        let error = $error;
        assert!(matches!(error, $variant), "got {error:?}");
    }};
}

fn refused(fixture: &Fixture, bundle: &Path, commit: &str, limits: &Limits) -> IntakeError {
    fixture
        .intake(bundle, commit, limits)
        .0
        .expect_err("accepted")
}

fn blob(fixture: &Fixture, content: &[u8]) -> String {
    let out = fixture.git_raw(&["hash-object", "-w", "--stdin"], content);
    String::from_utf8(out).unwrap().trim_end().to_owned()
}

/// A tree from raw entries, without any of git's checks on names and modes.
fn tree(fixture: &Fixture, entries: &[(&str, &str, &str)]) -> String {
    let mut raw = Vec::new();
    for (mode, name, id) in entries {
        write!(raw, "{mode} {name}\0").unwrap();
        raw.extend(
            (0..40)
                .step_by(2)
                .map(|i| u8::from_str_radix(&id[i..i + 2], 16).unwrap()),
        );
    }
    let args = ["hash-object", "-w", "-t", "tree", "--literally", "--stdin"];
    String::from_utf8(fixture.git_raw(&args, &raw))
        .unwrap()
        .trim_end()
        .to_owned()
}

/// Commits `tree` on a branch of its own and bundles it.
fn bundle_tree(fixture: &Fixture, tree: &str) -> (PathBuf, String) {
    let commit = fixture.git(&["commit-tree", "-m", "made", tree]);
    fixture.git(&["update-ref", "refs/heads/made", &commit]);
    (fixture.bundle("made.bundle", &["refs/heads/made"]), commit)
}

/// Two commits that change one long file.
fn history() -> (Fixture, String, String) {
    let fixture = Fixture::new();
    let mut long = long_text();
    fixture.write("long.txt", long.as_bytes());
    fixture.write("dir/small.txt", b"small");
    let first = fixture.commit_all();
    long.push_str("one more\n");
    fixture.write("long.txt", long.as_bytes());
    let second = fixture.commit_all();
    (fixture, first, second)
}

#[test]
fn incomplete_bundles() {
    let (fixture, first, second) = history();
    let limits = Limits::default();

    let prerequisite = fixture.bundle("prerequisite.bundle", &["main~1..main"]);
    assert_refused!(
        refused(&fixture, &prerequisite, &second, &limits),
        IntakeError::Prerequisite
    );

    // The same content without the line that admits it.
    let range = format!("main\n^{first}\n");
    let thin = fixture.hand_bundle(&second, &["--revs", "--thin"], &range);
    assert_refused!(
        refused(&fixture, &thin, &second, &limits),
        IntakeError::ThinPack
    );

    let tree = fixture.git(&["rev-parse", &format!("{second}^{{tree}}")]);
    let no_blobs = fixture.hand_bundle(&second, &[], &format!("{second}\n{tree}\n"));
    assert_refused!(
        refused(&fixture, &no_blobs, &second, &limits),
        IntakeError::ObjectMissing
    );

    let empty = fixture.hand_bundle(&second, &[], "");
    assert_refused!(
        refused(&fixture, &empty, &second, &limits),
        IntakeError::CommitNotFound
    );
}

#[test]
fn wrong_ids() {
    let (fixture, _, second) = history();
    let bundle = fixture.bundle("good.bundle", &["main"]);
    let limits = Limits::default();
    let absent = "0123456789012345678901234567890123456789";
    assert_refused!(
        refused(&fixture, &bundle, absent, &limits),
        IntakeError::CommitNotFound
    );
    for object in ["^{tree}", ":long.txt"] {
        let id = fixture.git(&["rev-parse", &format!("{second}{object}")]);
        assert_refused!(
            refused(&fixture, &bundle, &id, &limits),
            IntakeError::NotACommit
        );
    }
}

#[test]
fn damaged_bundles() {
    let (fixture, _, second) = history();
    let good = std::fs::read(fixture.bundle("good.bundle", &["main"])).unwrap();
    let bad = fixture.path("bad.bundle");
    let refused = |bytes: &[u8]| {
        std::fs::write(&bad, bytes).unwrap();
        refused(&fixture, &bad, &second, &Limits::default())
    };

    assert_refused!(refused(b"garbage\n\n"), IntakeError::NotABundle);
    assert_refused!(
        refused(b"# v2 git bundle\ngarbage\n\n"),
        IntakeError::MalformedHeader
    );
    assert_refused!(
        refused(b"# v3 git bundle\n@object-format=sha1\n\n"),
        IntakeError::UnsupportedVersion
    );
    for length in [good.len() - 1, good.len() - 30, good.len() / 2] {
        assert_refused!(refused(&good[..length]), IntakeError::Pack(_));
    }
    let mut flipped = good.clone();
    let last = flipped.len() - 1;
    flipped[last] ^= 1;
    assert_refused!(refused(&flipped), IntakeError::Pack(_));
    let mut longer = good.clone();
    longer.push(0);
    assert_refused!(refused(&longer), IntakeError::TrailingData);
}

#[test]
fn limits() {
    let (fixture, _, second) = history();
    let bundle = fixture.bundle("good.bundle", &["main"]);
    let with = |change: fn(&mut Limits)| {
        let mut limits = Limits::default();
        change(&mut limits);
        refused(&fixture, &bundle, &second, &limits)
    };
    assert_refused!(
        with(|l| l.max_bundle_bytes = 100),
        IntakeError::BundleTooLarge
    );
    assert_refused!(with(|l| l.max_objects = 2), IntakeError::TooManyObjects);
    assert_refused!(
        with(|l| l.max_object_bytes = 1000),
        IntakeError::ObjectTooLarge
    );
    assert_refused!(
        with(|l| l.max_unpacked_bytes = 30_000),
        IntakeError::UnpackedTooLarge
    );
    assert_refused!(with(|l| l.max_entries = 2), IntakeError::TooManyEntries);
    assert_refused!(with(|l| l.max_depth = 0), IntakeError::TooDeep);
}

#[test]
fn work_must_be_empty() {
    let (fixture, _, second) = history();
    let bundle = fixture.bundle("good.bundle", &["main"]);
    let commit = second.parse().unwrap();
    let source = fixture.source();
    let result = intake::checkout_bundle(&bundle, &commit, &source, &Limits::default());
    assert_refused!(result.unwrap_err(), IntakeError::WorkNotEmpty);
}

/// The same small content many times over: a small pack, a large checkout.
#[test]
fn expansion_at_checkout() {
    let fixture = Fixture::new();
    let limits = Limits {
        max_unpacked_bytes: 10_000,
        max_entries: 50,
        ..Limits::default()
    };
    let content = blob(&fixture, &[b'x'; 1000]);
    let names: Vec<String> = (10..30).map(|i| format!("f{i}")).collect();
    let entries: Vec<_> = names
        .iter()
        .map(|name| ("100644", name.as_str(), content.as_str()))
        .collect();
    let flat = tree(&fixture, &entries);
    let (bundle, commit) = bundle_tree(&fixture, &flat);
    assert_refused!(
        refused(&fixture, &bundle, &commit, &limits),
        IntakeError::UnpackedTooLarge
    );

    let mut nested = tree(&fixture, &[]);
    for _ in 0..10 {
        nested = tree(
            &fixture,
            &[("40000", "a", &nested), ("40000", "b", &nested)],
        );
    }
    let (bundle, commit) = bundle_tree(&fixture, &nested);
    assert_refused!(
        refused(&fixture, &bundle, &commit, &limits),
        IntakeError::TooManyEntries
    );
}

#[test]
fn refused_entries() {
    type Expected = fn(&IntakeError) -> bool;
    let cases: &[(&str, &str, Expected)] = &[
        ("120000", "link", |e| matches!(e, IntakeError::Symlink)),
        ("160000", "module", |e| matches!(e, IntakeError::Submodule)),
        ("100644", ".GIT", |e| matches!(e, IntakeError::DotGit)),
        ("100644", ".git", |e| matches!(e, IntakeError::DotGit)),
        ("100644", "..", |e| matches!(e, IntakeError::DotName)),
        ("100644", ".", |e| matches!(e, IntakeError::DotName)),
        ("100644", "../out", |e| {
            matches!(e, IntakeError::BadCharacter)
        }),
        ("100644", r"..\out", |e| {
            matches!(e, IntakeError::BadCharacter)
        }),
        ("100644", "c:out", |e| {
            matches!(e, IntakeError::BadCharacter)
        }),
        ("100644", "dot.", |e| {
            matches!(e, IntakeError::TrailingDotOrSpace)
        }),
        ("100644", "space ", |e| {
            matches!(e, IntakeError::TrailingDotOrSpace)
        }),
        ("100644", "Nul.txt", |e| {
            matches!(e, IntakeError::ReservedName)
        }),
        ("100644", "com1", |e| matches!(e, IntakeError::ReservedName)),
        ("100644", "FINE", |e| {
            matches!(e, IntakeError::CaseCollision)
        }),
    ];
    let fixture = Fixture::new();
    let content = blob(&fixture, b"content");
    for (mode, name, expected) in cases {
        // A harmless file first: nothing may be written when a later entry is refused.
        let inner = tree(
            &fixture,
            &[("100644", "fine", &content), (mode, name, &content)],
        );
        let root = tree(
            &fixture,
            &[("100644", "first", &content), ("40000", "sub", &inner)],
        );
        let (bundle, commit) = bundle_tree(&fixture, &root);
        let (result, work) = fixture.intake(&bundle, &commit, &Limits::default());
        let error = result.expect_err(name);
        assert!(expected(&error), "{name:?}: {error:?}");
        let written = std::fs::read_dir(work.path().join("checkout")).unwrap();
        assert_eq!(written.count(), 0, "{name:?}");
    }
}

/// Trees that git itself will not walk, packed by naming the objects.
#[test]
fn unreadable_trees() {
    let fixture = Fixture::new();
    let content = blob(&fixture, b"content");
    let empty_name = tree(&fixture, &[("100644", "", &content)]);
    let args = ["hash-object", "-w", "-t", "tree", "--literally", "--stdin"];
    let garbage = fixture.git_raw(&args, b"garbage");
    let garbage = String::from_utf8(garbage).unwrap().trim_end().to_owned();

    let refusal = |root: &str| {
        let commit = fixture.git(&["commit-tree", "-m", "made", root]);
        let ids = format!("{commit}\n{root}\n{content}\n");
        let bundle = fixture.hand_bundle(&commit, &[], &ids);
        refused(&fixture, &bundle, &commit, &Limits::default())
    };
    assert_refused!(refusal(&empty_name), IntakeError::EmptyName);
    assert_refused!(refusal(&garbage), IntakeError::MalformedObject);
}
