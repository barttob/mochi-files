//! Windows' own menu for files, their properties, and the programs to open one with. **Only for a helper process:**
//! all of it runs the code of other programs, which may hang, crash or take its time.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId, TerminateProcess};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    ASSOC_FILTER_RECOMMENDED, BHID_DataObject, BHID_SFObject, BHID_SFUIObject, CMF_CANRENAME, CMF_EXTENDEDVERBS,
    CMF_ITEMMENU, CMF_NORMAL, CMIC_MASK_PTINVOKE, CMINVOKECOMMANDINFOEX, GCS_VERBW, IAssocHandler, IContextMenu,
    IContextMenu2, IContextMenu3, IShellFolder, IShellItem, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT,
    OPENASINFO, SEE_MASK_UNICODE, SHAssocEnumHandlers, SHCreateItemFromIDList, SHCreateShellItemArrayFromIDLists,
    SHCreateThreadRef, SHOpenWithDialog, SHParseDisplayName, SHSetInstanceExplorer, SHSetThreadRef,
    SIGDN_DESKTOPABSOLUTEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, EnumWindows,
    GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HMENU, IsWindowVisible, MSG, PostMessageW,
    RegisterClassW, SW_SHOWNORMAL, SetForegroundWindow, SetTimer, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenuEx,
    TranslateMessage, WINDOW_EX_STYLE, WM_DRAWITEM, WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, Error, HSTRING, IUnknown, Interface, PCSTR, PCWSTR, PSTR, Result, w};

use crate::bin::{name, tidied};
use crate::com::Com;
use crate::known::take;

/// The numbers that the lines of the menu may have.
const FIRST: u32 = 1;
const LAST: u32 = 0x7FFF;
/// How often it is looked whether anything is still open, and how long that may take to come.
const LOOK_MS: u32 = 250;
const GRACE: Duration = Duration::from_secs(2);

/// What other programs' code holds of this process while it still has something to do.
static HELD: AtomicI32 = AtomicI32::new(0);

thread_local! {
    /// The menu that is shown, which draws some of its lines itself.
    static SHOWN: RefCell<Option<IContextMenu>> = const { RefCell::new(None) };
}

/// Ends this process, whatever hangs in it, unless `done` is true after so long.
pub fn end_unless(done: &'static AtomicBool, after: Duration) {
    std::thread::spawn(move || {
        std::thread::sleep(after);
        if !done.load(Ordering::Relaxed) {
            let _ = unsafe { TerminateProcess(GetCurrentProcess(), 1) };
        }
    });
}

/// Has menus follow Windows' dark mode, as Explorer's do. Windows has no documented call for that; where this one is
/// missing they are light.
fn follow_dark_mode() {
    /// `SetPreferredAppMode` has only this number, and 1 is for "dark when Windows is".
    const SET_PREFERRED_APP_MODE: usize = 135;
    const ALLOW_DARK: i32 = 1;
    let Ok(theme) = (unsafe { LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) }) else { return };
    if let Some(set) = unsafe { GetProcAddress(theme, PCSTR(SET_PREFERRED_APP_MODE as *const u8)) } {
        // SAFETY: since Windows 10 1903 it takes and gives one number, and this program is for Windows 11.
        unsafe {
            let set: extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            set(ALLOW_DARK);
        }
    }
}

/// Where the shell is asked for all this, with a window that owns what it shows.
pub struct Shell {
    owner: HWND,
    /// The window that gets the keyboard back.
    from: HWND,
    at: (i32, i32),
    /// Neither the thread nor the process holds it for us.
    held: Option<IUnknown>,
    /// How often it is held when nobody else does.
    alone: i32,
}

/// The programs that Windows recommends for files that end as `path` does, the best first: what each is called, and what
/// to give `open_with`.
pub fn programs(path: &Path) -> Vec<(String, PathBuf)> {
    let _com = Com::start();
    let text = |handler: &IAssocHandler| unsafe {
        Some((take(handler.GetUIName().ok()?).to_string_lossy().into_owned(), take(handler.GetName().ok()?)))
    };
    handlers(path).iter().filter_map(text).collect()
}

fn handlers(path: &Path) -> Vec<IAssocHandler> {
    let Some(ending) = path.extension() else { return Vec::new() };
    let mut dot = OsString::from(".");
    dot.push(ending);
    let found = unsafe { SHAssocEnumHandlers(&HSTRING::from(dot.as_os_str()), ASSOC_FILTER_RECOMMENDED) };
    let Ok(found) = found else { return Vec::new() };
    let next = || {
        let mut one = [None];
        // At the end it says yes too, and gives none.
        unsafe { found.Next(&mut one, None) }.ok()?;
        one[0].take()
    };
    std::iter::from_fn(next).collect()
}

