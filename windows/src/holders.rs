//! Why Windows refused to change a file: which programs have it open, or something in it, or whose it is.
//!
//! The file system says which processes hold a file or folder, and the Restart Manager what those are called. The latter
//! alone would not do: it takes no folders.

use std::fs;
use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Wdk::Storage::FileSystem::{FileProcessIdsUsingFileInformation, NtQueryInformationFile};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::Storage::FileSystem::FILE_READ_ATTRIBUTES;
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::Win32::System::RestartManager::{
    CCH_RM_SESSION_KEY, RM_PROCESS_INFO, RM_UNIQUE_PROCESS, RmEndSession, RmGetList, RmRegisterResources,
    RmStartSession,
};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use crate::access;
use crate::change::{all, exact, open};

const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
/// How long a folder is searched for what is open in it.
const PATIENCE: Duration = Duration::from_secs(1);
/// Files the Restart Manager is asked about together.
const TOGETHER: usize = 500;
/// More processes with one file open are not told.
const MOST: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// `what`, the file itself or something in the folder, is open in programs with these names; none when Windows does
    /// not say.
    Open {
        what: PathBuf,
        by: Vec<String>,
    },
    /// This user may not change `what`. It belongs to `owner`, unless that is the user or nobody known.
    NoRight {
        what: PathBuf,
        owner: Option<String>,
    },
    Unknown,
}

/// Why the file or folder at `path` could not be changed or deleted, as far as that is still so. Changes nothing.
pub fn why(path: &Path) -> Why {
    if let Some(why) = tried(path) {
        return why;
    }
    match fs::symlink_metadata(exact(path)) {
        Ok(data) if data.is_dir() && !data.is_symlink() => within(path),
        Ok(_) => open_in(path).unwrap_or(Why::Unknown),
        Err(_) => Why::Unknown,
    }
}

/// Opens it as if to delete it, which tells a file in use from one that is not the user's. For a folder with something
/// open in it Windows says the same for both.
fn tried(path: &Path) -> Option<Why> {
    match open(path, all()).err()?.raw_os_error()? {
        ERROR_SHARING_VIOLATION => Some(open_in(path).unwrap_or(Why::Open { what: path.into(), by: Vec::new() })),
        ERROR_ACCESS_DENIED => Some(Why::NoRight { what: path.into(), owner: access::other_owner(path) }),
        _ => None,
    }
}

fn open_in(path: &Path) -> Option<Why> {
    let by = names(&processes(path).ok()?);
    (!by.is_empty()).then(|| Why::Open { what: path.into(), by })
}

/// Looks for the first thing in a folder that keeps it from being moved or deleted.
fn within(folder: &Path) -> Why {
    if let Some(why) = open_in(folder) {
        return why;
    }
    let start = Instant::now();
    let (mut folders, mut files) = (vec![folder.to_path_buf()], Vec::new());
    while let Some(folder) = folders.pop() {
        for found in fs::read_dir(exact(&folder)).into_iter().flatten().flatten() {
            if start.elapsed() > PATIENCE {
                return Why::Unknown;
            }
            let path = folder.join(found.file_name());
            if let Some(why) = tried(&path) {
                return why;
            }
            match found.file_type() {
                Ok(kind) if kind.is_dir() => folders.push(path),
                Ok(kind) if kind.is_file() => files.push(path),
                _ => {}
            }
        }
    }
    // Programs that run, and files opened by those that let others delete them.
    for some in files.chunks(TOGETHER) {
        let mut some = some;
        if start.elapsed() > PATIENCE {
            break;
        }
        if named(some, &[]).is_empty() {
            continue;
        }
        while some.len() > 1 {
            let (first, second) = some.split_at(some.len() / 2);
            some = if named(first, &[]).is_empty() { second } else { first };
        }
        if let Some(why) = some.first().and_then(|path| open_in(path)) {
            return why;
        }
    }
    Why::Unknown
}

/// The other processes that have the file or folder itself open, or run it.
fn processes(path: &Path) -> io::Result<Vec<u32>> {
    let file = access::open(path, FILE_READ_ATTRIBUTES.0)?;
    // How many there are, then their numbers.
    let mut found = vec![0usize; MOST + 1];
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: the buffer is as long as is said, and Windows only writes to it during the call.
    unsafe {
        NtQueryInformationFile(
            HANDLE(file.as_raw_handle()),
            &mut status,
            found.as_mut_ptr().cast(),
            size_of_val(&found[..]) as u32,
            FileProcessIdsUsingFileInformation,
        )
    }
    .ok()
    .map_err(|_| io::Error::from(io::ErrorKind::Unsupported))?;
    let count = (found[0] as u32 as usize).min(MOST);
    let ours = std::process::id();
    Ok(found[1..=count].iter().map(|id| *id as u32).filter(|id| *id != ours).collect())
}

/// What the programs of these processes are called.
fn names(processes: &[u32]) -> Vec<String> {
    let unique: Vec<_> = processes.iter().filter_map(|&id| process(id)).collect();
    if unique.is_empty() { Vec::new() } else { named(&[], &unique) }
}

