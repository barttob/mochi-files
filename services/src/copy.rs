//! Copying a file, a link or a whole folder: under a waiting name beside its place, looked over, and only then renamed. So
//! nothing half copied ever has the name of the whole, and nothing is ever replaced.

use std::ffi::{OsStr, OsString};
use std::fs::{self, Metadata};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use files_windows::change::{self, Id, Refused, exact};
use files_windows::copy;
use files_windows::spin::spins;

use crate::archive::{self, Archive, Node};

/// How often a free name is looked for.
pub(crate) const TRIES: u32 = 10_000;
/// The longest name, in units of UTF-16.
pub(crate) const LONGEST: usize = 255;
/// How long the speed is measured before it is said.
const SPEED: Duration = Duration::from_millis(500);
/// At the end of a name while it is copied.
const WAITING: &str = ".copying";
/// What a file costs beside its bytes, for saying how much is done.
pub(crate) const EACH: u64 = 32 * 1024;
/// Files below this size take longer to begin and end than to copy. So many of them are copied by several threads.
const SMALL: u64 = 1 << 20;
const MANY: usize = 16;
const THREADS: usize = 8;
/// How long a copy is tried to be renamed that somebody looks into, as those who search for viruses do.
const HELD: Duration = Duration::from_secs(2);

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;

/// What went wrong with which file.
#[derive(Debug)]
pub(crate) struct Trouble {
    pub path: PathBuf,
    pub error: io::Error,
}

pub(crate) fn at(path: &Path) -> impl FnOnce(io::Error) -> Trouble + '_ {
    |error| Trouble { path: path.into(), error }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Folder,
    /// Never followed.
    Link,
}

#[derive(Debug, PartialEq, Eq)]
struct Item {
    /// Below the one that is copied; empty for that one itself.
    below: PathBuf,
    kind: Kind,
    size: u64,
    modified: u64,
}

impl Item {
    fn new(below: PathBuf, data: &Metadata) -> Self {
        let kind = match data.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
            // Folders of OneDrive have something of a link, but are none.
            _ if data.is_symlink() => Kind::Link,
            true => Kind::Folder,
            false => Kind::File,
        };
        let size = if kind == Kind::File { data.file_size() } else { 0 };
        Self { below, kind, size, modified: data.last_write_time() }
    }

    fn of(&self, base: &Path) -> PathBuf {
        if self.below.as_os_str().is_empty() { base.into() } else { base.join(&self.below) }
    }
}

/// Everything that is to be copied for one file or folder, as it was when it was looked at.
pub(crate) struct Plan {
    from: PathBuf,
    /// Folders before what is in them.
    items: Vec<Item>,
    /// The archive that they are in, with where each of them is in that.
    packed: Option<(Arc<Archive>, Vec<Node>)>,
}

impl Plan {
    pub(crate) fn new(from: &Path, stopped: &dyn Fn() -> bool) -> Result<Self, Trouble> {
        if let Some(source) = archive::source(from) {
            return source.and_then(|(archive, way)| Self::unpacks(from, archive, &way)).map_err(at(from));
        }
        let data = fs::symlink_metadata(exact(from)).map_err(at(from))?;
        let mut items = vec![Item::new(PathBuf::new(), &data)];
        let mut next = 0;
        while let Some(item) = items.get(next) {
            next += 1;
            if item.kind != Kind::Folder {
                continue;
            }
            if stopped() {
                return Err(at(from)(io::ErrorKind::Interrupted.into()));
            }
            let (folder, below) = (item.of(from), item.below.clone());
            for found in fs::read_dir(exact(&folder)).map_err(at(&folder))? {
                let name = found.map_err(at(&folder))?.file_name();
                // Asked for each: a folder is behind with the dates and sizes that it tells, until a while after a file is
                // closed. What was written since would go unnoticed, and with the original.
                let path = folder.join(&name);
                let data = fs::symlink_metadata(exact(&path)).map_err(at(&path))?;
                items.push(Item::new(below.join(name), &data));
            }
        }
        // Drives give names in orders of their own, and two lists are to be compared.
        items.sort_unstable_by(|a, b| a.below.cmp(&b.below));
        Ok(Self { from: from.into(), items, packed: None })
    }

