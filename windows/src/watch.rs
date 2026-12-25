//! Watching one folder, without those below it, and telling what changed in it. It speaks even while the folder never
//! rests, and lets go of a drive that is being ejected.
//!
//! `mochi_windows::filewatch` serves settings files and small trees; docs/files.md says why it does not serve here.

use std::ffi::{OsString, c_void};
use std::fs::{File, OpenOptions};
use std::mem::offset_of;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_NOTIFY_ACTION, CM_NOTIFY_ACTION_DEVICEQUERYREMOVE, CM_NOTIFY_EVENT_DATA, CM_NOTIFY_FILTER, CM_NOTIFY_FILTER_0,
    CM_NOTIFY_FILTER_0_1, CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE, CM_Register_Notification, CM_Unregister_Notification,
    CR_SUCCESS, HCMNOTIFICATION,
};
use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_NOTIFY_ENUM_DIR, HANDLE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION, FILE_ACTION_REMOVED, FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE,
    FILE_NOTIFY_CHANGE_ATTRIBUTES, FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_EXTENDED_INFORMATION, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, ReadDirectoryChangesExW, ReadDirectoryChangesW,
    ReadDirectoryNotifyExtendedInformation,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};

/// Changes this close together are told together.
const SETTLE: Duration = Duration::from_millis(100);
/// How long the first change waits at most, however busy the folder is.
const LONGEST: Duration = Duration::from_millis(500);
/// How long Windows waits for the folder to be let go of before the drive is ejected.
const LET_GO_MS: u32 = 2000;
/// The most a server accepts.
const BUFFER: usize = 64 * 1024;
const FILTER: FILE_NOTIFY_CHANGE = FILE_NOTIFY_CHANGE(
    FILE_NOTIFY_CHANGE_FILE_NAME.0
        | FILE_NOTIFY_CHANGE_DIR_NAME.0
        | FILE_NOTIFY_CHANGE_ATTRIBUTES.0
        | FILE_NOTIFY_CHANGE_SIZE.0
        | FILE_NOTIFY_CHANGE_LAST_WRITE.0,
);

/// A file or folder as it was when it changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub name: OsString,
    pub attributes: u32,
    pub size: u64,
    /// The last write in Windows' time: tenths of a microsecond since 1601-01-01 UTC.
    pub written: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// It is new, or different now.
    Is(Found),
    Gone(OsString),
    Renamed {
        from: OsString,
        to: Found,
    },
}

/// What a watch has to tell.
#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    /// What changed, in the order it did.
    Changes(Vec<Change>),
    /// Something changed, and Windows cannot say what: read the folder again.
    Unknown,
    /// Nothing more will come, because the folder is gone or its server does not answer.
    Ended,
    /// `Stop::set` was called, or the drive is being ejected. The folder must not be opened again.
    Stopped,
}

