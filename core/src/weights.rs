//! What is in a folder and all below it, by how much room it takes: a tree that grows while the folders are looked through.

use std::cmp::Reverse;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// More files of one folder are never told apart, and those below this are not once `MANY` are.
const EACH: usize = 500;
const SMALL: u64 = 1 << 20;
pub const MANY: usize = 200_000;

/// What one folder has in it. Numbers of folders are given by whoever looks through them; the first is 0.
#[derive(Debug, Default)]
pub struct Had {
    pub folder: u32,
    /// The number of the first folder in it. The others follow.
    pub first: u32,
    pub folders: Vec<Box<OsStr>>,
    /// The files that are told apart, and how many others there are and their size.
    named: Vec<(Box<OsStr>, u64)>,
    others: (u32, u64),
    /// The size of files that are online and take no room here.
    pub online: u64,
    /// Not all of it could be looked at.
    pub missed: bool,
}

impl Had {
    pub fn new(folder: u32) -> Self {
        Self { folder, ..Self::default() }
    }

    /// Takes the files in, the largest by name; all of them, unless there are `many` in the whole tree by now. Gives how
    /// many are told apart.
    pub fn take(&mut self, mut files: Vec<(Box<OsStr>, u64)>, many: bool) -> usize {
        files.sort_unstable_by_key(|(_, bytes)| Reverse(*bytes));
        let most = if many { files.partition_point(|(_, bytes)| *bytes >= SMALL) } else { files.len() };
        let others = files.split_off(most.min(EACH));
        self.others = (others.len() as u32, others.iter().map(|(_, bytes)| bytes).sum());
        self.named = files;
        self.named.shrink_to_fit();
        self.named.len()
    }
}

/// One thing in a folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Folder(u32),
    /// By its place among those that are told apart.
    File(u32),
    /// The small ones together.
    Others,
}

#[derive(Debug, Default)]
struct Folder {
    name: Box<OsStr>,
    up: u32,
    first: u32,
    count: u32,
    /// With everything below.
    bytes: u64,
    files: u64,
    named: Vec<(Box<OsStr>, u64)>,
    others: (u32, u64),
    missed: bool,
}

#[derive(Debug)]
pub struct Tree {
    folders: Vec<Folder>,
    pub online: u64,
    /// Folders that could not be looked into.
    pub missed: usize,
}

impl Default for Tree {
    fn default() -> Self {
        Self { folders: vec![Folder::default()], online: 0, missed: 0 }
    }
}

impl Tree {
    /// What was found in one folder. The one it is in has to come before it.
    pub fn add(&mut self, had: Had) {
        let end = had.first as usize + had.folders.len();
        if self.folders.len() < end {
            self.folders.resize_with(end, Folder::default);
        }
        let count = had.folders.len() as u32;
        for (folder, name) in self.folders[had.first as usize..].iter_mut().zip(had.folders) {
            (folder.name, folder.up) = (name, had.folder);
        }
        self.online += had.online;
        self.missed += usize::from(had.missed);
        let files = had.named.len() as u64 + u64::from(had.others.0);
        let bytes = had.others.1 + had.named.iter().map(|(_, bytes)| bytes).sum::<u64>();
        let folder = &mut self.folders[had.folder as usize];
        (folder.first, folder.count, folder.missed) = (had.first, count, had.missed);
        (folder.named, folder.others) = (had.named, had.others);
        let mut at = had.folder;
        loop {
            let folder = &mut self.folders[at as usize];
            folder.bytes += bytes;
            folder.files += files;
            if at == 0 {
                break;
            }
            at = folder.up;
        }
    }

    pub fn bytes(&self, folder: u32) -> u64 {
        self.folders[folder as usize].bytes
    }

    pub fn up(&self, folder: u32) -> Option<u32> {
        (folder != 0).then(|| self.folders[folder as usize].up)
    }

    /// The size of something in `folder`, and how many files that is.
    pub fn size(&self, folder: u32, what: What) -> (u64, u64) {
        let of = &self.folders[folder as usize];
        match what {
            What::Folder(below) => (self.folders[below as usize].bytes, self.folders[below as usize].files),
            What::File(file) => (of.named[file as usize].1, 1),
            What::Others => (of.others.1, u64::from(of.others.0)),
        }
    }

