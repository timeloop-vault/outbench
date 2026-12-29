//! The router: the bundle upload and the MCP endpoint, both behind the bearer check.

use std::io;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::middleware;
use axum::routing::put;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;

use crate::Service;
use crate::auth::require_bearer;
use crate::job::JobError;
use crate::tools::Tools;
use crate::upload::put_bundle;

pub fn router(service: Arc<Service>) -> Router {
    let tools = Tools::new(Arc::clone(&service.jobs));
    // The default config allows loopback Host headers only.
    let mcp = StreamableHttpService::new(
        move || Ok(tools.clone()),
        Arc::new(LocalSessionManager::default()),
        StreamableHttpServerConfig::default(),
    );
    Router::new()
        .route("/bundle/{commit}", put(put_bundle))
        .nest_service("/mcp", mcp)
        // Added last, so that it also covers unknown paths and methods.
        .layer(middleware::from_fn_with_state(
            Arc::clone(&service),
            require_bearer,
        ))
        .with_state(service)
}

/// Serves until `stop` completes, then ends a running job.
///
/// # Errors
///
/// When the server fails.
pub async fn serve(
    service: Arc<Service>,
    listener: TcpListener,
    stop: impl Future<Output = ()>,
) -> io::Result<()> {
    service.log.line(format_args!("started"));
    // Not a graceful shutdown: an open event stream would hold that up for ever.
    let served = tokio::select! {
        served = axum::serve(listener, router(Arc::clone(&service))) => served,
        () = stop => Ok(()),
    };
    // A job that is still being checked out can only be ended once it has started. No job is an
    // answer here, not a failure.
    while matches!(service.jobs.stop().await, Err(JobError::Starting)) {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    service.log.line(format_args!("stopped"));
    served
}