fn event() -> crate::Result<OwnedHandle> {
    let handle = unsafe { CreateEventW(None, true, false, None)? };
    // SAFETY: CreateEventW succeeded, so the handle is open and owned by nobody else.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

fn raw(handle: &impl AsRawHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// Ends a watch from another thread, without waiting for it.
#[derive(Clone, Debug)]
pub struct Stop(Arc<OwnedHandle>);

impl Stop {
    pub fn new() -> crate::Result<Self> {
        event().map(|event| Self(Arc::new(event)))
    }

    pub fn set(&self) {
        // Fails only for a handle that is no event.
        let _ = unsafe { SetEvent(raw(&*self.0)) };
    }
}

/// A folder being watched. Changes are kept from `start` on; `wait` tells them.
pub struct Watch {
    /// None once let go of.
    folder: Option<File>,
    io: OwnedHandle,
    stop: Stop,
    eject: Option<Eject>,
    /// Records need an alignment of 8. Windows writes into this and `overlapped` while `queued`.
    buffer: Vec<u64>,
    overlapped: Box<OVERLAPPED>,
    queued: bool,
    /// Whether changes come with sizes and dates. Some servers and file systems cannot; then they are `Unknown`.
    full: bool,
    /// The old name of a rename whose new one is still to come.
    from: Option<OsString>,
}

impl Watch {
    pub fn start(folder: &Path, stop: &Stop) -> crate::Result<Self> {
        // The standard library's open takes paths of any length.
        let folder = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY.0)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).0)
            .open(folder)?;
        let mut watch = Self {
            folder: Some(folder),
            io: event()?,
            stop: stop.clone(),
            eject: None,
            buffer: vec![0; BUFFER / 8],
            overlapped: Box::default(),
            queued: false,
            full: true,
            from: None,
        };
        watch.queue()?;
        Ok(watch)
    }

    /// Lets go of the folder when its drive is about to be ejected, which an open folder would prevent.
    pub fn follow_ejecting(&mut self) {
        self.eject = self.folder.as_ref().and_then(|folder| Eject::follow(folder).ok());
    }

    /// Waits until something changed and settled, at most half a second after the first change.
    pub fn wait(&mut self) -> Event {
        let mut changes = Vec::new();
        let mut unknown = false;
        // When the first and the last change came.
        let mut came: Option<(Instant, Instant)> = None;
        let told = |changes: Vec<Change>, unknown| if unknown { Event::Unknown } else { Event::Changes(changes) };
        loop {
            // The next call finds out again that it ended.
            if !self.queued && self.queue().is_err() {
                return if came.is_some() { told(changes, unknown) } else { Event::Ended };
            }
            let timeout = match came {
                None => INFINITE,
                Some((first, last)) => {
                    let left = (first + LONGEST).min(last + SETTLE).saturating_duration_since(Instant::now());
                    // Asked before waiting: in a folder that never rests there is always something to read.
                    if left.is_zero() {
                        return told(changes, unknown);
                    }
                    left.as_millis() as u32 + 1
                }
            };
            let mut handles = vec![raw(&*self.stop.0), raw(&self.io)];
            handles.extend(self.eject.as_ref().map(|eject| raw(&eject.signals.asked)));
            let woke = unsafe { WaitForMultipleObjects(&handles, false, timeout) };
            if woke == WAIT_TIMEOUT {
                return told(changes, unknown);
            } else if woke.0 != WAIT_OBJECT_0.0 + 1 {
                self.let_go();
                return Event::Stopped;
            }
            match self.read(&mut changes) {
                Ok(known) => unknown |= !known,
                Err(_) if came.is_some() => return told(changes, unknown),
                Err(_) => return Event::Ended,
            }
            // A long list would take as long to go through as reading the folder again.
            if unknown {
                changes.clear();
            }
            let now = Instant::now();
            came = Some((came.map_or(now, |(first, _)| first), now));
        }
    }

    /// Has Windows write the next changes into the buffer.
    fn queue(&mut self) -> crate::Result<()> {
        let folder = self.folder.as_ref().map(raw).ok_or_else(crate::Error::empty)?;
        *self.overlapped = OVERLAPPED { hEvent: raw(&self.io), ..Default::default() };
        unsafe { ResetEvent(raw(&self.io)) }?;
        let (buffer, overlapped) = (self.buffer.as_mut_ptr().cast(), Some(&raw mut *self.overlapped));
        // SAFETY (both): the buffer is BUFFER long; it and `overlapped` stay where they are and untouched until the
        // read has ended, which `let_go` waits for before they are dropped.
        if self.full {
            let class = ReadDirectoryNotifyExtendedInformation;
            let asked = unsafe {
                ReadDirectoryChangesExW(folder, buffer, BUFFER as u32, false, FILTER, None, overlapped, None, class)
            };
            match asked {
                Err(error) if cannot(&error) => self.full = false,
                asked => {
                    self.queued = asked.is_ok();
                    return asked;
                }
            }
        }
        unsafe { ReadDirectoryChangesW(folder, buffer, BUFFER as u32, false, FILTER, None, overlapped, None) }?;
        self.queued = true;
        Ok(())
    }

    /// Takes the changes of a read that has ended; false when they are not known.
    fn read(&mut self, changes: &mut Vec<Change>) -> crate::Result<bool> {
        self.queued = false;
        let Some(folder) = &self.folder else { return Err(crate::Error::empty()) };
        let mut size = 0;
        match unsafe { GetOverlappedResult(raw(folder), &*self.overlapped, &mut size, false) } {
            Ok(()) => {}
            Err(error) if error.code() == ERROR_NOTIFY_ENUM_DIR.to_hresult() => return Ok(false),
            Err(error) if self.full && cannot(&error) => {
                self.full = false;
                return Ok(false);
            }
            Err(error) => return Err(error),
        }
        // Nothing written means more changes than fit.
        if size == 0 || !self.full {
            return Ok(false);
        }
        // SAFETY: the read has ended, so Windows writes no more; it wrote at most the buffer's length.
        let records =
            unsafe { std::slice::from_raw_parts(self.buffer.as_ptr().cast::<u8>(), (size as usize).min(BUFFER)) };
        Ok(parse(records, &mut self.from, changes))
    }

    /// Ends the read under way and closes the folder.
    fn let_go(&mut self) {
        if let Some(folder) = self.folder.take()
            && self.queued
        {
            let mut size = 0;
            unsafe {
                let _ = CancelIoEx(raw(&folder), Some(&*self.overlapped));
                // Until then Windows may still write.
                let _ = GetOverlappedResult(raw(&folder), &*self.overlapped, &mut size, true);
            }
            self.queued = false;
        }
        if let Some(eject) = &self.eject {
            let _ = unsafe { SetEvent(raw(&eject.signals.closed)) };
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.let_go();
    }
}