    pub fn name(&self, folder: u32, what: What) -> String {
        let of = &self.folders[folder as usize];
        match what {
            What::Folder(below) => self.folders[below as usize].name.to_string_lossy().into(),
            What::File(file) => of.named[file as usize].0.to_string_lossy().into(),
            What::Others if of.named.is_empty() => format!("{} small files", of.others.0),
            What::Others => format!("{} smaller files", of.others.0),
        }
    }

    /// Whether not all of what lies in it could be looked at.
    pub fn is_missed(&self, folder: u32) -> bool {
        self.folders[folder as usize].missed
    }

    /// What is in `folder` and takes any room, the largest first.
    pub fn items(&self, folder: u32) -> Vec<(What, u64)> {
        let of = &self.folders[folder as usize];
        let below = (of.first..of.first + of.count).map(What::Folder);
        let all = below.chain((0..of.named.len() as u32).map(What::File)).chain([What::Others]);
        let mut items: Vec<_> = all.map(|what| (what, self.size(folder, what).0)).filter(|item| item.1 > 0).collect();
        // Those of the same size stay where they are.
        items.sort_by_key(|(_, bytes)| Reverse(*bytes));
        items
    }

    /// The way from the first folder to this one.
    pub fn way(&self, folder: u32) -> PathBuf {
        let mut names: Vec<&OsStr> = Vec::new();
        let mut at = folder;
        while let Some(up) = self.up(at) {
            names.push(&self.folders[at as usize].name);
            at = up;
        }
        names.into_iter().rev().collect()
    }

    /// The way to something in `folder`; None for several files.
    pub fn way_to(&self, folder: u32, what: What) -> Option<PathBuf> {
        let name: OsString = match what {
            What::Folder(below) => return Some(self.way(below)),
            What::File(file) => self.folders[folder as usize].named[file as usize].0.clone().into(),
            What::Others => return None,
        };
        Some(self.way(folder).join(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn had(folder: u32, first: u32, folders: &[&str], files: &[(&str, u64)], many: bool) -> Had {
        let name = |name: &str| OsStr::new(name).into();
        let mut had = Had { folder, first, folders: folders.iter().map(|n| name(n)).collect(), ..Had::default() };
        had.take(files.iter().map(|(n, bytes)| (name(n), *bytes)).collect(), many);
        had
    }

    #[test]
    fn a_tree_adds_up_whichever_folder_comes_first() {
        let mut tree = Tree::default();
        tree.add(had(0, 1, &["a", "b", "empty"], &[("x", 5)], false));
        // The folders in `b` have higher numbers than those in `a`, which come later.
        tree.add(had(2, 6, &["deep"], &[], false));
        tree.add(had(6, 7, &[], &[("big", 100)], false));
        tree.add(had(1, 4, &["one", "two"], &[("y", 7), ("z", 9)], false));
        assert_eq!((tree.bytes(0), tree.size(0, What::Folder(2))), (121, (100, 1)));
        assert_eq!(tree.items(0), [(What::Folder(2), 100), (What::Folder(1), 16), (What::File(0), 5)]);
        assert_eq!(tree.name(1, What::File(0)), "z");
        assert_eq!(tree.way_to(6, What::File(0)), Some(r"b\deep\big".into()));
        assert_eq!((tree.way(0), tree.up(6), tree.up(0)), (PathBuf::new(), Some(2), None));
    }

    #[test]
    fn small_files_are_told_together_once_there_are_many_but_are_counted() {
        let files = [("small", 3), ("large", SMALL), ("tiny", 1)];
        let mut tree = Tree::default();
        tree.add(had(0, 1, &[], &files, true));
        assert_eq!(tree.items(0), [(What::File(0), SMALL), (What::Others, 4)]);
        assert_eq!((tree.name(0, What::Others), tree.size(0, What::Others)), ("2 smaller files".into(), (4, 2)));
        assert_eq!(tree.way_to(0, What::Others), None);
        let files: Vec<(&str, u64)> = vec![("f", 1); EACH + 3];
        let mut tree = Tree::default();
        tree.add(had(0, 1, &[], &files, false));
        assert_eq!((tree.size(0, What::Others), tree.bytes(0)), ((3, 3), EACH as u64 + 3));
    }
}
