//! Every process on the machine that belongs to one user.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::RemoteDesktop::{
    WTS_PROCESS_INFO_EXW, WTSEnumerateProcessesExW, WTSFreeMemoryExW, WTSTypeProcessInfoLevel1,
};
use windows_sys::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
};

use super::account::Sid;
use super::last_error;
use crate::census::Seen;

/// `WTS_ANY_SESSION` of `wtsapi32.h`, `(DWORD)-2`, which `windows-sys` lacks.
const ANY_SESSION: u32 = 0xFFFF_FFFE;

/// The array that `WTSEnumerateProcessesExW` allocated.
struct Listing {
    first: *mut WTS_PROCESS_INFO_EXW,
    count: u32,
}

impl Listing {
    #[allow(unsafe_code)]
    fn take() -> io::Result<Self> {
        let mut level = 1;
        let mut first: *mut WTS_PROCESS_INFO_EXW = ptr::null_mut();
        let mut count = 0;
        // SAFETY: a null server handle means this machine; `level` 1 asks for
        // `WTS_PROCESS_INFO_EXW`, so the pointer the call stores through its string-typed
        // parameter is one to that structure; `count` receives the number of them.
        let listed = unsafe {
            WTSEnumerateProcessesExW(
                ptr::null_mut(),
                &raw mut level,
                ANY_SESSION,
                (&raw mut first).cast(),
                &raw mut count,
            )
        };
        if listed == 0 {
            return Err(last_error());
        }
        Ok(Self { first, count })
    }

    #[allow(unsafe_code)]
    fn entries(&self) -> &[WTS_PROCESS_INFO_EXW] {
        if self.first.is_null() {
            return &[];
        }
        // SAFETY: the call that succeeded stored `count` initialised entries at `first`, which
        // live as long as `self`. A `u32` fits `usize` on Windows.
        unsafe { std::slice::from_raw_parts(self.first, self.count as usize) }
    }
}

impl Drop for Listing {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the array came from `WTSEnumerateProcessesExW` with level 1, has `count`
        // entries and is freed once.
        unsafe {
            WTSFreeMemoryExW(
                WTSTypeProcessInfoLevel1,
                self.first.cast::<c_void>(),
                self.count,
            )
        };
    }
}

/// The processes whose user is `user`, in any session. An entry without a user SID is skipped.
#[allow(unsafe_code)]
pub fn of_user(user: &Sid) -> io::Result<Vec<Seen>> {
    let listing = Listing::take()?;
    let mut seen = Vec::new();
    for entry in listing.entries() {
        // SAFETY: a SID pointer of an entry that is not null points to a valid SID inside the
        // listing.
        if entry.pUserSid.is_null() || !unsafe { user.equals(entry.pUserSid) } {
            continue;
        }
        // SAFETY: the name of an entry is null or a NUL-terminated string inside the listing.
        let image = unsafe { text(entry.pProcessName) };
        let created = open(entry.ProcessId, PROCESS_QUERY_LIMITED_INFORMATION)
            .and_then(|process| creation_time(&process))
            .ok();
        seen.push(Seen::new(entry.ProcessId, created, &image));
    }
    Ok(seen)
}

/// # Safety
///
/// `start` is null or points to a NUL-terminated UTF-16 string.
#[allow(unsafe_code)]
unsafe fn text(start: *const u16) -> String {
    if start.is_null() {
        return String::new();
    }
    let mut len = 0;
    // SAFETY: by the contract above, every unit up to the NUL is readable.
    while unsafe { *start.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: the `len` units before the NUL were just read.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(start, len) })
}

/// A handle to the process that has `pid` now, not inheritable.
#[allow(unsafe_code)]
pub fn open(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
    // SAFETY: takes only numbers.
    let handle = unsafe { OpenProcess(access, 0, pid) };
    if handle.is_null() {
        return Err(last_error());
    }
    // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
}

/// The creation time of a process as one number. `process` may query limited information.
#[allow(unsafe_code)]
pub fn creation_time(process: &OwnedHandle) -> io::Result<u64> {
    let mut created = FILETIME::default();
    let mut exited = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    // SAFETY: `process` is open and each pointer receives one `FILETIME`.
    let read = unsafe {
        GetProcessTimes(
            process.as_raw_handle(),
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    };
    if read == 0 {
        return Err(last_error());
    }
    Ok(u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
}
