//! ZIP files as folders to look into and copy out of. Nothing is ever written into one.
//!
//! A path can go on in an archive: `D:\a.zip\photos\1.jpg`. One that ends in a backslash, `D:\a.zip\`, means all that is in
//! it, and `D:\a.zip` the file itself.

mod inflate;
mod zip;

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::{Duration, SystemTime};

use files_core::entry::Entry;
use files_windows::change::exact;
use files_windows::{dates, preview};

use crate::copy::{Meter, Plan, erase};
use crate::read;
use zip::{Name, Packed, Stamp};

/// The kinds of files that open like folders.
const KIND: &str = "zip";
/// Windows' note that a file came from elsewhere, which makes it ask before a program is started.
const MARK: &str = ":Zone.Identifier";
const LONGEST_MARK: u64 = 64 << 10;
/// How long files taken out to be opened stay.
const STAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Kinds that would start something, which seldom works without what is beside it.
const STARTS: [&str; 14] =
    ["exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg"];

/// Windows' flag to open folders too, and the right to change dates.
const BACKUP_SEMANTICS: u32 = 0x0200_0000;
const WRITE_ATTRIBUTES: u32 = 0x100;

/// A file or folder in an archive.
#[derive(Clone, Debug)]
pub(crate) struct Node {
    /// The way to it in the archive.
    pub below: PathBuf,
    pub folder: bool,
    pub size: u64,
    /// Seconds since 1970-01-01 UTC.
    pub modified: i64,
    hidden: bool,
    packed: Option<Packed>,
}

impl Node {
    fn entry(&self) -> Entry {
        let name = self.below.file_name().unwrap_or_default().to_os_string();
        Entry::new(name, self.folder, self.size, self.modified, self.hidden)
    }
}

pub(crate) struct Archive {
    file: File,
    /// Folders before what is in them.
    nodes: Vec<Node>,
    /// Which one has this way, in lower case.
    ways: HashMap<String, usize>,
    /// What it says about where it came from, which holds for all that is in it.
    mark: Vec<u8>,
}

/// The archive that is in use, for as long as it is: opening one again for each of a thousand files takes a while.
static OPEN: Mutex<Option<(Key, Weak<Archive>)>> = Mutex::new(None);

/// Which archive it is, and that it is still the same: its path, size and date.
type Key = (PathBuf, u64, u64);

/// The archive that `path` goes on in, or is, and the way in it.
fn split(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let mut parts = path.components();
    let mut so_far = PathBuf::new();
    while let Some(part) = parts.next() {
        so_far.push(part);
        // A folder may be called so as well.
        let named = matches!(part, Component::Normal(_)) && is_named_so(&so_far);
        if named && fs::metadata(exact(&so_far)).ok()?.is_file() {
            return Some((so_far, parts.as_path().to_path_buf()));
        }
    }
    None
}

fn is_named_so(path: &Path) -> bool {
    path.extension().is_some_and(|kind| kind.eq_ignore_ascii_case(KIND))
}

/// The archive and the way in it, when `path` is of something in an archive and not of one itself.
fn inside(path: &Path) -> Option<(PathBuf, PathBuf)> {
    let ends = path.as_os_str().encode_wide().last() == Some(u16::from(b'\\'));
    split(path).filter(|(_, way)| ends || !way.as_os_str().is_empty())
}

/// Whether `path` is of something in an archive.
pub(crate) fn has(path: &Path) -> bool {
    inside(path).is_some()
}

/// Whether the folder `path` is an archive, or in one.
pub(crate) fn is(path: &Path) -> bool {
    split(path).is_some()
}

