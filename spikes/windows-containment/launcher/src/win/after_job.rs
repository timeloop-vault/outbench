//! What is done about processes of the job account that outlived the job object.

use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use proto::{AfterJob, AfterJobMode};
use windows_sys::Win32::System::RemoteDesktop::WTSLogoffSession;
use windows_sys::Win32::System::Threading::{
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};

use super::account::Sid;
use super::{caller, last_error, processes, session};
use crate::census::{Seen, newcomers, reply_list};
use crate::logging::{Log, untrusted};

/// The longest wait for all swept processes together to be gone.
const SWEEP_WAIT: Duration = Duration::from_secs(5);

/// `baseline` is what the job account ran before the job, `session_id` where the job ran.
pub fn run(
    mode: AfterJobMode,
    job_user: &Sid,
    baseline: &[Seen],
    session_id: u32,
    log: &Log,
) -> Result<AfterJob> {
    let running = processes::of_user(job_user).context("cannot list processes")?;
    let before = running.len();
    let mut leftover = newcomers(baseline, running);
    report(log, "left over", &leftover);
    let ended = match mode {
        AfterJobMode::None => 0,
        AfterJobMode::Sweep => {
            let ended = sweep(&leftover, log);
            let after = processes::of_user(job_user).context("cannot list after the sweep")?;
            leftover = newcomers(baseline, after);
            report(log, "still there after the sweep", &leftover);
            ended
        }
        AfterJobMode::Logoff => match logoff(job_user, session_id) {
            Ok(()) => {
                log.line(&format!("logged off session {session_id}"));
                count(before)
            }
            Err(error) => {
                log.line(&format!("cannot log off session {session_id}: {error:#}"));
                0
            }
        },
    };
    let listed = reply_list(&leftover);
    if listed.len() < leftover.len() {
        log.line(&format!(
            "the reply lists {} of {} left over processes",
            listed.len(),
            leftover.len()
        ));
    }
    Ok(AfterJob {
        mode,
        leftover: listed,
        ended,
    })
}

fn count(processes: usize) -> u32 {
    u32::try_from(processes).unwrap_or(u32::MAX)
}

fn report(log: &Log, what: &str, processes: &[Seen]) {
    for process in processes {
        log.line(&format!(
            "{what}: pid {} {}",
            process.pid,
            untrusted(&process.image)
        ));
    }
}

/// Ends each of the processes and returns how many it ended.
fn sweep(leftover: &[Seen], log: &Log) -> u32 {
    let mut ending = Vec::new();
    for process in leftover {
        match terminate(process) {
            Ok(handle) => ending.push(handle),
            Err(error) => log.line(&format!("cannot end pid {}: {error}", process.pid)),
        }
    }
    let deadline = Instant::now() + SWEEP_WAIT;
    for handle in &ending {
        wait_until(handle, deadline);
    }
    count(ending.len())
}

/// Ends the process that was listed, and not another one that has its pid by now.
#[allow(unsafe_code)]
fn terminate(process: &Seen) -> io::Result<OwnedHandle> {
    let handle = processes::open(
        process.pid,
        PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
    )?;
    if process.created != Some(processes::creation_time(&handle)?) {
        return Err(io::Error::other(
            "cannot tell that it is the listed process",
        ));
    }
    // SAFETY: `handle` is open with the right to terminate.
    if unsafe { TerminateProcess(handle.as_raw_handle(), 1) } == 0 {
        return Err(last_error());
    }
    Ok(handle)
}

#[allow(unsafe_code)]
fn wait_until(process: &OwnedHandle, deadline: Instant) {
    let left = deadline.saturating_duration_since(Instant::now());
    let millis = u32::try_from(left.as_millis()).unwrap_or(u32::MAX);
    // SAFETY: `process` is open with the right to wait. A failure or time-out shows in the
    // listing that follows.
    unsafe { WaitForSingleObject(process.as_raw_handle(), millis) };
}

/// Logs the session off and waits for it, if it is still the job account's.
#[allow(unsafe_code)]
fn logoff(job_user: &Sid, session_id: u32) -> Result<()> {
    let token = session::user_token(session_id).context("cannot get the session's user")?;
    ensure!(
        caller::compare(&token, job_user)?.is_none(),
        "the session is not the job account's"
    );
    drop(token);
    // SAFETY: a null server handle means this machine; 1 asks to wait.
    if unsafe { WTSLogoffSession(ptr::null_mut(), session_id, 1) } == 0 {
        return Err(last_error()).context("WTSLogoffSession failed");
    }
    Ok(())
}
