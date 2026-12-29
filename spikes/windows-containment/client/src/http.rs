//! The plain HTTP requests: the bundle upload and the two calls that must be refused. Also
//! builds the one HTTP client that the MCP transport uses too.

use std::time::Duration;

use anyhow::{Context, Result, ensure};
use proto::CommitId;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::{Client, StatusCode};
use serde_json::json;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Longest wait for a whole plain request, so a silent server cannot hang the client.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(300);

/// Sent by `raw-unauthorized`. No service should have it.
const WRONG_CREDENTIAL: &str = "wrong-credential-not-real";

/// A client that sends the credential nowhere but to the URL given: no proxy, no redirects.
pub fn client() -> Result<Client> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        // As rmcp's own default: reused connections can stall on delayed ACKs.
        .pool_max_idle_per_host(0)
        .connect_timeout(CONNECT_TIMEOUT)
        .build()
        .context("cannot set up the HTTP client")
}

pub async fn upload(
    client: &Client,
    url: &str,
    token: &str,
    commit: &CommitId,
    bundle: Vec<u8>,
) -> Result<()> {
    let status = client
        .put(format!("{url}/bundle/{commit}"))
        .bearer_auth(token)
        .header(CONTENT_TYPE, "application/octet-stream")
        .timeout(REQUEST_TIMEOUT)
        .body(bundle)
        .send()
        .await
        .context("cannot upload the bundle")?
        .status();
    ensure!(status.is_success(), "the bundle was refused: HTTP {status}");
    Ok(())
}

/// The status of an `initialize` request to `/mcp` with no credential, then with a wrong one.
pub async fn unauthorized(client: &Client, url: &str) -> Result<[StatusCode; 2]> {
    let initialize = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": {"name": "ob-client", "version": env!("CARGO_PKG_VERSION")},
        },
    })
    .to_string();
    let mut statuses = [StatusCode::OK; 2];
    for (status, credential) in statuses.iter_mut().zip([None, Some(WRONG_CREDENTIAL)]) {
        let mut request = client
            .post(format!("{url}/mcp"))
            .header(CONTENT_TYPE, "application/json")
            .header(ACCEPT, "application/json, text/event-stream")
            .timeout(REQUEST_TIMEOUT)
            .body(initialize.clone());
        if let Some(credential) = credential {
            request = request.bearer_auth(credential);
        }
        *status = request.send().await.context("cannot reach /mcp")?.status();
    }
    Ok(statuses)
}
