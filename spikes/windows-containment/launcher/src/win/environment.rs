//! The environment of the user of a token, built by Windows. Nothing of the launcher's own
//! environment goes into it.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};

use super::last_error;

/// A UTF-16 environment block.
pub struct Environment(*mut c_void);

impl Environment {
    #[allow(unsafe_code)]
    pub fn of_user(token: &OwnedHandle) -> io::Result<Self> {
        let mut block: *mut c_void = ptr::null_mut();
        // SAFETY: `block` receives the result, `token` is an open token, and 0 asks for no
        // inheritance from this process.
        if unsafe { CreateEnvironmentBlock(&raw mut block, token.as_raw_handle(), 0) } == 0 {
            return Err(last_error());
        }
        Ok(Self(block))
    }

    /// Valid as long as `self`.
    pub fn as_ptr(&self) -> *const c_void {
        self.0
    }
}

impl Drop for Environment {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the block came from `CreateEnvironmentBlock` and is destroyed once.
        unsafe { DestroyEnvironmentBlock(self.0) };
    }
}
