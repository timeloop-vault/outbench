//! One MCP session over streamable HTTP.

use std::time::Duration;

use anyhow::{Context, Result};
use rmcp::ServiceExt as _;
use rmcp::model::{CallToolRequestParams, CallToolResult};
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use serde_json::Value;

use crate::reply::{MAX_IMAGE_BYTES, MAX_TEXT_BYTES};

/// Longest wait for one call, so a silent server cannot hang the client.
const CALL_TIMEOUT: Duration = Duration::from_secs(120);
/// Room for the largest image as base64 and the largest text, with JSON escapes.
const MAX_REPLY_BYTES: usize = MAX_IMAGE_BYTES.div_ceil(3) * 4 + 8 * MAX_TEXT_BYTES;

pub struct Session(RunningService<RoleClient, ()>);

impl Session {
    pub async fn open(http: reqwest::Client, url: &str, token: &str) -> Result<Self> {
        // The transport adds "Bearer " itself, so it gets the bare credential.
        let config = StreamableHttpClientTransportConfig::with_uri(format!("{url}/mcp"))
            .auth_header(token)
            .max_json_response_size(MAX_REPLY_BYTES)
            .max_sse_event_size(MAX_REPLY_BYTES);
        let transport = StreamableHttpClientTransport::with_client(http, config);
        let service = tokio::time::timeout(CALL_TIMEOUT, ().serve(transport))
            .await
            .context("no answer to initialize")?
            .context("cannot open an MCP session")?;
        Ok(Self(service))
    }

    pub async fn call(&self, tool: &'static str, arguments: Value) -> Result<CallToolResult> {
        let mut params = CallToolRequestParams::new(tool);
        if let Value::Object(arguments) = arguments {
            params = params.with_arguments(arguments);
        }
        tokio::time::timeout(CALL_TIMEOUT, self.0.call_tool(params))
            .await
            .with_context(|| format!("no answer to {tool}"))?
            .with_context(|| format!("{tool} failed"))
    }

    /// Ends the session. The job, if any, is left to its lease.
    pub async fn close(self) {
        // The result is in hand; a failure to say goodbye changes nothing.
        let _ = tokio::time::timeout(Duration::from_secs(5), self.0.cancel()).await;
    }
}
