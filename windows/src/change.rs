//! Changing files without ever replacing one: another name for a file or folder, and taking a new, empty one away again.
//! Both go through a handle, so that what is looked at is what is changed.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::offset_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_DIR_NOT_EMPTY, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_POSIX_SEMANTICS,
    FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_DISPOSITION_INFO_EX_FLAGS, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_INFO_BY_HANDLE_CLASS, FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FileDispositionInfo, FileDispositionInfoEx, FileRenameInfo,
    GetFileInformationByHandle, SetFileInformationByHandle,
};

/// Tells a file from every other on its drive, whatever its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Id {
    volume: u32,
    index: u64,
}

impl Id {
    /// To send it to another process, which `from_parts` makes it from again.
    pub fn parts(self) -> (u32, u64) {
        (self.volume, self.index)
    }

    pub fn from_parts((volume, index): (u32, u64)) -> Self {
        Self { volume, index }
    }
}

/// Why a file was left as it is.
#[derive(Debug)]
pub enum Refused {
    /// There is another file with this name than the one meant.
    Another,
    /// Something is in it by now.
    NotEmpty,
    Windows(io::Error),
}

impl From<io::Error> for Refused {
    fn from(error: io::Error) -> Self {
        Self::Windows(error)
    }
}

/// `path`, which is whole and has no `.` or `..` in it, in the form that Windows takes letter for letter: of any length,
/// with a dot or a space at the end of a name, and with the name of a device.
pub fn exact(path: &Path) -> PathBuf {
    let text: Vec<u16> = path.as_os_str().encode_wide().collect();
    let starts = |with: &str| text.starts_with(&with.encode_utf16().collect::<Vec<_>>());
    let (prefix, from) = if starts(r"\\?\") || !path.is_absolute() {
        return path.to_path_buf();
    } else if starts(r"\\") {
        (r"\\?\UNC\", 2)
    } else {
        (r"\\?\", 0)
    };
    let mut out = OsString::from(prefix);
    out.push(OsString::from_wide(&text[from..]));
    out.into()
}

/// Opens the file, folder or link itself, never what a link points to, and reads nothing of it.
pub(crate) fn open(path: &Path, share: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode((DELETE | FILE_READ_ATTRIBUTES).0)
        .share_mode(share)
        .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT).0)
        .open(exact(path))
}

pub(crate) fn all() -> u32 {
    (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0
}

/// The code that Windows gave, which the standard library knows only without the bits around it.
fn error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(error.code().0 & 0xFFFF)
}

/// Which file it is, and how long.
fn look(file: &File) -> io::Result<(Id, u64)> {
    let mut data = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut data) }.map_err(error)?;
    let long = |high: u32, low: u32| u64::from(high) << 32 | u64::from(low);
    let id = Id { volume: data.dwVolumeSerialNumber, index: long(data.nFileIndexHigh, data.nFileIndexLow) };
    Ok((id, long(data.nFileSizeHigh, data.nFileSizeLow)))
}

fn set<T>(file: &File, class: FILE_INFO_BY_HANDLE_CLASS, info: *const T, size: usize) -> io::Result<()> {
    // SAFETY: the callers pass `size` bytes laid out as `class` wants them.
    unsafe { SetFileInformationByHandle(HANDLE(file.as_raw_handle()), class, info.cast(), size as u32) }.map_err(error)
}

/// Which file `path` is. Takes no more than the right to look at it.
pub fn id(path: &Path) -> io::Result<Id> {
    look(&crate::access::open(path, FILE_READ_ATTRIBUTES.0)?).map(|(id, _)| id)
}

/// The number of the drive that `path` is on.
pub fn drive(path: &Path) -> io::Result<u32> {
    id(path).map(|id| id.volume)
}

