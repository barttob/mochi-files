//! What a window needs beside mochi-windows: places in its title strip that take clicks themselves instead of dragging
//! the window, and a pointer that shows that something can be made wider.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    HTCAPTION, HTCLIENT, IDC_ARROW, IDC_SIZEWE, LoadCursorW, SetCursor, WM_NCDESTROY, WM_NCHITTEST, WM_SETCURSOR,
};
use windows::core::PCWSTR;

const HOOK: usize = 2;

/// Left, top, right and bottom, pixels in the window.
pub type Place = [i32; 4];

#[derive(Default)]
struct Shared {
    places: RefCell<Vec<Place>>,
    widens: Cell<bool>,
}

/// For one window. Use it on the window's thread.
pub struct Strip(Rc<Shared>);

impl Strip {
    pub fn start(window: isize) -> Self {
        let shared = Rc::<Shared>::default();
        let data = Rc::into_raw(shared.clone());
        if !unsafe { SetWindowSubclass(HWND(window as _), Some(hooked), HOOK, data as usize) }.as_bool() {
            // SAFETY: nobody took the reference, so it is given back here.
            drop(unsafe { Rc::from_raw(data) });
        }
        Self(shared)
    }

    pub fn set(&self, places: Vec<Place>) {
        self.0.places.replace(places);
    }

    /// Shows the pointer over the window as an arrow to both sides, or as the window has it. Call it as the pointer
    /// moves.
    pub fn show_widens(&self, on: bool) {
        // Windows asked for the pointer's shape before it told of the move, so a change shows right away.
        if self.0.widens.replace(on) != on {
            show_cursor(if on { IDC_SIZEWE } else { IDC_ARROW });
        }
    }
}

fn show_cursor(name: PCWSTR) {
    if let Ok(cursor) = unsafe { LoadCursorW(None, name) } {
        unsafe { SetCursor(Some(cursor)) };
    }
}

unsafe extern "system" fn hooked(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    data: usize,
) -> LRESULT {
    let shared = data as *const Shared;
    // SAFETY: the window holds a reference until WM_NCDESTROY, below, after which this is not called again.
    if message == WM_SETCURSOR && lparam.0 as u32 & 0xFFFF == HTCLIENT && unsafe { &*shared }.widens.get() {
        show_cursor(IDC_SIZEWE);
        return LRESULT(1);
    }
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    if message == WM_NCDESTROY {
        let _ = unsafe { RemoveWindowSubclass(window, Some(hooked), HOOK) };
        // SAFETY: the reference `start` gave the window, which hears nothing more.
        drop(unsafe { Rc::from_raw(shared) });
    } else if message == WM_NCHITTEST && result.0 == HTCAPTION as isize {
        let mut point = POINT { x: i32::from(lparam.0 as i16), y: i32::from((lparam.0 >> 16) as i16) };
        let _ = unsafe { ScreenToClient(window, &mut point) };
        // SAFETY: the window holds a reference until WM_NCDESTROY.
        let places = unsafe { &*shared }.places.borrow();
        let over = |[left, top, right, bottom]: &Place| {
            (*left..*right).contains(&point.x) && (*top..*bottom).contains(&point.y)
        };
        if places.iter().any(over) {
            return LRESULT(HTCLIENT as isize);
        }
    }
    result
}