    fn unpacks(from: &Path, archive: Arc<Archive>, way: &Path) -> io::Result<Self> {
        let mut nodes = archive.plan(way)?;
        nodes.sort_unstable_by(|(a, _), (b, _)| a.cmp(b));
        let item = |(below, node): (PathBuf, Node)| {
            let kind = if node.folder { Kind::Folder } else { Kind::File };
            // Its date is only for telling whether an original has changed, and nothing is moved out of an archive.
            (Item { below, kind, size: node.size, modified: 0 }, node)
        };
        let (items, nodes) = nodes.into_iter().map(item).unzip();
        Ok(Self { from: from.into(), items, packed: Some((archive, nodes)) })
    }

    pub(crate) fn cost(&self) -> u64 {
        self.items.iter().map(|item| item.size + EACH).sum()
    }

    /// Everything in it: where that is, its way from what is copied, of which kind, and its size.
    pub(crate) fn each(&self) -> impl Iterator<Item = (PathBuf, &Path, Kind, u64)> {
        self.items.iter().map(|item| (item.of(&self.from), item.below.as_path(), item.kind, item.size))
    }

    pub(crate) fn is_folder(&self) -> bool {
        self.items.first().is_some_and(|item| item.kind == Kind::Folder)
    }

    /// Whether everything is still as it was looked at, so that nothing written since would go with the original.
    pub(crate) fn still(&self, stopped: &dyn Fn() -> bool) -> bool {
        Self::new(&self.from, stopped).is_ok_and(|now| now.items == self.items)
    }

    /// Copies it to `to`, or the next free name after that when `free`. Gives the name it has and which file it is. When
    /// that fails, the copy is taken away again. `moved` when the original is to go: then the copy passes for it, is on
    /// the drive and not on its way there, and has every byte.
    pub(crate) fn run(&self, to: &Path, free: bool, moved: bool, meter: &mut Meter) -> Result<(PathBuf, Id), Trouble> {
        self.run_at(&waiting(to)?, to, free, moved, meter)
    }

    /// The same by way of `waiting`, a name beside `to` that is free.
    pub(crate) fn run_at(
        &self,
        waiting: &Path,
        to: &Path,
        free: bool,
        moved: bool,
        meter: &mut Meter,
    ) -> Result<(PathBuf, Id), Trouble> {
        if !free && fs::symlink_metadata(exact(to)).is_ok() {
            return Err(at(to)(io::ErrorKind::AlreadyExists.into()));
        }
        self.make(waiting, moved, meter)?;
        settle(waiting, to, free, self.is_folder()).inspect_err(|_| {
            // Only what was made here just now.
            let _ = erase(waiting);
        })
    }

    /// Copies it to `waiting`, whole. When that fails, there is nothing.
    pub(crate) fn make(&self, waiting: &Path, moved: bool, meter: &mut Meter) -> Result<(), Trouble> {
        let mut made = false;
        let done = self.fill(waiting, moved, meter, &mut made);
        if done.is_err() && made {
            let _ = erase(waiting);
        }
        done
    }

    fn fill(&self, to: &Path, moved: bool, meter: &mut Meter, made: &mut bool) -> Result<(), Trouble> {
        let small = self.together(to);
        for (i, item) in self.items.iter().enumerate() {
            if small.binary_search(&i).is_ok() {
                continue;
            }
            let (from, to) = (item.of(&self.from), item.of(to));
            meter.stop().map_err(at(&from))?;
            match (item.kind, &self.packed) {
                (Kind::File, Some((archive, nodes))) => {
                    // Unlike Windows, which leaves nothing of a file that it could not copy, this may have begun one.
                    *made |= i == 0;
                    archive.unpack(&nodes[i], &to, &mut |bytes| meter.go_on(bytes.min(item.size)))
                }
                (Kind::Folder, Some(_)) => fs::create_dir(exact(&to)),
                (Kind::Folder, None) => {
                    let done = fs::create_dir(exact(&to));
                    *made |= done.is_ok();
                    done.and_then(|()| copy::folder_streams(&from, &to))
                }
                (Kind::Link, _) => copy::link(&from, &to),
                (Kind::File, None) => {
                    copy::file(&from, &to, &mut |bytes| meter.go_on(bytes.min(item.size))).and_then(|()| {
                        // Whole, and to be taken away again if it cannot be settled.
                        *made = true;
                        if moved { settle_file(&from, &to) } else { Ok(()) }
                    })
                }
            }
            .map_err(at(&from))?;
            // From here on it is ours; what fails above leaves nothing.
            *made = true;
            meter.finished(item.size);
        }
        self.fill_together(&small, to, moved, meter)?;
        // Whatever is put into a folder changes its date.
        for (i, item) in self.items.iter().enumerate().rev().filter(|(_, item)| item.kind == Kind::Folder) {
            let (from, to) = (item.of(&self.from), item.of(to));
            match &self.packed {
                Some((_, nodes)) => Archive::date_folder(&nodes[i], &to),
                None => copy::marks(&from, &to, moved),
            }
            .map_err(at(&from))?;
        }
        if self.is_whole(to, moved) { Ok(()) } else { Err(at(&self.from)(io::ErrorKind::UnexpectedEof.into())) }
    }

