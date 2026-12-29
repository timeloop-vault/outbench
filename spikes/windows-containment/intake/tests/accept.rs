mod common;

use std::path::Path;

use common::{Fixture, long_text};
use intake::Limits;

/// All files below `directory`, as sorted `/`-separated relative paths.
fn files(directory: &Path, prefix: &str, out: &mut Vec<String>) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let entry = entry.unwrap();
        let name = format!("{prefix}{}", entry.file_name().to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            files(&entry.path(), &format!("{name}/"), out);
        } else {
            out.push(name);
        }
    }
    out.sort();
}

#[test]
fn checkout_equals_the_commit() {
    let fixture = Fixture::new();
    // Text that changes a little between the commits, so the pack holds a delta.
    let mut long = long_text();
    let binary: Vec<u8> = (0..=255).cycle().take(5000).collect();
    fixture.write("long.txt", long.as_bytes());
    fixture.write("a/b/c/deep.bin", &binary);
    fixture.write("empty", b"");
    let first = fixture.commit_all();
    long.push_str("one more\n");
    fixture.write("long.txt", long.as_bytes());
    fixture.write("a/new.txt", b"new\r\n");
    let second = fixture.commit_all();
    let bundle = fixture.bundle("good.bundle", &["main"]);

    for commit in [&first, &second] {
        let (result, work) = fixture.intake(&bundle, commit, &Limits::default());
        let result = result.unwrap();
        assert_eq!(result.commit.as_str(), commit);

        let listed = fixture.git(&["ls-tree", "-r", "--name-only", commit]);
        let expected: Vec<&str> = listed.lines().collect();
        let checkout = work.path().join("checkout");
        let mut written = Vec::new();
        files(&checkout, "", &mut written);
        assert_eq!(written, expected);

        let mut bytes = 0;
        for name in &written {
            let blob = fixture.git_raw(&["cat-file", "blob", &format!("{commit}:{name}")], b"");
            assert_eq!(std::fs::read(checkout.join(name)).unwrap(), blob, "{name}");
            bytes += blob.len() as u64;
        }
        assert_eq!(result.files, written.len() as u64);
        assert_eq!(result.bytes, bytes);
    }
}

#[test]
fn ref_deltas_within_the_pack_are_resolved() {
    let fixture = Fixture::new();
    let mut long = long_text();
    fixture.write("long.txt", long.as_bytes());
    fixture.commit_all();
    long.push_str("one more\n");
    fixture.write("long.txt", long.as_bytes());
    let commit = fixture.commit_all();
    // Without --delta-base-offset, pack-objects names delta bases by id.
    let bundle = fixture.hand_bundle(&commit, &["--revs"], "main\n");
    let (result, _work) = fixture.intake(&bundle, &commit, &Limits::default());
    assert_eq!(result.unwrap().files, 1);
}
