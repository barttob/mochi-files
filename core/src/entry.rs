//! What a folder holds, and the orders it can be shown in.

use std::cmp::Ordering;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// A file or folder in a listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// For showing. Not always the real one: see `file_name`.
    pub name: String,
    /// The real name, kept only when it is not valid Unicode and `name` has stand-ins, or when it is the way to a file below.
    real: Option<Box<OsStr>>,
    /// `name` in lower case, kept because sorting and typing ahead compare it all the time.
    key: String,
    pub folder: bool,
    /// Bytes; 0 for folders until they are counted.
    pub size: u64,
    /// Seconds since 1970-01-01 UTC.
    pub modified: i64,
    pub hidden: bool,
    /// Whether the user has chosen it. Kept here so that it goes where the entry goes.
    pub chosen: bool,
    /// Whether it stays chosen whatever the frame being dragged takes in.
    pub kept: bool,
    /// Whether Windows may know an icon for it alone, as for programs and some folders.
    pub own_icon: bool,
    /// Whether it is likely to have a picture of what is in it, and can be looked into without downloading it.
    pub pictured: bool,
    /// For a folder: whether `size` says how much is in it.
    pub counted: Counted,
    /// The folder it was in, for one in the Recycle Bin.
    pub home: Option<Box<Path>>,
    /// Which files are the same as this one, for duplicates that were found: those with the same number. 0 for all others.
    pub same: u32,
}

/// How far the size of a folder is known.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Counted {
    #[default]
    No,
    /// So much so far.
    Going,
    /// At least so much: not everything could be looked at.
    Partly,
    Done,
}

/// The same of a name in lower case.
pub(crate) fn extension(key: &str, folder: bool) -> &str {
    match key.bytes().rposition(|byte| byte == b'.') {
        Some(dot) if !folder && dot > 0 => &key[dot + 1..],
        _ => "",
    }
}

impl Entry {
    pub fn new(name: OsString, folder: bool, size: u64, modified: i64, hidden: bool) -> Self {
        let (name, real) = match name.into_string() {
            Ok(name) => (name, None),
            Err(real) => (real.to_string_lossy().into_owned(), Some(real.into_boxed_os_str())),
        };
        Self {
            key: name.to_lowercase(),
            name,
            real,
            folder,
            size,
            modified,
            hidden,
            chosen: false,
            kept: false,
            own_icon: false,
            pictured: false,
            counted: Counted::No,
            home: None,
            same: 0,
        }
    }

    /// One in the Recycle Bin, which was at `was` and is at `kept` by now: its real name is that whole path, which stays the
    /// same whatever folder it is joined to. `modified` is when it was deleted.
    pub fn binned(was: &Path, kept: PathBuf, folder: bool, size: u64, deleted: i64) -> Self {
        let mut entry = Self::new(was.file_name().unwrap_or_default().into(), folder, size, deleted, false);
        entry.real = Some(kept.into_os_string().into_boxed_os_str());
        entry.home = Some(was.parent().unwrap_or(Path::new("")).into());
        entry.counted = if folder { Counted::Done } else { Counted::No };
        entry
    }

    /// The name Windows knows it by, which tells it from every other in its folder.
    pub fn file_name(&self) -> &OsStr {
        self.real.as_deref().unwrap_or(OsStr::new(&self.name))
    }

    /// The same file in `folder` below the one that is shown, for what a search has found: its real name is the way there.
    pub fn below(mut self, folder: &Path) -> Self {
        let name = Path::new(self.file_name()).file_name().unwrap_or(self.file_name()).to_os_string();
        let path = folder.join(&name).into_os_string();
        self.real = (path != self.name.as_str()).then(|| path.into_boxed_os_str());
        self
    }

    /// The folder it is in, below the one that is shown; None when it is in that itself.
    pub fn folder_below(&self) -> Option<&Path> {
        self.real.as_ref().and_then(|real| Path::new(real).parent()).filter(|folder| !folder.as_os_str().is_empty())
    }

    /// Where it is, or was, to be told beside its name; None when that is the folder shown.
    pub fn elsewhere(&self) -> Option<&Path> {
        self.home.as_deref().or_else(|| self.folder_below())
    }

    /// Its name in lower case.
    pub(crate) fn key(&self) -> &str {
        &self.key
    }

