//! Copying one file or one link, letter for letter and never over another. No other program's code runs here.
//!
//! Whole folders are `files_services`' work: the shell's own copying leaves out what is deeper than 260 characters, takes
//! another file for one whose name ends in a dot, and says that all went well.

use std::ffi::{OsString, c_void};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{
    ERROR_HANDLE_EOF, ERROR_INVALID_NAME, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    COPY_FILE_FAIL_IF_EXISTS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW, FILE_ATTRIBUTE_ARCHIVE,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED,
    FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    FILE_WRITE_ATTRIBUTES, FileBasicInfo, FindClose, FindFirstStreamW, FindNextStreamW, FindStreamInfoStandard,
    GetFileInformationByHandleEx, LPPROGRESS_ROUTINE_CALLBACK_REASON, PROGRESS_CANCEL, PROGRESS_CONTINUE,
    SetFileInformationByHandle, WIN32_FIND_STREAM_DATA,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT};
use windows::core::HSTRING;

use crate::change::exact;

/// The most that Windows keeps about a link.
const LINK: usize = 16 * 1024;

type Step<'a> = &'a mut dyn FnMut(u64) -> bool;

unsafe extern "system" fn heard(
    _: i64,
    moved: i64,
    _: i64,
    _: i64,
    _: u32,
    _: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _: HANDLE,
    _: HANDLE,
    step: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    // SAFETY: `file` passes a `Step` that lives for the whole call, on this thread.
    let step = unsafe { &mut *step.cast_mut().cast::<Step>() };
    if step(moved as u64) { PROGRESS_CONTINUE } else { PROGRESS_CANCEL }
}

fn error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0 & 0xFFFF)
}

/// Copies what is in the file, its streams, attributes and when it was changed. `step` hears how many bytes are copied, and
/// ends it with false. When it fails or ends, nothing of it is left at `to`.
pub fn file(from: &Path, to: &Path, mut step: Step) -> io::Result<()> {
    let (from, to) = (HSTRING::from(exact(from).as_path()), HSTRING::from(exact(to).as_path()));
    let data = (&raw mut step).cast_const().cast();
    // SAFETY: `heard` gets the `Step` above, and only during the call.
    unsafe { CopyFileExW(&from, &to, Some(heard), Some(data), None, COPY_FILE_FAIL_IF_EXISTS) }.map_err(error)
}

/// The names of what a file or folder has besides what is in it, such as `:Zone.Identifier:$DATA`, to be put after its path. None
/// where the drive knows no such things.
pub fn streams(path: &Path) -> io::Result<Vec<OsString>> {
    /// Its contents, which are a stream too.
    const CONTENTS: &str = "::$DATA";
    let mut found = WIN32_FIND_STREAM_DATA::default();
    let room = (&raw mut found).cast();
    let mut out = Vec::new();
    // SAFETY: `found` is what this level of information is, here and below.
    let search =
        match unsafe { FindFirstStreamW(&HSTRING::from(exact(path).as_path()), FindStreamInfoStandard, room, None) } {
            Ok(search) => search,
            Err(why)
                if [ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED]
                    .map(Into::into)
                    .contains(&why.code()) =>
            {
                return Ok(out);
            }
            Err(why) => return Err(error(why)),
        };
    loop {
        let long = found.cStreamName.iter().position(|unit| *unit == 0).unwrap_or(found.cStreamName.len());
        let name = OsString::from_wide(&found.cStreamName[..long]);
        if name != CONTENTS {
            out.push(name);
        }
        if let Err(why) = unsafe { FindNextStreamW(search, room) } {
            let _ = unsafe { FindClose(search) };
            return if why.code() == ERROR_HANDLE_EOF.into() { Ok(out) } else { Err(error(why)) };
        }
    }
}

/// Copies the streams of a folder; `file` does so for files. Left out where the drive cannot keep them, as Windows does with those
/// of files.
pub fn folder_streams(from: &Path, to: &Path) -> io::Result<()> {
    for name in streams(from)? {
        let of = |path: &Path| {
            let mut path = path.as_os_str().to_os_string();
            path.push(&name);
            PathBuf::from(path)
        };
        // They are short, and what cannot be read must not be taken for what the drive cannot keep.
        let what = std::fs::read(of(&exact(from)))?;
        match std::fs::write(of(&exact(to)), what) {
            Err(why) if why.raw_os_error() == Some(ERROR_INVALID_NAME.0 as i32) => return Ok(()),
            done => done?,
        }
    }
    Ok(())
}

fn open(path: &Path, access: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(exact(path))
}

/// Makes a link at `to` that points to where the one at `from` does. Windows lets only administrators and developers do so
/// with symbolic links; junctions are for all.
pub fn link(from: &Path, to: &Path) -> io::Result<()> {
    let source = open(from, FILE_READ_ATTRIBUTES.0)?;
    let folder = source.metadata()?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
    let mut data = vec![0u8; LINK];
    let mut size = 0;
    let handle = HANDLE(source.as_raw_handle());
    let room = Some(data.as_mut_ptr().cast());
    // SAFETY: `data` has room for as many bytes as are said.
    unsafe { DeviceIoControl(handle, FSCTL_GET_REPARSE_POINT, None, 0, room, LINK as u32, Some(&mut size), None) }
        .map_err(error)?;
    if folder {
        std::fs::create_dir(exact(to))?;
    } else {
        File::create_new(exact(to))?;
    }
    let made = open(to, FILE_WRITE_ATTRIBUTES.0).and_then(|made| {
        let handle = HANDLE(made.as_raw_handle());
        // SAFETY: Windows wrote `size` bytes into `data`.
        unsafe {
            DeviceIoControl(handle, FSCTL_SET_REPARSE_POINT, Some(data.as_ptr().cast()), size, None, 0, None, None)
        }
        .map_err(error)
    });
    if made.is_err() {
        let _ = if folder { std::fs::remove_dir(exact(to)) } else { std::fs::remove_file(exact(to)) };
    }
    made
}

/// Gives the file or folder at `to` the dates and marks (hidden, read-only and so on) of the one at `from`; when it was
/// made only if it is to pass for the same, `moved`.
pub fn marks(from: &Path, to: &Path, moved: bool) -> io::Result<()> {
    let source = open(from, FILE_READ_ATTRIBUTES.0)?;
    let target = open(to, FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0)?;
    let mut info = FILE_BASIC_INFO::default();
    let size = size_of_val(&info) as u32;
    // SAFETY (both): `info` is what this class of information is, and as large as said.
    unsafe {
        let from = HANDLE(source.as_raw_handle());
        GetFileInformationByHandleEx(from, FileBasicInfo, (&raw mut info).cast(), size).map_err(error)?;
    }
    let kept = FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_SYSTEM
        | FILE_ATTRIBUTE_ARCHIVE
        | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
    // 0 leaves a date as it is, and no attributes at all would leave those.
    let marks = match info.FileAttributes & kept.0 {
        0 => FILE_ATTRIBUTE_NORMAL.0,
        marks => marks,
    };
    info = FILE_BASIC_INFO {
        CreationTime: if moved { info.CreationTime } else { 0 },
        LastAccessTime: 0,
        LastWriteTime: info.LastWriteTime,
        ChangeTime: 0,
        FileAttributes: marks,
    };
    unsafe {
        let to = HANDLE(target.as_raw_handle());
        SetFileInformationByHandle(to, FileBasicInfo, (&raw const info).cast(), size).map_err(error)
    }
}