    /// The files that are quicker to copy several at a time: many small ones in a folder, between drives that do not spin.
    fn together(&self, to: &Path) -> Vec<usize> {
        let is_small = |item: &Item| item.kind == Kind::File && item.size < SMALL;
        if self.packed.is_some() || !self.is_folder() || self.items.iter().filter(|item| is_small(item)).count() < MANY
        {
            return Vec::new();
        }
        let gains = |path: Option<&Path>| path.and_then(spins) == Some(false);
        // What is copied is not there yet, but the folder that it goes into is.
        if !gains(Some(&self.from)) || !gains(to.parent()) {
            return Vec::new();
        }
        (0..self.items.len()).filter(|i| is_small(&self.items[*i])).collect()
    }

    /// Copies these files, whose folders are there, several at a time. They are handed out one by one, so that a pause or a stop
    /// leaves no more than a few that go on to their end; and when this returns, nobody writes any more.
    fn fill_together(&self, files: &[usize], to: &Path, moved: bool, meter: &mut Meter) -> Result<(), Trouble> {
        if files.is_empty() {
            return Ok(());
        }
        let (work, works) = channel::<usize>();
        let (tell, told) = channel();
        let works = Mutex::new(works);
        let copy = |tell: Sender<(usize, io::Result<()>)>| loop {
            let next = works.lock().unwrap_or_else(PoisonError::into_inner).recv();
            let Ok(i) = next else { return };
            let item = &self.items[i];
            let (from, to) = (item.of(&self.from), item.of(to));
            let done = copy::file(&from, &to, &mut |_| true);
            let done = done.and_then(|()| if moved { settle_file(&from, &to) } else { Ok(()) });
            if tell.send((i, done)).is_err() {
                return;
            }
        };
        std::thread::scope(|scope| {
            // Dropping it ends the threads, however this ends.
            let work = work;
            let mut threads = 0;
            for _ in 0..THREADS {
                let (copy, tell) = (&copy, tell.clone());
                let thread = std::thread::Builder::new().name("files-copy".into());
                threads += usize::from(thread.spawn_scoped(scope, move || copy(tell)).is_ok());
            }
            drop(tell);
            let trouble = |i: usize| at(&self.from)(io::Error::other(format!("no threads for file {i}")));
            let (mut left, mut under_way) = (files.iter(), 0);
            loop {
                while under_way < threads
                    && let Some(i) = left.next()
                {
                    meter.stop().map_err(at(&self.items[*i].of(&self.from)))?;
                    work.send(*i).map_err(|_| trouble(*i))?;
                    under_way += 1;
                }
                if under_way == 0 {
                    return left.next().map_or(Ok(()), |i| Err(trouble(*i)));
                }
                let (i, done) = told.recv().map_err(|_| trouble(files[0]))?;
                done.map_err(at(&self.items[i].of(&self.from)))?;
                under_way -= 1;
                meter.finished(self.items[i].size);
            }
        })
    }