/// Gives the file, folder or link at `from` the path `to` on the same drive, when it is the one `expected`. Fails with
/// `AlreadyExists` when there is one with that name; other letters of the same name, large or small, are none.
pub fn rename(from: &Path, to: &Path, expected: Option<Id>) -> Result<Id, Refused> {
    let file = open(from, all())?;
    let (id, _) = look(&file)?;
    if expected.is_some_and(|expected| expected != id) {
        return Err(Refused::Another);
    }
    let to: Vec<u16> = exact(to).as_os_str().encode_wide().collect();
    let start = offset_of!(FILE_RENAME_INFO, FileName);
    let size = (start + 2 * (to.len() + 1)).max(size_of::<FILE_RENAME_INFO>());
    // Of u64 for the alignment. All 0 at first, which also means that nothing is replaced.
    let mut buffer = vec![0u64; size.div_ceil(8)];
    let info = buffer.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: the buffer has room for the structure with the name and a 0 after it.
    unsafe {
        (*info).Anonymous.ReplaceIfExists = false;
        (*info).FileNameLength = 2 * to.len() as u32;
        std::ptr::copy_nonoverlapping(to.as_ptr(), info.cast::<u8>().add(start).cast(), to.len());
    }
    set(&file, FileRenameInfo, info, size)?;
    // FAT numbers files by where they stand in their folder.
    Ok(look(&file)?.0)
}

