//! Maximising this program's own window and undoing that, at once. Both bring it to the front.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{SW_RESTORE, SW_SHOWMAXIMIZED, ShowWindow};

/// Shows the window too, when it was not yet.
pub fn maximise(window: isize) {
    let _ = unsafe { ShowWindow(HWND(window as _), SW_SHOWMAXIMIZED) };
}

pub fn restore(window: isize) {
    let _ = unsafe { ShowWindow(HWND(window as _), SW_RESTORE) };
}
