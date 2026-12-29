//! The real [`JobHost`]: one job at a time, in the logged-on session, inside a job object.

use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, ensure};
use proto::{JobId, Response, ScriptName};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;

use super::account::Sid;
use super::environment::Environment;
use super::job::JobObject;
use super::process::{self, Suspended};
use super::{after_job, caller, helper, processes, session};
use crate::census::Seen;
use crate::config::{Config, UiLimits};
use crate::host::JobHost;
use crate::logging::{Log, untrusted};
use crate::plan::{Plan, join, plan};
use crate::shot;

/// The longest wait for a terminated job to become empty.
const END_WAIT: Duration = Duration::from_secs(10);
const END_POLL: Duration = Duration::from_millis(50);
/// The wait for the first process to be signalled once its job is empty.
const EXIT_WAIT_MS: u32 = 1000;

struct OpenJob {
    id: JobId,
    job: JobObject,
    /// The process that was started.
    first: OwnedHandle,
    /// What the job account ran just before the start.
    baseline: Vec<Seen>,
    session: u32,
}

pub struct WinHost<'a> {
    config: &'a Config,
    job_user: &'a Sid,
    log: &'a Log,
    open: Option<OpenJob>,
    /// Screenshots asked for so far, to give each its own file name.
    shots: u32,
}

impl<'a> WinHost<'a> {
    pub fn new(config: &'a Config, job_user: &'a Sid, log: &'a Log) -> Self {
        Self {
            config,
            job_user,
            log,
            open: None,
            shots: 0,
        }
    }

    fn launch(&mut self, job_id: &JobId, script: &ScriptName) -> Result<u32> {
        ensure!(self.open.is_none(), "a job is already open");
        let plan = plan(self.config, job_id, script);
        check_exe(&plan.exe)?;

        let session = session::console_session().context("no session at the console")?;
        let token = session::user_token(session).context("nobody is logged on")?;
        if let Some(other) = caller::compare(&token, self.job_user)? {
            self.log
                .line(&format!("logged on: user {}", untrusted(&other)));
            return Err(anyhow!("the logged-on user is not the job account"));
        }
        self.log
            .line(&format!("session {session}, {}", session::describe(&token)));

        let baseline =
            processes::of_user(self.job_user).context("cannot take the process baseline")?;
        self.log
            .line(&format!("baseline: {} processes", baseline.len()));

        let environment = Environment::of_user(&token).context("cannot build the environment")?;
        let (job, first, pid) = self.start_in_job(&token, &plan, &environment)?;

        self.open = Some(OpenJob {
            id: job_id.clone(),
            job,
            first,
            baseline,
            session,
        });
        Ok(pid)
    }

    /// Starts the program, suspended, and lets it run only once it is in its job with every
    /// limit that the config asks for.
    fn start_in_job(
        &self,
        token: &OwnedHandle,
        plan: &Plan,
        environment: &Environment,
    ) -> Result<(JobObject, OwnedHandle, u32)> {
        let limits = &self.config.limits;
        let ui_limits = limits.ui_limits;
        self.log.line(&format!("UI limits mode: {ui_limits:?}"));
        let job = self.step("create job", JobObject::empty())?;
        self.step("extended limits", job.set_extended_limits(limits))?;
        if ui_limits == UiLimits::Before {
            self.step("UI limits", job.set_ui_limits())?;
        }
        if let Some(percent) = limits.cpu_rate_percent {
            self.step("CPU cap", job.set_cpu_cap(percent))?;
        }
        // From here, returning early drops `suspended`, which ends the process, and then `job`.
        let suspended = self.step(
            "create process",
            Suspended::create(token, plan, environment),
        )?;
        let process = suspended.process()?;
        self.log.line(&format!(
            "in a job before assign: launcher={}, child={}",
            answer(JobObject::launcher_in_any()),
            answer(JobObject::in_any(process))
        ));
        self.step("assign", job.assign(process))?;
        let member = self.step("check membership", job.contains(process))?;
        self.log.line(&format!("child in our job: {member}"));
        ensure!(member, "the process is not in the job");
        if ui_limits == UiLimits::After {
            self.step("UI limits", job.set_ui_limits())?;
        }
        let pid = suspended.pid();
        let first = self.step("resume", suspended.resume())?;
        Ok((job, first, pid))
    }

    /// Logs which step of the start failed, with the Win32 error code.
    fn step<T>(&self, name: &str, result: io::Result<T>) -> Result<T> {
        result
            .inspect_err(|error| {
                self.log
                    .line(&format!("start step {name:?} failed: {}", win32(error)));
            })
            .with_context(|| format!("start step {name:?} failed"))
    }

    /// Captures the desktop of the job's session into a new file in `shots_dir`.
    fn capture(&mut self, job_id: &JobId, session: u32) -> Result<Response> {
        ensure!(
            session::console_session() == Some(session),
            "the console session changed since the job started"
        );
        self.shots = self.shots.checked_add(1).context("too many screenshots")?;
        let file_name = shot::file_name(job_id, self.shots);
        let path = join(&self.config.shots_dir, &[&file_name]);
        // What is removed after a failure below must be this helper's own work.
        ensure!(
            fs::symlink_metadata(&path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound),
            "the output file is not free"
        );
        let timeout_secs = self.config.limits.capture_timeout_secs;
        let size = helper::capture(session, &path, timeout_secs)
            .and_then(|()| shot::size_of_file(Path::new(&path)));
        match size {
            Ok((width, height)) => Ok(Response::Shot {
                file_name,
                width,
                height,
            }),
            Err(error) => {
                if let Err(remove) = fs::remove_file(&path)
                    && remove.kind() != io::ErrorKind::NotFound
                {
                    self.log
                        .line(&format!("cannot remove {file_name}: {remove}"));
                }
                Err(error)
            }
        }
    }

