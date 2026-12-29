//! Start-up and the accept loop, the same for the service and the console mode.

use std::os::windows::io::AsHandle;
use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::account::{self, Sid};
use super::caller::{self, Caller};
use super::event::Event;
use super::host::WinHost;
use super::pipe::Pipe;
use crate::config::Config;
use crate::dispatch::serve;
use crate::host::JobHost;
use crate::logging::{Log, untrusted};
use crate::sddl::pipe_sddl;

/// The exit code when the thread could not stop impersonating a client.
const EXIT_REVERT_FAILED: i32 = 3;

pub struct Server {
    log: Log,
    pipe: Pipe,
    allowed: Sid,
    job: Sid,
    config: Config,
}

impl Server {
    /// Loads the config and creates the pipe. Failures after the log is open are logged.
    ///
    /// # Errors
    ///
    /// When the config is refused, an account does not resolve or the pipe cannot be created.
    pub fn prepare(config_path: &Path, stop: Event) -> Result<Self> {
        let config = Config::load(config_path)?;
        let log = Log::append(&config.log_file).context("cannot open the log file")?;
        match open_pipe(&config, stop) {
            Ok((pipe, allowed, job)) => {
                log.line("listening");
                Ok(Self {
                    log,
                    pipe,
                    allowed,
                    job,
                    config,
                })
            }
            Err(error) => {
                log.line(&format!("start failed: {error:#}"));
                Err(error)
            }
        }
    }

    /// Serves one caller at a time until `stop` is set.
    ///
    /// # Errors
    ///
    /// When the pipe fails.
    pub fn run(mut self, stop: &Event) -> Result<()> {
        // Dropping the host ends an open job, on every way out of this function.
        let mut host = WinHost::new(&self.config, &self.job, &self.log);
        while !stop.is_set() {
            if let Err(error) = self.pipe.connect() {
                if stop.is_set() {
                    break;
                }
                self.log.line(&format!("cannot accept a client: {error}"));
                return Err(error.into());
            }
            handle_client(&mut self.pipe, &self.allowed, &mut host, &self.log);
            if let Err(error) = self.pipe.disconnect() {
                self.log.line(&format!("cannot disconnect: {error}"));
                return Err(error.into());
            }
        }
        self.log.line("stopped");
        Ok(())
    }
}

/// Runs in the foreground until the process is ended. Setting the pipe's owner to `SYSTEM`
/// normally needs this to run as `SYSTEM`.
///
/// # Errors
///
/// When the launcher cannot start or the pipe fails.
pub fn run_console(config_path: &Path) -> Result<()> {
    let stop = Event::new()?;
    Server::prepare(config_path, stop.clone())?.run(&stop)
}

fn open_pipe(config: &Config, stop: Event) -> Result<(Pipe, Sid, Sid)> {
    let allowed = Sid::of_user(&config.service_account)?;
    let job = Sid::of_user(&config.job_account)?;
    // Two spellings can name one account.
    ensure!(
        !allowed.same_as(&job),
        "service_account and job_account are the same account"
    );
    let descriptor = account::security_descriptor(&pipe_sddl(&allowed.text()?))?;
    let pipe = Pipe::create(proto::PIPE_NAME, &descriptor, stop)
        .context("cannot create the pipe; another program may hold its name")?;
    Ok((pipe, allowed, job))
}

fn handle_client(pipe: &mut Pipe, allowed: &Sid, host: &mut dyn JobHost, log: &Log) {
    let authorize = |pipe: &Pipe| match caller::identify(pipe.as_handle(), allowed) {
        Caller::Allowed => {
            log.line("caller accepted");
            true
        }
        Caller::Other(sid) => {
            log.line(&format!("caller refused: user {}", untrusted(&sid)));
            false
        }
        Caller::Unknown(error) => {
            log.line(&format!("caller refused: cannot identify it: {error}"));
            false
        }
        Caller::RevertFailed(error) => {
            log.line(&format!("cannot revert impersonation, exiting: {error}"));
            std::process::exit(EXIT_REVERT_FAILED);
        }
    };
    serve(pipe, authorize, host, log);
}
