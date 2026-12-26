//! The names of all files on a drive in little room, so that a search need not read every folder. It is a tree that is brought up
//! to date folder by folder: whoever keeps it reads those again in which something has changed.
//!
//! Folders are known by the number the drive gives them, which stays when they are renamed or moved. So all that is below a folder
//! goes with it.

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::ops::Range;
use std::path::{Path, PathBuf};

use crate::entry::Entry;
use crate::search::{Filter, Known};

const FOLDER: u16 = 1;
const HIDDEN: u16 = 2;
const OWN_ICON: u16 = 4;
const PICTURED: u16 = 8;
/// What is in this folder is not known.
const MISSED: u16 = 16;
/// It is not there any more.
const GONE: u16 = 32;
/// Its name is not valid Unicode, and is in `odd`.
const ODD: u16 = 64;

/// The folder that holds the first one.
const NOWHERE: u32 = u32::MAX;
/// How a folder is reached from another.
const UNKNOWN: u8 = 0;
const INSIDE: u8 = 1;
const OUTSIDE: u8 = 2;
/// The start of what `write` gives, with the number of its form.
const MARK: &[u8; 8] = b"mfnames1";
/// Bytes of a file or folder there.
const ROW: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    size: u64,
    /// The folder it is in.
    parent: u32,
    /// Where its name begins in the text, and its length.
    name: u32,
    /// Seconds since 1970-01-01 UTC, which lasts until 2106. Before that there is only 1970.
    modified: u32,
    length: u16,
    marks: u16,
}

impl Row {
    fn is(&self, mark: u16) -> bool {
        self.marks & mark != 0
    }
}

/// A file or folder as its folder lists it.
#[derive(Clone, Debug)]
pub struct Item {
    pub entry: Entry,
    /// The number of a folder that can be looked into: links have none.
    pub folder: Option<u64>,
    /// Looking into it is not allowed, or would go online.
    pub missed: bool,
}

/// What was found in the folder of this number.
#[derive(Clone, Debug)]
pub struct Listing {
    pub folder: u64,
    pub modified: i64,
    /// None when it could not be read.
    pub items: Option<Vec<Item>>,
}

/// What a search has found.
#[derive(Clone, Debug, Default)]
pub struct Matches {
    /// In no order, each with its way from the folder that was looked through.
    pub entries: Vec<Entry>,
    /// Folders that are not known.
    pub missed: usize,
}

#[derive(Clone, Debug)]
pub struct Names {
    /// The first is the drive itself.
    rows: Vec<Row>,
    text: String,
    odd: HashMap<u32, OsString>,
    /// Where the folders are among the rows, by their numbers.
    folders: HashMap<u64, u32>,
    gone: usize,
}

/// The folders that are reached from one of them.
pub struct Reach {
    of: Vec<u8>,
    root: u32,
    hidden: bool,
}

impl Names {
    /// A drive with nothing known but the number of its first folder.
    pub fn new(root: u64) -> Self {
        let row = Row { size: 0, parent: NOWHERE, name: 0, modified: 0, length: 0, marks: FOLDER | MISSED };
        let folders = HashMap::from([(root, 0)]);
        Self { rows: vec![row], text: String::new(), odd: HashMap::new(), folders, gone: 0 }
    }

    /// Files and folders, with the drive.
    pub fn count(&self) -> usize {
        self.rows.len() - self.gone
    }

    pub fn rows(&self) -> Range<usize> {
        0..self.rows.len()
    }

    pub fn knows(&self, folder: u64) -> bool {
        self.folders.contains_key(&folder)
    }

    fn name(&self, at: u32) -> &OsStr {
        let row = &self.rows[at as usize];
        if row.is(ODD) {
            return self.odd.get(&at).map_or(OsStr::new(""), OsString::as_os_str);
        }
        OsStr::new(self.shown(row))
    }

    fn shown(&self, row: &Row) -> &str {
        let from = row.name as usize;
        self.text.get(from..from + usize::from(row.length)).unwrap_or("")
    }

    /// The way to the row `at` from the one at `from`; None when it does not lead there.
    fn way(&self, mut at: u32, from: u32) -> Option<PathBuf> {
        let mut parts = Vec::new();
        while at != from {
            let row = self.rows.get(at as usize).filter(|row| !row.is(GONE))?;
            // Deeper than any path: a file that was damaged could lead round in circles.
            if parts.len() > 40_000 {
                return None;
            }
            parts.push(self.name(at));
            at = row.parent;
        }
        Some(parts.into_iter().rev().collect())
    }

