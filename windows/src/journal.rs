//! What NTFS writes down of each change on a drive. Users without an administrator's rights learn from it in which folders
//! something changed, though not what, and also what happened while nobody was looking.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, FILE_TRAVERSE};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_UNPRIVILEGED_USN_JOURNAL, READ_USN_JOURNAL_DATA_V1, USN_JOURNAL_DATA_V0,
};

/// Read at a time.
const BUFFER: usize = 256 * 1024;
/// Where the folder's number is in a record of version 2 and of version 3, and how long numbers are there.
const PARENTS: [(u16, usize, usize); 2] = [(2, 16, 8), (3, 24, 16)];

/// A place in the journal of a drive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    /// Another when the journal was begun anew.
    pub journal: u64,
    pub next: i64,
}

/// The journal of a drive, which holds the drive open: not for long, or it could not be ejected.
pub struct Journal(File);

impl Journal {
    /// That of the drive with this letter. An error when it has none, as on FAT and where nobody has begun one.
    pub fn open(letter: char) -> io::Result<Self> {
        let drive = OpenOptions::new()
            .access_mode(FILE_TRAVERSE.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(Path::new(&format!(r"\\.\{letter}:")))?;
        let journal = Self(drive);
        journal.about().map(|_| journal)
    }

    fn about(&self) -> io::Result<USN_JOURNAL_DATA_V0> {
        let mut about = USN_JOURNAL_DATA_V0::default();
        let (out, size) = ((&raw mut about).cast(), size_of::<USN_JOURNAL_DATA_V0>() as u32);
        let mut got = 0;
        // SAFETY: Windows writes at most `size` bytes of the structure it is asked for.
        unsafe {
            DeviceIoControl(
                HANDLE(self.0.as_raw_handle()),
                FSCTL_QUERY_USN_JOURNAL,
                None,
                0,
                Some(out),
                size,
                Some(&mut got),
                None,
            )
        }?;
        if got < size { Err(io::ErrorKind::InvalidData.into()) } else { Ok(about) }
    }

    /// Where the next change will be written.
    pub fn end(&self) -> io::Result<Place> {
        self.about().map(|about| Place { journal: about.UsnJournalID, next: about.NextUsn })
    }

    /// Gives `each` the number of the folder of every change since `from`, and the end. None when not all of them are there any
    /// more.
    pub fn since(&self, from: Place, each: &mut dyn FnMut(u64)) -> io::Result<Option<Place>> {
        let about = self.about()?;
        if about.UsnJournalID != from.journal || from.next < about.FirstUsn || from.next > about.NextUsn {
            return Ok(None);
        }
        let mut place = from;
        // Records are aligned to 8.
        let mut buffer = vec![0u64; BUFFER / 8];
        // What is written meanwhile is for the next time.
        while place.next < about.NextUsn {
            let ask = READ_USN_JOURNAL_DATA_V1 {
                StartUsn: place.next,
                ReasonMask: u32::MAX,
                UsnJournalID: place.journal,
                MinMajorVersion: 2,
                MaxMajorVersion: 3,
                ..Default::default()
            };
            let mut got = 0;
            // SAFETY: Windows reads the structure, and writes at most `BUFFER` bytes.
            unsafe {
                DeviceIoControl(
                    HANDLE(self.0.as_raw_handle()),
                    FSCTL_READ_UNPRIVILEGED_USN_JOURNAL,
                    Some((&raw const ask).cast()),
                    size_of::<READ_USN_JOURNAL_DATA_V1>() as u32,
                    Some(buffer.as_mut_ptr().cast()),
                    BUFFER as u32,
                    Some(&mut got),
                    None,
                )
            }?;
            // SAFETY: `got` bytes of the buffer were written, and it is that long.
            let records =
                unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), (got as usize).min(BUFFER)) };
            let Some(next) = parse(records, each).filter(|&next| next > place.next) else { break };
            place.next = next;
        }
        Ok(Some(place))
    }
}

/// Reads what the journal gave: where to go on, then the records. None when there is not even the first.
fn parse(bytes: &[u8], each: &mut dyn FnMut(u64)) -> Option<i64> {
    let word = |at: usize, count: usize| -> Option<u64> {
        let mut out = [0; 8];
        out[..count].copy_from_slice(bytes.get(at..at + count)?);
        Some(u64::from_le_bytes(out))
    };
    let next = word(0, 8)? as i64;
    let mut at = 8;
    while let (Some(length), Some(version)) = (word(at, 4), word(at + 4, 2)) {
        let known = PARENTS.iter().find(|(major, ..)| u64::from(*major) == version);
        if let Some(&(_, parent, long)) = known
            && let Some(number) = word(at + parent, 8)
            // Longer ones are those of ReFS.
            && (long == 8 || word(at + parent + 8, 8) == Some(0))
        {
            each(number);
        }
        if length < 8 {
            break;
        }
        at += length as usize;
    }
    Some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::Folder;
    use std::collections::HashSet;

    #[test]
    fn tells_in_which_folders_something_changed() {
        let at = std::env::temp_dir().join(format!("mochi-files-journal-{}", std::process::id()));
        let letter = at.to_str().unwrap().chars().next().unwrap();
        // Not every drive has one.
        let Ok(journal) = Journal::open(letter) else { return };
        for folder in ["a", "b", "still"] {
            std::fs::create_dir_all(at.join(folder)).unwrap();
        }
        let number = |name: &str| Folder::open(&at.join(name)).unwrap().about().unwrap().number;
        let place = journal.end().unwrap();
        std::fs::write(at.join(r"a\x.txt"), "x").unwrap();
        std::fs::rename(at.join(r"a\x.txt"), at.join(r"b\x.txt")).unwrap();
        let mut told = HashSet::new();
        let end = journal.since(place, &mut |folder| _ = told.insert(folder)).unwrap().unwrap();
        assert!(told.contains(&number("a")) && told.contains(&number("b")) && !told.contains(&number("still")));
        assert!(end.next > place.next);
        assert_eq!(journal.since(Place { journal: 1, ..place }, &mut |_| ()).unwrap(), None, "another journal");
        assert_eq!(journal.since(Place { next: 0, ..place }, &mut |_| ()).unwrap(), None, "written over");
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn records_that_are_cut_off_do_no_harm() {
        let mut bytes = 77i64.to_le_bytes().to_vec();
        let mut record = vec![0u8; 80];
        record[..4].copy_from_slice(&80u32.to_le_bytes());
        record[4..6].copy_from_slice(&3u16.to_le_bytes());
        record[24..32].copy_from_slice(&5u64.to_le_bytes());
        bytes.extend(&record);
        bytes.extend(&record);
        for cut in 0..=bytes.len() {
            let mut told = Vec::new();
            let next = parse(&bytes[..cut], &mut |folder| told.push(folder));
            assert_eq!(next, (cut >= 8).then_some(77));
            assert!(told.iter().all(|&folder| folder == 5) && told.len() <= 2);
        }
    }
}
