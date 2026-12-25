//! Permissions of files: taking those of the folder a file is in now.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree, WIN32_ERROR};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, GetSecurityDescriptorControl, PSECURITY_DESCRIPTOR, SE_DACL_PROTECTED,
    UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    READ_CONTROL, WRITE_DAC,
};

use crate::change::exact;

/// Who may do what with a file, or a link itself.
struct Access {
    file: std::fs::File,
    /// Points into `all`.
    list: *mut ACL,
    all: PSECURITY_DESCRIPTOR,
}

impl Drop for Access {
    fn drop(&mut self) {
        // SAFETY: Windows made it for us, and nothing uses it after this.
        unsafe { LocalFree(Some(HLOCAL(self.all.0))) };
    }
}

fn done(code: WIN32_ERROR) -> io::Result<()> {
    if code.is_ok() { Ok(()) } else { Err(io::Error::from_raw_os_error(code.0 as i32)) }
}

impl Access {
    fn of(path: &Path, access: u32) -> io::Result<Self> {
        let file = OpenOptions::new()
            .access_mode(access)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
            .open(exact(path))?;
        let handle = HANDLE(file.as_raw_handle());
        let mut out = Self { file, list: std::ptr::null_mut(), all: PSECURITY_DESCRIPTOR::default() };
        let (list, all) = (Some(&raw mut out.list), Some(&raw mut out.all));
        done(unsafe {
            GetSecurityInfo(handle, SE_FILE_OBJECT, DACL_SECURITY_INFORMATION, None, None, list, None, all)
        })?;
        Ok(out)
    }

    /// Whether the user has it take none from its folder.
    fn is_apart(&self) -> bool {
        let (mut control, mut revision) = (0, 0);
        let known = unsafe { GetSecurityDescriptorControl(self.all, &mut control, &mut revision) };
        known.is_err() || control & SE_DACL_PROTECTED.0 != 0
    }

    fn list(&self) -> &[u8] {
        if self.list.is_null() {
            return &[];
        }
        // SAFETY: a list begins with its size, and lives as long as `self`.
        unsafe { std::slice::from_raw_parts(self.list.cast(), usize::from((*self.list).AclSize)) }
    }
}

/// Has the file or folder at `path` take the permissions of its folder again, with all that is in it. Those it has of its
/// own stay.
pub fn inherit(path: &Path) -> io::Result<()> {
    let access = Access::of(path, (READ_CONTROL | WRITE_DAC).0)?;
    if access.is_apart() {
        return Ok(());
    }
    let what = DACL_SECURITY_INFORMATION | UNPROTECTED_DACL_SECURITY_INFORMATION;
    let handle = HANDLE(access.file.as_raw_handle());
    done(unsafe { SetSecurityInfo(handle, SE_FILE_OBJECT, what, None, None, Some(access.list), None) })
}

/// Whether the folders have the same permissions, so that a file taken from one to the other keeps its own.
pub fn same(a: &Path, b: &Path) -> bool {
    match (Access::of(a, READ_CONTROL.0), Access::of(b, READ_CONTROL.0)) {
        (Ok(a), Ok(b)) => a.list() == b.list(),
        _ => false,
    }
}
