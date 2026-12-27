//! Permissions of files: taking those of the folder a file is in now, and whose a file is.

use std::fs::OpenOptions;
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WIN32_ERROR};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT, SetSecurityInfo,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, EqualSid, GetSecurityDescriptorControl, GetTokenInformation, LookupAccountSidW,
    OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SE_DACL_PROTECTED, SID_NAME_USE, TOKEN_INFORMATION_CLASS,
    TOKEN_QUERY, TokenOwner, TokenUser, UNPROTECTED_DACL_SECURITY_INFORMATION,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    READ_CONTROL, WRITE_DAC,
};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::core::PWSTR;

use crate::change::exact;

/// Opens the file, folder or link itself.
pub(crate) fn open(path: &Path, access: u32) -> io::Result<std::fs::File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(exact(path))
}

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
        let file = open(path, access)?;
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

/// Who the file or folder at `path` belongs to, for people. None when that is this user, or Windows does not say.
pub fn other_owner(path: &Path) -> Option<String> {
    let file = open(path, READ_CONTROL.0).ok()?;
    let (mut owner, mut all) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    let handle = HANDLE(file.as_raw_handle());
    let (to, whole) = (Some(&raw mut owner), Some(&raw mut all));
    done(unsafe { GetSecurityInfo(handle, SE_FILE_OBJECT, OWNER_SECURITY_INFORMATION, to, None, None, None, whole) })
        .ok()?;
    let name = if is_user(owner) { None } else { account(owner) };
    // SAFETY: Windows made it for us; `owner` points into it, and nothing uses that after this.
    unsafe { LocalFree(Some(HLOCAL(all.0))) };
    name
}

/// The user that this program runs for. Boxed, since what Windows fills it with points into it.
pub(crate) struct User(Box<[u64; 16]>);

impl User {
    pub(crate) fn this() -> Option<Self> {
        Self::of(TokenUser)
    }

    /// `what` begins with who that is, as `TokenUser` does.
    fn of(what: TOKEN_INFORMATION_CLASS) -> Option<Self> {
        let mut token = HANDLE::default();
        // Of u64 for the alignment. The longest that there can be takes 84 bytes.
        let mut buffer = Box::new([0u64; 16]);
        let mut size = 0;
        // SAFETY: the buffer is as long as is said.
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
            let room = Some(buffer.as_mut_ptr().cast());
            let known = GetTokenInformation(token, what, room, size_of_val(&*buffer) as u32, &mut size);
            let _ = CloseHandle(token);
            known.ok()?;
        }
        Some(Self(buffer))
    }

    /// Good for as long as `self`.
    pub(crate) fn sid(&self) -> PSID {
        // SAFETY: once filled, it begins with a pointer into it, in TOKEN_USER and in TOKEN_OWNER.
        unsafe { *self.0.as_ptr().cast::<PSID>() }
    }

    /// The same as text, `S-1-…`.
    pub(crate) fn text(&self) -> io::Result<String> {
        let mut text = PWSTR::null();
        // SAFETY: the string is ended by a 0, and freed once it was copied.
        unsafe {
            ConvertSidToStringSidW(self.sid(), &mut text)
                .map_err(|error| io::Error::from_raw_os_error(error.code().0 & 0xFFFF))?;
            let copy = text.to_string();
            LocalFree(Some(HLOCAL(text.0.cast())));
            copy.map_err(io::Error::other)
        }
    }
}

/// Whether `who` is the user that this program runs for, or whom what it makes belongs to: with an administrator's rights that
/// is their group.
fn is_user(who: PSID) -> bool {
    let mut all = [TokenUser, TokenOwner].into_iter().filter_map(User::of);
    all.any(|user| unsafe { EqualSid(user.sid(), who) }.is_ok())
}

/// The name of a user or a group.
fn account(who: PSID) -> Option<String> {
    let (mut name, mut domain) = ([0u16; 256], [0u16; 256]);
    let (mut long, mut domain_long) = (name.len() as u32, domain.len() as u32);
    let mut kind = SID_NAME_USE::default();
    let (to, its) = (Some(PWSTR(name.as_mut_ptr())), Some(PWSTR(domain.as_mut_ptr())));
    // SAFETY: both have the lengths that are said.
    unsafe { LookupAccountSidW(None, who, to, &mut long, its, &mut domain_long, &mut kind) }.ok()?;
    Some(String::from_utf16_lossy(&name[..long as usize])).filter(|name| !name.is_empty())
}

/// Whether the folders have the same permissions, so that a file taken from one to the other keeps its own.
pub fn same(a: &Path, b: &Path) -> bool {
    match (Access::of(a, READ_CONTROL.0), Access::of(b, READ_CONTROL.0)) {
        (Ok(a), Ok(b)) => a.list() == b.list(),
        _ => false,
    }
}