    /// The extension in lower case, without its dot; empty for folders and names without one.
    pub fn extension(&self) -> &str {
        extension(&self.key, self.folder)
    }

    /// What it is in words, such as `PDF file`.
    pub fn kind(&self) -> String {
        match self.extension() {
            _ if self.folder => "Folder".into(),
            "" => "File".into(),
            extension => format!("{} file", extension.to_uppercase()),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Column {
    #[default]
    Name,
    Modified,
    Kind,
    Size,
}

impl Column {
    pub const ALL: [Self; 4] = [Self::Name, Self::Modified, Self::Kind, Self::Size];

    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Modified => "Modified",
            Self::Kind => "Kind",
            Self::Size => "Size",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Order {
    pub column: Column,
    pub descending: bool,
}

impl Order {
    /// The order after a click on the heading of `column`: the other way round when it was in use already.
    pub fn clicked(self, column: Column) -> Self {
        Self { column, descending: self.column == column && !self.descending }
    }

    /// Folders before files, each by the column, and by name what is equal in it. No two names are equal. Duplicates stay
    /// together whatever the column, and what is the same as nothing comes after them.
    pub(crate) fn compare(self, a: &Entry, b: &Entry) -> Ordering {
        let compared = match self.column {
            Column::Name => natural(&a.key, &b.key),
            Column::Modified => a.modified.cmp(&b.modified),
            Column::Kind => a.extension().cmp(b.extension()),
            // Folders are not sorted by theirs, which comes later and would make them jump.
            Column::Size if a.folder || b.folder => Ordering::Equal,
            Column::Size => a.size.cmp(&b.size),
        };
        let compared = if self.descending { compared.reverse() } else { compared };
        let by_name = || natural(&a.key, &b.key).then_with(|| a.file_name().cmp(b.file_name()));
        let together = a.same.wrapping_sub(1).cmp(&b.same.wrapping_sub(1));
        together.then(b.folder.cmp(&a.folder)).then(compared).then_with(by_name)
    }
}

/// Lists longer than this are sorted by several threads, and by how many at most.
const LONG: usize = 10_000;
const SORTERS: usize = 4;

pub fn sort(entries: &mut [Entry], order: Order) {
    if entries.len() <= LONG {
        entries.sort_unstable_by(|a, b| order.compare(a, b));
        return;
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from).min(SORTERS);
    let share = entries.len().div_ceil(threads);
    std::thread::scope(|scope| {
        for part in entries.chunks_mut(share) {
            let sort = move || part.sort_unstable_by(|a, b| order.compare(a, b));
            // A part without a thread is put in order below.
            let _ = std::thread::Builder::new().name("files-sort".into()).spawn_scoped(scope, sort);
        }
    });
    // The stable one finds what is in order already, and only puts the parts together.
    entries.sort_by(|a, b| order.compare(a, b));
}

/// Compares names as people count: `track 2` before `track 10`.
fn natural(a: &str, b: &str) -> Ordering {
    // The bytes of UTF-8 have the order of the letters they stand for.
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    loop {
        let (Some(x), Some(y)) = (a.get(i), b.get(j)) else {
            return (a.len() - i).cmp(&(b.len() - j));
        };
        if x.is_ascii_digit() && y.is_ascii_digit() {
            let ((m, after_m), (n, after_n)) = (number(a, i), number(b, j));
            // Without leading zeros the longer number is the larger, however long both are.
            let compared = m.len().cmp(&n.len()).then_with(|| m.cmp(n));
            if compared != Ordering::Equal {
                return compared;
            }
            (i, j) = (after_m, after_n);
        } else if x != y {
            return x.cmp(y);
        } else {
            (i, j) = (i + 1, j + 1);
        }
    }
}

/// The digits of the number at `from` without its leading zeros, and where it ends.
fn number(text: &[u8], from: usize) -> (&[u8], usize) {
    let start = from + text[from..].iter().take_while(|&&byte| byte == b'0').count();
    let end = start + text[start..].iter().take_while(|byte| byte.is_ascii_digit()).count();
    (&text[start..end], end)
}

/// The first entry from `from` on, going round, whose name starts with `typed`.
pub fn starting_with(entries: &[Entry], typed: &str, from: usize) -> Option<usize> {
    let typed = typed.to_lowercase();
    let from = from.min(entries.len());
    let found = |range: std::ops::Range<usize>| range.into_iter().find(|&i| entries[i].key.starts_with(&typed));
    found(from..entries.len()).or_else(|| found(0..from))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, size: u64) -> Entry {
        Entry::new(name.into(), false, size, 0, false)
    }

    fn sorted(mut entries: Vec<Entry>, column: Column, descending: bool) -> Vec<String> {
        sort(&mut entries, Order { column, descending });
        entries.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn numbers_in_names_count_as_numbers() {
        let names = ["b10", "B9", "b", "a100000000000000000000000", "a99999999999999999999999", "b009x", "ß"];
        let entries = names.iter().map(|name| file(name, 0)).collect();
        let expected = ["a99999999999999999999999", "a100000000000000000000000", "b", "B9", "b009x", "b10", "ß"];
        assert_eq!(sorted(entries, Column::Name, false), expected);
    }

    #[test]
    fn letters_and_numbers_have_their_order_wherever_names_part() {
        for (less, more) in
            [("a", "ą"), ("ż", "日"), ("日", "🍡"), ("é1", "é02"), ("a1", "ab"), ("a", "a0"), ("1.", "1a")]
        {
            assert_eq!(
                (natural(less, more), natural(more, less)),
                (Ordering::Less, Ordering::Greater),
                "{less} {more}"
            );
        }
        assert_eq!(natural("a01b", "a1b"), Ordering::Equal, "which only the names themselves tell apart");
    }

    #[test]
    fn a_long_list_is_in_the_same_order_as_a_short_one() {
        let name =
            |i: usize| ["IMG_", "zażółć ", "report 0", "🍡"][i % 4].to_string() + &(i * 7919 % 10_007).to_string();
        for (column, descending) in [(Column::Name, false), (Column::Size, true)] {
            let order = Order { column, descending };
            let mut entries: Vec<Entry> = (0..3 * LONG + 1)
                .map(|i| Entry::new(format!("{} {i}", name(i)).into(), i % 50 == 0, (i % 9) as u64, 0, false))
                .collect();
            let mut expected = entries.clone();
            expected.sort_by(|a, b| order.compare(a, b));
            sort(&mut entries, order);
            assert!(entries == expected, "{column:?}");
        }
    }

    #[test]
    fn folders_stay_first_whichever_way_the_order_goes() {
        let folder = Entry::new("zoo".into(), true, 0, 0, false);
        let entries = vec![file("a", 5), folder, file("b", 9), file("c", 5)];
        assert_eq!(sorted(entries.clone(), Column::Size, true), ["zoo", "b", "a", "c"]);
        assert_eq!(sorted(entries.clone(), Column::Size, false), ["zoo", "a", "c", "b"]);
        assert_eq!(sorted(entries, Column::Name, true), ["zoo", "c", "b", "a"]);
    }

    #[test]
    fn duplicates_stay_together_whatever_the_order() {
        let same = |name: &str, same| Entry { same, ..file(name, 5) };
        let entries = vec![same("b", 2), same("x", 0), same("c", 1), same("a", 2), same("d", 1)];
        assert_eq!(sorted(entries.clone(), Column::Name, false), ["c", "d", "a", "b", "x"]);
        assert_eq!(sorted(entries, Column::Name, true), ["d", "c", "b", "a", "x"]);
    }

    #[test]
    fn a_dot_at_the_start_makes_no_extension() {
        assert_eq!(file(".gitignore", 0).kind(), "File");
        assert_eq!(file("Report.PDF", 0).kind(), "PDF file");
        assert_eq!(Entry::new("v1.2".into(), true, 0, 0, false).kind(), "Folder");
    }

    #[test]
    fn typing_finds_the_next_match_and_goes_round() {
        let entries: Vec<Entry> = ["Alpha", "beta", "alps"].iter().map(|n| file(n, 0)).collect();
        assert_eq!(starting_with(&entries, "AL", 1), Some(2));
        assert_eq!(starting_with(&entries, "alph", 1), Some(0));
        assert_eq!(starting_with(&entries, "x", 9), None);
        assert_eq!(starting_with(&[], "x", 1), None);
    }
}