/// Takes the file or folder at `path` away for good, when it is the one `expected` and nothing is in it. No other
/// program can have a file open meanwhile.
pub fn remove_empty(path: &Path, expected: Id, folder: bool) -> Result<(), Refused> {
    let file = open(path, if folder { all() } else { 0 })?;
    let (id, size) = look(&file)?;
    if id != expected {
        return Err(Refused::Another);
    }
    if size > 0 && !folder {
        return Err(Refused::NotEmpty);
    }
    // The first way makes the name free at once, even while somebody watches the folder. Not all file systems know it.
    let flags = FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0;
    let now = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_INFO_EX_FLAGS(flags) };
    let later = FILE_DISPOSITION_INFO { DeleteFile: true };
    let full = |error: &io::Error| error.raw_os_error() == Some(ERROR_DIR_NOT_EMPTY.0 as i32);
    let done = match set(&file, FileDispositionInfoEx, &now, size_of_val(&now)) {
        Err(error) if !full(&error) => set(&file, FileDispositionInfo, &later, size_of_val(&later)),
        done => done,
    };
    done.map_err(|error| if full(&error) { Refused::NotEmpty } else { Refused::Windows(error) })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::fs;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-change-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn names(&self) -> Vec<OsString> {
            let mut names: Vec<_> = fs::read_dir(&self.0).unwrap().map(|found| found.unwrap().file_name()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(exact(&self.0));
        }
    }

    /// The names of docs/files.md.
    pub(crate) fn hard() -> Vec<OsString> {
        let mut names: Vec<OsString> =
            ["zażółć 🍡.txt", "con.txt", "dot.", "space ", "שלום.txt", "مرحبا"].map(Into::into).into();
        names.push("x".repeat(255).into());
        names.push(OsString::from_wide(&[u16::from(b'h'), 0xD83C, u16::from(b'x')]));
        names
    }

    #[test]
    fn hard_names_are_taken_letter_for_letter_and_undone() {
        let folder = Folder::new("hard");
        // So deep that every path in it is longer than 260.
        let deep = folder.0.join("d".repeat(200)).join("e".repeat(100));
        fs::create_dir_all(exact(&deep)).unwrap();
        for at in [&folder.0, &deep] {
            for name in hard() {
                let (plain, hard) = (at.join("plain"), at.join(&name));
                fs::write(exact(&plain), "what is in it").unwrap();
                let id = rename(&plain, &hard, None).unwrap();
                let names: Vec<_> = fs::read_dir(exact(at)).unwrap().map(|found| found.unwrap().file_name()).collect();
                assert!(names.contains(&name) && !names.contains(&"plain".into()), "{name:?} in {names:?}");
                rename(&hard, &plain, Some(id)).unwrap();
                assert_eq!(fs::read(exact(&plain)).unwrap(), b"what is in it");
                fs::remove_file(exact(&plain)).unwrap();

                fs::create_dir(exact(&hard)).unwrap();
                remove_empty(&hard, super::id(&hard).unwrap(), true).unwrap();
                assert!(!fs::exists(exact(&hard)).unwrap(), "{name:?}");
            }
        }
    }

    #[test]
    fn nothing_is_ever_replaced() {
        let folder = Folder::new("clash");
        let at = |name: &str| folder.0.join(name);
        fs::write(at("a"), "first").unwrap();
        fs::write(at("b"), "second").unwrap();
        fs::create_dir(at("c")).unwrap();
        for to in ["b", "B", "c"] {
            let Err(Refused::Windows(error)) = rename(&at("a"), &at(to), None) else { panic!("{to}") };
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists, "{to}");
        }
        let Err(Refused::Windows(_)) = rename(&at("c"), &at("a"), None) else { panic!() };
        assert_eq!((fs::read(at("a")).unwrap(), fs::read(at("b")).unwrap()), (b"first".into(), b"second".into()));
        rename(&at("a"), &at("A"), None).unwrap();
        assert_eq!(folder.names(), ["A", "b", "c"], "only the letter is another");
        let Err(Refused::Windows(error)) = rename(&at("gone"), &at("x"), None) else { panic!() };
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_link_is_changed_and_not_what_it_points_to() {
        let folder = Folder::new("link");
        let at = |name: &str| folder.0.join(name);
        fs::create_dir(at("target")).unwrap();
        fs::write(at("target").join("kept"), "x").unwrap();
        let made =
            std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at("link")).arg(at("target")).output();
        assert!(made.unwrap().status.success());
        let id = rename(&at("link"), &at("other"), None).unwrap();
        assert_eq!(folder.names(), ["other", "target"]);
        assert_ne!(id, super::id(&at("target")).unwrap());
        remove_empty(&at("other"), id, true).unwrap();
        assert_eq!(
            (folder.names(), fs::read(at("target").join("kept")).unwrap()),
            (vec!["target".into()], b"x".into())
        );
    }

    #[test]
    fn only_the_same_and_empty_one_is_taken_away() {
        let folder = Folder::new("empty");
        let at = |name: &str| folder.0.join(name);
        fs::write(at("file"), "").unwrap();
        fs::create_dir(at("folder")).unwrap();
        let (file, dir) = (id(&at("file")).unwrap(), id(&at("folder")).unwrap());
        fs::write(at("file"), "written since").unwrap();
        fs::write(at("folder").join("in it"), "x").unwrap();
        assert!(matches!(remove_empty(&at("file"), file, false), Err(Refused::NotEmpty)));
        assert!(matches!(remove_empty(&at("folder"), dir, true), Err(Refused::NotEmpty)));
        // Another program saved by writing a new file and giving it the name.
        fs::write(at("new"), "").unwrap();
        fs::rename(at("new"), at("file")).unwrap();
        assert!(matches!(remove_empty(&at("file"), file, false), Err(Refused::Another)));
        assert!(matches!(rename(&at("file"), &at("x"), Some(file)), Err(Refused::Another)));
        let now = id(&at("file")).unwrap();
        let open = File::open(at("file")).unwrap();
        assert!(matches!(remove_empty(&at("file"), now, false), Err(Refused::Windows(_))), "in use");
        drop(open);
        remove_empty(&at("file"), now, false).unwrap();
        assert_eq!(folder.names(), ["folder"]);
    }

    #[test]
    fn exact_paths_of_drives_and_servers() {
        for (path, expected) in [
            (r"C:\a\b.", r"\\?\C:\a\b."),
            (r"\\nas\films\x", r"\\?\UNC\nas\films\x"),
            (r"\\?\C:\a", r"\\?\C:\a"),
            ("a", "a"),
        ] {
            assert_eq!(exact(Path::new(path)).as_os_str(), expected);
        }
    }
}
