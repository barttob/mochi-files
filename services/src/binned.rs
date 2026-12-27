//! What is in the Recycle Bin, on all drives together, as the list of a folder that is followed while it is shown.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;

use files_core::bin;
use files_core::entry::{Entry, Order, sort};
use files_windows::bin::{self as windows, Binned};
use files_windows::watch::{Event, Stop, Watch};

use crate::read;

/// What the bin knows of the file at `kept`; None when that is not in it.
pub(crate) fn origin(kept: &Path) -> Option<Binned> {
    bin::holds(kept).then(|| windows::origin(kept)).flatten()
}

/// The file at `kept` is deleted for good: if it was in the bin, that is not to list it any longer.
pub(crate) fn forget(kept: &Path) {
    if bin::holds(kept) {
        windows::forget(kept);
    }
}

fn entry((binned, data): (Binned, std::fs::Metadata)) -> Entry {
    let Binned { kept, path, size, deleted } = binned;
    let (attributes, folder) = (data.file_attributes(), data.is_dir());
    let mut out = Entry::binned(&path, kept, folder, size, read::seconds(deleted));
    (out.own_icon, out.pictured) = read::pictures(&out, attributes);
    out
}

/// Everything in these folders of the bin, hidden or not, since emptying it is about all of it. In no order. One that cannot
/// be read has nothing for this user.
fn list(folders: &[PathBuf]) -> Vec<Entry> {
    folders.iter().filter_map(|folder| windows::held(folder).ok()).flatten().map(entry).collect()
}

/// The same of the whole bin.
pub(crate) fn all() -> Vec<Entry> {
    list(&windows::folders())
}

/// Tells what is in the bin, in `order`, and again whenever that changes, until `stop`.
pub(crate) fn follow(order: Order, stop: Option<&Stop>, overtaken: &dyn Fn() -> bool, tell: &dyn Fn(Vec<Entry>)) {
    follow_in(&windows::folders(), order, stop, overtaken, tell);
}

fn follow_in(
    folders: &[PathBuf],
    order: Order,
    stop: Option<&Stop>,
    overtaken: &dyn Fn() -> bool,
    tell: &dyn Fn(Vec<Entry>),
) {
    let read = || {
        let mut entries = list(folders);
        sort(&mut entries, order);
        let wanted = !overtaken();
        if wanted {
            tell(entries);
        }
        wanted
    };
    let Some(stop) = stop else {
        read();
        return;
    };
    std::thread::scope(|scope| {
        let (tx, changed) = channel();
        for folder in folders {
            let tx = tx.clone();
            let watch = move || {
                let watch = Watch::start(folder, stop);
                // Before anything is read, so that nothing is missed.
                let _ = tx.send(());
                let Ok(mut watch) = watch else { return };
                watch.follow_ejecting();
                while let Event::Changes(_) | Event::Unknown = watch.wait() {
                    if tx.send(()).is_err() {
                        return;
                    }
                }
            };
            // Without one the bin is read all the same.
            let _ = std::thread::Builder::new().name("files-bin-watch".into()).spawn_scoped(scope, watch);
        }
        drop(tx);
        folders.iter().for_each(|_| _ = changed.recv());
        while read() && changed.recv().is_ok() {
            // Several drives at once are one change.
            changed.try_iter().for_each(drop);
        }
        stop.set();
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Duration;

    /// Two folders as Windows keeps them, away from the user's own bin.
    #[test]
    fn the_bin_is_one_list_of_all_drives_and_is_followed() {
        let at = std::env::temp_dir().join(format!("mochi-files-binned-{}", std::process::id()));
        let folders = ["1", "2"].map(|name| at.join("$Recycle.Bin").join(name));
        let put = |drive: usize, id: &str, path: &str, size: u64, deleted: u64| {
            let mut note = [2, size, (11_644_473_600 + deleted) * 10_000_000].map(u64::to_le_bytes).concat();
            note.extend((path.encode_utf16().count() as u32 + 1).to_le_bytes());
            note.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            fs::write(folders[drive].join(format!("$R{id}")), "x").unwrap();
            fs::write(folders[drive].join(format!("$I{id}")), note).unwrap();
        };
        folders.iter().for_each(|folder| fs::create_dir_all(folder).unwrap());
        put(0, "1.txt", r"C:\a\old.txt", 1, 5);
        put(1, "2.txt", r"D:\b\old.txt", 1, 7);
        fs::write(folders[0].join("$I3.txt"), "no file goes with it").unwrap();
        fs::write(folders[0].join("desktop.ini"), "").unwrap();
        let newest = Order { column: files_core::entry::Column::Modified, descending: true };
        let stop = Stop::new().unwrap();
        let (tx, told) = channel();
        let next = |told: &std::sync::mpsc::Receiver<Vec<Entry>>| {
            let entries = told.recv_timeout(Duration::from_secs(5)).unwrap();
            let words =
                entries.iter().map(|e| format!("{} {} {}", e.name, e.home.as_ref().unwrap().display(), e.modified));
            words.collect::<Vec<_>>().join(", ")
        };
        std::thread::scope(|scope| {
            let (stop_here, folders) = (stop.clone(), &folders);
            scope.spawn(move || follow_in(folders, newest, Some(&stop_here), &|| false, &|all| tx.send(all).unwrap()));
            assert_eq!(next(&told), r"old.txt D:\b 7, old.txt C:\a 5");
            put(0, "4", r"C:\new", 0, 9);
            // The file and its note may come one after the other.
            let last = std::iter::from_fn(|| told.recv_timeout(Duration::from_secs(1)).ok()).last().unwrap();
            assert_eq!((last.len(), last[0].name.as_str()), (3, "new"));
            assert_eq!(at.join("elsewhere").join(last[0].file_name()), folders[0].join("$R4"), "its path is whole");
            stop.set();
        });
        fs::remove_dir_all(&at).unwrap();
    }
}