    /// The way to a folder from the drive; None when it is not known, or is in one that is gone.
    pub fn path(&self, folder: u64) -> Option<PathBuf> {
        self.way(*self.folders.get(&folder)?, 0)
    }

    fn put_name(&mut self, at: u32, name: &OsStr) {
        let shown = name.to_string_lossy();
        let row = &mut self.rows[at as usize];
        // Names are 255 units long at most.
        (row.name, row.length) = (self.text.len() as u32, shown.len() as u16);
        self.text.push_str(&shown);
        if name.to_str().is_none() {
            row.marks |= ODD;
            self.odd.insert(at, name.into());
        } else {
            row.marks &= !ODD;
            self.odd.remove(&at);
        }
    }

    /// Takes over how these folders are now. Gives the numbers of those in them that were not known and are to be read too.
    pub fn update(&mut self, listings: Vec<Listing>) -> Vec<u64> {
        let of: HashMap<u32, usize> = listings
            .iter()
            .enumerate()
            .filter_map(|(i, listing)| Some((*self.folders.get(&listing.folder)?, i)))
            .collect();
        // What was in them until now. All rows are gone through once, which takes a millisecond or two.
        let mut were: Vec<HashMap<&OsStr, u32>> = vec![HashMap::new(); listings.len()];
        let mut left: HashSet<u32> = HashSet::new();
        for (at, row) in self.rows.iter().enumerate() {
            if let Some(&i) = of.get(&row.parent).filter(|_| !row.is(GONE))
                && listings[i].items.is_some()
            {
                were[i].insert(self.name(at as u32), at as u32);
                left.insert(at as u32);
            }
        }
        // By their places from here on, since the names are about to move.
        let known: Vec<Vec<Option<u32>>> = listings
            .iter()
            .zip(&were)
            .map(|(listing, were)| {
                let items = listing.items.iter().flatten();
                items.map(|item| were.get(item.entry.file_name()).copied()).collect()
            })
            .collect();
        drop(were);
        let mut new = Vec::new();
        for (listing, known) in listings.into_iter().zip(known) {
            let Some(&folder) = self.folders.get(&listing.folder) else { continue };
            let row = &mut self.rows[folder as usize];
            row.modified = moment(listing.modified);
            let Some(items) = listing.items else {
                row.marks |= MISSED;
                continue;
            };
            row.marks &= !MISSED;
            for (item, known) in items.into_iter().zip(known) {
                // A folder keeps its row wherever it went. A file does as long as it has its name.
                let own = item.folder.and_then(|number| self.folders.get(&number).copied());
                let same = known.filter(|&at| {
                    let was = &self.rows[at as usize];
                    item.folder.is_none()
                        && !was.is(GONE)
                        && was.is(FOLDER) == item.entry.folder
                        && !self.is_entered(at)
                });
                let at = own.or(same).unwrap_or_else(|| {
                    self.rows.push(Row { size: 0, parent: folder, name: 0, modified: 0, length: 0, marks: 0 });
                    (self.rows.len() - 1) as u32
                });
                if self.name(at) != item.entry.file_name() || self.rows[at as usize].length == 0 {
                    self.put_name(at, item.entry.file_name());
                }
                left.remove(&at);
                let entry = &item.entry;
                let row = &mut self.rows[at as usize];
                if row.is(GONE) {
                    self.gone -= 1;
                }
                let kept = row.marks & (ODD | if own.is_some() { MISSED } else { 0 });
                let marks = [
                    (FOLDER, entry.folder),
                    (HIDDEN, entry.hidden),
                    (OWN_ICON, entry.own_icon),
                    (PICTURED, entry.pictured),
                    (MISSED, item.missed),
                ];
                row.marks = marks.into_iter().filter(|(_, is)| *is).fold(kept, |all, (mark, _)| all | mark);
                (row.parent, row.size, row.modified) = (folder, entry.size, moment(entry.modified));
                if let (Some(number), None) = (item.folder, own) {
                    self.folders.insert(number, at);
                    if !item.missed {
                        new.push(number);
                    }
                }
            }
        }
        for at in left {
            self.rows[at as usize].marks |= GONE;
            self.gone += 1;
        }
        if self.gone > self.rows.len() / 4 + 1000 {
            self.tidy();
        }
        new
    }

