//! Places in a window's title strip that take clicks themselves instead of dragging the window: its tabs.

use std::cell::RefCell;
use std::rc::Rc;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{HTCAPTION, HTCLIENT, WM_NCDESTROY, WM_NCHITTEST};

const HOOK: usize = 2;

/// Left, top, right and bottom, pixels in the window.
pub type Place = [i32; 4];

/// The places of one window. Use it on the window's thread.
pub struct Strip(Rc<RefCell<Vec<Place>>>);

impl Strip {
    pub fn start(window: isize) -> Self {
        let places = Rc::<RefCell<Vec<Place>>>::default();
        let data = Rc::into_raw(places.clone());
        if !unsafe { SetWindowSubclass(HWND(window as _), Some(hooked), HOOK, data as usize) }.as_bool() {
            // SAFETY: nobody took the reference, so it is given back here.
            drop(unsafe { Rc::from_raw(data) });
        }
        Self(places)
    }

    pub fn set(&self, places: Vec<Place>) {
        self.0.replace(places);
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
    let result = unsafe { DefSubclassProc(window, message, wparam, lparam) };
    let places = data as *const RefCell<Vec<Place>>;
    if message == WM_NCDESTROY {
        let _ = unsafe { RemoveWindowSubclass(window, Some(hooked), HOOK) };
        // SAFETY: the reference `start` gave the window, which hears nothing more.
        drop(unsafe { Rc::from_raw(places) });
    } else if message == WM_NCHITTEST && result.0 == HTCAPTION as isize {
        let mut point = POINT { x: i32::from(lparam.0 as i16), y: i32::from((lparam.0 >> 16) as i16) };
        let _ = unsafe { ScreenToClient(window, &mut point) };
        // SAFETY: the window holds a reference until WM_NCDESTROY.
        let places = unsafe { &*places }.borrow();
        let over = |[left, top, right, bottom]: &Place| {
            (*left..*right).contains(&point.x) && (*top..*bottom).contains(&point.y)
        };
        if places.iter().any(over) {
            return LRESULT(HTCLIENT as isize);
        }
    }
    result
}
