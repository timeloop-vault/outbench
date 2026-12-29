//! Safe wrappers over the few Win32 calls the game needs.

use std::ptr;

use game::script::Rect;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, GetStockObject, InvalidateRect,
    PAINTSTRUCT, UpdateWindow, WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DispatchMessageW,
    GetMessageW, IDC_ARROW, KillTimer, LoadCursorW, MSG, PostQuitMessage, RegisterClassW,
    SW_SHOWNORMAL, SetTimer, SetWindowTextW, ShowWindow, TranslateMessage, USER_TIMER_MAXIMUM,
    WM_DESTROY, WM_PAINT, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

/// The id of the one timer each window has.
const TIMER_ID: usize = 1;

/// The window messages the game handles itself.
#[derive(Clone, Copy)]
pub enum Event {
    Timer,
    Paint,
    Destroy,
}

/// A window made by [`create_window`].
#[derive(Clone, Copy)]
pub struct Window(HWND);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Registers the class and shows a window with a client area of the given size.
pub fn create_window(title: &str, width: i32, height: i32) -> Option<Window> {
    let class_name = wide("outbench-sample-game");
    let title = wide(title);
    // SAFETY: a null name asks for the handle of the running exe; nothing is dereferenced.
    #[allow(unsafe_code)]
    let instance = unsafe { GetModuleHandleW(ptr::null()) };
    // SAFETY: a null instance with a predefined cursor id loads a shared system cursor.
    #[allow(unsafe_code)]
    let cursor = unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) };
    // SAFETY: `WHITE_BRUSH` is a valid stock object id.
    #[allow(unsafe_code)]
    let background = unsafe { GetStockObject(WHITE_BRUSH) };
    let class = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(window_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: instance,
        hIcon: ptr::null_mut(),
        hCursor: cursor,
        hbrBackground: background,
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: `class` and the name it points to live across the call, and `window_proc` has
    // the signature of a window procedure.
    #[allow(unsafe_code)]
    let atom = unsafe { RegisterClassW(&raw const class) };
    if atom == 0 {
        return None;
    }
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    // SAFETY: `frame` is a live, writable `RECT`.
    #[allow(unsafe_code)]
    let adjusted = unsafe { AdjustWindowRectEx(&raw mut frame, WS_OVERLAPPEDWINDOW, 0, 0) };
    if adjusted == 0 {
        return None;
    }
    // SAFETY: both strings are NUL-terminated and live across the call; the class was
    // registered above with this instance; the other pointers may be null.
    #[allow(unsafe_code)]
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            frame.right - frame.left,
            frame.bottom - frame.top,
            ptr::null_mut(),
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return None;
    }
    // SAFETY: `hwnd` is the window just created on this thread.
    #[allow(unsafe_code)]
    unsafe {
        ShowWindow(hwnd, SW_SHOWNORMAL);
        UpdateWindow(hwnd);
    }
    Some(Window(hwnd))
}

impl Window {
    pub fn set_title(self, title: &str) {
        let title = wide(title);
        // SAFETY: `title` is NUL-terminated and lives across the call. A stale window handle
        // only makes the call fail.
        #[allow(unsafe_code)]
        unsafe {
            SetWindowTextW(self.0, title.as_ptr());
        }
    }

    /// Asks for a repaint of the whole client area, background included.
    pub fn invalidate(self) {
        // SAFETY: a null rectangle means the whole client area.
        #[allow(unsafe_code)]
        unsafe {
            InvalidateRect(self.0, ptr::null(), 1);
        }
    }

    /// (Re)starts the timer. Windows raises very short delays to its minimum.
    pub fn set_timer(self, delay_ms: u32) -> bool {
        let delay_ms = delay_ms.min(USER_TIMER_MAXIMUM);
        // SAFETY: no callback is given, so the timer only posts `WM_TIMER`.
        #[allow(unsafe_code)]
        let id = unsafe { SetTimer(self.0, TIMER_ID, delay_ms, None) };
        id != 0
    }

    pub fn kill_timer(self) {
        // SAFETY: takes no pointers; an unknown timer only makes the call fail.
        #[allow(unsafe_code)]
        unsafe {
            KillTimer(self.0, TIMER_ID);
        }
    }

    /// Fills the rectangles. Call it only while handling [`Event::Paint`].
    pub fn paint(self, rects: &[Rect]) {
        let mut paint = PAINTSTRUCT::default();
        // SAFETY: `paint` is a live, writable `PAINTSTRUCT`.
        #[allow(unsafe_code)]
        let context = unsafe { BeginPaint(self.0, &raw mut paint) };
        if context.is_null() {
            return;
        }
        for rect in rects {
            let area = RECT {
                left: rect.x,
                top: rect.y,
                right: rect.x.saturating_add(rect.width),
                bottom: rect.y.saturating_add(rect.height),
            };
            let (r, g, b) = rect.color;
            let color = u32::from_le_bytes([r, g, b, 0]);
            // SAFETY: takes no pointers.
            #[allow(unsafe_code)]
            let brush = unsafe { CreateSolidBrush(color) };
            if brush.is_null() {
                continue;
            }
            // SAFETY: `context` is valid until `EndPaint`, `area` lives across the call and
            // `brush` was just created; it is not selected anywhere, so it may be deleted.
            #[allow(unsafe_code)]
            unsafe {
                FillRect(context, &raw const area, brush);
                DeleteObject(brush);
            }
        }
        // SAFETY: `paint` is the structure `BeginPaint` filled for this window.
        #[allow(unsafe_code)]
        unsafe {
            EndPaint(self.0, &raw const paint);
        }
    }
}

/// Ends the message loop with `code`.
pub fn quit(code: u8) {
    // SAFETY: takes no pointers.
    #[allow(unsafe_code)]
    unsafe {
        PostQuitMessage(i32::from(code));
    }
}

/// Dispatches messages until [`quit`]; returns its code, or `None` if the loop failed.
pub fn message_loop() -> Option<u8> {
    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a live, writable `MSG`.
        #[allow(unsafe_code)]
        let got = unsafe { GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) };
        match got {
            0 => return u8::try_from(message.wParam).ok(),
            -1 => return None,
            // SAFETY: `message` was just filled by `GetMessageW`.
            #[allow(unsafe_code)]
            _ => unsafe {
                TranslateMessage(&raw const message);
                DispatchMessageW(&raw const message);
            },
        }
    }
}

/// The window procedure. Private, so only Windows calls it.
extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let event = match message {
        WM_TIMER if wparam == TIMER_ID => Some(Event::Timer),
        WM_PAINT => Some(Event::Paint),
        WM_DESTROY => Some(Event::Destroy),
        _ => None,
    };
    if event.is_some_and(|event| super::handle(Window(hwnd), event)) {
        return 0;
    }
    // SAFETY: the arguments are passed on unchanged from the system's own call.
    #[allow(unsafe_code)]
    unsafe {
        DefWindowProcW(hwnd, message, wparam, lparam)
    }
}
