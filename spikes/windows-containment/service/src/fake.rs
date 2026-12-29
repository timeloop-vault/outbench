//! An in-process launcher that starts nothing, so that the whole call path runs on any system.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

use proto::{AfterJob, AfterJobMode, JobId, ScriptName};

use crate::launcher::{Launcher, LauncherError, Shot, Status, Stopped};

const EXIT_CODE: u32 = 7;

/// One blue-grey pixel.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x50, 0x48, 0x58, 0x00,
    0x00, 0x01, 0xc4, 0x01, 0x21, 0x62, 0x5f, 0x8a, 0xfd, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e,
    0x44, 0xae, 0x42, 0x60, 0x82,
];

struct FakeJob {
    id: JobId,
    polls: u32,
    shots: u32,
    exited: bool,
}

pub struct FakeLauncher {
    scratch_root: PathBuf,
    shots_dir: PathBuf,
    exit_after_polls: Option<u32>,
    job: Mutex<Option<FakeJob>>,
}

impl FakeLauncher {
    #[must_use]
    pub fn new(scratch_root: PathBuf, shots_dir: PathBuf, exit_after_polls: Option<u32>) -> Self {
        Self {
            scratch_root,
            shots_dir,
            exit_after_polls,
            job: Mutex::new(None),
        }
    }

    fn job(&self) -> MutexGuard<'_, Option<FakeJob>> {
        self.job.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn open<'a>(job: &'a mut Option<FakeJob>, id: &JobId) -> Result<&'a mut FakeJob, LauncherError> {
    job.as_mut()
        .filter(|job| job.id == *id)
        .ok_or_else(|| LauncherError::Refused("no such job".into()))
}

fn refused(error: &std::io::Error) -> LauncherError {
    LauncherError::Refused(error.to_string())
}

impl Launcher for FakeLauncher {
    fn start(&self, job_id: &JobId, script: &ScriptName) -> Result<u32, LauncherError> {
        let log = self.scratch_root.join(job_id.as_str()).join("game.log");
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .and_then(|mut file| writeln!(file, "fake game started with {script}"))
            .map_err(|error| refused(&error))?;
        *self.job() = Some(FakeJob {
            id: job_id.clone(),
            polls: 0,
            shots: 0,
            exited: false,
        });
        Ok(std::process::id())
    }

    fn stop(&self, job_id: &JobId) -> Result<Stopped, LauncherError> {
        let mut slot = self.job();
        let exited = open(&mut slot, job_id)?.exited;
        *slot = None;
        Ok(Stopped {
            exit_code: exited.then_some(EXIT_CODE),
            job_processes_ended: u32::from(!exited),
            after_job: AfterJob {
                mode: AfterJobMode::None,
                leftover: Vec::new(),
                ended: 0,
            },
        })
    }

    fn status(&self, job_id: &JobId) -> Result<Status, LauncherError> {
        let mut slot = self.job();
        let job = open(&mut slot, job_id)?;
        job.polls = job.polls.saturating_add(1);
        job.exited |= self.exit_after_polls.is_some_and(|n| job.polls >= n);
        Ok(if job.exited {
            Status::Exited {
                exit_code: EXIT_CODE,
            }
        } else {
            Status::Running {
                active_processes: 1,
            }
        })
    }

    fn screenshot(&self, job_id: &JobId) -> Result<Shot, LauncherError> {
        let mut slot = self.job();
        let job = open(&mut slot, job_id)?;
        job.shots = job.shots.wrapping_add(1);
        let file_name = format!("{job_id}-{}.png", job.shots);
        std::fs::write(self.shots_dir.join(&file_name), PNG).map_err(|error| refused(&error))?;
        Ok(Shot {
            file_name,
            width: 1,
            height: 1,
        })
    }
}
