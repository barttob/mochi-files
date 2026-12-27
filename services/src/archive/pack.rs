//! Making a ZIP file: under a waiting name beside its place, looked over, and only then renamed, as copies are. Files are read
//! in their order by one thread, packed in parts by several, and written in that order again.

use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io::{self, Read};
use std::os::windows::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};

use files_windows::change::{Id, exact};
use files_windows::dates;

use super::deflate::{BACK, END, Packer};
use super::zip::{self, Head, sum};
use crate::copy::{self, Meter, Plan, Trouble, at, erase};
use crate::read;

/// So much is packed at a time.
const PIECE: usize = 512 << 10;
const THREADS: usize = 8;
/// Parts that wait to be written, beside those that are being packed.
const WAITING: usize = 4;
/// What is written at a time.
const WRITE: usize = 1 << 20;
/// The marks that go along: only for reading, hidden, of the system, and to be saved.
const MARKS: u32 = 0x27;

struct One {
    path: PathBuf,
    /// As it is called in the archive.
    name: String,
    folder: bool,
    size: u64,
}

/// Everything that is to go into an archive.
pub(crate) struct Load {
    all: Vec<One>,
    /// Links, which are left out.
    pub links: usize,
}

/// Bytes to pack, how many of them were packed already, and who waits for them.
type Work = (Vec<u8>, usize, Sender<Vec<u8>>);

/// What is to be written, in this order.
enum Step {
    Begin(Head),
    Part(Receiver<Vec<u8>>),
    /// The file is over, with this sum and size.
    End(u32, u64),
}

impl Load {
    pub fn new(paths: &[PathBuf], stopped: &dyn Fn() -> bool) -> Result<Self, Trouble> {
        let (mut all, mut links, mut taken) = (Vec::new(), 0, HashSet::new());
        for path in paths {
            let plan = Plan::new(path, stopped)?;
            // Those that a search has found may be called the same, in different folders.
            let own = path.file_name().unwrap_or(OsStr::new("file"));
            let named = |i| copy::numbered(own, i, plan.is_folder()).to_string_lossy().into_owned();
            let base = (1..).map(named).find(|name| taken.insert(name.to_lowercase())).unwrap_or_default();
            for (path, below, kind, size) in plan.each() {
                let name = below
                    .components()
                    .fold(base.clone(), |name, part| format!("{name}/{}", part.as_os_str().to_string_lossy()));
                match kind {
                    copy::Kind::Link => links += 1,
                    kind => all.push(One { path, name, folder: kind == copy::Kind::Folder, size }),
                }
            }
        }
        Ok(Self { all, links })
    }

    pub fn cost(&self) -> u64 {
        self.all.iter().map(|one| one.size + copy::EACH).sum()
    }

    /// Makes the archive at `to`, or under the next free name, by way of `waiting`, a free one beside it. Gives the name it has and which file it is. When that fails,
    /// there is nothing.
    pub fn run(&self, waiting: &Path, to: &Path, meter: &mut Meter) -> Result<(PathBuf, Id), Trouble> {
        let mut file = File::create_new(exact(waiting)).map_err(at(to))?;
        let done = self.fill(&mut file, to, meter);
        drop(file);
        done.and_then(|()| copy::settle(waiting, to, true, false)).inspect_err(|_| {
            // Only what was made here just now.
            let _ = erase(waiting);
        })
    }

    fn fill(&self, file: &mut File, to: &Path, meter: &mut Meter) -> Result<(), Trouble> {
        let threads = std::thread::available_parallelism().map_or(2, usize::from).min(THREADS);
        let (work, works) = channel::<Work>();
        let works = Mutex::new(works);
        std::thread::scope(|scope| {
            // Ends when nobody has more, which dropping it says.
            let work = work;
            for _ in 0..threads {
                let thread = std::thread::Builder::new().name("files-pack".into());
                let _ = thread.spawn_scoped(scope, || {
                    let mut packer = Packer::new();
                    loop {
                        let next = works.lock().unwrap_or_else(PoisonError::into_inner).recv();
                        let Ok((bytes, from, back)) = next else { return };
                        let _ = back.send(packer.part(&bytes, from));
                    }
                });
            }
            let mut out = Out::new(file);
            let mut steps = VecDeque::new();
            for one in &self.all {
                meter.stop().map_err(at(&one.path))?;
                self.read(
                    one,
                    &mut |step| {
                        steps.push_back(step);
                        while steps.iter().filter(|step| matches!(step, Step::Part(_))).count() > threads + WAITING {
                            out.next(&mut steps)?;
                        }
                        Ok(())
                    },
                    &work,
                    meter,
                )
                .map_err(|(error, writing)| at(if writing { to } else { &one.path })(error))?;
                meter.finished(one.size);
            }
            while !steps.is_empty() {
                out.next(&mut steps).map_err(at(to))?;
            }
            out.end().map_err(at(to))
        })
    }