    /// Whether the row is a folder with a number.
    fn is_entered(&self, at: u32) -> bool {
        // Few folders have none, so few are looked for.
        self.rows[at as usize].is(FOLDER) && self.folders.values().any(|&row| row == at)
    }

    /// Leaves out what is gone, with all that was in it.
    fn tidy(&mut self) {
        let reach = self.reach(0, true);
        let mut now = vec![NOWHERE; self.rows.len()];
        let mut tidied =
            Self { rows: Vec::new(), text: String::new(), odd: HashMap::new(), folders: HashMap::new(), gone: 0 };
        for (at, row) in self.rows.iter().enumerate() {
            if at == 0 || (!row.is(GONE) && reach.has(row.parent)) {
                now[at] = tidied.rows.len() as u32;
                let name = self.name(at as u32).to_os_string();
                tidied.rows.push(*row);
                tidied.put_name(now[at], &name);
            }
        }
        for row in tidied.rows.iter_mut().skip(1) {
            row.parent = now[row.parent as usize];
        }
        let folders = self.folders.iter().map(|(&number, &at)| (number, now[at as usize]));
        tidied.folders = folders.filter(|(_, at)| *at != NOWHERE).collect();
        *self = tidied;
    }

    /// Which folders are in the one at the row `root` and below. Through hidden ones only when they are shown.
    fn reach(&self, root: u32, hidden: bool) -> Reach {
        let mut of = vec![UNKNOWN; self.rows.len()];
        of[root as usize] = INSIDE;
        let mut way = Vec::new();
        for start in 0..self.rows.len() as u32 {
            if !self.rows[start as usize].is(FOLDER) {
                continue;
            }
            let mut at = start;
            let found = loop {
                match of.get(at as usize) {
                    None => break OUTSIDE,
                    Some(&UNKNOWN) => {}
                    Some(&known) => break known,
                }
                let row = &self.rows[at as usize];
                // Until its end is known; so a way in circles ends too.
                of[at as usize] = OUTSIDE;
                way.push(at);
                if row.is(GONE) || (row.is(HIDDEN) && !hidden) {
                    break OUTSIDE;
                }
                at = row.parent;
            };
            way.drain(..).for_each(|at| of[at as usize] = found);
        }
        Reach { of, root, hidden }
    }

    /// The same for a folder by its number, and None for one that is not known.
    pub fn below(&self, folder: u64, hidden: bool) -> Option<Reach> {
        self.path(folder)?;
        self.folders.get(&folder).map(|&at| self.reach(at, hidden))
    }

    /// What `filter` finds in `rows` of those within `reach`, until `enough` says so of how many there are.
    pub fn find(&self, rows: Range<usize>, reach: &Reach, filter: &Filter, enough: &dyn Fn(usize) -> bool) -> Matches {
        let mut out = Matches::default();
        let mut key = String::new();
        // Files of one folder are mostly together.
        let mut last: Option<(u32, PathBuf)> = None;
        for at in rows {
            let row = &self.rows[at];
            if row.is(MISSED) && reach.of[at] == INSIDE && !row.is(GONE) {
                out.missed += 1;
            }
            if row.is(GONE) || !reach.has(row.parent) || at as u32 == reach.root || (row.is(HIDDEN) && !reach.hidden) {
                continue;
            }
            key.clear();
            let name = self.shown(row);
            if name.is_ascii() {
                key.push_str(name);
                key.make_ascii_lowercase();
            } else {
                key.push_str(&name.to_lowercase());
            }
            let known = Known { key: &key, folder: row.is(FOLDER), size: row.size, modified: row.modified.into() };
            if !filter.has(&known) {
                continue;
            }
            if last.as_ref().is_none_or(|(folder, _)| *folder != row.parent) {
                last = self.way(row.parent, reach.root).map(|way| (row.parent, way));
            }
            let Some((_, way)) = last.as_ref().filter(|(folder, _)| *folder == row.parent) else { continue };
            let name = self.name(at as u32).to_os_string();
            let mut entry = Entry::new(name, row.is(FOLDER), row.size, row.modified.into(), row.is(HIDDEN)).below(way);
            (entry.own_icon, entry.pictured) = (row.is(OWN_ICON), row.is(PICTURED));
            out.entries.push(entry);
            if enough(out.entries.len()) {
                break;
            }
        }
        out
    }

