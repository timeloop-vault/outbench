//! The job object that holds the program and everything it starts.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_CPU_RATE_CONTROL_ENABLE,
    JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_JOB_MEMORY, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_ACCOUNTING_INFORMATION, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_CPU_RATE_CONTROL_INFORMATION, JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOBOBJECTINFOCLASS, JobObjectBasicAccountingInformation,
    JobObjectBasicUIRestrictions, JobObjectCpuRateControlInformation,
    JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use super::last_error;
use crate::config::Limits;

/// An unnamed job whose only handle is this one, not inheritable. Closing it ends every process
/// in the job.
pub struct JobObject(OwnedHandle);

impl JobObject {
    /// A job without limits yet.
    #[allow(unsafe_code)]
    pub fn empty() -> io::Result<Self> {
        // SAFETY: null attributes (default security, not inheritable) and a null name are
        // allowed.
        let handle = unsafe { CreateJobObjectW(ptr::null(), ptr::null()) };
        if handle.is_null() {
            return Err(last_error());
        }
        // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(handle) }))
    }

    /// A job for one process that can start no other, ended when the handle is closed.
    pub fn single_process() -> io::Result<Self> {
        let job = Self::empty()?;
        let mut extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        extended.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        extended.BasicLimitInformation.ActiveProcessLimit = 1;
        job.set(JobObjectExtendedLimitInformation, &extended)?;
        Ok(job)
    }

    /// Kill on close, the process limit and the memory limit.
    pub fn set_extended_limits(&self, limits: &Limits) -> io::Result<()> {
        let mut extended = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        // No breakaway flag of either kind.
        extended.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_JOB_MEMORY;
        extended.BasicLimitInformation.ActiveProcessLimit = limits.active_processes;
        extended.JobMemoryLimit =
            usize::try_from(limits.job_memory_bytes).map_err(io::Error::other)?;
        self.set(JobObjectExtendedLimitInformation, &extended)
    }

    pub fn set_ui_limits(&self) -> io::Result<()> {
        let restrictions = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_EXITWINDOWS,
        };
        self.set(JobObjectBasicUIRestrictions, &restrictions)
    }

    /// A hard cap, in percent of all processors.
    pub fn set_cpu_cap(&self, percent: u32) -> io::Result<()> {
        let cap = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
            // In hundredths of a percent.
            Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
                CpuRate: percent * 100,
            },
        };
        self.set(JobObjectCpuRateControlInformation, &cap)
    }

    /// Whether the launcher itself is in any job.
    #[allow(unsafe_code)]
    pub fn launcher_in_any() -> io::Result<bool> {
        // SAFETY: takes nothing and returns the pseudo handle of this process.
        let this = unsafe { GetCurrentProcess() };
        Self::is_in(this, ptr::null_mut())
    }

    /// Whether the process is in any job.
    pub fn in_any(process: &OwnedHandle) -> io::Result<bool> {
        Self::is_in(process.as_raw_handle(), ptr::null_mut())
    }

    /// Whether the process is in this job.
    pub fn contains(&self, process: &OwnedHandle) -> io::Result<bool> {
        Self::is_in(process.as_raw_handle(), self.0.as_raw_handle())
    }

    /// A null `job` asks for any job.
    #[allow(unsafe_code)]
    fn is_in(process: HANDLE, job: HANDLE) -> io::Result<bool> {
        let mut result = 0;
        // SAFETY: the handles are only passed to Windows, which refuses one that is not valid; a
        // null job is allowed; `result` receives the answer.
        if unsafe { IsProcessInJob(process, job, &raw mut result) } == 0 {
            return Err(last_error());
        }
        Ok(result != 0)
    }

    /// `T` must be the structure that belongs to `class`.
    #[allow(unsafe_code)]
    fn set<T>(&self, class: JOBOBJECTINFOCLASS, information: &T) -> io::Result<()> {
        let size = u32::try_from(size_of::<T>()).map_err(io::Error::other)?;
        // SAFETY: the handle is open, and `information` is readable for the `size` bytes passed.
        // Windows refuses a size that does not fit the class.
        let set = unsafe {
            SetInformationJobObject(
                self.0.as_raw_handle(),
                class,
                ptr::from_ref(information).cast::<c_void>(),
                size,
            )
        };
        if set == 0 {
            return Err(last_error());
        }
        Ok(())
    }

    #[allow(unsafe_code)]
    pub fn assign(&self, process: &OwnedHandle) -> io::Result<()> {
        // SAFETY: both handles are open.
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), process.as_raw_handle()) } == 0
        {
            return Err(last_error());
        }
        Ok(())
    }

    /// The number of processes in the job that have not ended.
    #[allow(unsafe_code)]
    pub fn active_processes(&self) -> io::Result<u32> {
        let mut accounting = JOBOBJECT_BASIC_ACCOUNTING_INFORMATION::default();
        let size = u32::try_from(size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>())
            .map_err(io::Error::other)?;
        // SAFETY: the handle is open, `accounting` is the structure of this class and writable
        // for `size` bytes, and the returned length may be null.
        let read = unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&raw mut accounting).cast::<c_void>(),
                size,
                ptr::null_mut(),
            )
        };
        if read == 0 {
            return Err(last_error());
        }
        Ok(accounting.ActiveProcesses)
    }

    /// Ends every process in the job, with exit code 1. Returns before they are gone.
    #[allow(unsafe_code)]
    pub fn terminate(&self) -> io::Result<()> {
        // SAFETY: the handle is open.
        if unsafe { TerminateJobObject(self.0.as_raw_handle(), 1) } == 0 {
            return Err(last_error());
        }
        Ok(())
    }
}
