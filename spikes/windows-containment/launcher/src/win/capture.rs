//! The one-shot helper: copies the desktop with GDI into a PNG. It runs as `LocalSystem` on a
//! desktop that belongs to hostile code, so it makes no window, handles no message or input and
//! reads nothing from anywhere but the screen.

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::process::ExitCode;
use std::ptr;

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC, CreateDIBSection,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GdiFlush, GetDC, HBITMAP, HDC, HGDIOBJ, ReleaseDC,
    SRCCOPY, SelectObject,
};
use windows_sys::Win32::Security::TOKEN_QUERY;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
};

use super::{caller, helper, last_error};
use crate::shot::{self, MAX_SIDE};

const LOCAL_SYSTEM: &str = "S-1-5-18";

const EXIT_USAGE: u8 = 2;
const EXIT_NOT_SYSTEM: u8 = 3;
const EXIT_CAPTURE: u8 = 4;
const EXIT_WRITE: u8 = 5;

/// The whole of `ob-launcher capture --out <out>`. One line on stderr when it fails.
pub fn run(out: &Path) -> ExitCode {
    match capture_to(out) {
        Ok(()) => ExitCode::SUCCESS,
        Err((code, message)) => {
            eprintln!("ob-launcher capture: {message}");
            ExitCode::from(code)
        }
    }
}

fn capture_to(out: &Path) -> Result<(), (u8, String)> {
    if !shot::is_output_path(out) {
        let message = "--out must be an absolute path to a .png file";
        return Err((EXIT_USAGE, message.to_owned()));
    }
    let user = helper::own_token(TOKEN_QUERY)
        .and_then(|token| caller::user_text(&token))
        .map_err(|e| (EXIT_NOT_SYSTEM, format!("cannot read the own user: {e}")))?;
    if user != LOCAL_SYSTEM {
        return Err((EXIT_NOT_SYSTEM, "not running as LocalSystem".to_owned()));
    }
    let mut image = screen().map_err(|e| (EXIT_CAPTURE, e.to_string()))?;
    shot::bgra_to_rgba(&mut image.pixels);
    shot::write_png(out, image.width, image.height, &image.pixels)
        .map_err(|e| (EXIT_WRITE, format!("{e:#}")))
}

struct Image {
    width: u32,
    height: u32,
    /// Rows from the top, 4 bytes a pixel, as GDI gives them: BGRA.
    pixels: Vec<u8>,
}

/// The error of `call`, to be taken right after it. GDI does not always set one.
fn failed(call: &str) -> io::Error {
    io::Error::other(format!("{call} failed: {}", last_error()))
}

/// The whole virtual screen, in real pixels.
#[allow(unsafe_code)]
fn screen() -> io::Result<Image> {
    // Before anything is measured.
    // SAFETY: takes a constant.
    if unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) } == 0 {
        return Err(failed("SetProcessDpiAwarenessContext"));
    }
    // SAFETY: each takes a constant and only returns a number.
    let (left, top, wide, high) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    // The display mode can be set by hostile code.
    let side = |length: i32| {
        u32::try_from(length)
            .ok()
            .filter(|l| (1..=MAX_SIDE).contains(l))
            .ok_or_else(|| io::Error::other(format!("screen size {wide}x{high} is refused")))
    };
    let (width, height) = (side(wide)?, side(high)?);

    // The guards are dropped in reverse order: deselect, bitmap, memory DC, screen DC.
    let source = ScreenDc::get()?;
    let target = MemoryDc::compatible_with(&source)?;
    let bitmap = Bitmap::top_down(&source, wide, high)?;
    let selected = Selected::into(&target, &bitmap)?;

    // SAFETY: both DCs are open, and the bitmap of `wide` by `high` pixels is selected into the
    // target.
    let copied = unsafe {
        BitBlt(
            target.0,
            0,
            0,
            wide,
            high,
            source.0,
            left,
            top,
            SRCCOPY | CAPTUREBLT,
        )
    };
    if copied == 0 {
        return Err(failed("BitBlt"));
    }
    // GDI may batch drawing; it must be done before the bits are read.
    // SAFETY: takes no arguments.
    if unsafe { GdiFlush() } == 0 {
        return Err(failed("GdiFlush"));
    }
    // Both sides are at most `MAX_SIDE`, so this is at most 1 GiB.
    let length =
        usize::try_from(u64::from(width) * u64::from(height) * 4).map_err(io::Error::other)?;
    // SAFETY: `bitmap` is a live 32-bit DIB section of `width` by `height`, so `bits` points to
    // `length` initialised bytes, and GDI has finished writing them.
    let pixels = unsafe { std::slice::from_raw_parts(bitmap.bits.cast::<u8>(), length) }.to_vec();
    drop(selected);
    Ok(Image {
        width,
        height,
        pixels,
    })
}