    /// All of it as bytes, for a file.
    pub fn write(&self, out: &mut Vec<u8>) {
        let start = out.len();
        out.extend(MARK);
        for count in [self.rows.len(), self.text.len(), self.folders.len(), self.odd.len(), self.gone] {
            out.extend((count as u64).to_le_bytes());
        }
        for row in &self.rows {
            out.extend(row.size.to_le_bytes());
            [row.parent, row.name, row.modified].iter().for_each(|part| out.extend(part.to_le_bytes()));
            [row.length, row.marks].iter().for_each(|part| out.extend(part.to_le_bytes()));
        }
        for (number, at) in &self.folders {
            out.extend(number.to_le_bytes());
            out.extend(at.to_le_bytes());
        }
        out.extend(self.text.as_bytes());
        // A handful on most drives, and they are found again when their folder is read.
        for at in self.odd.keys() {
            out.extend(at.to_le_bytes());
        }
        let sum = sum(&out[start..]);
        out.extend(sum.to_le_bytes());
    }

    /// What `write` gave, and the numbers of folders to be read again for names that did not go through it. None for anything
    /// else, or when a byte of it is another.
    pub fn read(bytes: &[u8]) -> Option<(Self, Vec<u64>)> {
        let (bytes, last) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
        if sum(bytes) != u64::from_le_bytes(last.try_into().ok()?) {
            return None;
        }
        let mut from = Bytes(bytes);
        if from.take(MARK.len())? != MARK {
            return None;
        }
        let mut count = || from.u64().and_then(|count| usize::try_from(count).ok());
        let (rows, text, folders, odd, gone) = (count()?, count()?, count()?, count()?, count()?);
        let mut names = Self {
            rows: Vec::with_capacity(rows.min(bytes.len() / ROW)),
            text: String::new(),
            odd: HashMap::new(),
            folders: HashMap::with_capacity(folders.min(bytes.len() / 12)),
            gone,
        };
        for _ in 0..rows {
            let (size, parent, name, modified) = (from.u64()?, from.u32()?, from.u32()?, from.u32()?);
            let both = from.u32()?;
            names.rows.push(Row { size, parent, name, modified, length: both as u16, marks: (both >> 16) as u16 });
        }
        for _ in 0..folders {
            let (number, at) = (from.u64()?, from.u32()?);
            names.folders.insert(number, at);
        }
        names.text = std::str::from_utf8(from.take(text)?).ok()?.into();
        let mut again = HashSet::new();
        for _ in 0..odd {
            let at = from.u32()?;
            again.insert(names.rows.get(at as usize)?.parent);
        }
        let fits = |row: &Row| row.parent == NOWHERE || (row.parent as usize) < names.rows.len();
        let sound = from.0.is_empty() && !names.rows.is_empty() && names.rows.iter().all(fits);
        let inside = names.folders.values().all(|&at| (at as usize) < names.rows.len());
        if !sound || !inside {
            return None;
        }
        let again = names.folders.iter().filter(|(_, at)| again.contains(at)).map(|(&number, _)| number).collect();
        Some((names, again))
    }
}

impl Reach {
    fn has(&self, folder: u32) -> bool {
        self.of.get(folder as usize) == Some(&INSIDE)
    }
}

fn moment(modified: i64) -> u32 {
    modified.clamp(0, u32::MAX.into()) as u32
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
}

/// Another number for nearly any other bytes: against files that were cut off or damaged, not against people.
fn sum(bytes: &[u8]) -> u64 {
    let (words, rest) = bytes.as_chunks::<8>();
    let mix = |sum: u64, word: u64| (sum ^ word).wrapping_mul(0x100_0000_01b3).rotate_left(23);
    let whole = words.iter().fold(0xcbf2_9ce4_8422_2325, |sum, word| mix(sum, u64::from_le_bytes(*word)));
    rest.iter().fold(mix(whole, bytes.len() as u64), |sum, &byte| mix(sum, byte.into()))
}

