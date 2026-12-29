//! Manual-reset events: one per pending I/O, and the one that asks the server to stop.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::sync::Arc;

use windows_sys::Win32::Foundation::{HANDLE, WAIT_TIMEOUT};
use windows_sys::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject};

use super::last_error;

/// An unnamed, non-inheritable, manual-reset event.
#[derive(Debug, Clone)]
pub struct Event(Arc<OwnedHandle>);

impl Event {
    #[allow(unsafe_code)]
    pub fn new() -> io::Result<Self> {
        // SAFETY: null attributes and a null name are allowed; the other arguments are flags.
        let handle = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
        if handle.is_null() {
            return Err(last_error());
        }
        // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok(Self(Arc::new(handle)))
    }

    /// The handle, valid as long as `self`.
    pub fn raw(&self) -> HANDLE {
        self.0.as_raw_handle()
    }

    #[allow(unsafe_code)]
    pub fn set(&self) {
        // SAFETY: `self` keeps the event handle open.
        unsafe { SetEvent(self.raw()) };
    }

    /// Whether the event is set. A failing wait counts as set, so that the server stops.
    #[allow(unsafe_code)]
    pub fn is_set(&self) -> bool {
        // SAFETY: `self` keeps the event handle open.
        unsafe { WaitForSingleObject(self.raw(), 0) != WAIT_TIMEOUT }
    }
}
