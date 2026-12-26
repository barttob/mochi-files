//! "Show in folder" of other programs: Windows opens the folder as the user has it opened, then looks for a window of
//! Explorer's that shows it, to tell that which file is meant. This is such a window, without anything to see.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_NOTIMPL, HWND, LPARAM, RECT, SHANDLE_PTR, VARIANT_BOOL};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, DISPATCH_FLAGS, DISPPARAMS, EXCEPINFO, IDispatch, IDispatch_Impl,
    IServiceProvider, IServiceProvider_Impl, ITypeInfo,
};
use windows::Win32::System::Ole::IOleWindow_Impl;
use windows::Win32::System::Variant::{InitVariantFromBuffer, VARIANT};
use windows::Win32::UI::Controls::LPFNSVADDPROPSHEETPAGE;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    _SVGIO, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Profile, FOLDERID_Videos, FOLDERSETTINGS, GPFIDL_DEFAULT, ILCombine, ILGetSize, IShellBrowser, IShellItem,
    IShellView, IShellView_Impl, IShellWindows, IWebBrowser_Impl, IWebBrowserApp, IWebBrowserApp_Impl,
    KF_FLAG_DONT_VERIFY, SHCreateItemFromIDList, SHCreateItemFromRelativeName, SHGetIDListFromObject,
    SHGetKnownFolderIDList, SHGetPathFromIDListEx, SHParseDisplayName, SWC_BROWSER, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, WINDOW_EX_STYLE, WS_POPUP,
};
use windows::core::{BOOL, BSTR, GUID, HRESULT, HSTRING, Interface, PCWSTR, Ref, Result, w};
use windows_core::{IUnknownImpl, implement};

use crate::com::Com;

/// What the interfaces ask for and nobody calls.
macro_rules! nothing {
    ($(fn $name:ident($($what:ty),*) $(-> $gives:ty)?;)*) => {
        $(fn $name(&self, $(_: $what),*) -> Result<nothing!(@ $($gives)?)> { Err(E_NOTIMPL.into()) })*
    };
    (@) => { () };
    (@ $gives:ty) => { $gives };
}

/// "This PC", which holds the drives.
const THIS_PC: &str = "20D04FE0-3AEA-1069-A2D8-08002B30309D";

/// Files told come one after another; the first is meant.
type Told = Rc<RefCell<Option<OsString>>>;

/// An item in Windows' own words, freed with this.
struct Item(*mut ITEMIDLIST);

impl Item {
    fn of(path: &Path) -> Result<Self> {
        let mut item = std::ptr::null_mut();
        unsafe { SHParseDisplayName(&HSTRING::from(path), None, &mut item, 0, None)? };
        Ok(Self(item))
    }

    /// `path` by the name it has in this known folder; None when it is not in that.
    fn below(known: &GUID, path: &Path) -> Option<Self> {
        let item = Self(unsafe { SHGetKnownFolderIDList(known, KF_FLAG_DONT_VERIFY.0 as u32, None) }.ok()?);
        let rest = path.strip_prefix(item.path()?).ok()?;
        if rest.as_os_str().is_empty() {
            return Some(item);
        }
        let folder: IShellItem = unsafe { SHCreateItemFromIDList(item.0) }.ok()?;
        let below: IShellItem = unsafe { SHCreateItemFromRelativeName(&folder, &HSTRING::from(rest), None) }.ok()?;
        unsafe { SHGetIDListFromObject(&below) }.ok().map(Self)
    }

    fn bytes(&self) -> &[u8] {
        // SAFETY: Windows made it, and says how long it is.
        unsafe { std::slice::from_raw_parts(self.0.cast(), ILGetSize(Some(self.0)) as usize) }
    }

    fn path(&self) -> Option<PathBuf> {
        let mut path = vec![0; 32768];
        let there = unsafe { SHGetPathFromIDListEx(self.0, &mut path, GPFIDL_DEFAULT) }.as_bool();
        let end = path.iter().position(|unit| *unit == 0)?;
        there.then(|| PathBuf::from(<OsString as std::os::windows::ffi::OsStringExt>::from_wide(&path[..end])))
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        unsafe { CoTaskMemFree(Some(self.0.cast())) };
    }
}

/// What stands for the window. Windows asks it for its document, which is the view, and tells that.
///
/// Neither may be called from other threads, which `implement` would allow: what is told is no thread's but this one's.
#[implement(IWebBrowserApp, Agile = false)]
struct Browser {
    window: HWND,
    view: IShellView,
}

#[implement(IDispatch, IServiceProvider, IShellView, Agile = false)]
struct View {
    window: HWND,
    folder: PathBuf,
    told: Told,
}

