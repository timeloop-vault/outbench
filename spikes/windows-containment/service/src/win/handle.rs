//! Questions about an open handle, and the cancel of a blocked thread. All the unsafe code of the
//! library is here.

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr;
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, LocalFree};
use windows_sys::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
use windows_sys::Win32::Security::{
    IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, WinLocalSystemSid,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_NAME_NORMALIZED, GetFileInformationByHandle,
    GetFinalPathNameByHandleW, VOLUME_NAME_NT,
};
use windows_sys::Win32::System::IO::CancelSynchronousIo;

pub struct Information {
    pub attributes: u32,
    /// How many names (hard links) the file has.
    pub links: u32,
}

#[allow(unsafe_code)]
pub fn information(file: &File) -> io::Result<Information> {
    // SAFETY: the struct is plain data for which all zeros is a valid value.
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: `file` keeps the handle open and `information` is writable.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &raw mut information) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Information {
        attributes: information.dwFileAttributes,
        links: information.nNumberOfLinks,
    })
}

/// Where the open file really is, as an NT device path.
#[allow(unsafe_code)]
pub fn final_path(file: &File) -> io::Result<Vec<u16>> {
    // The longest path Windows has.
    let mut buffer = vec![0_u16; 32_768];
    // SAFETY: `file` keeps the handle open, and the length is that of `buffer`.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            buffer.as_mut_ptr(),
            32_768,
            FILE_NAME_NORMALIZED | VOLUME_NAME_NT,
        )
    } as usize;
    if length == 0 {
        return Err(io::Error::last_os_error());
    }
    if length >= buffer.len() {
        return Err(io::Error::other("the path is too long"));
    }
    buffer.truncate(length);
    Ok(buffer)
}

/// The security descriptor that `GetSecurityInfo` allocated.
struct Descriptor(PSECURITY_DESCRIPTOR);

impl Drop for Descriptor {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the pointer came from `GetSecurityInfo`, which asks for `LocalFree`, and is
        // freed only here.
        unsafe { LocalFree(self.0) };
    }
}

/// Whether the owner of the object behind `handle` is `LocalSystem` (`S-1-5-18`).
#[allow(unsafe_code)]
pub fn owned_by_system(handle: &File) -> io::Result<bool> {
    let mut owner: PSID = ptr::null_mut();
    let mut descriptor: PSECURITY_DESCRIPTOR = ptr::null_mut();
    // SAFETY: `handle` is open, the two out pointers are writable, and the parts not asked for
    // may be null.
    let status = unsafe {
        GetSecurityInfo(
            handle.as_raw_handle(),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &raw mut owner,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
            &raw mut descriptor,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(io::Error::from_raw_os_error(status.cast_signed()));
    }
    let _descriptor = Descriptor(descriptor);
    if owner.is_null() {
        return Ok(false);
    }
    // SAFETY: `owner` points into the descriptor, which lives to the end of this function.
    Ok(unsafe { IsWellKnownSid(owner, WinLocalSystemSid) } != 0)
}

/// Cancels the blocking I/O that `thread` is in, if it is in any.
#[allow(unsafe_code)]
pub fn cancel_io<T>(thread: &JoinHandle<T>) {
    // SAFETY: the join handle keeps the thread handle open, with all access rights. A failure
    // means there was nothing to cancel.
    unsafe { CancelSynchronousIo(thread.as_raw_handle()) };
}