    /// Whether everything is at `to`, with as many bytes when `sized`: a file that a program writes to may have grown.
    fn is_whole(&self, to: &Path, sized: bool) -> bool {
        let Ok(copy) = Self::new(to, &|| false) else { return false };
        let size = |item: &Item| match self.packed {
            Some(_) => Some(item.size),
            None => fs::symlink_metadata(exact(&item.of(&self.from))).map(|data| data.len()).ok(),
        };
        let sized = sized || self.packed.is_some();
        copy.items.len() == self.items.len()
            && copy.items.iter().zip(&self.items).all(|(copy, item)| {
                (&copy.below, copy.kind) == (&item.below, item.kind)
                    && !(sized && item.kind == Kind::File && Some(copy.size) != size(item))
            })
    }
}

/// A free name beside `to` for what is not yet to have that name.
pub(crate) fn waiting(to: &Path) -> Result<PathBuf, Trouble> {
    let mut name = to.file_name().unwrap_or(OsStr::new("copy")).to_os_string();
    name = shortened(&name, LONGEST - WAITING.len() - 8);
    name.push(WAITING);
    let free = (1..TRIES).map(|i| to.with_file_name(numbered(&name, i, true)));
    let free = free.into_iter().find(
        |path| matches!(fs::symlink_metadata(exact(path)), Err(error) if error.kind() == io::ErrorKind::NotFound),
    );
    free.ok_or_else(|| at(to)(io::ErrorKind::PermissionDenied.into()))
}

/// Gives what is at `waiting` the name `to`, or the next free one after that when `free`.
pub(crate) fn settle(waiting: &Path, to: &Path, free: bool, folder: bool) -> Result<(PathBuf, Id), Trouble> {
    let start = Instant::now();
    let mut i = 1;
    loop {
        let path = to.with_file_name(numbered(to.file_name().unwrap_or_default(), i, folder));
        let error = match change::rename(waiting, &path, None) {
            Ok(id) => return Ok((path, id)),
            Err(Refused::Windows(error)) => error,
            Err(_) => io::ErrorKind::Other.into(),
        };
        let held = matches!(error.raw_os_error(), Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION));
        match error.kind() {
            io::ErrorKind::AlreadyExists if free && i < TRIES => i += 1,
            _ if held && start.elapsed() < HELD => std::thread::sleep(Duration::from_millis(20)),
            _ => return Err(at(&path)(error)),
        }
    }
}

/// Has Windows write a copied file to the drive now, and makes it pass for the original.
fn settle_file(from: &Path, to: &Path) -> io::Result<()> {
    let mut rights = fs::metadata(exact(to))?.permissions();
    if rights.readonly() {
        // It is again in a moment.
        #[expect(clippy::permissions_set_readonly_false, reason = "Windows has no other meaning for it")]
        rights.set_readonly(false);
        fs::set_permissions(exact(to), rights)?;
    }
    fs::OpenOptions::new().append(true).open(exact(to))?.sync_all()?;
    copy::marks(from, to, true)
}

/// Deletes for good what is at `path`, a folder with all that is in it. A link goes, not what it points to.
pub(crate) fn erase(path: &Path) -> io::Result<()> {
    let path = exact(path);
    let data = fs::symlink_metadata(&path)?;
    match data.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0 {
        true if data.is_symlink() => fs::remove_dir(&path),
        true => fs::remove_dir_all(&path),
        false => fs::remove_file(&path),
    }
}

/// The first `most` units of `name`, and never half a sign more.
pub(crate) fn shortened(name: &OsStr, most: usize) -> OsString {
    let mut units: Vec<u16> = name.encode_wide().collect();
    if units.len() > most {
        units.truncate(most);
        if units.last().is_some_and(|unit| (0xD800..0xDC00).contains(unit)) {
            units.pop();
        }
    }
    OsString::from_wide(&units)
}

/// `name` when `i` is 1, then `name (2)` and so on, before the extension of a file.
pub(crate) fn numbered(name: &OsStr, i: u32, folder: bool) -> OsString {
    if i == 1 {
        return name.into();
    }
    let path = Path::new(name);
    let (stem, extension) = match path.extension() {
        Some(extension) if !folder => (path.file_stem().unwrap_or(name), extension),
        _ => (name, OsStr::new("")),
    };
    let mut end = OsString::from(format!(" ({i})"));
    if !extension.is_empty() {
        end.push(".");
        end.push(extension);
    }
    let mut out = shortened(stem, LONGEST.saturating_sub(end.encode_wide().count()));
    out.push(end);
    out
}

