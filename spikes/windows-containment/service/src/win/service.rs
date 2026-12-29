//! The service control manager side. Registration is the operator's job (`sc.exe`).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use service::config::Config;
use service::log::Log;
use tokio::sync::mpsc;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

const NAME: &str = "OutbenchSpikeService";
/// Start-up removes leftovers.
const START_HINT: Duration = Duration::from_secs(60);
/// Longer than the service waits for the launcher to stop a job.
const STOP_HINT: Duration = Duration::from_secs(240);

// The service entry point takes no user data, so it is passed through statics.
static CONFIG: OnceLock<PathBuf> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);

define_windows_service!(ffi_service_main, service_main);

/// Runs under the service control manager until it asks for a stop.
pub fn run(config: PathBuf) -> Result<()> {
    CONFIG
        .set(config)
        .map_err(|_| anyhow!("the service was already started"))?;
    service_dispatcher::start(NAME, ffi_service_main)?;
    ensure!(
        !FAILED.load(Ordering::SeqCst),
        "the service failed, see its log"
    );
    Ok(())
}

fn service_main(_arguments: Vec<OsString>) {
    if let Err(error) = serve_until_stopped() {
        FAILED.store(true, Ordering::SeqCst);
        // A service has no console. Without a config there is no log to write to either.
        if let Some(config) = CONFIG.get().and_then(|path| Config::load(path).ok())
            && let Ok(log) = Log::open(&config.log_file)
        {
            log.line(format_args!("the service failed: {error:#}"));
        }
    }
}

fn serve_until_stopped() -> Result<()> {
    // Room for one: a second stop request has nothing to add.
    let (stop, mut stopped) = mpsc::channel(1);
    let status = service_control_handler::register(NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            let _ = stop.try_send(());
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;
    let report = move |state, exit_code, wait_hint| {
        status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: if state == ServiceState::Running {
                ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
            } else {
                ServiceControlAccept::empty()
            },
            exit_code: ServiceExitCode::Win32(exit_code),
            checkpoint: 0,
            wait_hint,
            process_id: None,
        })
    };

    report(ServiceState::StartPending, 0, START_HINT)?;
    let result = CONFIG
        .get()
        .ok_or_else(|| anyhow!("no config path"))
        .and_then(|path| Ok(Config::load(path)?))
        .and_then(|config| {
            let runtime = tokio::runtime::Runtime::new().context("cannot start the runtime")?;
            let stop = async move {
                // A closed channel means no stop can arrive any more: stop then, too.
                stopped.recv().await;
                // The end of a job goes ahead whether or not this report is taken.
                let _ = report(ServiceState::StopPending, 0, STOP_HINT);
            };
            runtime.block_on(crate::serve(config, stop, |_| {
                let _ = report(ServiceState::Running, 0, Duration::ZERO);
            }))
        });
    // 1 is as good as any non-zero code; the reason is in the log.
    report(
        ServiceState::Stopped,
        u32::from(result.is_err()),
        Duration::ZERO,
    )?;
    result
}
