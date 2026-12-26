//! Files on the clipboard, the way Explorer has them there: their paths, and whether they are to be copied or moved. And
//! paths as text.
//!
//! All but `sequence` may wait for another program: never on the interface thread. `mochi_windows::dragdrop` has the same for
//! Pocket, but takes paths as text, which not all are, and does not say whether they were cut.

use std::cell::Cell;
use std::ffi::{OsStr, OsString};
use std::mem::offset_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::time::Duration;

use windows::Win32::Foundation::{E_OUTOFMEMORY, GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{CFSTR_PREFERREDDROPEFFECT, DROPFILES, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW,
    HWND_MESSAGE, MSG, PostQuitMessage, RegisterClassW, SetWindowLongPtrW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_DESTROYCLIPBOARD, WM_RENDERFORMAT, WNDCLASSW,
};
use windows::core::{Error, Result, w};

/// Windows' numbers for text and for a list of paths.
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
/// What is to be done with the files: `DROPEFFECT_COPY`, `_MOVE` and `_LINK`.
const COPY: u32 = 1;
const MOVE: u32 = 2;
const LINK: u32 = 4;
/// Other programs hold the clipboard for a moment.
const TRIES: u32 = 20;
const PAUSE: Duration = Duration::from_millis(10);

/// Files that were copied or cut.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Files {
    pub paths: Vec<PathBuf>,
    /// They are to be moved, not copied.
    pub cut: bool,
    /// The number of the clipboard with them, for `forget`.
    pub sequence: u32,
}

/// The clipboard, closed again at the end.
struct Opened;

impl Opened {
    fn new() -> Result<Self> {
        Self::by(None)
    }

    /// What is put on it from now on is that window's.
    fn by(window: Option<HWND>) -> Result<Self> {
        let mut tries = 1;
        loop {
            match unsafe { OpenClipboard(window) } {
                Ok(()) => return Ok(Self),
                Err(error) if tries == TRIES => return Err(error),
                Err(_) => tries += 1,
            }
            std::thread::sleep(PAUSE);
        }
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        let _ = unsafe { CloseClipboard() };
    }
}

/// Another each time something is put on the clipboard. Asks nobody.
pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// `bytes` in memory that can be given to other programs.
pub(crate) fn memory(bytes: &[u8]) -> Result<HGLOBAL> {
    // SAFETY: the memory is as long as `bytes`, and nobody else has it yet.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let at = GlobalLock(memory);
        if at.is_null() {
            let _ = GlobalFree(Some(memory));
            return Err(Error::from(E_OUTOFMEMORY));
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
        // It says so with an error that is none once nobody holds it.
        let _ = GlobalUnlock(memory);
        Ok(memory)
    }
}

fn put(format: u32, bytes: &[u8]) -> Result<()> {
    let memory = memory(bytes)?;
    let set = unsafe { SetClipboardData(format, Some(HANDLE(memory.0))) };
    if set.is_err() {
        // Otherwise it is the clipboard's.
        let _ = unsafe { GlobalFree(Some(memory)) };
    }
    set.map(drop)
}

/// Puts these files on the clipboard, to be copied or, when `cut`, moved. Gives its number with them.
pub fn set(paths: &[PathBuf], cut: bool) -> Result<u32> {
    let list = list(paths);
    let _open = Opened::new()?;
    unsafe { EmptyClipboard() }?;
    // First, since files without it would be copied.
    put(effect(), &(if cut { MOVE } else { COPY | LINK }).to_le_bytes())?;
    put(CF_HDROP, &list)?;
    Ok(sequence())
}

/// Makes files that are in archives for another program, and says where they are now; None when that did not go.
pub type Make = Box<dyn FnOnce() -> Option<Vec<PathBuf>> + Send>;

/// Puts files that are in archives on the clipboard, to be copied. Only this program knows such paths, so others are not offered
/// any files at all.
pub fn set_archived(paths: &[PathBuf]) -> Result<u32> {
    let list = list(paths);
    let _open = Opened::new()?;
    unsafe { EmptyClipboard() }?;
    put(archived(), &list)?;
    Ok(sequence())
}

/// The same, but others are offered files too, which `make` makes once one of them asks. A thread waits for that as long as they
/// are on the clipboard.
pub fn set_archived_for_all(paths: Vec<PathBuf>, make: Make) -> Result<u32> {
    let (tell, done) = channel();
    let owner = std::thread::Builder::new().name("files-clip-owner".into());
    owner.spawn(move || own(&paths, make, &tell)).map_err(|_| Error::from(E_OUTOFMEMORY))?;
    done.recv().unwrap_or_else(|_| Err(E_OUTOFMEMORY.into()))
}

/// Offers them with a window of its own, which Windows asks for the files, until something else is on the clipboard.
fn own(paths: &[PathBuf], make: Make, tell: &Sender<Result<u32>>) {
    let make = Cell::new(Some(make));
    let offered = (|| unsafe {
        let class = w!("MochiFilesClip");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(asked), lpszClassName: class, ..Default::default() });
        let (ex, style, parent) = (WINDOW_EX_STYLE(0), WINDOW_STYLE(0), Some(HWND_MESSAGE));
        let window = CreateWindowExW(ex, class, None, style, 0, 0, 0, 0, parent, None, None, None)?;
        let put = (|| {
            let _open = Opened::by(Some(window))?;
            EmptyClipboard()?;
            put(archived(), &list(paths))?;
            put(effect(), &COPY.to_le_bytes())?;
            // Nothing for now, which it gives back as an error that is none.
            let _ = SetClipboardData(CF_HDROP, None);
            IsClipboardFormatAvailable(CF_HDROP)?;
            Ok(sequence())
        })();
        if put.is_err() {
            let _ = DestroyWindow(window);
        } else {
            // From here on, since emptying the clipboard was told to this window too.
            SetWindowLongPtrW(window, GWLP_USERDATA, &raw const make as isize);
        }
        put.map(|sequence| (window, sequence))
    })();
    let window = match offered {
        Ok((window, sequence)) => {
            let _ = tell.send(Ok(sequence));
            window
        }
        Err(error) => return drop(tell.send(Err(error))),
    };
    let mut message = MSG::default();
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&message);
        }
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        let _ = DestroyWindow(window);
    }
}

