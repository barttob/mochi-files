//! Opening a file with its program, whatever its name (`mochi_windows::shell::open` takes only valid Unicode), and a
//! terminal in a folder.

use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, GetLastError};
use windows::Win32::System::Pipes::WaitNamedPipeW;
use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, SW_SHOWNORMAL};
use windows::core::{HSTRING, w};

use crate::bin::tidied;
use crate::com::Com;

/// Lets another program come to the front, as long as this one may.
pub fn let_front() {
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
}

/// Whether a program answers on the pipe `name`, without troubling it.
pub fn answers(name: &str) -> bool {
    // One that is busy with somebody else is there too.
    unsafe { WaitNamedPipeW(&HSTRING::from(name), 1) }.as_bool() || unsafe { GetLastError() } != ERROR_FILE_NOT_FOUND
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

/// Opens a terminal in `folder`: Windows Terminal, or without it PowerShell. Neither is looked for in the folder itself.
pub fn terminal(folder: &Path) -> io::Result<()> {
    if tidied(folder) {
        // Windows would begin in another folder, or in none.
        return Err(io::Error::other("Windows cannot work in a folder whose name ends in a dot or a space"));
    }
    let_front();
    // Its own words for folders would have to be told apart from the path; the folder it is started in needs none.
    match Command::new("wt.exe").args(["-d", "."]).current_dir(folder).spawn() {
        Err(error) if error.kind() == io::ErrorKind::NotFound && folder.is_dir() => {
            Command::new("powershell.exe").current_dir(folder).creation_flags(CREATE_NEW_CONSOLE.0).spawn().map(drop)
        }
        started => started.map(drop),
    }
}
