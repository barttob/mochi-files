//! Maximising this program's own window and undoing that, at once, which both bring it to the front; and where on the
//! screen something in it is.

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, SW_SHOWMAXIMIZED, ShowWindow};

/// Shows the window too, when it was not yet.
pub fn maximise(window: isize) {
    let _ = unsafe { ShowWindow(HWND(window as _), SW_SHOWMAXIMIZED) };
}

pub fn restore(window: isize) {
    let _ = unsafe { ShowWindow(HWND(window as _), SW_RESTORE) };
}

/// Where on the screen a point in the window is, both in pixels.
pub fn on_screen(window: isize, (x, y): (i32, i32)) -> (i32, i32) {
    let mut point = POINT { x, y };
    let _ = unsafe { ClientToScreen(HWND(window as _), &mut point) };
    (point.x, point.y)
}