/// The DC of the screen.
struct ScreenDc(HDC);

impl ScreenDc {
    #[allow(unsafe_code)]
    fn get() -> io::Result<Self> {
        // SAFETY: a null window asks for the whole screen.
        let dc = unsafe { GetDC(ptr::null_mut()) };
        if dc.is_null() {
            return Err(failed("GetDC"));
        }
        Ok(Self(dc))
    }
}

impl Drop for ScreenDc {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the DC came from `GetDC` with a null window and is released once.
        unsafe { ReleaseDC(ptr::null_mut(), self.0) };
    }
}

struct MemoryDc(HDC);

impl MemoryDc {
    #[allow(unsafe_code)]
    fn compatible_with(screen: &ScreenDc) -> io::Result<Self> {
        // SAFETY: `screen` holds an open DC.
        let dc = unsafe { CreateCompatibleDC(screen.0) };
        if dc.is_null() {
            return Err(failed("CreateCompatibleDC"));
        }
        Ok(Self(dc))
    }
}

impl Drop for MemoryDc {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the DC came from `CreateCompatibleDC` and is deleted once.
        unsafe { DeleteDC(self.0) };
    }
}

/// A DIB section, whose pixels are in memory of this process.
struct Bitmap {
    handle: HBITMAP,
    /// Valid as long as `handle`.
    bits: *mut c_void,
}

impl Bitmap {
    /// 32 bits a pixel, the first row on top.
    #[allow(unsafe_code)]
    fn top_down(screen: &ScreenDc, width: i32, height: i32) -> io::Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                // The size of a small struct fits.
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).map_err(io::Error::other)?,
                biWidth: width,
                // Negative means top-down.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..BITMAPINFOHEADER::default()
            },
            ..BITMAPINFO::default()
        };
        let mut bits: *mut c_void = ptr::null_mut();
        // SAFETY: `screen` is open, `info` has its size set and needs no colour table, `bits`
        // receives the result, and without a file mapping Windows allocates the memory.
        let handle = unsafe {
            CreateDIBSection(
                screen.0,
                &raw const info,
                DIB_RGB_COLORS,
                &raw mut bits,
                ptr::null_mut(),
                0,
            )
        };
        if handle.is_null() {
            return Err(failed("CreateDIBSection"));
        }
        let bitmap = Self { handle, bits };
        if bitmap.bits.is_null() {
            return Err(failed("CreateDIBSection"));
        }
        Ok(bitmap)
    }
}

impl Drop for Bitmap {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the bitmap came from `CreateDIBSection`, is selected into no DC any more and
        // is deleted once.
        unsafe { DeleteObject(self.handle) };
    }
}

/// A bitmap selected into a DC. Dropping it puts the previous one back.
struct Selected<'a> {
    dc: &'a MemoryDc,
    previous: HGDIOBJ,
}

impl<'a> Selected<'a> {
    #[allow(unsafe_code)]
    fn into(dc: &'a MemoryDc, bitmap: &'a Bitmap) -> io::Result<Self> {
        // SAFETY: the DC and the bitmap are open, and the bitmap is in no other DC.
        let previous = unsafe { SelectObject(dc.0, bitmap.handle) };
        if previous.is_null() {
            return Err(failed("SelectObject"));
        }
        Ok(Self { dc, previous })
    }
}

impl Drop for Selected<'_> {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the DC is open, and `previous` is the object that it held before.
        unsafe { SelectObject(self.dc.0, self.previous) };
    }
}