impl IDispatch_Impl for Browser_Impl {
    nothing! {
        fn GetTypeInfoCount() -> u32;
        fn GetTypeInfo(u32, u32) -> ITypeInfo;
        fn GetIDsOfNames(*const GUID, *const PCWSTR, u32, u32, *mut i32);
        fn Invoke(i32, *const GUID, u32, DISPATCH_FLAGS, *const DISPPARAMS, *mut VARIANT, *mut EXCEPINFO, *mut u32);
    }
}

impl IWebBrowser_Impl for Browser_Impl {
    nothing! {
        fn GoBack();
        fn GoForward();
        fn GoHome();
        fn GoSearch();
        fn Navigate(&BSTR, *const VARIANT, *const VARIANT, *const VARIANT, *const VARIANT);
        fn Refresh();
        fn Refresh2(*const VARIANT);
        fn Stop();
        fn Application() -> IDispatch;
        fn Parent() -> IDispatch;
        fn Container() -> IDispatch;
        fn TopLevelContainer() -> VARIANT_BOOL;
        fn Type() -> BSTR;
        fn Left() -> i32;
        fn SetLeft(i32);
        fn Top() -> i32;
        fn SetTop(i32);
        fn Width() -> i32;
        fn SetWidth(i32);
        fn Height() -> i32;
        fn SetHeight(i32);
        fn LocationName() -> BSTR;
        fn LocationURL() -> BSTR;
        fn Busy() -> VARIANT_BOOL;
    }
    fn Document(&self) -> Result<IDispatch> {
        self.view.cast()
    }
}

impl IWebBrowserApp_Impl for Browser_Impl {
    nothing! {
        fn Quit();
        fn ClientToWindow(*mut i32, *mut i32);
        fn PutProperty(&BSTR, &VARIANT);
        fn GetProperty(&BSTR) -> VARIANT;
        fn Name() -> BSTR;
        fn FullName() -> BSTR;
        fn Path() -> BSTR;
        fn Visible() -> VARIANT_BOOL;
        fn SetVisible(VARIANT_BOOL);
        fn StatusBar() -> VARIANT_BOOL;
        fn SetStatusBar(VARIANT_BOOL);
        fn StatusText() -> BSTR;
        fn SetStatusText(&BSTR);
        fn ToolBar() -> i32;
        fn SetToolBar(i32);
        fn MenuBar() -> VARIANT_BOOL;
        fn SetMenuBar(VARIANT_BOOL);
        fn FullScreen() -> VARIANT_BOOL;
        fn SetFullScreen(VARIANT_BOOL);
    }
    fn HWND(&self) -> Result<SHANDLE_PTR> {
        Ok(SHANDLE_PTR(self.window.0 as isize))
    }
}

impl IDispatch_Impl for View_Impl {
    nothing! {
        fn GetTypeInfoCount() -> u32;
        fn GetTypeInfo(u32, u32) -> ITypeInfo;
        fn GetIDsOfNames(*const GUID, *const PCWSTR, u32, u32, *mut i32);
        fn Invoke(i32, *const GUID, u32, DISPATCH_FLAGS, *const DISPPARAMS, *mut VARIANT, *mut EXCEPINFO, *mut u32);
    }
}

impl IServiceProvider_Impl for View_Impl {
    fn QueryService(&self, _: *const GUID, wanted: *const GUID, object: *mut *mut core::ffi::c_void) -> Result<()> {
        let view: IShellView = self.to_interface();
        // SAFETY: COM gives both places, and what is put into the second is counted for whoever asked.
        unsafe { view.query(wanted, object).ok() }
    }
}

impl IOleWindow_Impl for View_Impl {
    nothing! {
        fn ContextSensitiveHelp(BOOL);
    }
    fn GetWindow(&self) -> Result<HWND> {
        Ok(self.window)
    }
}

/// Only `SelectItem` is asked for.
impl IShellView_Impl for View_Impl {
    nothing! {
        fn EnableModeless(BOOL);
        fn UIActivate(u32);
        fn Refresh();
        fn CreateViewWindow(Ref<IShellView>, *const FOLDERSETTINGS, Ref<IShellBrowser>, *const RECT) -> HWND;
        fn DestroyViewWindow();
        fn GetCurrentInfo() -> FOLDERSETTINGS;
        fn AddPropertySheetPages(u32, LPFNSVADDPROPSHEETPAGE, LPARAM);
        fn SaveViewState();
    }
    fn TranslateAccelerator(&self, _: *const MSG) -> HRESULT {
        E_NOTIMPL
    }
    fn SelectItem(&self, item: *const ITEMIDLIST, _: u32) -> Result<()> {
        // None is said to choose nothing.
        if item.is_null() || self.told.borrow().is_some() {
            return Ok(());
        }
        let folder = Item::of(&self.folder)?;
        // SAFETY: Windows gives an item of the folder, which is good as long as this call lasts.
        let whole = Item(unsafe { ILCombine(Some(folder.0), Some(item)) });
        *self.told.borrow_mut() = whole.path().and_then(|path| path.file_name().map(OsString::from));
        Ok(())
    }
    fn GetItemObject(&self, _: &_SVGIO, _: *const GUID, object: *mut *mut core::ffi::c_void) -> Result<()> {
        // SAFETY: COM gives a place for it, which has to be empty when there is none.
        unsafe { *object = std::ptr::null_mut() };
        Err(E_NOTIMPL.into())
    }
}