/// All that is in the archive at `path`, as a path to copy from.
pub(crate) fn all_of(path: &Path) -> PathBuf {
    let mut all = path.as_os_str().to_os_string();
    all.push(r"\");
    all.into()
}

impl Archive {
    pub fn open(path: &Path) -> io::Result<Arc<Self>> {
        let about = fs::metadata(exact(path))?;
        let key = (path.to_path_buf(), about.len(), about.last_write_time());
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((known, archive)) = &*open
            && *known == key
            && let Some(archive) = archive.upgrade()
        {
            return Ok(archive);
        }
        let archive = Arc::new(Self::read(path, read::seconds(about.last_write_time()))?);
        *open = Some((key, Arc::downgrade(&archive)));
        Ok(archive)
    }

    fn read(path: &Path, modified: i64) -> io::Result<Self> {
        let file = File::open(exact(path))?;
        let mut mark = exact(path).into_os_string();
        mark.push(MARK);
        let small = fs::metadata(&mark).is_ok_and(|about| about.len() <= LONGEST_MARK);
        let mark = if small { fs::read(mark).unwrap_or_default() } else { Vec::new() };
        let listed = zip::list(&file)?;
        let mut out = Self { file, nodes: Vec::with_capacity(listed.len()), ways: HashMap::new(), mark };
        let mut files = Vec::new();
        for one in listed {
            let name = match one.name {
                Name::Text(name) => name,
                Name::Old(name) => preview::dos_text(&name),
            };
            let Some(way) = safe(&name) else { continue };
            let changed = match one.stamp {
                Stamp::Known(at) => at,
                Stamp::Clock(clock) => dates::at(clock).unwrap_or(modified),
            };
            if one.folder {
                let at = out.folder(&way);
                (out.nodes[at].modified, out.nodes[at].hidden) = (changed, one.hidden);
                continue;
            }
            if let Some(above) = way.parent().filter(|above| !above.as_os_str().is_empty()) {
                out.folder(above);
            }
            files.push((way, changed, one.hidden, one.packed));
        }
        // After all folders, so that a file with the name of one gets another whichever came first.
        for (way, modified, hidden, packed) in files {
            let (above, name) = (way.parent().unwrap_or(Path::new("")), way.file_name().unwrap_or_default());
            let free = (1..).map(|i| above.join(crate::copy::numbered(name, i, false)));
            let below = free.into_iter().find(|way| !out.ways.contains_key(&key(way))).unwrap_or(way.clone());
            out.add(Node { below, folder: false, size: packed.size, modified, hidden, packed: Some(packed) });
        }
        // Of folders that nobody listed nothing is known.
        for node in out.nodes.iter_mut().filter(|node| node.modified == i64::MIN) {
            node.modified = modified;
        }
        Ok(out)
    }

    fn add(&mut self, node: Node) -> usize {
        self.ways.insert(key(&node.below), self.nodes.len());
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    /// The folder at `way`, which is there from now on, with all those above it.
    fn folder(&mut self, way: &Path) -> usize {
        if let Some(at) = self.ways.get(&key(way)) {
            return *at;
        }
        let (mut so_far, mut last) = (PathBuf::new(), 0);
        for part in way.components() {
            so_far.push(part);
            last = match self.ways.get(&key(&so_far)) {
                Some(at) => *at,
                None => {
                    let below = so_far.clone();
                    self.add(Node { below, folder: true, size: 0, modified: i64::MIN, hidden: false, packed: None })
                }
            };
        }
        last
    }

    fn at(&self, way: &Path) -> Option<&Node> {
        self.ways.get(&key(way)).map(|at| &self.nodes[*at])
    }

    /// What is in the folder at `way` and below it, that itself left out.
    fn below<'a>(&'a self, way: &'a Path) -> impl Iterator<Item = &'a Node> {
        // By the names as they are here, whatever was typed.
        let way = self.at(way).map_or(way, |node| &node.below);
        self.nodes.iter().filter(move |node| node.below != way && node.below.starts_with(way))
    }

    fn check(&self, way: &Path) -> io::Result<()> {
        let there = way.as_os_str().is_empty() || self.at(way).is_some_and(|node| node.folder);
        if there { Ok(()) } else { Err(io::ErrorKind::NotFound.into()) }
    }

    /// Whether it is hidden, or in a folder that is.
    fn is_hidden(&self, node: &Node) -> bool {
        node.below.ancestors().any(|way| self.at(way).is_some_and(|node| node.hidden))
    }

    /// The nodes to copy for what is at `way`, each with its way from there.
    pub fn plan(&self, way: &Path) -> io::Result<Vec<(PathBuf, Node)>> {
        if way.as_os_str().is_empty() {
            let root = Node {
                below: PathBuf::new(),
                folder: true,
                size: 0,
                modified: self.nodes.iter().map(|node| node.modified).max().unwrap_or_default(),
                hidden: false,
                packed: None,
            };
            let all = self.nodes.iter().map(|node| (node.below.clone(), node.clone()));
            return Ok(std::iter::once((PathBuf::new(), root)).chain(all).collect());
        }
        let first = self.at(way).ok_or(io::ErrorKind::NotFound)?;
        let mut out = vec![(PathBuf::new(), first.clone())];
        if first.folder {
            for node in self.below(&first.below) {
                let below = node.below.strip_prefix(&first.below).unwrap_or(&node.below);
                out.push((below.to_path_buf(), node.clone()));
            }
        }
        Ok(out)
    }

    /// Unpacks `node` into a new file at `to`. `step` hears how many bytes there are, and ends it with false. What is there
    /// when it fails is for the caller to take away.
    pub fn unpack(&self, node: &Node, to: &Path, step: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
        let packed = node.packed.ok_or(io::ErrorKind::NotFound)?;
        let mut file = File::create_new(exact(to))?;
        let mut done = 0;
        zip::unpack(&self.file, packed, &mut |bytes| {
            file.write_all(bytes)?;
            done += bytes.len() as u64;
            if step(done) { Ok(()) } else { Err(io::ErrorKind::Interrupted.into()) }
        })?;
        if !self.mark.is_empty() {
            let mut mark = exact(to).into_os_string();
            mark.push(MARK);
            // Not every drive can keep it.
            let _ = fs::write(mark, &self.mark);
        }
        date(&file, node.modified)
    }

    /// Gives the folder at `to` the date of `node`.
    pub fn date_folder(node: &Node, to: &Path) -> io::Result<()> {
        let mut open = fs::OpenOptions::new();
        let folder = open.access_mode(WRITE_ATTRIBUTES).custom_flags(BACKUP_SEMANTICS).open(exact(to))?;
        date(&folder, node.modified)
    }
}

fn date(file: &File, modified: i64) -> io::Result<()> {
    let since = Duration::from_secs(modified.unsigned_abs());
    let at = if modified < 0 {
        SystemTime::UNIX_EPOCH.checked_sub(since)
    } else {
        SystemTime::UNIX_EPOCH.checked_add(since)
    };
    // One that Windows cannot have stays today's.
    at.map_or(Ok(()), |at| file.set_modified(at).or(Ok(())))
}

/// Ways that are the same for Windows.
fn key(way: &Path) -> String {
    way.to_string_lossy().to_lowercase()
}

/// A name in an archive as a way that stays in the folder it is unpacked into, and that Windows can have. None when nothing
/// is left of it.
fn safe(name: &str) -> Option<PathBuf> {
    let part = |part: &str| -> Option<OsString> {
        // Neither up nor nowhere. A drive becomes a folder, since no name can have a colon.
        if matches!(part, "" | "." | "..") {
            return None;
        }
        let letter = |ch: char| if ch < ' ' || r#"<>:"|?*"#.contains(ch) { '_' } else { ch };
        Some(part.chars().map(letter).collect::<String>().into())
    };
    let way: PathBuf = name.split(['/', '\\']).filter_map(part).collect();
    (!way.as_os_str().is_empty()).then_some(way)
}

/// What the folder `path` in an archive holds, in no order; None when it is not in one.
pub(crate) fn folder(path: &Path, hidden: bool) -> Option<io::Result<Vec<Entry>>> {
    let (archive, way) = split(path)?;
    Some(Archive::open(&archive).and_then(|archive| {
        archive.check(&way)?;
        let deep = way.components().count() + 1;
        let here = archive.below(&way).filter(|node| node.below.components().count() == deep);
        Ok(here.filter(|node| hidden || !node.hidden).map(Node::entry).collect())
    }))
}

/// Everything below that folder, each with the folder that it is in from there.
pub(crate) fn everything(path: &Path, hidden: bool) -> Option<io::Result<Vec<(PathBuf, Entry)>>> {
    let (archive, way) = split(path)?;
    Some(Archive::open(&archive).and_then(|archive| {
        archive.check(&way)?;
        let deep = way.components().count();
        let shown = archive.below(&way).filter(|node| hidden || !archive.is_hidden(node));
        let folder = |node: &Node| {
            let parts: Vec<_> = node.below.components().skip(deep).collect();
            parts[..parts.len().saturating_sub(1)].iter().collect::<PathBuf>()
        };
        Ok(shown.map(|node| (folder(node), node.entry())).collect())
    }))
}

/// How much is in that folder.
pub(crate) fn size(path: &Path) -> Option<io::Result<u64>> {
    let (archive, way) = split(path)?;
    Some(Archive::open(&archive).map(|archive| archive.below(&way).map(|node| node.size).sum()))
}

/// The entry for something in an archive; None when `path` is not in one.
pub(crate) fn entry(path: &Path) -> Option<io::Result<Entry>> {
    let (archive, way) = inside(path)?;
    Some(
        Archive::open(&archive)
            .and_then(|archive| archive.at(&way).map(Node::entry).ok_or_else(|| io::ErrorKind::NotFound.into())),
    )
}

/// Opens the archive that `path` is in, and gives the way in it. None when it is not in one.
pub(crate) fn source(path: &Path) -> Option<io::Result<(Arc<Archive>, PathBuf)>> {
    let (archive, way) = inside(path)?;
    Some(Archive::open(&archive).map(|archive| (archive, way)))
}

/// What unpacking the archive at `path` is to copy: the one thing in it, or else all of it as a folder. And the name.
pub(crate) fn to_unpack(path: &Path) -> io::Result<(PathBuf, OsString)> {
    let archive = Archive::open(path)?;
    let mut first = archive.nodes.iter().filter(|node| node.below.components().count() == 1);
    Ok(match (first.next(), first.next()) {
        (Some(only), None) => (path.join(&only.below), only.below.clone().into_os_string()),
        _ => (all_of(path), path.file_stem().unwrap_or_default().to_os_string()),
    })
}

/// Whether opening it would start something.
pub(crate) fn starts(path: &Path) -> bool {
    let kind = path.extension().map(|kind| kind.to_string_lossy().to_lowercase());
    kind.is_some_and(|kind| STARTS.contains(&kind.as_str()))
}

/// Where files are that were taken out of archives to be opened.
fn taken_out() -> PathBuf {
    std::env::temp_dir().join("MochiFiles")
}

/// Takes a file of `most` bytes out of its archive, to be looked at. It cannot be written to there: whoever changes it is asked
/// where to keep it, and does not lose it with the folder.
pub(crate) fn take_out(path: &Path, most: u64) -> io::Result<PathBuf> {
    take_out_into(path, most, &taken_out())
}

fn take_out_into(path: &Path, most: u64, root: &Path) -> io::Result<PathBuf> {
    let (from, way) = inside(path).ok_or(io::ErrorKind::NotFound)?;
    let about = fs::metadata(exact(&from))?;
    let archive = Archive::open(&from)?;
    let node = archive.at(&way).filter(|node| !node.folder).ok_or(io::ErrorKind::NotFound)?;
    if node.size > most {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let mut hash = DefaultHasher::new();
    (key(&from), key(&node.below), about.len(), about.last_write_time()).hash(&mut hash);
    let folder = root.join(format!("{:016x}", hash.finish()));
    let to = folder.join(node.below.file_name().unwrap_or_default());
    if fs::metadata(exact(&to)).is_ok_and(|there| there.len() == node.size) {
        return Ok(to);
    }
    fs::create_dir_all(&folder)?;
    let plan = Plan::new(path, &|| false).map_err(|trouble| trouble.error)?;
    let mut meter = Meter::new(0, &|_| {}, &|| false);
    match plan.run(&to, false, false, &mut meter) {
        Ok(_) => {}
        // Somebody else was quicker.
        Err(trouble) if trouble.error.kind() == io::ErrorKind::AlreadyExists => return Ok(to),
        Err(trouble) => return Err(trouble.error),
    }
    let mut rights = fs::metadata(exact(&to))?.permissions();
    rights.set_readonly(true);
    fs::set_permissions(exact(&to), rights)?;
    Ok(to)
}

/// Deletes what was taken out a day ago or more. What is still open stays until the next time.
pub(crate) fn tidy() {
    tidy_in(&taken_out(), STAY);
}

fn tidy_in(root: &Path, stay: Duration) {
    let Ok(folders) = fs::read_dir(root) else { return };
    for folder in folders.flatten() {
        let old =
            folder.metadata().and_then(|about| about.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|t| t >= stay));
        // Only what is called as this program calls it.
        let name = folder.file_name();
        let ours = name.len() == 16 && name.to_string_lossy().bytes().all(|byte| byte.is_ascii_hexdigit());
        if old && ours {
            let _ = erase(&folder.path());
        }
    }
    let _ = fs::remove_dir(root);
}

#[cfg(test)]
pub(crate) mod tests {
    use super::zip::tests::{Maker, Odd};
    use super::*;

    pub struct Folder(pub PathBuf);

    impl Folder {
        pub fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-archive-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = erase(&self.0);
        }
    }

    /// An archive with these files; a name that ends in `/` is a folder.
    pub fn make(at: &Path, files: &[(&str, &str)]) {
        let mut zip = Maker::default();
        files.iter().for_each(|(name, content)| _ = zip.add(name.as_bytes(), content.as_bytes(), Odd::default()));
        fs::write(at, zip.end(b"")).unwrap();
    }

    fn names(path: &Path) -> String {
        let mut names: Vec<String> =
            folder(path, false).unwrap().unwrap().into_iter().map(|entry| entry.name).collect();
        names.sort();
        names.join(", ")
    }

    #[test]
    fn it_is_gone_through_like_a_folder() {
        let at = Folder::new("through");
        let zip = at.0.join("Pack.ZIP");
        make(&zip, &[("a.txt", "12345"), ("deep/er/b.txt", "1"), ("deep/c.txt", "12"), ("empty/", "")]);
        assert_eq!(names(&zip), "a.txt, deep, empty");
        assert_eq!(names(&zip.join("DEEP")), "c.txt, er", "whatever the case");
        assert_eq!(names(&all_of(&zip)), "a.txt, deep, empty");
        assert_eq!(size(&zip.join("deep")).unwrap().unwrap(), 3);
        let all = everything(&zip.join("deep"), false).unwrap().unwrap();
        let all: Vec<_> = all.iter().map(|(folder, entry)| (folder.to_str().unwrap(), entry.name.as_str())).collect();
        assert_eq!(all, [("", "er"), ("er", "b.txt"), ("", "c.txt")]);
        let gone = folder(&zip.join("nope"), false).unwrap().unwrap_err();
        assert_eq!(gone.kind(), io::ErrorKind::NotFound);
        assert!(folder(&zip.join("a.txt"), false).unwrap().is_err());
        // The file itself, what is in it, and a folder that is only called so.
        assert!(is(&zip) && !has(&zip) && has(&all_of(&zip)) && has(&zip.join("a.txt")));
        fs::create_dir(at.0.join("folder.zip")).unwrap();
        assert!(!is(&at.0.join("folder.zip")) && folder(&at.0.join("folder.zip"), false).is_none());
    }

    #[test]
    fn no_name_leads_out_of_it_or_takes_that_of_another() {
        for (name, way) in [
            ("../../up.txt", Some("up.txt")),
            (r"..\..\up.txt", Some("up.txt")),
            ("/Windows/x", Some(r"Windows\x")),
            (r"C:\Windows\x", Some(r"C_\Windows\x")),
            (r"\\server\share\x", Some(r"server\share\x")),
            ("a/./b//c", Some(r"a\b\c")),
            ("file.txt:stream", Some("file.txt_stream")),
            ("a\0b\n?.txt", Some("a_b__.txt")),
            ("dot./con", Some(r"dot.\con")),
            ("../..", None),
            ("", None),
        ] {
            assert_eq!(safe(name), way.map(PathBuf::from), "{name}");
        }
        let at = Folder::new("names");
        let zip = at.0.join("a.zip");
        make(
            &zip,
            &[("X.txt", "1"), ("x.TXT", "2"), ("x?.txt", "3"), ("x*.txt", "4"), ("both", "5"), ("both/in", "6")],
        );
        assert_eq!(names(&zip), "X.txt, both, both (2), x (2).TXT, x_ (2).txt, x_.txt");
        assert_eq!(names(&zip.join("both")), "in");
    }

    #[test]
    fn a_file_to_be_opened_is_a_copy_that_cannot_be_written_to_and_goes_again() {
        let at = Folder::new("out");
        let (zip, root) = (at.0.join("a.zip"), at.0.join("out"));
        make(&zip, &[("dir/letter.txt", "Dear")]);
        fs::write(at.0.join("a.zip:Zone.Identifier"), "[ZoneTransfer]\r\nZoneId=3").unwrap();
        let out = take_out_into(&zip.join(r"dir\letter.txt"), 100, &root).unwrap();
        assert_eq!(
            (out.file_name().unwrap().to_str(), fs::read(&out).unwrap()),
            (Some("letter.txt"), b"Dear".to_vec())
        );
        assert!(fs::write(&out, "changed").is_err());
        let mut mark = out.clone().into_os_string();
        mark.push(MARK);
        assert!(fs::read_to_string(mark).unwrap().contains("ZoneId=3"), "it still came from elsewhere");
        assert_eq!(take_out_into(&zip.join(r"dir\letter.txt"), 100, &root).unwrap(), out, "the same one again");
        assert_eq!(
            take_out_into(&zip.join(r"dir\letter.txt"), 3, &root).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge
        );
        assert!(take_out_into(&zip.join("dir"), 100, &root).is_err());
        fs::create_dir(root.join("not ours")).unwrap();
        tidy_in(&root, STAY);
        assert!(out.exists());
        tidy_in(&root, Duration::ZERO);
        assert!(!out.exists() && root.join("not ours").exists());
    }

    #[test]
    fn what_is_unpacked_has_one_folder_and_not_two() {
        let at = Folder::new("unpack");
        let zip = at.0.join("Holiday.v2.zip");
        make(&zip, &[("photos/1.jpg", "1"), ("photos/2.jpg", "2")]);
        assert_eq!(to_unpack(&zip).unwrap(), (zip.join("photos"), "photos".into()));
        make(&zip, &[("1.jpg", "1"), ("2.jpg", "2")]);
        assert_eq!(to_unpack(&zip).unwrap(), (all_of(&zip), "Holiday.v2".into()));
        fs::write(&zip, "no archive").unwrap();
        assert!(to_unpack(&zip).is_err());
    }

    /// Run with `--release --ignored --nocapture` and a ZIP file in `MOCHI_MEASURE`; unpacks it into the folder in `MOCHI_INTO`.
    #[test]
    #[ignore = "measures"]
    fn measure_an_archive() {
        let var = |name| PathBuf::from(std::env::var_os(name).unwrap());
        let (path, into) = (var("MOCHI_MEASURE"), var("MOCHI_INTO"));
        let start = std::time::Instant::now();
        let archive = Archive::open(&path).unwrap();
        println!("{:?}: {} entries", start.elapsed(), archive.nodes.len());
        let start = std::time::Instant::now();
        let plan = Plan::new(&all_of(&path), &|| false).unwrap();
        let meter = &mut Meter::new(plan.cost(), &|_| {}, &|| false);
        let done =
            plan.run(&into, false, false, meter).map(|(path, _)| path).map_err(|trouble| (trouble.path, trouble.error));
        println!("{:?}: {done:?}", start.elapsed());
    }
}
