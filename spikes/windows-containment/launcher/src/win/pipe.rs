//! The one instance of the named pipe. It stays open from start to exit, so the name is never
//! free for another program while the launcher runs. All I/O is overlapped only so that a stop
//! request can end a wait; to its users it blocks.

use std::io::{self, Read, Write};
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_NOT_CONNECTED, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::Threading::{INFINITE, WaitForMultipleObjects};

use super::account::LocalMemory;
use super::event::Event;
use super::{last_error, wide};

const BUFFER: u32 = 4096;

pub struct Pipe {
    handle: OwnedHandle,
    done: Event,
    stop: Event,
}

impl Pipe {
    /// Creates the pipe. Fails when the name exists already.
    #[allow(unsafe_code)]
    pub fn create(name: &str, descriptor: &LocalMemory, stop: Event) -> io::Result<Self> {
        let done = Event::new()?;
        let name = wide(name);
        let attributes = SECURITY_ATTRIBUTES {
            // The size of a small struct fits.
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).map_err(io::Error::other)?,
            lpSecurityDescriptor: descriptor.as_ptr(),
            bInheritHandle: 0,
        };
        // SAFETY: `name` is NUL-terminated; `attributes` and the descriptor it points to are
        // valid and outlive the call, which copies them.
        let handle = unsafe {
            CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1, // one instance
                BUFFER,
                BUFFER,
                0,
                &raw const attributes,
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            return Err(last_error());
        }
        // SAFETY: the call succeeded, so this is a new handle that nothing else owns.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle) };
        Ok(Self { handle, done, stop })
    }

    /// Waits for a client.
    #[allow(unsafe_code)]
    pub fn connect(&self) -> io::Result<()> {
        loop {
            let result = self.complete(|handle, overlapped| {
                // SAFETY: `complete` passes an open handle and an `OVERLAPPED` that lives until
                // the operation has ended.
                unsafe { ConnectNamedPipe(handle, overlapped) }
            });
            match result {
                Ok(_) => return Ok(()),
                Err(error) if is(&error, ERROR_PIPE_CONNECTED) => return Ok(()),
                // A client came and went before this call.
                Err(error) if is(&error, ERROR_NO_DATA) => self.disconnect()?,
                Err(error) => return Err(error),
            }
        }
    }

    /// Drops the client. Data it has not read is discarded, so this never waits for it.
    #[allow(unsafe_code)]
    pub fn disconnect(&self) -> io::Result<()> {
        // SAFETY: `self` keeps the handle open, and no I/O is pending on it.
        if unsafe { DisconnectNamedPipe(self.handle.as_raw_handle()) } == 0 {
            let error = last_error();
            if !is(&error, ERROR_PIPE_NOT_CONNECTED) {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Runs one overlapped operation to its end and returns the bytes it moved. A stop request
    /// cancels it. `begin` starts it and returns what the Windows call returned.
    #[allow(unsafe_code)]
    fn complete(
        &self,
        begin: impl FnOnce(*mut std::ffi::c_void, *mut OVERLAPPED) -> i32,
    ) -> io::Result<u32> {
        if self.stop.is_set() {
            return Err(stopping());
        }
        let handle = self.handle.as_raw_handle();
        // SAFETY: `OVERLAPPED` is plain data for which all zeros is the initial state.
        let mut overlapped: OVERLAPPED = unsafe { std::mem::zeroed() };
        overlapped.hEvent = self.done.raw();
        let mut stopped = false;
        if begin(handle, &raw mut overlapped) == 0 {
            let error = last_error();
            if !is(&error, ERROR_IO_PENDING) {
                return Err(error);
            }
            let events = [self.stop.raw(), self.done.raw()];
            // SAFETY: `events` holds two handles that `self` keeps open.
            let woken = unsafe { WaitForMultipleObjects(2, events.as_ptr(), 0, INFINITE) };
            if woken != WAIT_OBJECT_0 + 1 {
                stopped = true;
                // SAFETY: the handle is open and `overlapped` names the pending operation.
                unsafe { CancelIoEx(handle, &raw const overlapped) };
            }
        }
        let mut moved = 0;
        // SAFETY: waits until the operation has really ended, also after a cancel, so that
        // Windows no longer uses `overlapped` or the caller's buffer when this function returns.
        let ok = unsafe { GetOverlappedResult(handle, &raw const overlapped, &raw mut moved, 1) };
        if stopped {
            return Err(stopping());
        }
        if ok == 0 {
            return Err(last_error());
        }
        Ok(moved)
    }
}

impl AsHandle for Pipe {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.handle.as_handle()
    }
}

impl Read for Pipe {
    #[allow(unsafe_code)]
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let data = buffer.as_mut_ptr();
        let result = self.complete(|handle, overlapped| {
            // SAFETY: `data` has room for `len` bytes and, like `overlapped`, stays borrowed
            // until `complete` has seen the operation end.
            unsafe { ReadFile(handle, data, len, ptr::null_mut(), overlapped) }
        });
        match result {
            Ok(moved) => Ok(moved as usize),
            Err(error) if is(&error, ERROR_BROKEN_PIPE) => Ok(0),
            Err(error) => Err(error),
        }
    }
}

impl Write for Pipe {
    #[allow(unsafe_code)]
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let len = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
        let data = buffer.as_ptr();
        let moved = self.complete(|handle, overlapped| {
            // SAFETY: `data` holds `len` bytes and, like `overlapped`, stays borrowed until
            // `complete` has seen the operation end.
            unsafe { WriteFile(handle, data, len, ptr::null_mut(), overlapped) }
        })?;
        Ok(moved as usize)
    }

    /// Nothing is buffered here. `FlushFileBuffers` would wait for the client to read.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn is(error: &io::Error, code: u32) -> bool {
    error.raw_os_error() == i32::try_from(code).ok()
}

/// Not `ErrorKind::Interrupted`, which readers retry.
fn stopping() -> io::Error {
    io::Error::other("the launcher is stopping")
}
