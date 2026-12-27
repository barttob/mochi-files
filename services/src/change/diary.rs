//! What a job is about to put beside its place, written down before it does so, and seeing to that when the job was cut off: by a
//! crash, by the power, or since the process was ended (docs/decisions/0048-cut-off.md).
//!
//! A file that was moved there on its drive is the only one there is, and only ever gets a name. A copy may be half of one, but
//! has its original: it goes into the bin, and is made again.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use files_windows::bin::Fate;
use files_windows::change::{self, Id, exact};

use super::bring::{LetGo, Name, Wanted};
use super::wire::{Wire, kinds};
use super::{Changer, Job, Told, entry, shown};
use crate::{archive, copy};

const KIND: &str = "job";
/// Windows writes to the drive when it wants to. So often it is told to do it now, which takes milliseconds.
const SYNC: Duration = Duration::from_millis(200);
/// What is on a drive that is not there is looked for so long.
const STAY: Duration = Duration::from_secs(30 * 24 * 3600);

/// Something that is, or is about to be, at `waiting`, which is beside the place `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Note {
    /// The file `id` itself, from `from` on the same drive. It is to replace `old`.
    Moved { waiting: PathBuf, from: PathBuf, to: PathBuf, id: Id, old: Id },
    /// A copy of what is at `from`, whole or not. The original is to go when `moves`.
    Copied { waiting: PathBuf, from: PathBuf, to: PathBuf, old: Option<Id>, free: bool, moves: bool },
    /// An archive that is being made.
    Packed { waiting: PathBuf },
    /// What was at `to`, and is to be deleted for good once another has that place.
    Aside { waiting: PathBuf, to: PathBuf },
}

kinds! {
    Note {
        0 Moved { waiting, from, to, id, old },
        1 Copied { waiting, from, to, old, free, moves },
        2 Packed { waiting },
        3 Aside { waiting, to }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stands {
    There,
    Gone,
    /// The folder that it is in is not there: perhaps the drive is not.
    Away,
}

impl Note {
    fn waiting(&self) -> &Path {
        match self {
            Self::Moved { waiting, .. }
            | Self::Copied { waiting, .. }
            | Self::Packed { waiting }
            | Self::Aside { waiting, .. } => waiting,
        }
    }

    fn stands(&self) -> Stands {
        let is = |path: &Path| fs::symlink_metadata(exact(path)).is_ok();
        match self.waiting() {
            path if is(path) => Stands::There,
            path if path.parent().is_some_and(is) => Stands::Gone,
            _ => Stands::Away,
        }
    }
}

/// The notes of one job. They go with it, unless its process ends first.
#[derive(Default)]
pub(crate) struct Diary {
    /// Without one nothing is written down.
    folder: Option<PathBuf>,
    book: RefCell<Option<Book>>,
}

struct Book {
    file: File,
    path: PathBuf,
    synced: Option<Instant>,
}

impl Diary {
    pub(crate) fn at(folder: PathBuf) -> Self {
        Self { folder: Some(folder), book: RefCell::default() }
    }

    /// Writes it down. A job goes on when that cannot be done, as without a diary.
    pub(super) fn note(&self, note: &Note) {
        let Some(folder) = &self.folder else { return };
        let mut book = self.book.borrow_mut();
        if book.is_none() {
            *book = begin(folder).ok();
        }
        let Some(Book { file, synced, .. }) = &mut *book else { return };
        let mut bytes = Vec::new();
        if note.put(&mut bytes).and_then(|()| file.write_all(&bytes)).is_ok()
            && synced.is_none_or(|synced| synced.elapsed() >= SYNC)
        {
            let _ = file.sync_data();
            *synced = Some(Instant::now());
        }
    }
}

impl Drop for Diary {
    fn drop(&mut self) {
        if let Some(Book { file, path, .. }) = self.book.take() {
            drop(file);
            let _ = fs::remove_file(path);
        }
    }
}

/// A new book, which nobody else can open for as long as this process has it: so others know that it is not cut off.
fn begin(folder: &Path) -> io::Result<Book> {
    fs::create_dir_all(folder)?;
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |now| now.as_nanos());
    let path = folder.join(format!("{}-{now}.{KIND}", std::process::id()));
    let file = OpenOptions::new().write(true).create_new(true).share_mode(0).open(&path)?;
    Ok(Book { file, path, synced: None })
}

/// One that a job left behind which was cut off.
struct Left {
    path: PathBuf,
    notes: Vec<Note>,
    /// As long as this is open, no other window takes it too.
    file: BufReader<File>,
}

fn left_behind(folder: &Path) -> Vec<Left> {
    let mut out = Vec::new();
    for found in fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = found.path();
        if path.extension().is_none_or(|kind| kind != KIND) {
            continue;
        }
        let Ok(file) = OpenOptions::new().read(true).share_mode(0).open(&path) else { continue };
        let mut file = BufReader::new(file);
        // The last one may be half written, and then nothing had been done about it.
        let all = std::iter::from_fn(|| Note::take(&mut file).ok());
        // A name may have been used more than once: what it was used for last counts.
        let mut notes: Vec<Note> = Vec::new();
        let mut known: HashMap<PathBuf, usize> = HashMap::new();
        for note in all {
            match known.get(note.waiting()) {
                Some(&at) => notes[at] = note,
                None => {
                    known.insert(note.waiting().into(), notes.len());
                    notes.push(note);
                }
            }
        }
        out.push(Left { path, notes, file });
    }
    out
}

