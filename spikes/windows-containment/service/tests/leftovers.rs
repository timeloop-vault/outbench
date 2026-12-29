//! The clean-up at start-up.

mod common;
#[path = "common/names.rs"]
mod names;

use std::fs;

use common::Env;
use names::names;

#[test]
fn what_an_earlier_run_left_is_removed() {
    let env = Env::new();
    let service = env.service();
    let config = &env.config;
    for root in [&config.jobs_root, &config.scratch_root] {
        let folder = root.join("0123456789abcdef").join("deep");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("left");
        fs::write(&file, b"x").unwrap();
        let mut permissions = fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&file, permissions).unwrap();
    }
    fs::write(config.shots_dir.join("job-1.png"), b"x").unwrap();
    let bundles = &config.bundles_dir;
    fs::write(bundles.join(".upload-0123"), b"x").unwrap();
    fs::write(bundles.join(format!("{}.bundle", "1".repeat(40))), b"x").unwrap();
    fs::write(bundles.join("unrelated.txt"), b"x").unwrap();

    service.remove_leftovers();

    assert_eq!(names(&config.jobs_root), [""; 0]);
    assert_eq!(names(&config.scratch_root), [""; 0]);
    assert_eq!(names(&config.shots_dir), [""; 0]);
    assert_eq!(names(bundles), ["unrelated.txt"]);
}

#[cfg(unix)]
#[test]
fn links_are_removed_and_their_targets_left_alone() {
    use std::os::unix::fs::symlink;

    let env = Env::new();
    let service = env.service();
    let config = &env.config;
    let target = config.shots_dir.with_file_name("target");
    fs::create_dir(&target).unwrap();
    let kept = target.join("kept");
    fs::write(&kept, b"keep me").unwrap();

    // Inside a seeded folder, and directly in each folder that is cleaned.
    for root in [&config.jobs_root, &config.scratch_root] {
        let folder = root.join("0123456789abcdef");
        fs::create_dir(&folder).unwrap();
        symlink(&target, folder.join("to-folder")).unwrap();
        symlink(&kept, folder.join("to-file")).unwrap();
        symlink(&target, root.join("direct")).unwrap();
    }
    symlink(&kept, config.shots_dir.join("shot.png")).unwrap();
    symlink(&target, config.shots_dir.join("folder.png")).unwrap();
    symlink(&kept, config.bundles_dir.join(".upload-link")).unwrap();
    symlink(&kept, config.bundles_dir.join("link.bundle")).unwrap();

    service.remove_leftovers();

    for dir in [
        &config.jobs_root,
        &config.scratch_root,
        &config.shots_dir,
        &config.bundles_dir,
    ] {
        assert_eq!(names(dir), [""; 0], "{}", dir.display());
    }
    assert_eq!(names(&target), ["kept"]);
    assert_eq!(fs::read(kept).unwrap(), b"keep me");
}
