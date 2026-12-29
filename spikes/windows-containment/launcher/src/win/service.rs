//! The service control manager side. Registration is the operator's job (`sc.exe`).

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Result, anyhow, ensure};
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

use super::event::Event;
use super::server::Server;

const NAME: &str = "OutbenchSpikeLauncher";

// The service entry point takes no user data, so it is passed through statics.
static CONFIG: OnceLock<PathBuf> = OnceLock::new();
static FAILED: AtomicBool = AtomicBool::new(false);

define_windows_service!(ffi_service_main, service_main);

/// Runs under the service control manager until it asks for a stop.
///
/// # Errors
///
/// When the process was not started as a service, or the service failed.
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
    if serve_until_stopped().is_err() {
        FAILED.store(true, Ordering::SeqCst);
    }
}

fn serve_until_stopped() -> Result<()> {
    let stop = Event::new()?;
    let on_control = stop.clone();
    let status = service_control_handler::register(NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            on_control.set();
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;
    let report = |state, exit_code| {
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
            wait_hint: Duration::from_secs(10),
            process_id: None,
        })
    };

    report(ServiceState::StartPending, 0)?;
    let result = CONFIG
        .get()
        .ok_or_else(|| anyhow!("no config path"))
        .and_then(|path| Server::prepare(path, stop.clone()))
        .and_then(|server| {
            report(ServiceState::Running, 0)?;
            server.run(&stop)
        });
    // 1 is as good as any non-zero code; the reason is in the log.
    report(ServiceState::Stopped, u32::from(result.is_err()))?;
    result
}