/// The hidden window and its entries in Windows' list of windows with folders.
struct StandIn {
    window: HWND,
    list: IShellWindows,
    entries: Vec<i32>,
}

impl StandIn {
    fn start(folder: &Path, told: Told) -> Result<Self> {
        let list: IShellWindows = unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)? };
        let window = unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), w!("Static"), None, WS_POPUP, 0, 0, 0, 0, None, None, None, None)?
        };
        let mut all = Self { window, list, entries: Vec::new() };
        for item in known_as(folder)? {
            let view = View { window, folder: folder.into(), told: told.clone() }.into();
            let browser: IWebBrowserApp = Browser { window, view }.into();
            let bytes = item.bytes();
            // SAFETY: the bytes are there for the call, which copies them.
            let place = unsafe { InitVariantFromBuffer(bytes.as_ptr().cast(), bytes.len() as u32)? };
            let entry = unsafe { all.list.Register(&browser, window.0 as i32, SWC_BROWSER)? };
            all.entries.push(entry);
            unsafe { all.list.OnNavigate(entry, &place)? };
        }
        Ok(all)
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        for entry in &self.entries {
            let _ = unsafe { self.list.Revoke(*entry) };
        }
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// All that Windows calls a folder. It looks for the one that the other program used: Downloads is there by itself, below the
/// user's folder and below the drive, and none of these is the same as another.
fn known_as(folder: &Path) -> Result<Vec<Item>> {
    let mut all = vec![Item::of(folder)?];
    let from_drive = PathBuf::from(format!(r"::{{{THIS_PC}}}\{}", folder.display()));
    let known = [
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Music,
        FOLDERID_Pictures,
        FOLDERID_Profile,
        FOLDERID_Videos,
    ];
    let below = known.iter().filter_map(|known| Item::below(known, folder));
    for item in Item::of(&from_drive).ok().into_iter().chain(below) {
        if all.iter().all(|other| other.bytes() != item.bytes()) {
            all.push(item);
        }
    }
    Ok(all)
}

/// Waits until Windows says which file in `folder` another program means, for `patience` at most. Call it on a thread of its
/// own, right after the folder was asked for.
pub fn file_meant(folder: &Path, patience: Duration) -> Option<OsString> {
    let _com = Com::start();
    let told = Told::default();
    let until = Instant::now() + patience;
    let _stand_in = StandIn::start(folder, told.clone()).ok()?;
    // Windows' calls come as messages.
    while told.borrow().is_none() {
        let left = until.checked_duration_since(Instant::now())?;
        unsafe { MsgWaitForMultipleObjectsEx(None, left.as_millis() as u32 + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE) };
        let mut message = MSG::default();
        while unsafe { PeekMessageW(&mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            unsafe { DispatchMessageW(&message) };
        }
    }
    told.take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::SHOpenFolderAndSelectItems;

    #[test]
    fn a_folder_has_a_name_for_each_way_to_it() {
        let _com = Com::start();
        let music = Item(unsafe { SHGetKnownFolderIDList(&FOLDERID_Music, 0, None) }.unwrap());
        let folder = music.path().unwrap();
        let all = known_as(&folder).unwrap();
        assert!(all.len() > 1 && all.iter().any(|item| item.bytes() == music.bytes()));
        assert!(all.iter().all(|item| item.path().as_ref() == Some(&folder)));
        assert_eq!(known_as(Path::new(r"C:\Windows")).unwrap().iter().filter(|item| item.path().is_none()).count(), 0);
        assert!(known_as(Path::new(r"C:\mochi-files never there")).is_err());
    }

    #[test]
    fn windows_says_which_file_is_meant() {
        let root = std::env::temp_dir().join(format!("mochi-files-meant-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let name = "Rechnung ä 🍡.txt";
        std::fs::write(root.join(name), "x").unwrap();
        let folder = root.clone();
        let waits = std::thread::spawn(move || file_meant(&folder, Duration::from_secs(10)));
        std::thread::sleep(Duration::from_millis(500));
        let _com = Com::start();
        let file = Item::of(&root.join(name)).unwrap();
        // What browsers call. It finds the stand-in, so it opens nothing.
        unsafe { SHOpenFolderAndSelectItems(file.0, None, 0) }.unwrap();
        assert_eq!(waits.join().unwrap(), Some(name.into()));
        assert_eq!(file_meant(&root, Duration::from_millis(100)), None, "nobody says anything");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