/// Whether the folder's file system or server does not know a call.
fn cannot(error: &crate::Error) -> bool {
    [ERROR_INVALID_FUNCTION, ERROR_NOT_SUPPORTED, ERROR_INVALID_PARAMETER]
        .iter()
        .any(|code| error.code() == code.to_hresult())
}

/// Reads FILE_NOTIFY_EXTENDED_INFORMATION records into `changes`; false when one does not say which file it is about.
fn parse(records: &[u8], from: &mut Option<OsString>, changes: &mut Vec<Change>) -> bool {
    type Record = FILE_NOTIFY_EXTENDED_INFORMATION;
    let mut rest = records;
    loop {
        let word = |at: usize| Some(u32::from_le_bytes(rest.get(at..at + 4)?.try_into().ok()?));
        let long = |at: usize| Some(u64::from_le_bytes(rest.get(at..at + 8)?.try_into().ok()?));
        let read = || {
            let start = offset_of!(Record, FileName);
            let name = rest.get(start..start + word(offset_of!(Record, FileNameLength))? as usize)?;
            let units: Vec<u16> = name.as_chunks::<2>().0.iter().map(|&pair| u16::from_le_bytes(pair)).collect();
            let found = Found {
                attributes: word(offset_of!(Record, FileAttributes))?,
                size: long(offset_of!(Record, FileSize))?,
                written: long(offset_of!(Record, LastModificationTime))?,
                name: OsString::from_wide(&units),
            };
            let action = FILE_ACTION(word(offset_of!(Record, Action))?);
            Some((word(offset_of!(Record, NextEntryOffset))? as usize, action, found, is_short(&units)))
        };
        let Some((next, action, found, short)) = read() else { return false };
        if short {
            *from = None;
            return false;
        }
        let old = from.take();
        match (action, old) {
            (FILE_ACTION_RENAMED_NEW_NAME, Some(from)) => changes.push(Change::Renamed { from, to: found }),
            (_, old) => {
                changes.extend(old.map(Change::Gone));
                match action {
                    FILE_ACTION_REMOVED => changes.push(Change::Gone(found.name)),
                    FILE_ACTION_RENAMED_OLD_NAME => *from = Some(found.name),
                    _ => changes.push(Change::Is(found)),
                }
            }
        }
        if next == 0 {
            return true;
        }
        let Some(after) = rest.get(next..) else { return false };
        rest = after;
    }
}

