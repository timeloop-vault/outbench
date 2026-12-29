//! Starting the program, suspended, as the user of a token; and asking how it ended.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_PROCESS_GROUP, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    GetExitCodeProcess, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};

use super::environment::Environment;
use super::{last_error, wide};
use crate::plan::Plan;

/// The interactive desktop of the session that the token belongs to.
const DESKTOP: &str = r"winsta0\default";

/// What [`Suspended::spawn`] starts.
pub struct Spawn<'a> {
    pub exe: &'a str,
    pub command_line: &'a str,
    pub working_dir: &'a str,
    /// The launcher's own environment when absent.
    pub environment: Option<&'a Environment>,
    /// Added to `CREATE_SUSPENDED`. Must name `CREATE_UNICODE_ENVIRONMENT` when there is an
    /// environment.
    pub flags: PROCESS_CREATION_FLAGS,
}

/// A process that has not run yet. Dropping it ends the process.
pub struct Suspended {
    /// Taken by [`Suspended::resume`].
    process: Option<OwnedHandle>,
    thread: OwnedHandle,
    pid: u32,
}

impl Suspended {
    /// The program of a job, with the environment of its user.
    pub fn create(token: &OwnedHandle, plan: &Plan, environment: &Environment) -> io::Result<Self> {
        Self::spawn(
            token,
            &Spawn {
                exe: &plan.exe,
                command_line: &plan.command_line,
                working_dir: &plan.working_dir,
                environment: Some(environment),
                flags: CREATE_UNICODE_ENVIRONMENT | CREATE_NEW_PROCESS_GROUP,
            },
        )
    }

    /// No handle is inherited. The exe is named to Windows, so nothing is searched for.
    #[allow(unsafe_code)]
    pub fn spawn(token: &OwnedHandle, spawn: &Spawn<'_>) -> io::Result<Self> {
        let exe = wide(spawn.exe);
        // Windows may write to the command line and to the desktop name.
        let mut command_line = wide(spawn.command_line);
        let mut desktop = wide(DESKTOP);
        let directory = wide(spawn.working_dir);
        let environment = spawn.environment.map_or(ptr::null(), Environment::as_ptr);
        let startup = STARTUPINFOW {
            // The size of a small struct fits.
            cb: u32::try_from(size_of::<STARTUPINFOW>()).map_err(io::Error::other)?,
            lpDesktop: desktop.as_mut_ptr(),
            ..STARTUPINFOW::default()
        };
        let mut info = PROCESS_INFORMATION::default();
        // SAFETY: every string is NUL-terminated and outlives the call, the writable ones are in
        // buffers of our own; `environment` is null or a UTF-16 block, which the flags of a
        // caller that passes one say; `startup` has
        // its size set; null process and thread attributes are allowed; `info` receives the
        // result.
        let created = unsafe {
            CreateProcessAsUserW(
                token.as_raw_handle(),
                exe.as_ptr(),
                command_line.as_mut_ptr(),
                ptr::null(),
                ptr::null(),
                0, // bInheritHandles
                CREATE_SUSPENDED | spawn.flags,
                environment,
                directory.as_ptr(),
                &raw const startup,
                &raw mut info,
            )
        };
        if created == 0 {
            return Err(last_error());
        }
        // SAFETY: the call succeeded, so both are new handles that nothing else owns.
        let (process, thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(info.hProcess),
                OwnedHandle::from_raw_handle(info.hThread),
            )
        };
        Ok(Self {
            process: Some(process),
            thread,
            pid: info.dwProcessId,
        })
    }

    pub fn process(&self) -> io::Result<&OwnedHandle> {
        self.process
            .as_ref()
            .ok_or_else(|| io::Error::other("the process was resumed"))
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// Lets the process run. Call this only once it is in its job.
    #[allow(unsafe_code)]
    pub fn resume(mut self) -> io::Result<OwnedHandle> {
        // SAFETY: `self` keeps the thread handle open.
        if unsafe { ResumeThread(self.thread.as_raw_handle()) } == u32::MAX {
            return Err(last_error());
        }
        self.process
            .take()
            .ok_or_else(|| io::Error::other("the process was resumed"))
    }
}

impl Drop for Suspended {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        if let Some(process) = &self.process {
            // SAFETY: `process` is open, with the full access that creating it gave.
            unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        }
    }
}

/// The exit code, or `None` when the process has not ended within `wait_ms`.
#[allow(unsafe_code)]
pub fn exit_code(process: &OwnedHandle, wait_ms: u32) -> io::Result<Option<u32>> {
    // SAFETY: `process` is an open process handle with the right to wait.
    if unsafe { WaitForSingleObject(process.as_raw_handle(), wait_ms) } != WAIT_OBJECT_0 {
        return Ok(None);
    }
    let mut code = 0;
    // SAFETY: `process` is open and `code` receives the result.
    if unsafe { GetExitCodeProcess(process.as_raw_handle(), &raw mut code) } == 0 {
        return Err(last_error());
    }
    Ok(Some(code))
}