/// How many files wait beside their places since jobs were cut off, as `folder` says. Forgets what there is nothing left of.
pub(crate) fn count(folder: &Path) -> usize {
    let mut count = 0;
    for Left { path, notes, file } in left_behind(folder) {
        let there = notes.iter().filter(|note| note.stands() == Stands::There).count();
        count += there;
        let young = || {
            let written = file.get_ref().metadata().and_then(|data| data.modified());
            written.is_ok_and(|at| at.elapsed().is_ok_and(|since| since < STAY))
        };
        let away = there == 0 && notes.iter().any(|note| note.stands() == Stands::Away) && young();
        drop(file);
        if there == 0 && !away {
            let _ = fs::remove_file(path);
        }
    }
    count
}

/// Keeps `notes` for another time.
fn keep(folder: &Path, notes: &[Note]) -> io::Result<()> {
    if notes.is_empty() {
        return Ok(());
    }
    let mut bytes = Vec::new();
    notes.iter().try_for_each(|note| note.put(&mut bytes))?;
    let mut book = begin(folder)?;
    book.file.write_all(&bytes)?;
    book.file.sync_data()
}

/// What to do about the name `to`, where `old` was to be replaced. Whatever else is there by now stays.
fn place(to: &Path, old: Option<Id>) -> Name {
    match change::id(to) {
        Err(_) => Name::Only,
        Ok(id) if Some(id) == old => Name::Replace(id),
        Ok(_) => Name::Free,
    }
}

