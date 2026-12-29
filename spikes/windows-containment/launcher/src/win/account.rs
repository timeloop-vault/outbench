//! Account names to SIDs, and the pipe's security descriptor.

use std::ffi::c_void;
use std::io;
use std::ptr;

use anyhow::{Context, Result, bail, ensure};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{EqualSid, LookupAccountNameW, PSID, SID_NAME_USE, SidTypeUser};

use super::{last_error, wide};

/// A SID, in a buffer aligned well enough for it.
pub struct Sid(Vec<u64>);

impl Sid {
    /// Resolves the name of a user account. Groups, domains and built-in principals are refused,
    /// since granting one of them access would let in more than one account.
    #[allow(unsafe_code)]
    pub fn of_user(name: &str) -> Result<Self> {
        let account = wide(name);
        // Comfortably above SECURITY_MAX_SID_SIZE (68 bytes) and any domain name.
        let mut sid = vec![0_u64; 32];
        let mut domain = vec![0_u16; 512];
        let mut sid_len: u32 = 32 * 8;
        let mut domain_len: u32 = 512;
        let mut kind: SID_NAME_USE = 0;
        // SAFETY: `account` is NUL-terminated, each length is the size of its buffer (bytes for
        // the SID, UTF-16 units for the domain), and all of them outlive the call.
        let found = unsafe {
            LookupAccountNameW(
                ptr::null(),
                account.as_ptr(),
                sid.as_mut_ptr().cast(),
                &raw mut sid_len,
                domain.as_mut_ptr(),
                &raw mut domain_len,
                &raw mut kind,
            )
        };
        if found == 0 {
            return Err(last_error()).with_context(|| format!("cannot resolve account {name:?}"));
        }
        ensure!(kind == SidTypeUser, "{name:?} is not a user account");
        Ok(Self(sid))
    }

    /// Whether `other` is this SID.
    ///
    /// # Safety
    ///
    /// `other` points to a valid SID.
    #[allow(unsafe_code)]
    pub unsafe fn equals(&self, other: PSID) -> bool {
        // SAFETY: `self` holds a SID written by Windows, `other` is valid by the contract above,
        // and `EqualSid` writes to neither.
        unsafe { EqualSid(self.as_psid(), other) != 0 }
    }

    #[allow(unsafe_code)]
    pub fn same_as(&self, other: &Self) -> bool {
        // SAFETY: `other` holds a SID written by Windows.
        unsafe { self.equals(other.as_psid()) }
    }

    fn as_psid(&self) -> PSID {
        self.0.as_ptr().cast_mut().cast()
    }

    /// The `S-1-...` form.
    ///
    /// # Safety
    ///
    /// `sid` points to a valid SID.
    #[allow(unsafe_code)]
    pub unsafe fn text_of(sid: PSID) -> io::Result<String> {
        let mut text: *mut u16 = ptr::null_mut();
        // SAFETY: `sid` is valid by the contract above and `text` receives the result.
        if unsafe { ConvertSidToStringSidW(sid, &raw mut text) } == 0 {
            return Err(last_error());
        }
        let owned = LocalMemory(text.cast());
        let mut len = 0;
        // SAFETY: the call succeeded, so `text` is a NUL-terminated string.
        while unsafe { *text.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: the `len` units before the NUL were just read, and `owned` is still alive.
        let units = unsafe { std::slice::from_raw_parts(text, len) };
        let result = String::from_utf16_lossy(units);
        drop(owned);
        Ok(result)
    }

    #[allow(unsafe_code)]
    pub fn text(&self) -> io::Result<String> {
        // SAFETY: `self` holds a SID written by Windows.
        unsafe { Self::text_of(self.as_psid()) }
    }
}

/// Memory that Windows allocated with `LocalAlloc`.
pub struct LocalMemory(*mut c_void);

impl LocalMemory {
    pub fn as_ptr(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for LocalMemory {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the pointer came from a call that documents `LocalFree`, and is freed once.
        unsafe { LocalFree(self.0) };
    }
}

/// Builds a security descriptor from SDDL.
#[allow(unsafe_code)]
pub fn security_descriptor(sddl: &str) -> Result<LocalMemory> {
    let text = wide(sddl);
    let mut descriptor: *mut c_void = ptr::null_mut();
    // SAFETY: `text` is NUL-terminated, `descriptor` receives the result, and the size pointer
    // may be null.
    let built = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text.as_ptr(),
            SDDL_REVISION_1,
            &raw mut descriptor,
            ptr::null_mut(),
        )
    };
    if built == 0 || descriptor.is_null() {
        bail!(
            "cannot build the pipe's security descriptor: {}",
            last_error()
        );
    }
    Ok(LocalMemory(descriptor))
}
