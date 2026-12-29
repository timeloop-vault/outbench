//! What each subcommand does.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use reqwest::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::args::{Args, Command};
use crate::mcp::Session;
use crate::output::emit;
use crate::reply::{self, Reply};
use crate::{bundle, http};

pub async fn run(args: Args) -> Result<()> {
    let client = http::client()?;
    if args.command == Command::RawUnauthorized {
        return raw_unauthorized(&client, &args.url).await;
    }
    let token_file = args.token_file.context("--token-file is required")?;
    let token = read_token(&token_file)?;

    // Before the session opens, so that a bad revision never reaches the service.
    let prepared = match &args.command {
        Command::Run { repo, rev, .. } => {
            let commit = bundle::resolve(repo, rev)?;
            let bytes = bundle::create(repo, &commit)?;
            eprintln!("uploading {commit} ({} bytes)", bytes.len());
            http::upload(&client, &args.url, &token, &commit, bytes).await?;
            Some(commit)
        }
        _ => None,
    };

    let session = Session::open(client, &args.url, &token).await?;
    let outcome = match args.command {
        Command::Run { script, .. } => {
            let commit = prepared.context("no commit was prepared")?;
            let arguments = json!({"commit": commit, "script": script});
            call(&session, "run_game", arguments, &token)
                .await
                .map(drop)
        }
        Command::Screenshot { out } => screenshot(&session, &out, &token).await,
        Command::Log { max_bytes } => {
            let arguments = max_bytes.map_or_else(|| json!({}), |n| json!({"max_bytes": n}));
            call(&session, "read_log", arguments, &token)
                .await
                .map(drop)
        }
        Command::Status => call(&session, "status", json!({}), &token).await.map(drop),
        Command::Stop => call(&session, "stop", json!({}), &token).await.map(drop),
        Command::Hold { interval } => hold(&session, interval, &token).await,
        Command::RawUnauthorized => bail!("handled above"),
    };
    session.close().await;
    outcome
}

/// The credential, trimmed. Errors name the file and never quote its content.
fn read_token(path: &Path) -> Result<String> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("cannot read the token file {}", path.display()))?;
    let token = text.trim();
    ensure!(
        !token.is_empty() && token.bytes().all(|b| b.is_ascii_graphic()),
        "the token file {} does not hold one token",
        path.display()
    );
    Ok(token.to_owned())
}

/// Calls a tool, prints its reply and fails when the tool reports an error.
async fn call(
    session: &Session,
    tool: &'static str,
    arguments: Value,
    token: &str,
) -> Result<Reply> {
    let reply = Reply::new(&session.call(tool, arguments).await?)?;
    emit(&reply.to_json(tool), Some(token))?;
    ensure!(!reply.is_error, "{tool} reported an error");
    Ok(reply)
}

async fn screenshot(session: &Session, out: &Path, token: &str) -> Result<()> {
    let result = session.call("screenshot", json!({})).await?;
    let reply = Reply::new(&result)?;
    if reply.is_error {
        emit(&reply.to_json("screenshot"), Some(token))?;
        bail!("screenshot reported an error");
    }
    let image = reply::png(&result)?;
    std::fs::write(out, &image).with_context(|| format!("cannot write {}", out.display()))?;

    let sha256 = Sha256::digest(&image)
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        });
    let server = reply.field("sha256");
    let matches = server
        .as_ref()
        .and_then(Value::as_str)
        .is_some_and(|theirs| theirs.eq_ignore_ascii_case(&sha256));
    let mut line = reply.to_json("screenshot");
    line["file"] = json!(out.display().to_string());
    line["size"] = json!(image.len());
    line["sha256"] = json!(sha256);
    line["server_sha256"] = json!(server);
    line["sha256_matches"] = json!(matches);
    emit(&line, Some(token))?;
    ensure!(
        matches,
        "the server reported no sha256 or one that differs from the image"
    );
    Ok(())
}

/// Calls `status` until the job has ended. Each call renews the lease, so stopping this process
/// lets it run out.
async fn hold(session: &Session, interval: Duration, token: &str) -> Result<()> {
    loop {
        if call(session, "status", json!({}), token).await?.job_ended() {
            return Ok(());
        }
        tokio::time::sleep(interval).await;
    }
}

async fn raw_unauthorized(client: &reqwest::Client, url: &str) -> Result<()> {
    let [none, wrong] = http::unauthorized(client, url).await?;
    let line = json!({"no_credential": none.as_u16(), "wrong_credential": wrong.as_u16()});
    emit(&line, None)?;
    ensure!(
        none == StatusCode::UNAUTHORIZED && wrong == StatusCode::UNAUTHORIZED,
        "the service did not answer 401 to both"
    );
    Ok(())
}
