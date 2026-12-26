//! What is in a folder, with the numbers its drive gives the folders in there, which stay when they are renamed or moved. And the
//! drives themselves.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::offset_of;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{ERROR_NO_MORE_FILES, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_ID_BOTH_DIR_INFO,
    FILE_LIST_DIRECTORY, FileIdBothDirectoryInfo, GetDriveTypeW, GetFileInformationByHandle,
    GetFileInformationByHandleEx,
};
use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
use windows::core::HSTRING;

use crate::change::exact;

const BUFFER: usize = 64 * 1024;
/// A mark in the kind of a reparse point: it stands for something elsewhere, as links do and files in a cloud do not.
const SURROGATE: u32 = 0x2000_0000;
/// DRIVE_FIXED, which is in a part of `windows` that nothing else here needs.
const FIXED: u32 = 3;

/// A file or folder in a folder.
#[derive(Clone, Debug)]
pub struct Item {
    pub name: OsString,
    pub attributes: u32,
    pub size: u64,
    /// The last write in Windows' time.
    pub written: u64,
    pub number: u64,
    /// It leads elsewhere.
    pub link: bool,
}

/// What is known of a folder itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    /// The number of its drive's file system.
    pub drive: u32,
    pub number: u64,
    pub written: u64,
}

pub struct Folder(File);

impl Folder {
    pub fn open(path: &Path) -> io::Result<Self> {
        let options = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(exact(path))?;
        Ok(Self(options))
    }

    pub fn about(&self) -> io::Result<About> {
        let mut about = BY_HANDLE_FILE_INFORMATION::default();
        unsafe { GetFileInformationByHandle(HANDLE(self.0.as_raw_handle()), &mut about) }?;
        let whole = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
        Ok(About {
            drive: about.dwVolumeSerialNumber,
            number: whole(about.nFileIndexHigh, about.nFileIndexLow),
            written: whole(about.ftLastWriteTime.dwHighDateTime, about.ftLastWriteTime.dwLowDateTime),
        })
    }

    /// Everything in it.
    pub fn items(&self) -> io::Result<Vec<Item>> {
        let mut out = Vec::new();
        let mut buffer = vec![0u64; BUFFER / 8];
        loop {
            // SAFETY: Windows writes at most `BUFFER` bytes into it.
            let read = unsafe {
                GetFileInformationByHandleEx(
                    HANDLE(self.0.as_raw_handle()),
                    FileIdBothDirectoryInfo,
                    buffer.as_mut_ptr().cast(),
                    BUFFER as u32,
                )
            };
            match read {
                Ok(()) => {}
                Err(error) if error.code() == ERROR_NO_MORE_FILES.to_hresult() => return Ok(out),
                Err(error) => return Err(error.into()),
            }
            // SAFETY: all of the buffer is initialised, whatever was written.
            let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), BUFFER) };
            if parse(bytes, &mut out).is_none() {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
}

/// Reads FILE_ID_BOTH_DIR_INFO records.
fn parse(bytes: &[u8], out: &mut Vec<Item>) -> Option<()> {
    type Info = FILE_ID_BOTH_DIR_INFO;
    let mut at = 0;
    loop {
        let word = |part: usize| Some(u32::from_le_bytes(bytes.get(at + part..at + part + 4)?.try_into().ok()?));
        let long = |part: usize| Some(u64::from_le_bytes(bytes.get(at + part..at + part + 8)?.try_into().ok()?));
        let from = at + offset_of!(Info, FileName);
        let name = bytes.get(from..from + word(offset_of!(Info, FileNameLength))? as usize)?;
        let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
        if units != [u16::from(b'.')] && units != [u16::from(b'.'); 2] {
            let attributes = word(offset_of!(Info, FileAttributes))?;
            // For these it is the kind of reparse point.
            let kind = word(offset_of!(Info, EaSize))?;
            out.push(Item {
                name: OsString::from_wide(&units),
                attributes,
                size: long(offset_of!(Info, EndOfFile))?,
                written: long(offset_of!(Info, LastWriteTime))?,
                number: long(offset_of!(Info, FileId))?,
                link: attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && kind & SURROGATE != 0,
            });
        }
        match word(offset_of!(Info, NextEntryOffset))? as usize {
            0 => return Some(()),
            next => at += next,
        }
    }
}

/// The letters of the drives that stay in the PC, and of those that say so.
pub fn drives() -> Vec<char> {
    let fixed = |letter: &char| unsafe { GetDriveTypeW(&HSTRING::from(format!(r"{letter}:\"))) } == FIXED;
    ('A'..='Z').filter(fixed).collect()
}

/// This thread works only when nobody else needs the processor or the disk, until it ends.
pub fn step_back() {
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::fs::MetadataExt;

    #[test]
    fn lists_a_folder_as_the_standard_library_does_and_knows_links() {
        let at = std::env::temp_dir().join(format!("mochi-files-list-{}", std::process::id()));
        std::fs::create_dir_all(at.join("folder")).unwrap();
        // More than fit in one buffer.
        for i in 0..900 {
            std::fs::write(at.join(format!("zażółć 🍡 a rather long name to fill it sooner {i}")), vec![0; i % 7])
                .unwrap();
        }
        let mut link = std::process::Command::new("cmd");
        link.args(["/c", "mklink", "/J"]).arg(at.join("link")).arg(at.join("folder"));
        assert!(link.output().unwrap().status.success());
        let folder = Folder::open(&at).unwrap();
        let mut items = folder.items().unwrap();
        items.sort_by(|a, b| a.name.cmp(&b.name));
        let mut there: Vec<_> = std::fs::read_dir(&at).unwrap().map(Result::unwrap).collect();
        there.sort_by_key(std::fs::DirEntry::file_name);
        assert_eq!((items.len(), there.len()), (902, 902));
        for (item, there) in items.iter().zip(&there) {
            let data = there.metadata().unwrap();
            assert_eq!(
                (&item.name, item.attributes, item.size),
                (&there.file_name(), data.file_attributes(), data.file_size())
            );
            assert_eq!((item.written, item.link), (data.last_write_time(), item.name == "link"));
        }
        let inside = Folder::open(&at.join("folder")).unwrap().about().unwrap();
        let listed = items.iter().find(|item| item.name == "folder").unwrap();
        assert_eq!((listed.number, folder.about().unwrap().drive), (inside.number, inside.drive));
        assert!(Folder::open(&at.join("folder")).unwrap().items().unwrap().is_empty());
        assert!(Folder::open(&at.join("nope")).is_err());
        std::fs::remove_dir(at.join("link")).unwrap();
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn windows_drive_is_among_the_drives() {
        assert!(drives().contains(&std::env::var("SystemDrive").unwrap().chars().next().unwrap()));
    }
}