/// The process with this number, told from others that have it later.
fn process(id: u32) -> Option<RM_UNIQUE_PROCESS> {
    let mut out = RM_UNIQUE_PROCESS { dwProcessId: id, ..Default::default() };
    let (mut end, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the handle is open until it is closed here, and nobody else has it.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?;
        let known = GetProcessTimes(handle, &mut out.ProcessStartTime, &mut end, &mut kernel, &mut user);
        let _ = CloseHandle(handle);
        known.ok()?;
    }
    Some(out)
}

/// The names, each once, of the programs that have one of `files` open or are one of `processes`.
fn named(files: &[PathBuf], processes: &[RM_UNIQUE_PROCESS]) -> Vec<String> {
    let mut session = 0;
    let mut key = [0u16; CCH_RM_SESSION_KEY as usize + 1];
    // SAFETY: the key has the length that Windows asks for.
    if unsafe { RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())) }.is_err() {
        return Vec::new();
    }
    let files: Vec<HSTRING> = files.iter().map(|path| HSTRING::from(exact(path).as_path())).collect();
    let files: Vec<PCWSTR> = files.iter().map(|path| PCWSTR(path.as_ptr())).collect();
    let mut found = vec![RM_PROCESS_INFO::default(); MOST];
    let (mut needed, mut count, mut reasons) = (0, found.len() as u32, 0);
    // SAFETY: the lists live until the session has ended, and `count` is the room there is.
    let done = unsafe {
        let asked = RmRegisterResources(
            session,
            (!files.is_empty()).then_some(&files[..]),
            (!processes.is_empty()).then_some(processes),
            None,
        );
        let done = asked
            .ok()
            .and_then(|()| RmGetList(session, &mut needed, &mut count, Some(found.as_mut_ptr()), &mut reasons).ok());
        let _ = RmEndSession(session);
        done
    };
    let mut out = Vec::new();
    if done.is_ok() {
        let ours = std::process::id();
        for one in found.iter().take(count as usize).filter(|one| one.Process.dwProcessId != ours) {
            let end = one.strAppName.iter().position(|unit| *unit == 0).unwrap_or(one.strAppName.len());
            let name = String::from_utf16_lossy(&one.strAppName[..end]);
            if !name.is_empty() && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-holders-{name}-{}", std::process::id()));
            // With a name that only the exact form of its path leads to.
            fs::create_dir_all(exact(&path.join("dir").join("in."))).unwrap();
            fs::write(exact(&path.join("dir").join("in.").join("file")), "x").unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(exact(&self.0));
        }
    }

    struct Held(Child);

    impl Drop for Held {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// Runs `command`, and waits until it has begun to say something.
    fn held(command: &mut Command) -> Held {
        use std::io::Read;
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        child.stdout.as_mut().unwrap().read_exact(&mut [0]).unwrap();
        Held(child)
    }

    fn who(why: Why) -> (PathBuf, String) {
        match why {
            Why::Open { what, by } => (what, by.join(", ")),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_program_with_a_file_open_is_named_also_for_the_folder_around_it() {
        let folder = Folder::new("file");
        let (dir, file) = (folder.0.join("dir"), folder.0.join("dir").join("in.").join("file"));
        assert_eq!((why(&dir), why(&file)), (Why::Unknown, Why::Unknown));
        for share in ["None", "ReadWrite,Delete"] {
            let open =
                format!("$f=[IO.File]::Open('{}','Open','Read','{share}');'o';Read-Host", exact(&file).display());
            let held = held(Command::new("powershell").args(["-NoProfile", "-Command", &open]));
            for asked in [&dir, &file] {
                let (what, by) = who(why(asked));
                assert_eq!(what, file, "{share}");
                assert!(by.contains("PowerShell"), "{by}");
            }
            drop(held);
        }
        assert_eq!(why(&dir), Why::Unknown);
    }

    #[test]
    fn a_program_that_runs_or_works_in_a_folder_is_named() {
        let folder = Folder::new("runs");
        let (dir, exe) = (folder.0.join("dir"), folder.0.join("dir").join("run.exe"));
        fs::copy(r"C:\Windows\System32\cmd.exe", &exe).unwrap();
        let runs = held(Command::new(&exe).args(["/k", "echo on"]));
        assert_eq!(who(why(&dir)).0, exe);
        assert!(!who(why(&exe)).1.is_empty());
        drop(runs);
        let below = folder.0.join("dir").join("below");
        fs::create_dir(&below).unwrap();
        let works = held(Command::new("cmd").args(["/k", "echo on"]).current_dir(&below));
        for asked in [&dir, &below] {
            let (what, by) = who(why(asked));
            assert_eq!(what, below);
            assert!(!by.is_empty());
        }
        drop(works);
    }

    #[test]
    fn what_belongs_to_windows_is_told_from_what_is_open() {
        let system = Path::new(r"C:\Windows\System32\ntdll.dll");
        let Why::NoRight { what, owner } = why(system) else { panic!("{:?}", why(system)) };
        assert_eq!(what, system);
        assert!(owner.is_some_and(|owner| !owner.is_empty()));
        let folder = Folder::new("rights");
        let file = folder.0.join("dir");
        assert_eq!(access::other_owner(&file), None, "one's own");
    }
}
