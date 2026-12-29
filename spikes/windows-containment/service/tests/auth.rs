//! The bearer check over real HTTP.

mod common;
#[path = "common/names.rs"]
mod names;
#[path = "common/server.rs"]
mod server;

use common::{Env, TOKEN};
use names::names;
use reqwest::header::AUTHORIZATION;
use reqwest::{Method, StatusCode};
use server::{Server, log};

const COMMIT: &str = "0123456789012345678901234567890123456789";

fn routes() -> [(Method, String); 4] {
    [
        (Method::POST, "/mcp".to_owned()),
        (Method::GET, "/mcp".to_owned()),
        (Method::PUT, format!("/bundle/{COMMIT}")),
        (Method::GET, "/no-such-path".to_owned()),
    ]
}

#[tokio::test]
async fn anything_but_the_exact_credential_gets_401_with_an_empty_body() {
    let env = Env::new();
    let server = Server::start(env.service()).await;
    let wrong = [
        None,
        Some("Bearer sk-test-wrong".to_owned()),
        Some(format!("Basic {TOKEN}")),
        Some(format!("bearer {TOKEN}")),
        Some(TOKEN.to_owned()),
        Some("Bearer".to_owned()),
        Some(format!("Bearer {}", &TOKEN[..TOKEN.len() - 1])),
        Some(format!("Bearer {TOKEN}x")),
    ];
    for header in &wrong {
        for (method, path) in routes() {
            let mut request = server.request(method.clone(), &path);
            if let Some(value) = header {
                request = request.header(AUTHORIZATION, value);
            }
            let response = request.send().await.unwrap();
            let status = response.status();
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} {header:?}"
            );
            assert_eq!(response.bytes().await.unwrap(), "");
        }
    }
    assert_eq!(names(&env.config.bundles_dir), [""; 0]);
    assert!(!log(&env).contains("sk-test"));
}

#[tokio::test]
async fn the_right_token_passes_the_check_on_every_route() {
    let env = Env::new();
    let server = Server::start(env.service()).await;
    for (method, path) in routes() {
        let response = server
            .request(method.clone(), &path)
            .bearer_auth(TOKEN)
            .send()
            .await
            .unwrap();
        assert_ne!(
            response.status(),
            StatusCode::UNAUTHORIZED,
            "{method} {path}"
        );
        if path == "/no-such-path" {
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
        }
    }
    assert_eq!(names(&env.config.bundles_dir), [format!("{COMMIT}.bundle")]);
}

#[tokio::test]
async fn an_initialize_request_with_the_token_reaches_mcp() {
    let env = Env::new();
    let server = Server::start(env.service()).await;
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "test", "version": "0"}
        }
    });
    let response = server
        .request(Method::POST, "/mcp")
        .bearer_auth(TOKEN)
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .body(body.to_string())
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
}
