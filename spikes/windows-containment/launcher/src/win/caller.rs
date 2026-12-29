//! Who is at the other end of the pipe: impersonate, read the token's user, revert.

use std::io;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
    GetTokenInformation, PSID, RevertToSelf, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Pipes::ImpersonateNamedPipeClient;
use windows_sys::Win32::System::Threading::{GetCurrentThread, OpenThreadToken};

use super::account::Sid;
use super::last_error;

pub enum Caller {
    Allowed,
    /// Another user, with its SID as text.
    Other(String),
    /// The user could not be established.
    Unknown(io::Error),
    /// The thread still acts as the client. The process must exit.
    RevertFailed(io::Error),
}

/// Compares the user of the client of `pipe` with `allowed`. Something must have been read from
/// the pipe before this is called.
#[allow(unsafe_code)]
pub fn identify(pipe: BorrowedHandle<'_>, allowed: &Sid) -> Caller {
    // SAFETY: `pipe` is an open server end of a named pipe for as long as it is borrowed.
    if unsafe { ImpersonateNamedPipeClient(pipe.as_raw_handle()) } == 0 {
        return Caller::Unknown(last_error());
    }
    // No early return from here to `RevertToSelf`.
    let token = thread_token();
    // SAFETY: takes no arguments and only changes the token of this thread.
    if unsafe { RevertToSelf() } == 0 {
        return Caller::RevertFailed(last_error());
    }
    match token.and_then(|token| compare(&token, allowed)) {
        Ok(None) => Caller::Allowed,
        Ok(Some(other)) => Caller::Other(other),
        Err(error) => Caller::Unknown(error),
    }
}

#[allow(unsafe_code)]
fn thread_token() -> io::Result<OwnedHandle> {
    let mut token: HANDLE = ptr::null_mut();
    // SAFETY: `GetCurrentThread` returns a pseudo handle that needs no closing, and `token`
    // receives the result. The third argument opens the token with the process's own rights,
    // which an identification-level client token requires.
    let opened = unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, 1, &raw mut token) };
    if opened == 0 {
        return Err(last_error());
    }
    // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(token) })
}

/// `None` when the token's user is `allowed`, else that user's SID as text.
#[allow(unsafe_code)]
pub(super) fn compare(token: &OwnedHandle, allowed: &Sid) -> io::Result<Option<String>> {
    let mut buffer = [0_u64; 64];
    let sid = token_user(token, &mut buffer)?;
    // SAFETY: `sid` points to a valid SID inside `buffer`, which is still alive.
    if unsafe { allowed.equals(sid) } {
        return Ok(None);
    }
    // SAFETY: as above.
    unsafe { Sid::text_of(sid) }.map(Some)
}

/// The SID of the token's user, as `S-1-...` text.
#[allow(unsafe_code)]
pub(super) fn user_text(token: &OwnedHandle) -> io::Result<String> {
    let mut buffer = [0_u64; 64];
    let sid = token_user(token, &mut buffer)?;
    // SAFETY: `sid` points to a valid SID inside `buffer`, which is still alive.
    unsafe { Sid::text_of(sid) }
}

/// The SID of the token's user. It points into `buffer`, which must not move while it is used.
/// A `TOKEN_USER` and the largest SID fit many times over, and `u64` gives the alignment.
#[allow(unsafe_code)]
fn token_user(token: &OwnedHandle, buffer: &mut [u64; 64]) -> io::Result<PSID> {
    let mut length = 0_u32;
    // SAFETY: the length is the size of `buffer` in bytes, and `token` is open.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            64 * 8,
            &raw mut length,
        )
    };
    if read == 0 {
        return Err(last_error());
    }
    // SAFETY: on success the buffer starts with an initialised `TOKEN_USER`, suitably aligned.
    let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
    Ok(user.User.Sid)
}