/// How far several copies are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Step {
    pub hundredths: u32,
    /// Bytes in a second, lately; 0 until that is known.
    pub speed: u64,
}

/// Says how far several copies are, and hears whether they are to stop.
pub(crate) struct Meter<'a> {
    /// What all of it costs, and what is done of that.
    all: u64,
    done: u64,
    /// Bytes of the files that are done.
    bytes: u64,
    said: Step,
    /// Since when the speed is measured, and how many bytes there were then.
    since: (Instant, u64),
    step: &'a dyn Fn(Step),
    stopped: &'a dyn Fn() -> bool,
}

impl<'a> Meter<'a> {
    /// With nothing to copy it says nothing.
    pub(crate) fn new(all: u64, step: &'a dyn Fn(Step), stopped: &'a dyn Fn() -> bool) -> Self {
        if all > 0 {
            step(Step::default());
        }
        Self { all, done: 0, bytes: 0, said: Step::default(), since: (Instant::now(), 0), step, stopped }
    }

    /// Whether to stop; the time that it is paused does not count for the speed.
    fn is_stopped(&mut self) -> bool {
        let before = Instant::now();
        let stopped = (self.stopped)();
        self.since.0 += before.elapsed();
        stopped
    }

    pub(crate) fn stop(&mut self) -> io::Result<()> {
        if self.is_stopped() { Err(io::ErrorKind::Interrupted.into()) } else { Ok(()) }
    }

    /// So much of the file that is being copied. False to stop.
    pub(crate) fn go_on(&mut self, within: u64) -> bool {
        let hundredths = u128::from(self.done + within) * 100 / u128::from(self.all.max(1));
        let mut now = Step { hundredths: hundredths.min(100) as u32, ..self.said };
        let (since, elapsed) = (self.since.1, self.since.0.elapsed());
        if elapsed >= SPEED {
            let bytes = self.bytes + within;
            let speed = (bytes.saturating_sub(since) as f64 / elapsed.as_secs_f64()) as u64;
            // Half of what it was, so that it does not jump about.
            now.speed = if self.said.speed == 0 { speed } else { (self.said.speed + speed) / 2 };
            self.since = (Instant::now(), bytes);
        }
        if now != self.said {
            self.said = now;
            (self.step)(now);
        }
        !self.is_stopped()
    }