    /// Reads one file and gives it on in parts. An error says whether it came of writing.
    fn read(
        &self,
        one: &One,
        give: &mut dyn FnMut(Step) -> io::Result<()>,
        work: &Sender<Work>,
        meter: &mut Meter,
    ) -> Result<(), (io::Error, bool)> {
        let reading = |error| (error, false);
        let writing = |error| (error, true);
        let (mut file, about) = if one.folder {
            (None, fs::metadata(exact(&one.path)).map_err(reading)?)
        } else {
            let file = File::open(exact(&one.path)).map_err(reading)?;
            let about = file.metadata().map_err(reading)?;
            (Some(file), about)
        };
        let modified = about.last_write_time();
        give(Step::Begin(Head {
            name: if one.folder { format!("{}/", one.name) } else { one.name.clone() },
            folder: one.folder,
            marks: about.file_attributes() & MARKS,
            modified,
            clock: dates::clock(read::seconds(modified)),
            wide: about.len() >= 0xF000_0000,
        }))
        .map_err(writing)?;
        let (mut size, mut added, mut before) = (0u64, 0, Vec::new());
        while let Some(file) = &mut file {
            let from = before.len();
            let mut bytes = std::mem::take(&mut before);
            let room = PIECE.min((one.size.saturating_sub(size) as usize).saturating_add(1));
            bytes.reserve(room);
            let count = file.take(PIECE as u64).read_to_end(&mut bytes).map_err(reading)?;
            if count == 0 {
                break;
            }
            size += count as u64;
            added = sum(added, &bytes[from..]);
            if count == PIECE {
                before = bytes[bytes.len() - BACK..].to_vec();
            }
            let (back, packed) = channel();
            // Without a thread it never comes back, which `next` says.
            let _ = work.send((bytes, from, back));
            give(Step::Part(packed)).map_err(writing)?;
            if !meter.go_on(size.min(one.size)) {
                return Err((io::ErrorKind::Interrupted.into(), false));
            }
            if count < PIECE {
                break;
            }
        }
        give(Step::End(added, size)).map_err(writing)
    }
}

/// The archive as it is written.
struct Out<'a> {
    file: &'a mut File,
    /// What is not written yet, and where that begins.
    bytes: Vec<u8>,
    begun: u64,
    /// The file that is on its way, and where its head is.
    now: Option<(Head, u64)>,
    list: Vec<zip::Done>,
}

impl<'a> Out<'a> {
    fn new(file: &'a mut File) -> Self {
        Self { file, bytes: Vec::with_capacity(WRITE + PIECE), begun: 0, now: None, list: Vec::new() }
    }

    fn at(&self) -> u64 {
        self.begun + self.bytes.len() as u64
    }

    fn put(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.bytes.extend_from_slice(bytes);
        if self.bytes.len() >= WRITE { self.write() } else { Ok(()) }
    }

    fn write(&mut self) -> io::Result<()> {
        whole(self.file, &self.bytes, self.begun)?;
        self.begun = self.at();
        self.bytes.clear();
        Ok(())
    }

    /// Puts other bytes over those at `at`.
    fn put_over(&mut self, at: u64, bytes: &[u8]) -> io::Result<()> {
        match at.checked_sub(self.begun) {
            Some(at) => {
                self.bytes[at as usize..][..bytes.len()].copy_from_slice(bytes);
                Ok(())
            }
            None => {
                // Some of it may still be here.
                self.write()?;
                whole(self.file, bytes, at)
            }
        }
    }

    fn next(&mut self, steps: &mut VecDeque<Step>) -> io::Result<()> {
        match steps.pop_front() {
            None => {}
            Some(Step::Begin(head)) => {
                let at = self.at();
                self.put(&head.bytes(0, 0, 0))?;
                self.now = Some((head, at));
            }
            Some(Step::Part(packed)) => {
                let packed = packed.recv().map_err(|_| io::ErrorKind::OutOfMemory)?;
                self.put(&packed)?;
            }
            Some(Step::End(sum, size)) => {
                let Some((head, at)) = self.now.take() else { return Ok(()) };
                if size > 0 {
                    self.put(&END)?;
                }
                let packed = self.at() - at - head.long();
                if !head.wide && size.max(packed) >= u64::from(u32::MAX) {
                    // It has grown by gigabytes since it was opened.
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                self.put_over(at, &head.bytes(sum, size, packed))?;
                self.list.push(zip::Done { head, at, sum, size, packed });
            }
        }
        Ok(())
    }

    /// Writes the list, and looks whether it is what everybody will find.
    fn end(mut self) -> io::Result<()> {
        let list = zip::list_of(&self.list, self.at());
        self.put(&list)?;
        self.write()?;
        // On the drive and not on its way there: the originals may be deleted next.
        self.file.sync_all()?;
        let found = zip::list(self.file)?;
        let same = found.len() == self.list.len() && found.iter().zip(&self.list).all(|(found, done)| done.is(found));
        if same { Ok(()) } else { Err(io::ErrorKind::InvalidData.into()) }
    }
}

fn whole(file: &File, mut bytes: &[u8], mut at: u64) -> io::Result<()> {
    while !bytes.is_empty() {
        let count = file.seek_write(bytes, at)?;
        if count == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        (bytes, at) = (&bytes[count..], at + count as u64);
    }
    Ok(())
}

/// What an archive of these is called: as the only one of them, or as the folder that they are in.
pub(crate) fn name(paths: &[PathBuf], into: &Path) -> OsString {
    let name = match paths {
        [only] if fs::metadata(exact(only)).is_ok_and(|about| about.is_file()) => only.file_stem(),
        [only] => only.file_name(),
        // A drive has none.
        _ => into.file_name(),
    };
    const END: &str = ".zip";
    let mut name = copy::shortened(name.unwrap_or(OsStr::new("Files")), copy::LONGEST - END.len());
    name.push(END);
    name
}
