//! The window: runs a session from a timer on the UI thread and paints its rectangles.
//!
//! One command runs per timer message, so input and painting are handled between any two
//! commands, also in a script that loops without waiting.

use std::cell::RefCell;

use game::script::Effect;
use game::session::Session;

mod sys;

use sys::{Event, Window};

const CLIENT_WIDTH: i32 = 640;
const CLIENT_HEIGHT: i32 = 480;
/// Exit code when Windows refuses to make or drive the window.
const EXIT_NO_WINDOW: u8 = 1;

thread_local! {
    /// The running session, reachable from the window procedure.
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

/// Shows the window and runs the session until it exits or the window is closed.
pub fn run(session: Session) -> u8 {
    SESSION.set(Some(session));
    let Some(window) = sys::create_window("sample-game", CLIENT_WIDTH, CLIENT_HEIGHT) else {
        return EXIT_NO_WINDOW;
    };
    if !window.set_timer(0) {
        return EXIT_NO_WINDOW;
    }
    sys::message_loop().unwrap_or(EXIT_NO_WINDOW)
}

/// Handles one window message. `false` leaves it to the default handling.
fn handle(window: Window, event: Event) -> bool {
    match event {
        Event::Timer => tick(window),
        Event::Paint => SESSION.with_borrow(|session| {
            window.paint(session.as_ref().map_or(&[], Session::rects));
        }),
        Event::Destroy => sys::quit(0),
    }
    true
}

fn tick(window: Window) {
    // The borrow ends here: the calls below can re-enter the window procedure.
    let effect = SESSION.with_borrow_mut(|session| session.as_mut().and_then(Session::step));
    let delay = match effect {
        None => {
            window.kill_timer();
            return;
        }
        Some(Effect::Exit(code)) => {
            window.kill_timer();
            sys::quit(code);
            return;
        }
        Some(Effect::Wait(ms)) => ms,
        Some(Effect::Title(title)) => {
            window.set_title(&title);
            0
        }
        Some(Effect::Redraw) => {
            window.invalidate();
            0
        }
        Some(Effect::Next) => 0,
    };
    if !window.set_timer(delay) {
        sys::quit(EXIT_NO_WINDOW);
    }
}
