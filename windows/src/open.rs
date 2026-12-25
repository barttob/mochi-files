//! Opening a file with its program, whatever its name: `mochi_windows::shell::open` takes only valid Unicode.

use std::path::Path;

use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{HSTRING, w};

use crate::com::Com;

/// Lets another program come to the front, as long as this one may.
pub fn let_front() {
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Opens `path` as a double click in Explorer does. Call it on a thread of its own: it may take long.
pub fn file(path: &Path) -> crate::Result<()> {
    let path = HSTRING::from(path);
    let _com = Com::start();
    // Allowed because the user has just pressed a key or button here. Otherwise the program opens behind this one.
    let_front();
    let result = unsafe { ShellExecuteW(None, w!("open"), &path, None, None, SW_SHOWNORMAL) };
    // Above 32 is success; the reason of a failure is read before anything else can replace it.
    if result.0 as isize > 32 { Ok(()) } else { Err(crate::Error::from_thread()) }
}