/// Whether a name may be the short one of a file with a longer, such as `PROGRA~1`: Windows tells whichever the
/// program that made the change used.
fn is_short(name: &[u16]) -> bool {
    let digit = |unit: &u16| (u16::from(b'0')..=u16::from(b'9')).contains(unit);
    name.len() <= 12 && name.windows(2).any(|pair| pair[0] == u16::from(b'~') && digit(&pair[1]))
}

/// Windows' question whether a drive may be ejected. Dropping it stops the questions.
struct Eject {
    registration: HCMNOTIFICATION,
    /// Its callback reads them until it is unregistered.
    signals: Arc<Signals>,
}

struct Signals {
    /// The drive is to be ejected.
    asked: OwnedHandle,
    /// The folder is closed.
    closed: OwnedHandle,
}

impl Eject {
    fn follow(folder: &File) -> crate::Result<Self> {
        let signals = Arc::new(Signals { asked: event()?, closed: event()? });
        let filter = CM_NOTIFY_FILTER {
            cbSize: size_of::<CM_NOTIFY_FILTER>() as u32,
            FilterType: CM_NOTIFY_FILTER_TYPE_DEVICEHANDLE,
            u: CM_NOTIFY_FILTER_0 { DeviceHandle: CM_NOTIFY_FILTER_0_1 { hTarget: raw(folder) } },
            ..Default::default()
        };
        let mut registration = HCMNOTIFICATION::default();
        // SAFETY: the context lives until `drop` has unregistered the callback.
        let context = Arc::as_ptr(&signals).cast::<c_void>();
        let done = unsafe { CM_Register_Notification(&filter, Some(context), Some(asked), &mut registration) };
        // Folders on servers have no device to ask about.
        if done != CR_SUCCESS { Err(crate::Error::empty()) } else { Ok(Self { registration, signals }) }
    }
}

impl Drop for Eject {
    fn drop(&mut self) {
        // Waits for a callback under way, which must not be left waiting for the folder: `let_go` came first.
        unsafe { CM_Unregister_Notification(self.registration) };
    }
}

