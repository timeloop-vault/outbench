//! `PUT /bundle/{commit}`: the body goes to a temporary file, capped while it arrives, and is
//! then renamed to `<commit>.bundle`. The content is checked later, by intake.

use std::path::{Path as FsPath, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use futures_util::StreamExt as _;
use proto::CommitId;
use tokio::io::AsyncWriteExt as _;

use crate::Service;
use crate::job::{bundle_path, random_id};
use crate::leftovers::cap_bundles;
use crate::log::clip;

enum Failure {
    TooLarge,
    Body,
    Io(std::io::Error),
}

impl From<std::io::Error> for Failure {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

/// Removes the temporary file, also when the request is dropped half way.
struct Temporary(Option<PathBuf>);

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            // Nothing to do when it cannot be removed; it is never read as a bundle.
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(crate) async fn put_bundle(
    State(service): State<Arc<Service>>,
    Path(commit): Path<String>,
    body: Body,
) -> StatusCode {
    let Ok(commit) = commit.parse::<CommitId>() else {
        service
            .log
            .line(format_args!("upload refused: bad commit {}", clip(&commit)));
        return StatusCode::BAD_REQUEST;
    };
    let config = &service.config;
    let to = bundle_path(&config.bundles_dir, &commit);
    match receive(body, &config.bundles_dir, &to, config.max_bundle_bytes).await {
        Ok(bytes) => {
            service
                .log
                .line(format_args!("bundle {commit} received, {bytes} bytes"));
            let (dir, log) = (config.bundles_dir.clone(), Arc::clone(&service.log));
            let capped = tokio::task::spawn_blocking(move || cap_bundles(&dir, &to, &log)).await;
            if capped.is_err() {
                service.log.line(format_args!("capping the bundles failed"));
            }
            StatusCode::NO_CONTENT
        }
        Err(Failure::TooLarge) => {
            service
                .log
                .line(format_args!("upload of {commit} refused: too large"));
            StatusCode::PAYLOAD_TOO_LARGE
        }
        Err(Failure::Body) => {
            service
                .log
                .line(format_args!("upload of {commit} broke off"));
            StatusCode::BAD_REQUEST
        }
        Err(Failure::Io(error)) => {
            service
                .log
                .line(format_args!("upload of {commit} failed: {error}"));
            StatusCode::INTERNAL_SERVER_ERROR
        }
    }
}

async fn receive(body: Body, dir: &FsPath, to: &FsPath, max: u64) -> Result<u64, Failure> {
    let path = dir.join(format!(".upload-{}", random_id()?));
    let mut file = tokio::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .await?;
    let mut temporary = Temporary(Some(path.clone()));
    let mut stream = body.into_data_stream();
    let mut size: u64 = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|_| Failure::Body)?;
        size = size.saturating_add(chunk.len() as u64);
        if size > max {
            return Err(Failure::TooLarge);
        }
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    drop(file);
    tokio::fs::rename(&path, to).await?;
    temporary.0 = None;
    Ok(size)
}