    pub(crate) fn finished(&mut self, size: u64) {
        self.done += size + EACH;
        self.bytes += size;
        self.go_on(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("mochi-files-copy-{name}-{}", std::process::id()));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn at(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }

        fn names(&self, name: &str) -> Vec<OsString> {
            let found = fs::read_dir(self.at(name)).unwrap();
            let mut names: Vec<_> = found.map(|found| found.unwrap().file_name()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(exact(&self.0));
        }
    }

    fn go(from: &Path, to: &Path, free: bool, moved: bool, stopped: &dyn Fn() -> bool) -> Result<PathBuf, Trouble> {
        let plan = Plan::new(from, stopped)?;
        plan.run(to, free, moved, &mut Meter::new(plan.cost(), &|_| {}, stopped)).map(|(path, _)| path)
    }

    /// Everything below `path` with what is in it and in its streams, and its dates and marks.
    fn all(path: &Path) -> Vec<(PathBuf, Vec<u8>, u32, u64)> {
        let mut streams = Vec::new();
        let items = Plan::new(path, &|| false).unwrap().items;
        let mut out = Vec::new();
        for item in items {
            let at = exact(&item.of(path));
            let data = fs::symlink_metadata(&at).unwrap();
            let content = match item.kind {
                Kind::File => fs::read(&at).unwrap(),
                Kind::Link => fs::read_link(&at).unwrap().as_os_str().as_encoded_bytes().to_vec(),
                Kind::Folder => Vec::new(),
            };
            // Of a link only where it leads: Windows marks and dates it anew.
            let link = item.kind == Kind::Link;
            let (marks, modified) = if link { (0, 0) } else { (data.file_attributes(), data.last_write_time()) };
            if !link {
                for name in copy::streams(&at).unwrap() {
                    let whole =
                        |path: &Path| PathBuf::from([path.as_os_str(), &name].into_iter().collect::<OsString>());
                    streams.push((whole(&item.below), fs::read(whole(&at)).unwrap(), 0, 0));
                }
            }
            out.push((item.below, content, marks, modified));
        }
        out.extend(streams);
        out
    }

    fn same(a: &Path, b: &Path) {
        let (a, b) = (all(a), all(b));
        let ways = |all: &[(PathBuf, Vec<u8>, u32, u64)]| all.iter().map(|(way, ..)| way.clone()).collect::<Vec<_>>();
        assert_eq!(ways(&a), ways(&b));
        for (a, b) in a.iter().zip(&b) {
            assert!(a.1 == b.1, "{:?}: something else is in it", a.0);
            assert_eq!((a.2, a.3), (b.2, b.3), "{:?}: its marks and date", a.0);
        }
    }

    fn junction(at: &Path, to: &Path) {
        let mut make = std::process::Command::new("cmd");
        make.args(["/c", "mklink", "/J"]).arg(at).arg(to);
        assert!(make.output().unwrap().status.success());
    }

    /// The names of docs/files.md, each beside the one that Windows would take for it.
    fn tree(folder: &Folder) -> PathBuf {
        let tree = folder.at("tree");
        let deep = tree.join("d".repeat(200)).join("e".repeat(100));
        fs::create_dir_all(exact(&deep)).unwrap();
        for at in [&tree, &deep] {
            for name in ["zażółć 🍡.txt", "con.txt", "dot.", "dot", "space ", "space", "שלום.txt"] {
                fs::write(exact(&at.join(name)), format!("what is in {name}")).unwrap();
            }
            fs::write(exact(&at.join("x".repeat(255))), "long").unwrap();
            fs::write(exact(&at.join(OsString::from_wide(&[0x68, 0xD83C, 0x78]))), "half").unwrap();
        }
        fs::create_dir(tree.join("empty")).unwrap();
        fs::write(tree.join("web"), "x").unwrap();
        fs::write(tree.join("web:Zone.Identifier"), "[ZoneTransfer]").unwrap();
        fs::write(tree.join("web:zażółć 🍡"), vec![5; 2 << 20]).unwrap();
        // Folders can have some too, and so can one that is empty or read-only, or a name that ends in a dot.
        for (name, stream) in [("empty", "note"), ("", "of the whole"), ("dot dir.", "x")] {
            let at = exact(&if name.is_empty() { tree.clone() } else { tree.join(name) });
            fs::create_dir_all(&at).unwrap();
            fs::write([at.as_os_str(), format!(":{stream}").as_ref()].into_iter().collect::<OsString>(), name).unwrap();
        }
        for name in ["read only", "hidden"] {
            fs::write(tree.join(name), name).unwrap();
        }
        for (mark, name) in [("+r", "read only"), ("+h", "hidden"), ("+h", "empty")] {
            assert!(std::process::Command::new("attrib").arg(mark).arg(tree.join(name)).status().unwrap().success());
        }
        fs::create_dir_all(folder.at("target")).unwrap();
        fs::write(folder.at("target").join("not mine"), "x").unwrap();
        junction(&tree.join("link"), &folder.at("target"));
        // Into itself: whoever follows it never ends.
        junction(&tree.join("round"), &tree);
        tree
    }

    #[test]
    fn a_whole_tree_arrives_as_it_was_whatever_its_names() {
        let folder = Folder::new("tree");
        let tree = tree(&folder);
        std::thread::sleep(Duration::from_millis(20));
        for moved in [false, true] {
            let to = folder.at(if moved { "moved" } else { "copy" });
            assert_eq!(go(&tree, &to, false, moved, &|| false).unwrap(), to);
            same(&to, &tree);
            assert_eq!(fs::read(to.join("web:Zone.Identifier")).unwrap(), b"[ZoneTransfer]");
            let made = |path: &Path| fs::metadata(path.join("web")).unwrap().creation_time();
            assert_eq!(made(&to) == made(&tree), moved, "when it was made");
        }
        let link = go(&tree.join("link"), &folder.at("link"), false, false, &|| false).unwrap();
        assert_eq!(fs::read_link(link).unwrap(), fs::read_link(tree.join("link")).unwrap());
    }

    #[test]
    fn nothing_is_replaced_and_a_free_name_is_found() {
        let folder = Folder::new("free");
        fs::create_dir(folder.at("to")).unwrap();
        fs::create_dir(folder.at("dir.d")).unwrap();
        let long = "x".repeat(251) + ".txt";
        for name in ["a.txt", ".conf", &long] {
            fs::write(folder.at(name), "new").unwrap();
            fs::write(folder.at("to").join(name), "old").unwrap();
        }
        fs::create_dir(folder.at("to").join("dir.d")).unwrap();
        // Somebody else's, with the name that ours would have meanwhile.
        fs::write(folder.at("to").join("a.txt.copying"), "theirs").unwrap();
        for (name, free) in [("a.txt", "a (2).txt"), (".conf", ".conf (2)"), ("dir.d", "dir.d (2)")] {
            let to = folder.at("to").join(name);
            let Err(Trouble { error, .. }) = go(&folder.at(name), &to, false, false, &|| false) else { panic!() };
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            let path = go(&folder.at(name), &to, true, false, &|| false).unwrap();
            assert_eq!(path, folder.at("to").join(free));
        }
        let path = go(&folder.at(&long), &folder.at("to").join(&long), true, false, &|| false).unwrap();
        assert_eq!(path.file_name().unwrap().to_str().unwrap(), "x".repeat(247) + " (2).txt");
        assert_eq!(fs::read(folder.at("to").join("a.txt")).unwrap(), b"old");
        assert_eq!(fs::read(folder.at("to").join("a.txt.copying")).unwrap(), b"theirs");
        assert_eq!(folder.names("to").len(), 9);
    }

    #[test]
    fn stopped_at_any_moment_there_is_all_or_nothing() {
        let folder = Folder::new("stop");
        let tree = tree(&folder);
        fs::write(tree.join("large"), vec![7; 3 << 20]).unwrap();
        fs::create_dir(folder.at("to")).unwrap();
        let (before, to) = (all(&tree), folder.at("to").join("copy"));
        let (mut stopped, mut whole) = (0, 0);
        for after in 0.. {
            let asked = Cell::new(0);
            let stop = || {
                asked.set(asked.get() + 1);
                asked.get() > after
            };
            match go(&tree, &to, false, after % 2 == 0, &stop) {
                Ok(_) => {
                    assert!(all(&to) == before);
                    whole += 1;
                    break;
                }
                Err(Trouble { error, .. }) => {
                    let raw = error.raw_os_error();
                    assert!(error.kind() == io::ErrorKind::Interrupted || raw == Some(1235), "{error}");
                    assert!(folder.names("to").is_empty(), "after {after}");
                    stopped += 1;
                }
            }
        }
        assert!(all(&tree) == before);
        assert!(stopped > 40 && whole == 1, "{stopped}");
    }

    #[test]
    fn one_that_cannot_be_read_leaves_nothing_behind_and_says_which() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new("held");
        fs::create_dir_all(folder.at("dir").join("in")).unwrap();
        fs::write(folder.at("dir").join("a"), "x").unwrap();
        let held = folder.at("dir").join("in").join("held");
        fs::write(&held, "x").unwrap();
        let open = fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
        let Err(trouble) = go(&folder.at("dir"), &folder.at("copy"), true, false, &|| false) else { panic!() };
        drop(open);
        assert_eq!((trouble.path, trouble.error.raw_os_error()), (held, Some(32)));
        assert_eq!(folder.names(""), ["dir"]);
    }

