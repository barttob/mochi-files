//! Paths as Windows' shell has them, and never another file in the place of one.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::E_INVALIDARG;
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    BHID_DataObject, IShellItem, IShellItemArray, SHCreateItemFromIDList, SHCreateShellItemArrayFromIDLists,
    SHParseDisplayName, SIGDN_DESKTOPABSOLUTEPARSING,
};
use windows::core::{HSTRING, Result};

use crate::bin::{is_same, name, tidied};

pub(crate) struct Items(Vec<*mut ITEMIDLIST>);

// SAFETY: plain memory that belongs to the whole process and is only read until it is freed.
unsafe impl Send for Items {}

impl Drop for Items {
    fn drop(&mut self) {
        // SAFETY: each came from SHParseDisplayName, which leaves it to the caller.
        self.0.iter().for_each(|item| unsafe { CoTaskMemFree(Some(item.cast())) });
    }
}

impl Items {
    /// Looks at each of them, with COM on this thread. An error when Windows would take another file for one of them.
    pub(crate) fn of(paths: &[PathBuf]) -> Result<Self> {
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
            let named = name(&there, SIGDN_DESKTOPABSOLUTEPARSING)?;
            if plain(&named) != plain(path) && !is_same(&named, path) {
                return Err(E_INVALIDARG.into());
            }
        }
        Ok(items)
    }

    /// The first of them. There has to be one.
    pub(crate) fn first(&self) -> Result<IShellItem> {
        unsafe { SHCreateItemFromIDList(self.0[0]) }
    }

    pub(crate) fn array(&self) -> Result<IShellItemArray> {
        let list: Vec<*const ITEMIDLIST> = self.0.iter().map(|item| item.cast_const()).collect();
        unsafe { SHCreateShellItemArrayFromIDLists(&list) }
    }

    /// As they are given to other programs.
    pub(crate) fn data(&self) -> Result<IDataObject> {
        unsafe { self.array()?.BindToHandler(None, &BHID_DataObject) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_windows_tidies_is_never_taken_for_another() {
        let at = std::env::temp_dir().join(format!("mochi-files-items-{}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        std::fs::write(at.join("a.txt"), "x").unwrap();
        let _com = crate::com::Com::start();
        assert!(Items::of(&[at.join("a.txt")]).is_ok() && Items::of(&[at.join("A.TXT")]).is_ok());
        let other = Items::of(&[at.join("a.txt"), at.join("a.txt.")]).err().unwrap();
        assert!(crate::menu::is_other_file(&other), "{other}");
        assert!(Items::of(&[at.join("gone")]).is_err());
        std::fs::remove_dir_all(&at).unwrap();
    }
}