/// What was chosen in the menu.
enum Chosen {
    Nothing,
    /// By its number after `FIRST`, and by its name for programs, if it has one.
    Line(u32, String),
}

struct Lines(HMENU);

impl Drop for Lines {
    fn drop(&mut self) {
        let _ = unsafe { DestroyMenu(self.0) };
    }
}

/// Paths as the shell has them.
struct Items(Vec<*mut ITEMIDLIST>);

impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: each came from SHParseDisplayName, which leaves it to the caller.
        self.0.iter().for_each(|item| unsafe { CoTaskMemFree(Some(item.cast())) });
    }
}

impl Items {
    /// An error when Windows would take another file for one of them.
    fn of(paths: &[PathBuf]) -> Result<Self> {
        let mut items = Self(Vec::with_capacity(paths.len()));
        for path in paths {
            if tidied(path) {
                return Err(E_INVALIDARG.into());
            }
            let mut item = std::ptr::null_mut();
            unsafe { SHParseDisplayName(&HSTRING::from(path.as_path()), None, &mut item, 0, None)? };
            items.0.push(item);
            let there: IShellItem = unsafe { SHCreateItemFromIDList(item)? };
            // In other letters it is the same file.
            let plain = |path: &Path| path.to_string_lossy().to_lowercase();
            if plain(&name(&there, SIGDN_DESKTOPABSOLUTEPARSING)?) != plain(path) {
                return Err(E_INVALIDARG.into());
            }
        }
        Ok(items)
    }
}