impl Changer<'_> {
    /// Gives everything its place that waits beside it since a job was cut off.
    pub(super) fn finish(&mut self, let_go: LetGo) -> Told {
        let Some(folder) = self.diary.folder.clone() else { return Told::Brought { files: Vec::new(), problem: None } };
        let left = left_behind(&folder);
        let notes = left.iter().flat_map(|left| &left.notes);
        let (there, others): (Vec<&Note>, Vec<&Note>) =
            notes.filter(|note| note.stands() != Stands::Gone).partition(|note| note.stands() == Stands::There);
        let (mut moves, mut copies, mut leftovers, mut asides) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut origins = HashMap::new();
        let mut words = Vec::new();
        for note in &there {
            let wanted = |from: &Path, to: &Path, expected, name| Wanted {
                from: from.into(),
                to: to.into(),
                below: PathBuf::new(),
                expected,
                name,
            };
            match note {
                Note::Moved { waiting, from, to, id, old } => {
                    // Some drives number a file anew with each name. Then nothing is replaced for it.
                    let same = change::id(waiting).ok() == Some(*id);
                    let name = place(to, same.then_some(*old));
                    moves.push(wanted(waiting, to, same.then_some(*id), name));
                    origins.insert(waiting.clone(), from.clone());
                }
                Note::Copied { waiting, from, to, old, free, moves: goes } => {
                    if archive::entry(from).unwrap_or_else(|| entry(from)).is_err() {
                        let name = shown(waiting);
                        words.push(format!("{name} may be half a copy, and its original is gone: look at it yourself"));
                        continue;
                    }
                    leftovers.push(waiting.clone());
                    let name = if *free { Name::Free } else { place(to, *old) };
                    if *goes { &mut moves } else { &mut copies }.push(wanted(from, to, None, name));
                }
                Note::Packed { waiting } => leftovers.push(waiting.clone()),
                Note::Aside { waiting, to } => asides.push((waiting, to)),
            }
        }
        for (path, fate) in leftovers.iter().zip(self.bin_all(&leftovers, let_go)) {
            if !matches!(fate, Fate::Binned(_)) {
                words.push(format!("{} is left of a copy that was cut off, and can be deleted", shown(path)));
            }
        }
        let mut files = Vec::new();
        for (wanted, moves) in [(moves, true), (copies, false)] {
            if !wanted.is_empty() {
                let (brought, problem) = self.bring_left(wanted, moves, &origins, let_go);
                files.extend(brought);
                words.splice(0..0, problem);
            }
        }
        for (aside, to) in asides {
            // The user had agreed to lose it, but not to this.
            let is_folder = entry(aside).is_ok_and(|entry| entry.folder);
            match copy::settle(aside, to, true, is_folder) {
                Ok((to, _)) => files.extend(entry(&to).ok().map(|entry| super::Brought { from: None, to, entry })),
                Err(_) => words.push(format!("{} was to be deleted, and is still there", shown(aside))),
            }
        }
        // Only what is the only one there is has to be offered again; of the rest it was said.
        let still = there
            .into_iter()
            .filter(|note| matches!(note, Note::Moved { .. } | Note::Aside { .. }) && note.stands() == Stands::There);
        let still: Vec<Note> = still.chain(others).cloned().collect();
        if keep(&folder, &still).is_ok() {
            for Left { path, file, .. } in left {
                drop(file);
                let _ = fs::remove_file(path);
            }
        }
        if self.again.is_some() {
            self.again = Some(Job::Finish);
        }
        Told::Brought { files, problem: words.into_iter().next() }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, brought, changer, never};
    use super::*;

    fn put(path: &Path, what: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, what).unwrap();
    }

    /// A job that was cut off once it had written these down.
    fn cut_off(folder: &Folder, notes: &[Note]) -> Changer<'static> {
        keep(&folder.at("diary"), notes).unwrap();
        Changer { diary: Diary::at(folder.at("diary")), ..changer() }
    }

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn what_was_moved_beside_its_place_gets_it_and_goes_back_to_where_it_was() {
        for (is, there) in [("still there", "old"), ("in the bin already", ""), ("something else by now", "other")] {
            let folder = Folder::new("cut-moved");
            let (from, to, waiting) = (folder.at("from").join("a.txt"), folder.at("a.txt"), folder.at("a.txt.copying"));
            fs::create_dir_all(folder.at("from")).unwrap();
            put(&to, "old");
            put(&waiting, "new");
            let (id, old) = (change::id(&waiting).unwrap(), change::id(&to).unwrap());
            if there != "old" {
                // Beside the first, so that it cannot get its number.
                put(&folder.at("other"), there);
                fs::remove_file(&to).unwrap();
                if there.is_empty() {
                    fs::remove_file(folder.at("other"))
                } else {
                    fs::rename(folder.at("other"), &to)
                }
                .unwrap();
            }
            let note = Note::Moved { waiting: waiting.clone(), from: from.clone(), to: to.clone(), id, old };
            let mut all = cut_off(&folder, &[note]);
            assert_eq!(count(&folder.at("diary")), 1, "{is}");
            let (files, problem) = brought(all.run(Job::Finish, &never));
            assert_eq!((files.len(), problem), (1, None), "{is}");
            let kept = there == "other";
            assert_eq!(read(&if kept { folder.at("a (2).txt") } else { to.clone() }), "new", "{is}");
            assert!(!waiting.exists() && (!kept || read(&to) == "other"), "{is}");
            assert_eq!(count(&folder.at("diary")), 0);
            all.run(Job::Undo, &never);
            assert_eq!((read(&from).as_str(), read(&to).as_str()), ("new", there), "undone: {is}");
        }
    }

    #[test]
    fn half_a_copy_goes_into_the_bin_and_is_made_again_but_not_without_its_original() {
        for moves in [false, true] {
            let folder = Folder::new("cut-copied");
            let (from, to, waiting) = (folder.at("from").join("a.txt"), folder.at("a.txt"), folder.at("a.txt.copying"));
            put(&from, "all of it");
            put(&waiting, "all");
            let note = |from: &Path| Note::Copied {
                waiting: waiting.clone(),
                from: from.into(),
                to: to.clone(),
                old: None,
                free: false,
                moves,
            };
            let mut all = cut_off(&folder, &[note(&from)]);
            assert_eq!(brought(all.run(Job::Finish, &never)), (vec![(moves, "a.txt".into())], None));
            assert_eq!((read(&to).as_str(), waiting.exists(), from.exists()), ("all of it", false, !moves));

            put(&waiting, "all");
            let mut all = cut_off(&folder, &[note(&folder.at("gone"))]);
            let (_, problem) = brought(all.run(Job::Finish, &never));
            assert!(problem.unwrap().contains("its original is gone") && read(&waiting) == "all");
            assert_eq!(count(&folder.at("diary")), 0, "it was said, and is not offered for ever");
        }
    }

    #[test]
    fn what_was_to_be_deleted_for_good_stays_and_archives_that_were_begun_go() {
        let folder = Folder::new("cut-aside");
        for (name, what) in [("a.txt", "new"), ("a.txt.copying", "old"), ("b.zip.copying", "half")] {
            put(&folder.at(name), what);
        }
        let aside = Note::Aside { waiting: folder.at("a.txt.copying"), to: folder.at("a.txt") };
        let mut all = cut_off(&folder, &[aside, Note::Packed { waiting: folder.at("b.zip.copying") }]);
        assert_eq!(brought(all.run(Job::Finish, &never)).1, None);
        assert_eq!(folder.names(), "a (2).txt, a.txt, diary");
        assert_eq!((read(&folder.at("a.txt")).as_str(), read(&folder.at("a (2).txt")).as_str()), ("new", "old"));
    }

    #[test]
    fn a_job_that_goes_on_is_left_alone_and_one_that_ended_leaves_nothing() {
        let folder = Folder::new("diary");
        let diary = Diary::at(folder.at("diary"));
        put(&folder.at("x.copying"), "x");
        let packed = |name: &str| Note::Packed { waiting: folder.at(name) };
        diary.note(&packed("x.copying"));
        assert_eq!((count(&folder.at("diary")), left_behind(&folder.at("diary")).len()), (0, 0), "it still goes on");
        drop(diary);
        assert_eq!(fs::read_dir(folder.at("diary")).unwrap().count(), 0);

        // The last note is half written, and one is about a drive that is not there.
        let away = Note::Packed { waiting: folder.at("not here").join("y.copying") };
        keep(&folder.at("diary"), &[packed("gone"), packed("x.copying"), away]).unwrap();
        let book = fs::read_dir(folder.at("diary")).unwrap().next().unwrap().unwrap().path();
        let mut bytes = fs::read(&book).unwrap();
        bytes.extend([2, 0, 0, 0, 9]);
        fs::write(&book, bytes).unwrap();
        assert_eq!((count(&folder.at("diary")), left_behind(&folder.at("diary"))[0].notes.len()), (1, 3));
        fs::remove_file(folder.at("x.copying")).unwrap();
        assert_eq!(count(&folder.at("diary")), 0);
        assert!(book.exists(), "kept for when the drive is back");
    }
}