    #[test]
    fn many_small_files_come_whole_or_not_at_all_as_well() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = Folder::new("many");
        fs::create_dir_all(folder.at("dir").join("in")).unwrap();
        for i in 0..100usize {
            fs::write(folder.at("dir").join(if i % 2 == 0 { "" } else { "in" }).join(format!("{i}")), vec![7; i * 50])
                .unwrap();
        }
        fs::write(folder.at("dir").join("large"), vec![1; SMALL as usize]).unwrap();
        let held = folder.at("dir").join("in").join("77");
        let open = fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
        let Err(trouble) = go(&folder.at("dir"), &folder.at("copy"), true, true, &|| false) else { panic!() };
        drop(open);
        assert_eq!((trouble.path, trouble.error.raw_os_error()), (held, Some(32)));
        assert_eq!(folder.names(""), ["dir"]);

        let said = std::cell::RefCell::new(Vec::new());
        let step = |step: Step| said.borrow_mut().push(step.hundredths);
        let plan = Plan::new(&folder.at("dir"), &|| false).unwrap();
        plan.run(&folder.at("copy"), false, true, &mut Meter::new(plan.cost(), &step, &|| false)).unwrap();
        same(&folder.at("copy"), &folder.at("dir"));
        let said = said.into_inner();
        assert!(said.is_sorted() && said.last() == Some(&100), "{said:?}");
    }

    #[test]
    fn what_changes_meanwhile_is_noticed() {
        let folder = Folder::new("still");
        fs::create_dir(folder.at("dir")).unwrap();
        fs::write(folder.at("dir").join("a"), "x").unwrap();
        let plan = Plan::new(&folder.at("dir"), &|| false).unwrap();
        assert!(plan.still(&|| false));
        std::thread::sleep(Duration::from_millis(20));
        fs::write(folder.at("dir").join("a"), "y").unwrap();
        assert!(!plan.still(&|| false), "as long as before, but not the same");
        let plan = Plan::new(&folder.at("dir"), &|| false).unwrap();
        // Of a file that is not closed yet its folder tells the old size.
        let mut open = fs::OpenOptions::new().append(true).open(folder.at("dir").join("a")).unwrap();
        std::io::Write::write_all(&mut open, b"more").unwrap();
        assert!(!plan.still(&|| false), "still being written");
    }

    #[test]
    fn it_says_how_far_it_is() {
        let folder = Folder::new("meter");
        fs::write(folder.at("a"), vec![0; 8 << 20]).unwrap();
        let said = std::cell::RefCell::new(Vec::new());
        let plan = Plan::new(&folder.at("a"), &|| false).unwrap();
        let step = |step: Step| said.borrow_mut().push(step.hundredths);
        plan.run(&folder.at("b"), false, false, &mut Meter::new(2 * plan.cost(), &step, &|| false)).unwrap();
        let said = said.into_inner();
        assert!(said.is_sorted() && said.len() > 2 && said.first() == Some(&0) && said.last() == Some(&50), "{said:?}");
    }

    #[test]
    fn the_speed_leaves_out_the_time_that_it_was_paused() {
        let said = Cell::new(Step::default());
        let paused = Cell::new(false);
        let (step, stopped) = (
            |step| said.set(step),
            || {
                if paused.replace(false) {
                    std::thread::sleep(Duration::from_millis(1500));
                }
                false
            },
        );
        let mut meter = Meter::new(100 << 20, &step, &stopped);
        paused.set(true);
        meter.go_on(0);
        std::thread::sleep(SPEED);
        meter.go_on(10 << 20);
        // 10 MB in half a second, or a little more on a busy machine; with the pause it would be 5 MB a second.
        assert!(said.get().speed > 10 << 20, "{:?}", said.get());
    }

    /// Run with `--release --ignored --nocapture`, a folder in `MOCHI_MEASURE`, and one to copy it into in `MOCHI_INTO`.
    #[test]
    #[ignore = "measures"]
    fn measure_a_copy() {
        let var = |name| PathBuf::from(std::env::var_os(name).unwrap());
        let (from, to) = (var("MOCHI_MEASURE"), var("MOCHI_INTO").join("measured"));
        for moved in [false, true, false, true] {
            let start = Instant::now();
            let plan = Plan::new(&from, &|| false).unwrap();
            let looked = start.elapsed();
            let mut meter = Meter::new(plan.cost(), &|_| {}, &|| false);
            plan.run(&to, false, moved, &mut meter).unwrap();
            let done = start.elapsed();
            assert!(plan.is_whole(&to, true));
            let whole = start.elapsed() - done;
            println!("moved {moved}: {done:?}, of that {looked:?} to look at it and about {whole:?} at the copy");
            erase(&to).unwrap();
        }
    }
}
