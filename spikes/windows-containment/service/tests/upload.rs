//! `PUT /bundle/{commit}`.

mod common;
#[path = "common/names.rs"]
mod names;
#[path = "common/server.rs"]
mod server;

use std::fs::{self, File};
use std::time::{Duration, SystemTime};

use common::{Env, TOKEN};
use names::names;
use reqwest::{Method, StatusCode};
use server::{Server, log};

fn commit(n: u8) -> String {
    format!("{n:040x}")
}

async fn put(server: &Server, commit: &str, body: Vec<u8>) -> StatusCode {
    server
        .request(Method::PUT, &format!("/bundle/{commit}"))
        .bearer_auth(TOKEN)
        .body(body)
        .send()
        .await
        .unwrap()
        .status()
}

#[tokio::test]
async fn a_good_upload_lands_under_the_commit_name() {
    let env = Env::new();
    let server = Server::start(env.service()).await;
    let body: Vec<u8> = (0..=255).cycle().take(100_000).collect();
    let status = put(&server, &commit(1), body.clone()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let dir = &env.config.bundles_dir;
    assert_eq!(names(dir), [format!("{}.bundle", commit(1))]);
    assert_eq!(fs::read(dir.join(&names(dir)[0])).unwrap(), body);
}

#[tokio::test]
async fn a_bad_commit_id_is_refused_and_cannot_forge_a_log_line() {
    let env = Env::new();
    let server = Server::start(env.service()).await;
    let bad = [
        "abc".to_owned(),
        "A".repeat(40),
        "g".repeat(40),
        "0".repeat(41),
        "..%2f..%2fescape".to_owned(),
        "x%0Aforged".to_owned(),
    ];
    for id in &bad {
        let status = put(&server, id, Vec::new()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{id}");
    }
    assert_eq!(names(&env.config.bundles_dir), [""; 0]);
    let log = log(&env);
    assert!(!log.lines().any(|line| line.starts_with("forged")), "{log}");
}

#[tokio::test]
async fn a_body_over_the_cap_gets_413_and_leaves_no_file() {
    let mut env = Env::new();
    env.config.max_bundle_bytes = 1000;
    let server = Server::start(env.service()).await;
    // One byte over, so that the server has read all that was sent when it answers.
    let status = put(&server, &commit(1), vec![0; 1001]).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(names(&env.config.bundles_dir), [""; 0]);

    let status = put(&server, &commit(2), vec![0; 1000]).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(
        names(&env.config.bundles_dir),
        [format!("{}.bundle", commit(2))]
    );
}

#[tokio::test]
async fn only_the_four_newest_bundles_are_kept() {
    let env = Env::new();
    let service = env.service();
    let dir = &env.config.bundles_dir;
    // Four stored bundles with times far apart; the lowest number is the newest of them.
    for n in 1..=4_u8 {
        let path = dir.join(format!("{}.bundle", commit(n)));
        fs::write(&path, b"old").unwrap();
        let written = SystemTime::UNIX_EPOCH + Duration::from_secs(1000 * u64::from(10 - n));
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(written)
            .unwrap();
    }
    let server = Server::start(service).await;
    let status = put(&server, &commit(9), b"new".to_vec()).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let kept: Vec<String> = [1, 2, 3, 9]
        .into_iter()
        .map(|n| format!("{}.bundle", commit(n)))
        .collect();
    assert_eq!(names(dir), kept);
}
