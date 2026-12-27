//! Whether files are on a disk that spins, where doing several things at once makes all of them slower.

use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, MAX_PATH};
use windows::Win32::Storage::FileSystem::{
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, GetVolumeNameForVolumeMountPointW, GetVolumePathNameW,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY,
    StorageDeviceSeekPenaltyProperty,
};
use windows::core::HSTRING;

use crate::change::exact;

/// Whether the drive of `path`, which has to be there, says that it has to move something to find a place. None when it does not
/// say, as servers and many sticks. Asks the drive: not on the interface thread.
pub fn spins(path: &Path) -> Option<bool> {
    // A folder can be another drive, so it is not the letter that counts.
    let mut place = vec![0; path.as_os_str().len() + MAX_PATH as usize];
    unsafe { GetVolumePathNameW(&HSTRING::from(exact(path).as_path()), &mut place) }.ok()?;
    let mut name = [0; 50];
    unsafe { GetVolumeNameForVolumeMountPointW(&text(&place), &mut name) }.ok()?;
    // With the backslash at its end it would be the first folder on it.
    let volume = text(&name).to_string_lossy();
    let share = (FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0;
    // Only to ask it something, which everybody may.
    let volume = OpenOptions::new().access_mode(0).share_mode(share).open(volume.trim_end_matches('\\')).ok()?;
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let (mut answer, mut size) = (DEVICE_SEEK_PENALTY_DESCRIPTOR::default(), 0);
    let (asked, room) = (size_of_val(&query) as u32, size_of_val(&answer) as u32);
    // SAFETY: both are what this question takes and gives, and as large as said.
    unsafe {
        DeviceIoControl(
            HANDLE(volume.as_raw_handle()),
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const query).cast()),
            asked,
            Some((&raw mut answer).cast()),
            room,
            Some(&mut size),
            None,
        )
    }
    .ok()?;
    (size >= room).then_some(answer.IncursSeekPenalty)
}

/// The units before the first zero.
fn text(units: &[u16]) -> HSTRING {
    HSTRING::from_wide(&units[..units.iter().position(|unit| *unit == 0).unwrap_or(units.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run with `--ignored --nocapture` to see what each drive says.
    #[test]
    #[ignore = "looks at the drives of this PC"]
    fn what_the_drives_say() {
        for letter in crate::list::drives() {
            println!("{letter}: spins {:?}", spins(Path::new(&format!(r"{letter}:\"))));
        }
    }

    #[test]
    fn a_file_is_asked_about_as_its_drive() {
        let temp = std::env::temp_dir();
        let drive = temp.ancestors().last().unwrap();
        assert_eq!(spins(&temp), spins(drive));
        assert_eq!(spins(Path::new(r"\\localhost\nowhere\x")), None);
    }
}