/// The way of an entry as `find` gives it, without its name.
pub fn folder_of(entry: &Entry) -> &Path {
    entry.folder_below().unwrap_or(Path::new(""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::{Clock, Query};
    use std::collections::BTreeMap;

    /// A drive to compare with: files and folders by their paths, folders with their numbers.
    #[derive(Clone, Default)]
    struct Drive(BTreeMap<String, Option<u64>>);

    impl Drive {
        fn of(paths: &[(&str, Option<u64>)]) -> Self {
            Self(paths.iter().map(|(path, number)| (path.to_string(), *number)).collect())
        }

        fn listing(&self, folder: u64) -> Listing {
            let at = self.0.iter().find(|(_, number)| **number == Some(folder)).map(|(path, _)| path.clone());
            let at = at.unwrap_or_default();
            let inside = |path: &&String| path.rsplit_once('\\').map_or("", |(folder, _)| folder) == at;
            let items = self.0.iter().filter(|(path, _)| inside(path) && !path.is_empty()).map(|(path, number)| {
                let name = path.rsplit('\\').next().unwrap();
                let hidden = name.starts_with('.');
                let entry = Entry::new(name.into(), number.is_some(), name.len() as u64, 1000, hidden);
                Item { entry, folder: *number, missed: false }
            });
            Listing { folder, modified: 1000, items: Some(items.collect()) }
        }

        /// Has `names` look into these and all that is new in them.
        fn tell(&self, names: &mut Names, mut folders: Vec<u64>) {
            while !folders.is_empty() {
                folders = names.update(folders.into_iter().map(|folder| self.listing(folder)).collect());
            }
        }
    }

    fn find(names: &Names, text: &str, folder: u64, hidden: bool) -> Vec<String> {
        let filter = Query::parse(text).unwrap().by(&Clock { today: 0, begins: &|day| day * 86_400 });
        let reach = names.below(folder, hidden).unwrap();
        let found = names.find(names.rows(), &reach, &filter, &|_| false);
        let mut out: Vec<_> = found.entries.iter().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        out.sort();
        out
    }

    fn drive() -> Drive {
        Drive::of(&[
            ("a", Some(1)),
            (r"a\One.txt", None),
            (r"a\b", Some(2)),
            (r"a\b\two.TXT", None),
            (r"a\b\.secret", Some(3)),
            (r"a\b\.secret\three.txt", None),
            ("żółw.txt", None),
            ("x", None),
        ])
    }

    #[test]
    fn everything_is_found_below_any_folder_and_hidden_only_when_shown() {
        let mut names = Names::new(9);
        drive().tell(&mut names, vec![9]);
        assert_eq!(names.count(), 9);
        assert_eq!(find(&names, "txt", 9, false), [r"a\One.txt", r"a\b\two.TXT", "żółw.txt"]);
        assert_eq!(find(&names, "ŻÓŁ", 9, false), ["żółw.txt"]);
        assert_eq!(find(&names, "t", 2, true), [r".secret", r".secret\three.txt", "two.TXT"]);
        assert_eq!(find(&names, "type:folder", 9, false), ["a", r"a\b"]);
        assert_eq!(find(&names, "size:1", 1, false), ["One.txt", r"b\two.TXT"]);
        assert_eq!(find(&names, "three", 3, false), ["three.txt"], "in a hidden folder itself");
        assert!(names.below(7, true).is_none());
        assert_eq!(names.path(3), Some(r"a\b\.secret".into()));
    }

    #[test]
    fn a_folder_goes_with_all_that_is_in_it_and_comes_back() {
        let mut names = Names::new(9);
        let mut drive = drive();
        drive.tell(&mut names, vec![9]);
        // `a\b` to `c`: Windows says that something changed in both that hold it.
        let moved = |path: String| path.strip_prefix(r"a\b").map(|rest| format!("c{rest}")).unwrap_or(path);
        drive.0 = std::mem::take(&mut drive.0).into_iter().map(|(path, number)| (moved(path), number)).collect();
        for order in [vec![1, 9], vec![9, 1]] {
            let mut names = names.clone();
            drive.tell(&mut names, order);
            assert_eq!(
                find(&names, "t", 9, true),
                [r"a\One.txt", r"c\.secret", r"c\.secret\three.txt", r"c\two.TXT", "żółw.txt"]
            );
        }
        // First only what it left, as when the rest comes later.
        drive.tell(&mut names, vec![1]);
        assert_eq!(find(&names, "two", 9, false), [""; 0]);
        assert_eq!(names.path(2), None);
        drive.tell(&mut names, vec![9]);
        assert_eq!(find(&names, "two", 9, false), [r"c\two.TXT"]);
        // A file in place of the folder, with its name.
        drive.0.retain(|path, _| !path.starts_with('c'));
        drive.0.insert("c".into(), None);
        drive.tell(&mut names, vec![9]);
        assert_eq!((find(&names, "c", 9, false), find(&names, "two", 9, true)), (vec!["c".to_string()], vec![]));
    }

    #[test]
    fn it_is_the_same_as_the_drive_after_any_changes_and_after_being_written() {
        // The same numbers each time; from a book, not from chance.
        let mut seed = 7u64;
        let mut next = |most: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) as usize % most
        };
        let (mut drive, mut names, mut number) = (Drive::default(), Names::new(0), 1);
        names.update(vec![drive.listing(0)]);
        for round in 0..400 {
            let mut changed = HashSet::new();
            for _ in 0..next(6) + 1 {
                let folders: Vec<(String, u64)> = std::iter::once((String::new(), 0))
                    .chain(drive.0.iter().filter_map(|(path, number)| Some((path.clone(), (*number)?))))
                    .collect();
                let (folder, id) = folders[next(folders.len())].clone();
                let at =
                    |name: usize| if folder.is_empty() { format!("n{name}") } else { format!(r"{folder}\n{name}") };
                let path = at(next(12));
                match next(4) {
                    0 | 1 if !drive.0.contains_key(&path) => {
                        let is_folder = next(3) == 0;
                        drive.0.insert(path, is_folder.then_some(number));
                        number += u64::from(is_folder);
                        changed.insert(id);
                    }
                    2 => {
                        drive.0.retain(|other, _| *other != path && !other.starts_with(&format!(r"{path}\")));
                        changed.insert(id);
                    }
                    3 if !drive.0.contains_key(&path) => {
                        // Something else goes here, but not into itself.
                        let all: Vec<String> = drive.0.keys().cloned().collect();
                        let Some(from) = all.get(next(all.len().max(1))) else { continue };
                        if path.starts_with(&format!(r"{from}\")) || path == *from {
                            continue;
                        }
                        let holder = from.rsplit_once('\\').map_or("", |(folder, _)| folder).to_string();
                        let holder = folders.iter().find(|(path, _)| *path == holder).unwrap().1;
                        let go = |other: String| match other.strip_prefix(from.as_str()) {
                            Some(rest) if rest.is_empty() || rest.starts_with('\\') => format!("{path}{rest}"),
                            _ => other,
                        };
                        drive.0 = std::mem::take(&mut drive.0).into_iter().map(|(path, n)| (go(path), n)).collect();
                        changed.extend([id, holder]);
                    }
                    _ => {}
                }
            }
            // Those that are gone by now cannot be read, and Windows tells of what held them.
            changed.retain(|id| *id == 0 || drive.0.values().any(|number| *number == Some(*id)));
            drive.tell(&mut names, changed.into_iter().collect());
            if round % 50 == 0 {
                names.tidy();
            }
            if round % 30 == 0 {
                let mut bytes = Vec::new();
                names.write(&mut bytes);
                names = Names::read(&bytes).unwrap().0;
            }
            let mut all: Vec<String> = drive.0.keys().cloned().collect();
            all.sort();
            assert_eq!(find(&names, "", 0, true), all, "round {round}");
        }
        names.tidy();
        assert_eq!((names.gone, names.count()), (0, drive.0.len() + 1));
    }

    #[test]
    fn a_damaged_file_is_not_taken() {
        let mut names = Names::new(9);
        drive().tell(&mut names, vec![9]);
        let mut bytes = Vec::new();
        names.write(&mut bytes);
        assert_eq!(Names::read(&bytes).unwrap().0.count(), 9);
        for at in 0..bytes.len() {
            let mut other = bytes.clone();
            other[at] ^= 0x10;
            assert!(Names::read(&other).is_none(), "byte {at}");
            assert!(Names::read(&bytes[..at]).is_none(), "cut at {at}");
        }
    }

    #[test]
    fn folders_that_cannot_be_read_are_counted_where_they_are() {
        let mut names = Names::new(9);
        let drive = drive();
        drive.tell(&mut names, vec![9]);
        names.update(vec![Listing { folder: 2, modified: 0, items: None }]);
        let filter = Query::parse("one").unwrap().by(&Clock { today: 0, begins: &|_| 0 });
        let missed = |folder| names.find(names.rows(), &names.below(folder, true).unwrap(), &filter, &|_| false).missed;
        assert_eq!((missed(9), missed(2), missed(3)), (1, 1, 0));
    }
}