    /// Ends the job's processes, runs the after-job step and closes the job.
    fn end(&self, open: OpenJob) -> Response {
        let before = self.active(&open.job);
        if let Err(error) = open.job.terminate() {
            // Closing the handle below ends the processes too.
            self.log.line(&format!("cannot terminate the job: {error}"));
        }
        let remaining = self.wait_until_empty(&open.job);
        let job_processes_ended = before.saturating_sub(remaining);
        self.log.line(&format!(
            "job {}: ended {job_processes_ended} processes, {remaining} remain",
            open.id
        ));
        let exit_code = process::exit_code(&open.first, EXIT_WAIT_MS).unwrap_or_else(|error| {
            self.log
                .line(&format!("cannot read the exit code: {error}"));
            None
        });
        let after = after_job::run(
            self.config.after_job,
            self.job_user,
            &open.baseline,
            open.session,
            self.log,
        );
        // The job handle goes last.
        drop(open.job);
        match after {
            Ok(after_job) => Response::Stopped {
                exit_code,
                job_processes_ended,
                after_job,
            },
            Err(error) => self.refused("after-job step", &error),
        }
    }

    /// The active process count, or 0 with a log line when it cannot be read.
    fn active(&self, job: &JobObject) -> u32 {
        job.active_processes().unwrap_or_else(|error| {
            self.log.line(&format!("cannot query the job: {error}"));
            0
        })
    }

    /// Returns how many processes are left after at most [`END_WAIT`].
    fn wait_until_empty(&self, job: &JobObject) -> u32 {
        let deadline = Instant::now() + END_WAIT;
        loop {
            let active = self.active(job);
            if active == 0 || Instant::now() >= deadline {
                return active;
            }
            thread::sleep(END_POLL);
        }
    }

    fn state(open: &OpenJob) -> io::Result<Response> {
        // The exit code first: once the job is seen empty afterwards, nothing can join it.
        let exit_code = process::exit_code(&open.first, 0)?;
        let active_processes = open.job.active_processes()?;
        Ok(match exit_code {
            Some(exit_code) if active_processes == 0 => Response::Exited { exit_code },
            _ => Response::Running { active_processes },
        })
    }

    fn refused(&self, what: &str, error: &anyhow::Error) -> Response {
        let message = format!("{what} failed: {error:#}");
        self.log.line(&message);
        Response::Error { message }
    }

    fn no_such_job() -> Response {
        Response::Error {
            message: "no such job".to_owned(),
        }
    }
}

/// `true`, `false`, or why Windows did not say.
fn answer(result: io::Result<bool>) -> String {
    result.map_or_else(
        |error| format!("unknown ({})", win32(&error)),
        |value| value.to_string(),
    )
}

/// The error code as a number, then the text.
fn win32(error: &io::Error) -> String {
    let code = error
        .raw_os_error()
        .map_or_else(|| "none".to_owned(), |code| code.to_string());
    format!("win32 error {code}: {error}")
}

/// The exe must be a regular file, and not a link of any kind.
fn check_exe(path: &str) -> Result<()> {
    let metadata = fs::symlink_metadata(path).context("cannot find the program")?;
    ensure!(
        metadata.is_file() && metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0,
        "the program is not a regular file"
    );
    Ok(())
}

impl JobHost for WinHost<'_> {
    fn start(&mut self, job_id: &JobId, script: &ScriptName) -> Response {
        match self.launch(job_id, script) {
            Ok(pid) => {
                self.log.line(&format!("job {job_id}: started pid {pid}"));
                Response::Started { pid }
            }
            Err(error) => self.refused("start", &error),
        }
    }

    fn stop(&mut self, job_id: &JobId) -> Response {
        match self.open.take_if(|open| open.id == *job_id) {
            Some(open) => self.end(open),
            None => Self::no_such_job(),
        }
    }

    fn status(&mut self, job_id: &JobId) -> Response {
        match &self.open {
            Some(open) if open.id == *job_id => match Self::state(open) {
                Ok(response) => response,
                Err(error) => self.refused("status", &error.into()),
            },
            _ => Self::no_such_job(),
        }
    }

    fn screenshot(&mut self, job_id: &JobId) -> Response {
        let Some(session) = self
            .open
            .as_ref()
            .filter(|open| open.id == *job_id)
            .map(|open| open.session)
        else {
            return Self::no_such_job();
        };
        match self.capture(job_id, session) {
            Ok(response) => {
                self.log.line(&format!("job {job_id}: screenshot taken"));
                response
            }
            Err(error) => self.refused("screenshot", &error),
        }
    }

    fn caller_gone(&mut self) {
        if let Some(open) = self.open.take() {
            self.log
                .line(&format!("job {}: the caller is gone", open.id));
            // There is nobody to answer; the outcome is in the log.
            let _ = self.end(open);
        }
    }
}

/// Covers service stop and every other way out of the server loop.
impl Drop for WinHost<'_> {
    fn drop(&mut self) {
        self.caller_gone();
    }
}
