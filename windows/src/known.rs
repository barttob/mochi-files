//! Where Windows keeps the user's own folders, which may be in OneDrive or on another drive.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
    FOLDERID_Videos, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Known {
    Home,
    Desktop,
    Documents,
    Downloads,
    Pictures,
    Music,
    Videos,
}

/// Where `known` is, whether or not there is such a folder now.
pub fn folder(known: Known) -> Option<PathBuf> {
    let id = match known {
        Known::Home => FOLDERID_Profile,
        Known::Desktop => FOLDERID_Desktop,
        Known::Documents => FOLDERID_Documents,
        Known::Downloads => FOLDERID_Downloads,
        Known::Pictures => FOLDERID_Pictures,
        Known::Music => FOLDERID_Music,
        Known::Videos => FOLDERID_Videos,
    };
    let path = unsafe { SHGetKnownFolderPath(&id, KF_FLAG_DONT_VERIFY, None) }.ok()?;
    // SAFETY: on success it is a text ending in 0, which is ours until it is freed below.
    let text = OsString::from_wide(unsafe { path.as_wide() });
    unsafe { CoTaskMemFree(Some(path.0.cast_const().cast())) };
    Some(text.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_users_folder() {
        assert_eq!(folder(Known::Home), std::env::var_os("USERPROFILE").map(PathBuf::from));
        assert!(folder(Known::Downloads).unwrap().is_absolute());
    }
}
