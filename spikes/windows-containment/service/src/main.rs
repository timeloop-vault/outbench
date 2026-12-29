//! `ob-service console --config <path>` runs the service in the foreground. `ob-service service
//! --config <path>` is what the Windows service control manager starts.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use anyhow::{Context, Result, bail};
use service::Service;
use service::config::Config;

#[cfg(not(windows))]
#[path = "windows_service_stub.rs"]
mod wrapper;
#[cfg(windows)]
#[path = "win/service.rs"]
mod wrapper;

const USAGE: &str = "usage: ob-service console|service --config <path>";

/// How the program was started.
enum Command {
    Console { config: PathBuf },
    Service { config: PathBuf },
}

fn command() -> Result<Command> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next(), args.next(), args.next()) {
        (Some(verb), Some(flag), Some(path), None) if verb == "console" && flag == "--config" => {
            Ok(Command::Console {
                config: path.into(),
            })
        }
        (Some(verb), Some(flag), Some(path), None) if verb == "service" && flag == "--config" => {
            Ok(Command::Service {
                config: path.into(),
            })
        }
        _ => bail!(USAGE),
    }
}

fn run() -> Result<()> {
    match command()? {
        Command::Console { config } => {
            let config = Config::load(&config)?;
            let runtime = tokio::runtime::Runtime::new().context("cannot start the runtime")?;
            runtime.block_on(serve(config, ctrl_c(), |address| {
                println!("listening {address}");
            }))
        }
        Command::Service { config } => wrapper::run(config),
    }
}

async fn ctrl_c() {
    if tokio::signal::ctrl_c().await.is_err() {
        // Without the signal there is nothing to wait for but the server itself.
        std::future::pending::<()>().await;
    }
}

/// Serves until `stop` completes. `ready` is told the address once requests will be answered.
async fn serve(
    config: Config,
    stop: impl Future<Output = ()>,
    ready: impl FnOnce(SocketAddr),
) -> Result<()> {
    let listen = config.listen;
    let service = Service::new(config)?;
    let listener = tokio::net::TcpListener::bind(listen)
        .await
        .with_context(|| format!("cannot listen on {listen}"))?;
    let address = listener.local_addr().context("no local address")?;
    // The port is taken first, so that a second instance does not remove the files of a running
    // one. No request is accepted until the leftovers are gone.
    let cleaner = Arc::clone(&service);
    tokio::task::spawn_blocking(move || cleaner.remove_leftovers())
        .await
        .context("removing the leftovers failed")?;
    ready(address);
    service::http::serve(service, listener, stop)
        .await
        .context("the server failed")
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ob-service: {error:#}");
            ExitCode::FAILURE
        }
    }
}
