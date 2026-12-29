//! The logged-on desktop session and its user's token.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TOKEN_INFORMATION_CLASS,
    TOKEN_MANDATORY_LABEL, TokenElevationType, TokenIntegrityLevel,
};
use windows_sys::Win32::System::RemoteDesktop::{WTSGetActiveConsoleSessionId, WTSQueryUserToken};

use super::last_error;

/// What `WTSGetActiveConsoleSessionId` returns while no session is attached to the console.
const NO_SESSION: u32 = u32::MAX;

#[allow(unsafe_code)]
pub fn console_session() -> Option<u32> {
    // SAFETY: takes no arguments.
    let session = unsafe { WTSGetActiveConsoleSessionId() };
    (session != NO_SESSION).then_some(session)
}

/// The primary token of the user logged on to `session`. Needs `LocalSystem`.
#[allow(unsafe_code)]
pub fn user_token(session: u32) -> io::Result<OwnedHandle> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: `token` receives the result.
    if unsafe { WTSQueryUserToken(session, &raw mut token) } == 0 {
        return Err(last_error());
    }
    // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// The elevation type and integrity level of a token, for the log.
pub fn describe(token: &OwnedHandle) -> String {
    let elevation = match elevation_type(token) {
        Ok(1) => "default".to_owned(),
        Ok(2) => "full".to_owned(),
        Ok(3) => "limited".to_owned(),
        Ok(other) => other.to_string(),
        Err(error) => format!("unknown ({error})"),
    };
    let integrity = match integrity_level(token) {
        Ok(level) => format!("{level:#06x}"),
        Err(error) => format!("unknown ({error})"),
    };
    format!("elevation type {elevation}, integrity level {integrity}")
}

/// Fills `buffer` with a token property. The structure may hold pointers into `buffer`, so the
/// caller owns it and it does not move while they are used.
#[allow(unsafe_code)]
fn information(
    token: &OwnedHandle,
    class: TOKEN_INFORMATION_CLASS,
    buffer: &mut [u64; 32],
) -> io::Result<()> {
    let mut length = 0_u32;
    // SAFETY: the length is the size of `buffer` in bytes, and `token` is open.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            class,
            buffer.as_mut_ptr().cast(),
            32 * 8,
            &raw mut length,
        )
    };
    if read == 0 {
        return Err(last_error());
    }
    Ok(())
}

fn elevation_type(token: &OwnedHandle) -> io::Result<u64> {
    let mut buffer = [0_u64; 32];
    information(token, TokenElevationType, &mut buffer)?;
    // A `TOKEN_ELEVATION_TYPE` is the first 4 bytes of the zeroed buffer.
    Ok(buffer[0] & 0xffff_ffff)
}

#[allow(unsafe_code)]
fn integrity_level(token: &OwnedHandle) -> io::Result<u32> {
    let mut buffer = [0_u64; 32];
    information(token, TokenIntegrityLevel, &mut buffer)?;
    // SAFETY: the call filled the buffer with a `TOKEN_MANDATORY_LABEL`, suitably aligned.
    let label = unsafe { &*buffer.as_ptr().cast::<TOKEN_MANDATORY_LABEL>() };
    let sid = label.Label.Sid;
    // SAFETY: `sid` points to a valid SID inside `buffer`, which is alive and has not moved;
    // the call returns a pointer into that SID.
    let count = unsafe { *GetSidSubAuthorityCount(sid) };
    let last = u32::from(count)
        .checked_sub(1)
        .ok_or_else(|| io::Error::other("integrity SID without a level"))?;
    // SAFETY: `last` is below the number of sub-authorities of the same SID.
    Ok(unsafe { *GetSidSubAuthority(sid, last) })
}