extern "system" fn asked(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: `own` sets it on this thread to something that outlives the window's messages, and takes it away again.
    let make = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Cell<Option<Make>>).as_ref() };
    match (message, make) {
        (WM_RENDERFORMAT, Some(make)) if wparam.0 as u32 == CF_HDROP => {
            // Whoever asks has the clipboard open.
            if let Some(paths) = make.take().and_then(|make| make()) {
                let _ = put(CF_HDROP, &list(&paths));
            }
        }
        // Something else is on it.
        (WM_DESTROYCLIPBOARD, Some(_)) => unsafe { PostQuitMessage(0) },
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

fn archived() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("MochiFiles.Archived")) }
}

pub(crate) fn list(paths: &[PathBuf]) -> Vec<u8> {
    let mut list = vec![0u8; size_of::<DROPFILES>()];
    list[offset_of!(DROPFILES, pFiles)] = size_of::<DROPFILES>() as u8;
    list[offset_of!(DROPFILES, fWide)] = 1;
    let units = paths.iter().flat_map(|path| path.as_os_str().encode_wide().chain([0])).chain([0]);
    list.extend(units.flat_map(u16::to_le_bytes));
    list
}

/// Puts `text` on the clipboard, letter for letter even where it is not valid Unicode.
pub fn set_text(text: &OsStr) -> Result<()> {
    let units: Vec<u8> = text.encode_wide().chain([0]).flat_map(u16::to_le_bytes).collect();
    let _open = Opened::new()?;
    unsafe { EmptyClipboard() }?;
    put(CF_UNICODETEXT, &units)
}

fn effect() -> u32 {
    unsafe { RegisterClipboardFormatW(CFSTR_PREFERREDDROPEFFECT) }
}

/// The files on the clipboard, if there are any.
pub fn get() -> Result<Option<Files>> {
    let _open = Opened::new()?;
    let there = |format: &u32| unsafe { IsClipboardFormatAvailable(*format) }.is_ok();
    // Our own first: to ask for the others would make files that nobody needs here.
    let Some(format) = [archived(), CF_HDROP].into_iter().find(there) else { return Ok(None) };
    let list = HDROP(unsafe { GetClipboardData(format) }?.0);
    Ok(Some(Files {
        // SAFETY: the list is valid while the clipboard is open.
        paths: unsafe { listed(list) },
        cut: number(effect()).is_some_and(|effect| effect & (MOVE | COPY) == MOVE),
        sequence: sequence(),
    }))
}

/// The files in a list of Windows'.
///
/// # Safety
/// `list` has to be one, and valid.
pub(crate) unsafe fn listed(list: HDROP) -> Vec<PathBuf> {
    // SAFETY (all): as the caller says.
    let count = unsafe { DragQueryFileW(list, u32::MAX, None) };
    let path = |i| {
        let mut name = vec![0; unsafe { DragQueryFileW(list, i, None) } as usize + 1];
        let long = unsafe { DragQueryFileW(list, i, Some(&mut name)) } as usize;
        PathBuf::from(OsString::from_wide(&name[..long]))
    };
    (0..count).map(path).filter(|path| path.is_absolute()).collect()
}

fn number(format: u32) -> Option<u32> {
    unsafe { IsClipboardFormatAvailable(format) }.ok()?;
    let memory = HGLOBAL(unsafe { GetClipboardData(format) }.ok()?.0);
    // SAFETY: the memory is valid while the clipboard is open, and as long as asked for.
    unsafe {
        let at = GlobalLock(memory);
        let number = (!at.is_null() && GlobalSize(memory) >= 4).then(|| at.cast::<u32>().read_unaligned());
        let _ = GlobalUnlock(memory);
        number
    }
}

/// Empties the clipboard when it still has what it had as number `sequence`: files that were cut are where they belong by
/// now, and whoever cut them shows them as such until then.
pub fn forget(expected: u32) -> Result<()> {
    let _open = Opened::new()?;
    if sequence() == expected { unsafe { EmptyClipboard() } } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// This is the user's own clipboard, so only when asked for.
    #[test]
    #[ignore = "changes the clipboard"]
    fn files_come_back_from_the_clipboard_as_they_went() {
        let half = PathBuf::from(OsString::from_wide(&[0x43, 0x3A, 0x5C, 0xD83C, 0x78]));
        let paths = vec![half, r"C:\zażółć 🍡.txt".into(), r"\\nas\films\dot.".into()];
        for cut in [true, false] {
            let sequence = set(&paths, cut).unwrap();
            let files = get().unwrap().unwrap();
            assert_eq!((&files.paths, files.cut), (&paths, cut));
            assert_eq!(files.sequence, sequence);
        }
        let last = sequence();
        forget(last.wrapping_sub(1)).unwrap();
        assert!(get().unwrap().is_some(), "something else is on it by now");
        forget(last).unwrap();
        assert_eq!(get().unwrap(), None);
    }
}