extern "system" fn hear(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if matches!(message, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
        // Not borrowed while it runs: it may show another window, whose messages come here too.
        if let Some(menu) = SHOWN.with(|shown| shown.borrow().clone()) {
            let mut result = LRESULT(0);
            if let Ok(menu) = menu.cast::<IContextMenu3>() {
                if unsafe { menu.HandleMenuMsg2(message, wparam, lparam, Some(&mut result)) }.is_ok() {
                    return result;
                }
            } else if let Ok(menu) = menu.cast::<IContextMenu2>()
                && message != WM_MENUCHAR
                && unsafe { menu.HandleMenuMsg(message, wparam, lparam) }.is_ok()
            {
                return LRESULT(isize::from(message != WM_INITMENUPOPUP));
            }
        }
    }
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

impl Shell {
    /// `from` is the window that asks, and `at` where on the screen, in pixels.
    pub fn start(from: isize, at: (i32, i32)) -> Result<Self> {
        unsafe {
            OleInitialize(None)?;
            follow_dark_mode();
            // Other programs' code may go on in threads of its own. It holds this as long as it does.
            let mut held = None;
            SHCreateThreadRef(HELD.as_ptr(), &mut held)?;
            SHSetInstanceExplorer(held.as_ref());
            SHSetThreadRef(held.as_ref())?;
            let class = w!("MochiFilesShell");
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hear), lpszClassName: class, ..Default::default() });
            let (x, y) = at;
            let style: WINDOW_EX_STYLE = WS_EX_TOOLWINDOW;
            let owner = CreateWindowExW(style, class, None, WS_POPUP, x, y, 0, 0, None, None, None, None)?;
            // Without that a click elsewhere would not close the menu.
            let _ = SetForegroundWindow(owner);
            Ok(Self { owner, from: HWND(from as _), at, held, alone: HELD.load(Ordering::Relaxed) })
        }
    }

    /// Shows Windows' menu for these files in `folder`, or without any for the folder itself. Calls `shown` when it is
    /// about to be seen, and `chosen` once it is gone: with what was chosen if that is one of `ours`, which is then not
    /// done here.
    pub fn menu(
        &self,
        folder: &Path,
        paths: &[PathBuf],
        more: bool,
        ours: impl Fn(&str) -> bool,
        shown: impl FnOnce(),
        chosen: impl FnOnce(Option<&str>),
    ) -> Result<()> {
        let menu = self.of(folder, paths)?;
        let lines = Lines(unsafe { CreatePopupMenu()? });
        let mut flags = CMF_NORMAL;
        if !paths.is_empty() {
            flags |= CMF_CANRENAME | CMF_ITEMMENU;
        }
        if more {
            flags |= CMF_EXTENDEDVERBS;
        }
        unsafe { menu.QueryContextMenu(lines.0, 0, FIRST, LAST, flags).ok()? };
        SHOWN.with(|shown| shown.replace(Some(menu.clone())));
        shown();
        let what = self.track(&menu, &lines);
        SHOWN.with(|shown| shown.replace(None));
        match what {
            Chosen::Nothing => {
                self.give_back();
                chosen(None);
                Ok(())
            }
            Chosen::Line(_, verb) if ours(&verb) => {
                self.give_back();
                chosen(Some(&verb));
                Ok(())
            }
            Chosen::Line(line, _) => {
                chosen(None);
                self.invoke(&menu, folder, line as usize as *const u8, line as usize as *const u16)
            }
        }
    }

    /// Shows the properties of these.
    pub fn properties(&self, folder: &Path, paths: &[PathBuf]) -> Result<()> {
        let menu = self.of(folder, paths)?;
        self.invoke(&menu, folder, c"properties".as_ptr().cast(), w!("properties").as_ptr())
    }

    /// Opens `path` with one of `programs`.
    pub fn open_with(&self, path: &Path, program: &Path) -> Result<()> {
        let item = Items::of(&[path.to_path_buf()])?;
        let item: IShellItem = unsafe { SHCreateItemFromIDList(item.0[0])? };
        let is = |handler: &IAssocHandler| unsafe { handler.GetName() }.is_ok_and(|name| take(name) == *program);
        // It was there a moment ago.
        let handler = handlers(path).into_iter().find(is).ok_or_else(|| Error::from(E_FAIL))?;
        unsafe {
            let file: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
            handler.Invoke(&file)
        }
    }

    /// Has Windows ask with which program to open `path`, and open it with that. Comes back when that is over. Calls
    /// `shown` once there is a window on the screen that was not there before: Windows' question belongs to another process,
    /// and on some PCs never comes. What is in front says nothing, since that changes as soon as Windows is asked.
    pub fn choose_program(&self, path: &Path, shown: impl FnOnce() + Send + 'static) -> Result<()> {
        // As for the menu: no other file is to be opened in its place.
        drop(Items::of(&[path.to_path_buf()])?);
        let before = windows();
        std::thread::spawn(move || {
            while windows().iter().all(|(window, _)| before.iter().any(|(known, _)| known == window)) {
                std::thread::sleep(Duration::from_millis(100));
            }
            shown();
        });
        let path = HSTRING::from(path);
        let info = OPENASINFO {
            pcszFile: PCWSTR(path.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
        };
        unsafe { SHOpenWithDialog(Some(self.owner), &info) }
    }

    fn of(&self, folder: &Path, paths: &[PathBuf]) -> Result<IContextMenu> {
        if paths.is_empty() {
            let item = Items::of(&[folder.to_path_buf()])?;
            let item: IShellItem = unsafe { SHCreateItemFromIDList(item.0[0])? };
            let folder: IShellFolder = unsafe { item.BindToHandler(None, &BHID_SFObject)? };
            return unsafe { folder.CreateViewObject(self.owner) };
        }
        let items = Items::of(paths)?;
        let list: Vec<*const ITEMIDLIST> = items.0.iter().map(|item| item.cast_const()).collect();
        unsafe { SHCreateShellItemArrayFromIDLists(&list)?.BindToHandler(None, &BHID_SFUIObject) }
    }

    fn track(&self, menu: &IContextMenu, lines: &Lines) -> Chosen {
        let (x, y) = self.at;
        let flags = (TPM_RETURNCMD | TPM_RIGHTBUTTON).0;
        let line = unsafe { TrackPopupMenuEx(lines.0, flags, x, y, self.owner, None) };
        // Windows asks for this after a menu of a window that is not seen.
        let _ = unsafe { PostMessageW(Some(self.owner), WM_NULL, WPARAM(0), LPARAM(0)) };
        match (line.0 as u32).checked_sub(FIRST) {
            Some(line) => Chosen::Line(line, verb(menu, line)),
            None => Chosen::Nothing,
        }
    }

    /// The keyboard goes back to the window that asked, unless the user has gone elsewhere.
    fn give_back(&self) {
        unsafe {
            if GetForegroundWindow() == self.owner {
                let _ = SetForegroundWindow(self.from);
            }
        }
    }

    /// `line` and `wide` are the number of a line, or its name.
    fn invoke(&self, menu: &IContextMenu, folder: &Path, line: *const u8, wide: *const u16) -> Result<()> {
        let folder = HSTRING::from(folder);
        let info = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            hwnd: self.owner,
            lpVerb: PCSTR(line),
            lpVerbW: PCWSTR(wide),
            lpDirectoryW: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: POINT { x: self.at.0, y: self.at.1 },
            ..Default::default()
        };
        // SAFETY: the longer form begins as the shorter one does, and says how long it is.
        unsafe { menu.InvokeCommand((&raw const info).cast()) }
    }

    /// Stays as long as something that was begun here is still open or going on.
    pub fn stay(self) {
        unsafe { SetTimer(Some(self.owner), 1, LOOK_MS, None) };
        let mut last = Instant::now();
        let mut message = MSG::default();
        while last.elapsed() < GRACE && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
            unsafe {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            if HELD.load(Ordering::Relaxed) > self.alone || any_window() {
                last = Instant::now();
            }
        }
        unsafe {
            let _ = DestroyWindow(self.owner);
            let _ = SHSetThreadRef(None);
            SHSetInstanceExplorer(None);
        }
        drop(self.held);
        unsafe { OleUninitialize() };
    }
}