unsafe extern "system" fn asked(
    _: HCMNOTIFICATION,
    context: *const c_void,
    action: CM_NOTIFY_ACTION,
    _: *const CM_NOTIFY_EVENT_DATA,
    _: u32,
) -> u32 {
    if action == CM_NOTIFY_ACTION_DEVICEQUERYREMOVE {
        // SAFETY: `follow` passes its signals, which outlive the registration.
        let signals = unsafe { &*context.cast::<Signals>() };
        unsafe {
            let _ = SetEvent(raw(&signals.asked));
            WaitForSingleObject(raw(&signals.closed), LET_GO_MS);
        }
    }
    // Never against it.
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-watch-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn at(&self, name: impl AsRef<Path>) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn changes(event: Event) -> Vec<Change> {
        match event {
            Event::Changes(changes) => changes,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn tells_what_changed_here_and_not_below() {
        let folder = Folder::new("what");
        std::fs::create_dir(folder.at("below")).unwrap();
        let mut watch = Watch::start(&folder.0, &Stop::new().unwrap()).unwrap();
        watch.follow_ejecting();
        // Half of a surrogate pair: a name Windows allows and Unicode does not.
        let half = OsString::from_wide(&[0xD83C, u16::from(b'x')]);
        std::fs::write(folder.at("zażółć 🍡.txt"), "12345").unwrap();
        std::fs::rename(folder.at("zażółć 🍡.txt"), folder.at(&half)).unwrap();
        let told = changes(watch.wait());
        let Some(Change::Renamed { from, to }) = told.iter().find(|c| matches!(c, Change::Renamed { .. })) else {
            panic!("{told:?}")
        };
        assert_eq!((from.to_str(), &to.name, to.size), (Some("zażółć 🍡.txt"), &half, 5));
        let data = std::os::windows::fs::MetadataExt::last_write_time(&folder.at(&half).metadata().unwrap());
        assert_eq!(to.written, data);

        std::fs::remove_file(folder.at(&half)).unwrap();
        assert_eq!(changes(watch.wait()).last(), Some(&Change::Gone(half)));
        std::fs::write(folder.at(r"below\deep.txt"), "x").unwrap();
        std::fs::write(folder.at("last"), "x").unwrap();
        let told = changes(watch.wait());
        let deep = |change: &Change| matches!(change, Change::Is(found) if found.name == "deep.txt");
        assert!(!told.iter().any(deep), "{told:?}");
    }

    #[test]
    fn speaks_while_the_folder_never_rests() {
        let folder = Folder::new("busy");
        let mut watch = Watch::start(&folder.0, &Stop::new().unwrap()).unwrap();
        let (path, done) = (folder.at("busy"), Arc::new(()));
        let going = Arc::downgrade(&done);
        let writer = std::thread::spawn(move || {
            while going.strong_count() > 0 {
                std::fs::write(&path, "x").unwrap();
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        for _ in 0..3 {
            let start = Instant::now();
            assert!(!changes(watch.wait()).is_empty());
            assert!(start.elapsed() < LONGEST * 3, "{:?}", start.elapsed());
        }
        drop(done);
        writer.join().unwrap();
    }

    #[test]
    fn stops_from_another_thread_and_ends_with_its_folder() {
        let folder = Folder::new("stop");
        let stop = Stop::new().unwrap();
        let mut watch = Watch::start(&folder.0, &stop).unwrap();
        let other = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(50));
            stop.set();
        });
        assert_eq!(watch.wait(), Event::Stopped);
        other.join().unwrap();

        let mut watch = Watch::start(&folder.0, &Stop::new().unwrap()).unwrap();
        std::fs::remove_dir(&folder.0).unwrap();
        assert_eq!(watch.wait(), Event::Ended);
    }

    #[test]
    fn too_much_at_once_is_unknown() {
        let folder = Folder::new("much");
        let mut watch = Watch::start(&folder.0, &Stop::new().unwrap()).unwrap();
        for i in 0..2000 {
            std::fs::write(folder.at(format!("a rather long name, to fill the buffer sooner {i}")), "").unwrap();
        }
        assert_eq!(watch.wait(), Event::Unknown);
    }

    /// One FILE_NOTIFY_EXTENDED_INFORMATION record; `last` has none after it.
    fn record(action: FILE_ACTION, name: &str, last: bool) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let start = offset_of!(FILE_NOTIFY_EXTENDED_INFORMATION, FileName);
        let mut out = vec![0; (start + units.len()).next_multiple_of(8)];
        let next = if last { 0 } else { out.len() as u32 };
        out[..4].copy_from_slice(&next.to_le_bytes());
        out[4..8].copy_from_slice(&action.0.to_le_bytes());
        out[start - 4..start].copy_from_slice(&(units.len() as u32).to_le_bytes());
        out[start..start + units.len()].copy_from_slice(&units);
        out
    }

    #[test]
    fn a_rename_may_be_split_and_records_may_be_cut() {
        let (mut from, mut told) = (None, Vec::new());
        assert!(parse(&record(FILE_ACTION_RENAMED_OLD_NAME, "a", true), &mut from, &mut told) && told.is_empty());
        let mut second = record(FILE_ACTION_RENAMED_NEW_NAME, "b", false);
        second.extend(record(FILE_ACTION_REMOVED, "c", true));
        assert!(parse(&second, &mut from, &mut told));
        assert!(matches!(&told[..], [Change::Renamed { .. }, Change::Gone(name)] if name == "c"), "{told:?}");
        for len in 0..second.len() - 6 {
            assert!(!parse(&second[..len], &mut None, &mut Vec::new()), "cut at {len}");
        }
    }

    #[test]
    fn short_names_are_not_taken_for_new_files() {
        let short = |name: &str| is_short(&name.encode_utf16().collect::<Vec<_>>());
        assert!(short("PROGRA~1") && short("LONGNA~2.TXT"));
        assert!(!short("~$report.doc") && !short("backup~") && !short("a long name ~1.txt"));
    }
}
