//! Starting the capture helper: this exe, as `LocalSystem`, on the desktop of the console
//! session, in a job of its own.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use anyhow::{Context, Result, anyhow, bail};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, SetTokenInformation, TOKEN_ACCESS_MASK,
    TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_QUERY, TokenPrimary, TokenSessionId,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, GetCurrentProcess, OpenProcessToken,
};

use super::job::JobObject;
use super::last_error;
use super::process::{self, Spawn, Suspended};
use crate::plan::quote;

/// The wait for a terminated helper to be gone, so that its file is closed.
const EXIT_WAIT_MS: u32 = 1000;

/// Has a helper write the screen of `session` to `out`, and waits for it.
pub fn capture(session: u32, out: &str, timeout_secs: u32) -> Result<()> {
    let exe = std::env::current_exe().context("cannot find the launcher's own exe")?;
    let directory = exe
        .parent()
        .and_then(|p| p.to_str())
        .context("the launcher's folder is not text")?;
    let exe = exe.to_str().context("the launcher's path is not text")?;
    // The first argument takes quotes only; a Windows path holds none.
    let command_line = format!("\"{exe}\" capture --out {}", quote(out));

    let token = system_token_in(session).context("cannot make the helper's token")?;
    let job = JobObject::single_process().context("cannot create the helper's job")?;
    // From here, returning early drops `suspended` or `job`, which ends the helper.
    let suspended = Suspended::spawn(
        &token,
        &Spawn {
            exe,
            command_line: &command_line,
            working_dir: directory,
            environment: None,
            flags: CREATE_NO_WINDOW,
        },
    )
    .context("cannot start the helper")?;
    job.assign(suspended.process()?)
        .context("cannot put the helper into its job")?;
    let helper = suspended.resume().context("cannot resume the helper")?;

    let wait_ms = timeout_secs.saturating_mul(1000);
    match process::exit_code(&helper, wait_ms)? {
        Some(0) => Ok(()),
        Some(code) => bail!("the helper failed with exit code {code}"),
        None => {
            job.terminate().context("cannot end the helper")?;
            // The timeout is the error to report, whatever this finds.
            let _ = process::exit_code(&helper, EXIT_WAIT_MS);
            Err(anyhow!("the helper did not finish in {timeout_secs} s"))
        }
    }
}

/// The token of this process, opened for `access`.
#[allow(unsafe_code)]
pub(super) fn own_token(access: TOKEN_ACCESS_MASK) -> io::Result<OwnedHandle> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: `GetCurrentProcess` returns a pseudo handle that needs no closing, and `token`
    // receives the result.
    if unsafe { OpenProcessToken(GetCurrentProcess(), access, &raw mut token) } == 0 {
        return Err(last_error());
    }
    // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// A primary copy of this process's token that belongs to `session`. Changing the session needs
/// the privilege to act as part of the operating system, which `LocalSystem` has.
#[allow(unsafe_code)]
fn system_token_in(session: u32) -> io::Result<OwnedHandle> {
    let own = own_token(TOKEN_DUPLICATE | TOKEN_QUERY)?;
    let mut copy: HANDLE = ptr::null_mut();
    // SAFETY: `own` is open for duplication, null attributes are allowed (not inheritable), and
    // `copy` receives the result.
    let duplicated = unsafe {
        DuplicateTokenEx(
            own.as_raw_handle(),
            TOKEN_QUERY
                | TOKEN_DUPLICATE
                | TOKEN_ASSIGN_PRIMARY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            ptr::null(),
            SecurityImpersonation,
            TokenPrimary,
            &raw mut copy,
        )
    };
    if duplicated == 0 {
        return Err(last_error());
    }
    // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
    let copy = unsafe { OwnedHandle::from_raw_handle(copy) };
    let size = u32::try_from(size_of::<u32>()).map_err(io::Error::other)?;
    // SAFETY: `copy` is open with the right to adjust its session, and `session` is readable for
    // the `size` bytes that this class takes.
    let set = unsafe {
        SetTokenInformation(
            copy.as_raw_handle(),
            TokenSessionId,
            (&raw const session).cast(),
            size,
        )
    };
    if set == 0 {
        return Err(last_error());
    }
    Ok(copy)
}