/// What a line of the menu is called for programs, in small letters; empty when it has no such name.
fn verb(menu: &IContextMenu, line: u32) -> String {
    let mut text = [0u16; 128];
    // With GCS_VERBW it writes wide letters, for which the call has no type of its own.
    let into = PSTR(text.as_mut_ptr().cast());
    let named = unsafe { menu.GetCommandString(line as usize, GCS_VERBW, None, into, text.len() as u32) };
    let long = text.iter().position(|unit| *unit == 0).unwrap_or(0);
    if named.is_ok() { String::from_utf16_lossy(&text[..long]).to_lowercase() } else { String::new() }
}

/// Whether this process shows a window.
fn any_window() -> bool {
    let ours = unsafe { GetCurrentProcessId() };
    windows().iter().any(|(_, process)| *process == ours)
}

/// The windows that can be seen on the screen, each with its process.
fn windows() -> Vec<(isize, u32)> {
    extern "system" fn look(window: HWND, found: LPARAM) -> BOOL {
        let (mut process, mut hidden) = (0, 0u32);
        let into = (&raw mut hidden).cast();
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            // Apps from the Store that wait have windows that count as visible.
            let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, into, size_of::<u32>() as u32);
            if IsWindowVisible(window).as_bool() && hidden == 0 {
                // SAFETY: it is the list below, which nobody else has until EnumWindows is back.
                (*(found.0 as *mut Vec<(isize, u32)>)).push((window.0 as isize, process));
            }
        }
        true.into()
    }
    let mut found = Vec::new();
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut found as isize)) };
    found
}

/// The code of an error for a file that Windows' shell would take for another one.
pub fn is_other_file(error: &Error) -> bool {
    error.code() == E_INVALIDARG
}

/// The names for programs of the lines in Windows' menu for these.
#[cfg(test)]
fn verbs(shell: &Shell, folder: &Path, paths: &[PathBuf]) -> Result<Vec<String>> {
    let menu = shell.of(folder, paths)?;
    let lines = Lines(unsafe { CreatePopupMenu()? });
    unsafe { menu.QueryContextMenu(lines.0, 0, FIRST, LAST, CMF_NORMAL | CMF_CANRENAME).ok()? };
    use windows::Win32::UI::WindowsAndMessaging::{GetMenuItemCount, GetMenuItemID};
    let count = unsafe { GetMenuItemCount(Some(lines.0)) };
    let ids = (0..count).map(|i| unsafe { GetMenuItemID(lines.0, i) });
    Ok(ids.filter(|id| (FIRST..=LAST).contains(id)).map(|id| verb(&menu, id - FIRST)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "runs the code of other programs, and takes the keyboard"]
    fn windows_menu_has_the_lines_that_are_done_here() {
        let at = std::env::temp_dir().join(format!("mochi-files-menu-{}", std::process::id()));
        std::fs::create_dir_all(at.join("folder")).unwrap();
        let file = at.join("zażółć & co.txt");
        std::fs::write(&file, "x").unwrap();
        let shell = Shell::start(0, (0, 0)).unwrap();
        let has = |paths: &[PathBuf], wanted: &[&str]| {
            let verbs = verbs(&shell, &at, paths).unwrap();
            wanted.iter().for_each(|verb| assert!(verbs.iter().any(|v| v == verb), "{verb}: {verbs:?}"));
        };
        has(&[file.clone(), at.join("folder")], &["cut", "copy", "delete", "properties"]);
        has(&[file], &["cut", "copy", "delete", "rename", "properties"]);
        // Explorer adds pasting to it by itself.
        has(&[], &["properties"]);
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn programs_have_names_and_files_without_an_ending_have_none() {
        let found = programs(Path::new(r"C:\x.txt"));
        assert!(!found.is_empty() && found.iter().all(|(name, id)| !name.is_empty() && !id.as_os_str().is_empty()));
        assert!(programs(Path::new(r"C:\x")).is_empty());
    }

    #[test]
    fn a_name_that_windows_tidies_is_never_taken_for_another() {
        let at = std::env::temp_dir().join(format!("mochi-files-items-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("a.txt"), "x").unwrap();
        let _com = Com::start();
        assert!(Items::of(&[at.join("a.txt")]).is_ok() && Items::of(&[at.join("A.TXT")]).is_ok());
        let other = Items::of(&[at.join("a.txt"), at.join("a.txt.")]).err().unwrap();
        assert!(is_other_file(&other), "{other}");
        assert!(Items::of(&[at.join("gone")]).is_err());
        std::fs::remove_dir_all(&at).unwrap();
    }
}
