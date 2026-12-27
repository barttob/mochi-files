//! What becomes of each file that is copied or moved, asked before anything is changed; and folders that are merged with
//! those of the same name.
//!
//! Merging is no operation of its own: everything in the folder that comes is copied or moved for itself, so all that holds
//! for one file holds here (docs/decisions/0044-merging-folders.md).

use std::collections::{HashMap, HashSet, VecDeque};
use std::ffi::{OsStr, OsString};
use std::fs;
use std::io;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};

use files_core::entry::Entry;
use files_windows::bin;
use files_windows::change::{self, exact};

use super::bring::{Answer, Clash, LetGo, Name, Replace, Wanted, nowhere, real};
use super::{Brought, Changer, Done, Job, Kept, Problem, Told, entry, problem};
use crate::{archive, read};

const HIDDEN: u32 = 0x2;
const SYSTEM: u32 = 0x4;
/// What Windows keeps for itself in folders: how they look, and small pictures.
const NOTES: [&str; 2] = ["desktop.ini", "thumbs.db"];

/// What the user wants done with everything that was chosen.
#[derive(Default)]
pub(super) struct Asked {
    pub wanted: Vec<Wanted>,
    /// Folders that go into others, with those. The ones that hold others come before these.
    pub merged: Vec<(PathBuf, PathBuf)>,
    /// Notes of Windows' in them that stay, since there is one of the kind already.
    aside: HashSet<PathBuf>,
    /// Folders that could not be looked into.
    pub problems: Vec<Problem>,
    /// How many files and folders it is about.
    pub count: usize,
}

/// One whose name is taken.
struct Clashing {
    /// Which of the chosen ones it is, or is in.
    top: usize,
    from: PathBuf,
    to: PathBuf,
    /// The folder it goes to, seen from the one that everything goes to.
    below: PathBuf,
    comes: Entry,
    here: Entry,
}

/// A folder that is gone, since all that was in it has gone elsewhere.
#[derive(Clone, Debug)]
pub(super) struct Emptied {
    /// Where the bin has it, when it does.
    pub kept: Option<Kept>,
    /// Itself, and the folders that were in it, those that hold others first.
    pub folders: Vec<PathBuf>,
    /// The notes of Windows' that went with it.
    pub aside: Vec<PathBuf>,
}

impl Changer<'_> {
    /// Asks about all names that are taken, before anything is changed. None when the user wants none of it after all.
    pub(super) fn ask_first(&mut self, paths: &[PathBuf], into: &Path, moves: bool) -> Option<Asked> {
        let _open = paths.first().and_then(|path| archive::source(path));
        let mut out = Asked::default();
        let mut wanted: Vec<(usize, Wanted)> = Vec::new();
        let (mut folders, mut others) = (VecDeque::new(), VecDeque::new());
        let plain = if moves { Name::Only } else { Name::Free };
        for (top, from) in paths.iter().enumerate() {
            let to = into.join(from.file_name().unwrap_or_default());
            // A copy beside its original gets another name, without a word.
            let beside = real(from.parent()).is_some_and(|folder| real(to.parent()) == Some(folder));
            let clash = if beside || nowhere(from, &to, moves).is_some() { None } else { both(from, &to) };
            let below = PathBuf::new();
            match clash {
                Some((comes, here)) => {
                    let list = if merges(from, &comes, &to) { &mut folders } else { &mut others };
                    list.push_back(Clashing { top, from: from.clone(), to, below, comes, here });
                }
                None => wanted.push((top, Wanted { from: from.clone(), to, below, expected: None, name: plain })),
            }
        }
        // What is said once for all is said of folders, or of files: whoever wants files replaced may not mean whole folders.
        let mut all = [None, None];
        // Folders first, since what is in them may be asked about too.
        while let Some((clash, folder)) =
            folders.pop_front().map(|one| (one, true)).or_else(|| others.pop_front().map(|one| (one, false)))
        {
            let Clashing { top, from, to, below, comes, here } = clash;
            let inside =
                here.folder && real(Some(&from)).zip(real(Some(&to))).is_some_and(|(from, to)| from.starts_with(to));
            let id = change::id(&to).ok().filter(|_| !inside);
            let replace = if id.is_some() { Replace::ToBin } else { Replace::Never };
            let all = &mut all[usize::from(folder)];
            let answer = match all.filter(|answer| *answer != Answer::Replace || id.is_some()) {
                Some(answer) => answer,
                None => {
                    let left = if folder { folders.len() } else { others.len() };
                    let here = here.below(&below);
                    let clash = Clash { here, comes, moves, others: left, replace, merge: folder };
                    let reply = (self.ask)(clash)?;
                    *all = all.or(reply.all.then_some(reply.answer));
                    reply.answer
                }
            };
            let name = match (answer, id) {
                (Answer::KeepBoth, _) => Name::Free,
                (Answer::Replace, Some(id)) => Name::Replace(id),
                (Answer::Merge, _) if folder => {
                    self.spread(top, (from, to), plain, &mut out, &mut wanted, &mut others)?;
                    continue;
                }
                (Answer::Replace | Answer::Merge, _) => Name::Only,
                (Answer::Skip, _) => {
                    out.count += 1;
                    continue;
                }
            };
            wanted.push((top, Wanted { from, to, below, expected: None, name }));
        }
        wanted.sort_by_key(|(top, _)| *top);
        out.count += wanted.len() + out.problems.len();
        out.wanted = wanted.into_iter().map(|(_, one)| one).collect();
        Some(out)
    }

    /// Everything in the first of two folders is wanted in the second, and so on in folders that both have. None when it was
    /// stopped.
    fn spread(
        &self,
        top: usize,
        (from, to): (PathBuf, PathBuf),
        plain: Name,
        out: &mut Asked,
        wanted: &mut Vec<(usize, Wanted)>,
        taken: &mut VecDeque<Clashing>,
    ) -> Option<()> {
        let way = PathBuf::from(to.file_name().unwrap_or_default());
        let mut next = VecDeque::from([(from, to, way)]);
        while let Some((from, to, way)) = next.pop_front() {
            if (self.stopped)() {
                return None;
            }
            let names = match inside(&from) {
                Ok(names) => names,
                Err(error) => {
                    out.problems.push(problem(&from, None, error.into()));
                    continue;
                }
            };
            for name in names {
                let (from, to, below) = (from.join(&name), to.join(&name), way.clone());
                let Some((comes, here)) = both(&from, &to) else {
                    wanted.push((top, Wanted { from, to, below, expected: None, name: plain }));
                    continue;
                };
                if merges(&from, &comes, &to) {
                    next.push_back((from, to, way.join(&name)));
                } else if is_note(&from, &name) {
                    out.aside.insert(from);
                } else {
                    taken.push_back(Clashing { top, from, to, below, comes, here });
                }
            }
            out.merged.push((from, to));
        }
        Some(())
    }

    /// Puts those of `folders` into the bin in which there is nothing left but one another and `aside`. Those that hold others
    /// come first in `folders`. What came into one meanwhile is in the bin with it, and comes back with it. Gives what is
    /// gone, and what there is to say.
    pub(super) fn clear(
        &mut self,
        folders: &[PathBuf],
        aside: &HashSet<PathBuf>,
        let_go: LetGo,
    ) -> (Vec<Emptied>, Option<String>) {
        let mut groups = empty(folders, aside);
        if groups.is_empty() {
            return (groups, None);
        }
        let tops = groups.iter().map(|group| (group.folders[0].clone(), change::id(&group.folders[0]).ok()));
        // Whatever becomes of an empty folder, nobody needs more rights for it.
        let rights = self.rights;
        let (told, done) = self.recycle(tops.collect(), let_go);
        self.rights = rights;
        let Told::Deleted { gone, no_bin, problem, .. } = told else { return (Vec::new(), None) };
        let binned = if let Some(Done::Binned(all)) = done { all } else { Vec::new() };
        groups.retain_mut(|group| {
            let top = &group.folders[0];
            if no_bin.contains(top) {
                // Windows takes away only what is empty.
                let mut away: Vec<PathBuf> = group.folders.iter().rev().filter(|path| remove(path)).cloned().collect();
                away.reverse();
                group.folders = away;
                return !group.folders.is_empty();
            }
            group.kept = binned.iter().find(|kept| kept.path == *top).cloned();
            gone.contains(top)
        });
        (groups, problem.map(|words| format!("An empty folder is left. {words}")))
    }

    /// Makes folders again that `clear` has taken away. Gives those that are there now.
    pub(super) fn fill_in(&mut self, all: &[Emptied]) -> Vec<(PathBuf, Entry)> {
        let mut back = Vec::new();
        for Emptied { kept, folders, .. } in all {
            let restored = kept.as_ref().and_then(|kept| {
                let (id, _) = bin::restore(&kept.kept, &kept.path, kept.id).ok()?;
                self.became(kept.id, id);
                Some(())
            });
            if restored.is_none() {
                // One that is there again serves as well. Where none can be, what goes there says why.
                folders.iter().for_each(|path| drop(fs::create_dir(exact(path))));
            }
            back.extend(folders.first().and_then(|top| Some((top.clone(), entry(top).ok()?))));
        }
        back
    }
}

impl Asked {
    /// Takes the folders away that nothing is left in, and tells of all that were merged.
    pub(super) fn tidy(
        &self,
        changer: &mut Changer,
        moves: bool,
        let_go: LetGo,
    ) -> (Vec<Emptied>, Vec<Brought>, Option<String>) {
        let folders: Vec<PathBuf> = self.merged.iter().map(|(from, _)| from.clone()).collect();
        let (emptied, remark) = if moves { changer.clear(&folders, &self.aside, let_go) } else { (Vec::new(), None) };
        let gone: HashSet<&Path> = emptied.iter().map(|group| group.folders[0].as_path()).collect();
        let held: HashSet<&Path> = self.merged.iter().map(|(from, _)| from.as_path()).collect();
        let files = self.merged.iter().filter_map(|(from, to)| {
            let gone = gone.contains(from.as_path());
            // The others are in one of these.
            let first = !from.parent().is_some_and(|folder| held.contains(folder));
            let told = || Some(Brought { from: gone.then(|| from.clone()), to: to.clone(), entry: entry(to).ok()? });
            (gone || first).then(told).flatten()
        });
        let files = files.collect();
        (emptied, files, remark)
    }
}

impl Emptied {
    /// The same once the folders are there again: what is needed to take them away another time.
    pub(super) fn filled(all: &[Self]) -> Vec<Self> {
        all.iter().map(|one| Self { kept: None, ..one.clone() }).collect()
    }
}

/// The job that tries again what is `left`: from where to where. All that is chosen in `paths` when it goes to several folders.
pub(super) fn again(left: Vec<(PathBuf, PathBuf)>, paths: &[PathBuf], into: &Path, moves: bool) -> Job {
    let first = left.first().and_then(|(_, to)| to.parent()).unwrap_or(into).to_path_buf();
    let (paths, into) = if left.iter().all(|(_, to)| to.parent() == Some(&first)) {
        (left.into_iter().map(|(from, _)| from).collect(), first)
    } else {
        let has = |top: &&PathBuf| left.iter().any(|(from, _)| from.starts_with(top));
        (paths.iter().filter(has).cloned().collect(), into.to_path_buf())
    };
    if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } }
}

/// What there is at both paths. None when the name of the second is free.
fn both(from: &Path, to: &Path) -> Option<(Entry, Entry)> {
    let here = whatever(to).ok()?;
    let comes = archive::entry(from).unwrap_or_else(|| whatever(from)).ok()?;
    Some((comes, here))
}

/// The entry for what is at `path`, also when it is one that no list shows: its name is taken all the same.
fn whatever(path: &Path) -> io::Result<Entry> {
    let data = fs::symlink_metadata(exact(path))?;
    let name = path.file_name().unwrap_or_default().to_os_string();
    let entry = read::entry(name, data.file_attributes() & !SYSTEM, data.file_size(), data.last_write_time(), true);
    entry.ok_or_else(|| io::ErrorKind::NotFound.into())
}

/// Whether both are folders, neither a link to one, and not the same.
fn merges(from: &Path, comes: &Entry, to: &Path) -> bool {
    let is_folder = |path: &Path| fs::symlink_metadata(exact(path)).is_ok_and(|data| data.is_dir());
    let comes = comes.folder && (archive::has(from) || is_folder(from));
    comes && is_folder(to) && real(Some(to)).is_some_and(|to| real(Some(from)) != Some(to))
}

/// Whether it is one of the files that Windows makes in folders without a word, and hides from everybody.
fn is_note(path: &Path, name: &OsStr) -> bool {
    let hidden = |marks: u32| marks & (HIDDEN | SYSTEM) == HIDDEN | SYSTEM;
    NOTES.iter().any(|note| name.eq_ignore_ascii_case(note))
        && fs::symlink_metadata(exact(path)).is_ok_and(|data| hidden(data.file_attributes()))
}

/// The names of everything in a folder, shown or not.
fn inside(folder: &Path) -> io::Result<Vec<OsString>> {
    if let Some(entries) = archive::folder(folder, true) {
        return Ok(entries?.iter().map(|entry| entry.file_name().to_os_string()).collect());
    }
    fs::read_dir(exact(folder))?.map(|found| Ok(found?.file_name())).collect()
}

/// Those of `folders` with nothing in them but one another and `aside`, each with those that are in it.
fn empty(folders: &[PathBuf], aside: &HashSet<PathBuf>) -> Vec<Emptied> {
    let mut clear: HashSet<&Path> = HashSet::new();
    for folder in folders.iter().rev() {
        let nothing = |path: PathBuf| clear.contains(path.as_path()) || aside.contains(&path);
        if inside(folder).is_ok_and(|names| names.iter().all(|name| nothing(folder.join(name)))) {
            clear.insert(folder);
        }
    }
    let mut out: Vec<Emptied> = Vec::new();
    let mut group: HashMap<&Path, usize> = HashMap::new();
    for folder in folders.iter().filter(|folder| clear.contains(folder.as_path())) {
        let at = folder.parent().and_then(|above| group.get(above).copied()).unwrap_or_else(|| {
            out.push(Emptied { kept: None, folders: Vec::new(), aside: Vec::new() });
            out.len() - 1
        });
        out[at].folders.push(folder.clone());
        group.insert(folder, at);
    }
    for note in aside {
        if let Some(at) = note.parent().and_then(|above| group.get(above)) {
            out[*at].aside.push(note.clone());
        }
    }
    out
}

fn remove(folder: &Path) -> bool {
    change::id(folder).is_ok_and(|id| change::remove_empty(folder, id, true).is_ok())
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Folder, brought, changer, far, never, turn};
    use super::super::{Reply, Turn};
    use super::*;
    use files_windows::bin::Fate;
    use std::cell::RefCell;

    fn reply(answer: Answer, all: bool) -> Option<Reply> {
        Some(Reply { answer, all })
    }

    /// Merges folders, and answers `files` about all else.
    fn merge(files: Answer) -> impl Fn(Clash) -> Option<Reply> {
        move |clash| reply(if clash.merge { Answer::Merge } else { files }, false)
    }

    fn put(at: &Path, files: &[(&str, &str)]) {
        for (name, what) in files {
            let path = at.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            // A folder, when it says nothing.
            if what.is_empty() { fs::create_dir_all(path).unwrap() } else { fs::write(path, what).unwrap() }
        }
    }

    /// Everything below, folders with a backslash behind them.
    fn all(at: &Path) -> String {
        fn walk(path: &Path, base: &Path, out: &mut Vec<String>) {
            for found in fs::read_dir(path).unwrap() {
                let path = found.unwrap().path();
                let name = path.strip_prefix(base).unwrap().display().to_string();
                if path.is_dir() {
                    out.push(name + r"\");
                    walk(&path, base, out);
                } else {
                    out.push(format!("{name}={}", fs::read_to_string(&path).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(at, at, &mut out);
        out.sort();
        out.join(" ")
    }

    const NEW: [(&str, &str); 5] =
        [(r"x\a", "new"), (r"x\only new", "new"), (r"x\sub\b", "new"), (r"x\sub\empty", ""), (r"x\fresh\c", "new")];
    const OLD: [(&str, &str); 4] = [(r"x\a", "old"), (r"x\only old", "old"), (r"x\sub\b", "old"), (r"x\sub\d", "old")];

    fn two(name: &str) -> Folder {
        let folder = Folder::new(name);
        put(&folder.at("from"), &NEW);
        put(&folder.at("to"), &OLD);
        folder
    }

    fn job(folder: &Folder, moves: bool) -> Job {
        let (paths, into) = (vec![folder.at("from").join("x")], folder.at("to"));
        if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } }
    }

    fn look(folder: &Folder) -> (String, String) {
        (all(&folder.at("from")), all(&folder.at("to")))
    }

    #[test]
    fn a_merged_folder_has_what_was_in_both_and_all_of_it_is_undone() {
        let _turn = turn();
        for (kind, base) in [("near", changer()), ("far", far())] {
            for moves in [false, true] {
                let folder = two(&format!("merge-{kind}-{moves}"));
                let before = look(&folder);
                let asked = RefCell::new(Vec::new());
                let ask = |clash: Clash| {
                    assert_eq!(look(&folder), before, "nothing is changed before the last answer");
                    asked.borrow_mut().push((clash.here.file_name().to_os_string(), clash.others, clash.merge));
                    reply(if clash.merge { Answer::Merge } else { Answer::Replace }, true)
                };
                let mut changer =
                    Changer { ask: &ask, board: Default::default(), again: None, diary: Default::default(), ..base };
                let (files, problem) = brought(changer.run(job(&folder, moves), &never));
                assert_eq!(problem, None);
                assert!(files.contains(&(moves, "x".into())), "so that tabs in it go along: {files:?}");
                // Once about the folder, and once about the files in it.
                assert_eq!(asked.borrow()[..], [("x".into(), 0, true), (r"x\a".into(), 1, false)]);
                let after = look(&folder);
                let there = concat!(
                    r"x\ x\a=new x\fresh\ x\fresh\c=new x\only new=new x\only old=old ",
                    r"x\sub\ x\sub\b=new x\sub\d=old x\sub\empty\"
                );
                assert_eq!(after, (if moves { String::new() } else { before.0.clone() }, there.into()));
                for _ in 0..2 {
                    changer.run(Job::Undo, &never);
                    assert_eq!(look(&folder), before, "undone, {kind} {moves}");
                    let (_, problem) = brought(changer.run(Job::Redo, &never));
                    assert_eq!((look(&folder), problem), (after.clone(), None), "done again, {kind} {moves}");
                }
                changer.run(Job::Undo, &never);
                assert_eq!(look(&folder), before);
                assert!(matches!(changer.run(Job::Undo, &never), Told::Refused { .. }), "it was one step");
            }
        }
    }

    #[test]
    fn what_is_skipped_stays_with_its_folder_and_empty_ones_go() {
        let folder = two("merge-skip");
        put(&folder.at("from"), &[(r"x\old and empty\in\deep", "")]);
        put(&folder.at("to"), &[(r"x\old and empty\in\deep", "")]);
        let ask = |clash: Clash| {
            let skips = clash.here.file_name() == r"x\a";
            reply(
                if clash.merge {
                    Answer::Merge
                } else if skips {
                    Answer::Skip
                } else {
                    Answer::KeepBoth
                },
                false,
            )
        };
        let before = look(&folder);
        let mut changer = Changer { ask: &ask, ..changer() };
        let (files, problem) = brought(changer.run(job(&folder, true), &never));
        assert_eq!(problem, None);
        assert!(files.contains(&(false, "x".into())), "it is still there: {files:?}");
        let (from, to) = look(&folder);
        assert_eq!(from, r"x\ x\a=new");
        assert!(to.contains("a=old") && to.contains("b (2)=new") && to.contains("b=old"), "{to}");
        changer.run(Job::Undo, &never);
        assert_eq!(look(&folder), before);
    }

    #[test]
    fn a_file_that_comes_into_the_folder_meanwhile_is_kept() {
        let folder = two("merge-meanwhile");
        let ask = |clash: Clash| {
            if !clash.merge {
                put(&folder.at("from"), &[(r"x\sub\late", "late")]);
            }
            merge(Answer::Replace)(clash)
        };
        let mut changer = Changer { ask: &ask, ..changer() };
        brought(changer.run(job(&folder, true), &never));
        assert_eq!(look(&folder).0, r"x\ x\sub\ x\sub\late=late");
    }

    #[test]
    fn giving_up_at_any_question_changes_nothing() {
        for after in 0..3 {
            for moves in [false, true] {
                let folder = two("merge-given-up");
                let before = look(&folder);
                let left = RefCell::new(after);
                let ask = |clash: Clash| {
                    *left.borrow_mut() -= 1;
                    if *left.borrow() < 0 { None } else { merge(Answer::Replace)(clash) }
                };
                let mut changer = Changer { ask: &ask, ..changer() };
                assert_eq!(brought(changer.run(job(&folder, moves), &never)), (vec![], None));
                assert_eq!(look(&folder), before);
                assert!(matches!(changer.run(Job::Undo, &never), Told::Refused { .. }));
            }
        }
    }

    #[test]
    fn without_a_bin_empty_folders_go_and_are_made_again() {
        let folder = two("merge-no-bin");
        let before = look(&folder);
        let ask = merge(Answer::KeepBoth);
        let bin = |paths: &[PathBuf]| paths.iter().map(|_| Fate::NoBin).collect();
        let mut changer = Changer { ask: &ask, bin, ..changer() };
        for job in [job(&folder, true), Job::Redo] {
            let (_, problem) = brought(changer.run(job, &never));
            assert_eq!((look(&folder).0.as_str(), problem), ("", None));
            brought(changer.run(Job::Undo, &never));
            assert_eq!(look(&folder), before);
        }
    }

    #[test]
    fn a_file_and_a_folder_of_the_same_name_are_asked_about_and_a_link_is_not_looked_into() {
        let folder = Folder::new("merge-kinds");
        put(&folder.at("from"), &[(r"x\a\in", "new"), (r"x\b", "new"), (r"x\link\in", "new")]);
        put(&folder.at("to"), &[(r"x\a", "old"), (r"x\b\in", "old"), (r"elsewhere\in", "old")]);
        let link = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([folder.at("to").join(r"x\link"), folder.at("to").join("elsewhere")])
            .output();
        assert!(link.unwrap().status.success());
        let asked = RefCell::new(Vec::new());
        let ask = |clash: Clash| {
            asked.borrow_mut().push((clash.here.name.clone(), clash.merge));
            merge(Answer::Skip)(clash)
        };
        let before = look(&folder);
        brought(Changer { ask: &ask, ..changer() }.run(job(&folder, true), &never));
        asked.borrow_mut().sort();
        let names = [("a", false), ("b", false), ("link", false), ("x", true)];
        assert_eq!(asked.borrow()[..], names.map(|(name, merges)| (name.to_string(), merges)));
        assert_eq!(look(&folder), before);
        fs::remove_dir(folder.at("to").join(r"x\link")).unwrap();
    }

    #[test]
    fn how_windows_shows_a_folder_is_not_asked_about_but_a_hidden_file_is() {
        let folder = Folder::new("merge-notes");
        for (at, what) in [("from", "new"), ("to", "old")] {
            put(&folder.at(at), &[(r"x\Desktop.ini", what), (r"x\secret", what)]);
            for name in ["Desktop.ini", "secret"] {
                let marked = std::process::Command::new("attrib")
                    .args(["+h", "+s"])
                    .arg(folder.at(at).join("x").join(name))
                    .status();
                assert!(marked.unwrap().success());
            }
        }
        let before = look(&folder);
        let asked = RefCell::new(Vec::new());
        let ask = |clash: Clash| {
            asked.borrow_mut().push(clash.here.name.clone());
            merge(Answer::Replace)(clash)
        };
        let mut changer = Changer { ask: &ask, ..changer() };
        for job in [job(&folder, true), Job::Redo] {
            brought(changer.run(job, &never));
            assert_eq!(look(&folder), (String::new(), r"x\ x\Desktop.ini=old x\secret=new".into()));
            changer.run(Job::Undo, &never);
            assert_eq!(look(&folder), before);
        }
        assert_eq!(asked.borrow()[..], ["x", "secret"]);
    }

    #[test]
    fn a_folder_goes_into_the_one_of_the_same_name_that_it_is_in() {
        let folder = Folder::new("merge-out");
        put(&folder.0, &[(r"x\x\a", "in"), (r"x\x\x\b", "deep"), (r"x\c", "out")]);
        let ask = merge(Answer::Skip);
        let mut changer = Changer { ask: &ask, ..changer() };
        let paths = vec![folder.at("x").join("x")];
        let (_, problem) = brought(changer.run(Job::Move { paths, into: folder.0.clone(), cut: None }, &never));
        assert_eq!((all(&folder.0).as_str(), problem), (r"x\ x\a=in x\c=out x\x\ x\x\b=deep", None));
        changer.run(Job::Undo, &never);
        assert_eq!(all(&folder.0), r"x\ x\c=out x\x\ x\x\a=in x\x\x\ x\x\x\b=deep");
    }

    #[test]
    fn what_does_not_go_is_said_and_tried_again_where_it_belongs() {
        use std::os::windows::fs::OpenOptionsExt;
        for (kind, base) in [("near", changer()), ("far", far())] {
            let folder = two(&format!("merge-held-{kind}"));
            let ask = merge(Answer::Replace);
            let mut changer =
                Changer { ask: &ask, board: Default::default(), again: None, diary: Default::default(), ..base };
            let held = folder.at("from").join(r"x\sub\b");
            let open = fs::OpenOptions::new().read(true).share_mode(0).open(&held).unwrap();
            let (_, problem) = brought(changer.run(job(&folder, true), &never));
            assert!(problem.is_some_and(|words| words.starts_with("1 of 5 are not moved. ")), "{kind}");
            drop(open);
            assert_eq!(all(&folder.at("from")), r"x\ x\sub\ x\sub\b=new", "with the folders that it is in");
            let again = changer.again().unwrap();
            let into = folder.at("to").join(r"x\sub");
            assert_eq!(again, Job::Move { paths: vec![held], into, cut: None });
            let (_, problem) = brought(changer.run(again, &never));
            assert_eq!(problem, None);
            assert!(all(&folder.at("to")).contains(r"x\sub\b=new"));
        }
    }

    #[test]
    fn a_folder_comes_out_of_an_archive_into_one_that_is_there() {
        let folder = two("merge-archive");
        let from = folder.at("from");
        let mut changer = changer();
        changer.run(Job::Pack { paths: vec![from.join("x")], into: from.clone() }, &never);
        let ask = merge(Answer::Replace);
        let mut changer = Changer { ask: &ask, ..changer };
        let paths = vec![from.join("x.zip").join("x")];
        let (_, problem) = brought(changer.run(Job::Copy { paths, into: folder.at("to") }, &never));
        assert_eq!(problem, None);
        let there = all(&folder.at("to"));
        for part in [r"x\a=new", r"x\only old=old", r"x\sub\b=new", r"x\sub\d=old", r"x\fresh\c=new"] {
            assert!(there.contains(part), "{part}: {there}");
        }
    }

    /// Stops at every moment there is to stop: each file is whole at one end, or in the bin, and it can be undone.
    #[test]
    fn a_merge_that_is_stopped_at_any_moment_loses_nothing() {
        let _turn = turn();
        for after in 0.. {
            let folder = two("merge-stopped");
            let before = look(&folder);
            let left = RefCell::new(after);
            let stopped = || {
                *left.borrow_mut() -= 1;
                *left.borrow() < 0
            };
            let ask = merge(Answer::Replace);
            let mut all_of = Changer { ask: &ask, stopped: &stopped, ..far() };
            all_of.run(job(&folder, true), &never);
            let (from, to) = look(&folder);
            for name in [r"x\a=new", r"x\only new=new", r"x\sub\b=new", r"x\fresh\c=new"] {
                assert!(from.contains(name) || to.contains(name), "{name} is lost after {after}: {from} | {to}");
            }
            assert!(!to.contains(".copying") && to.contains(r"x\only old=old"), "after {after}: {to}");
            let done = *left.borrow() >= 0;
            let mut all_of = Changer { stopped: &|| false, ..all_of };
            all_of.run(Job::Undo, &never);
            assert_eq!(look(&folder), before, "undone after {after}");
            if done {
                assert!(after > 5, "there were moments to stop");
                return;
            }
        }
    }

    /// Two chosen files with the same name go one after the other, although several are replaced together.
    #[test]
    fn the_second_of_one_name_does_not_replace_the_first() {
        for (kind, base) in [("near", changer()), ("far", far())] {
            let folder = Folder::new(&format!("merge-twice-{kind}"));
            put(&folder.0, &[(r"one\a", "one"), (r"two\a", "two"), (r"to\a", "old")]);
            let ask = |_: Clash| reply(Answer::Replace, true);
            let large = |_: u64, _: &[&Path]| Turn::Now;
            let mut changer = Changer {
                ask: &ask,
                large: &large,
                board: Default::default(),
                again: None,
                diary: Default::default(),
                ..base
            };
            let paths = vec![folder.at("one").join("a"), folder.at("two").join("a")];
            let (files, problem) = brought(changer.run(Job::Move { paths, into: folder.at("to"), cut: None }, &never));
            assert!(files.len() == 1 && problem.is_some(), "{kind}: {files:?}");
            assert_eq!(all(&folder.0), r"one\ to\ to\a=one two\ two\a=two", "{kind}");
        }
    }

    /// How long it takes to replace many: `cargo test --release -p files-services measure_a_merge -- --ignored --nocapture`.
    #[test]
    #[ignore = "measures"]
    fn measure_a_merge() {
        let _turn = turn();
        for moves in [false, true] {
            for taken in [false, true] {
                let folder = Folder::new("merge-measured");
                for i in 0..1000 {
                    let name = format!(r"x\{}\{i}.txt", i % 10);
                    put(&folder.at("from"), &[(&name, "new")]);
                    let old = format!(r"x\{}\{}{i}.txt", i % 10, if taken { "" } else { "old " });
                    put(&folder.at("to"), &[(&old, "old")]);
                }
                let ask = merge(Answer::Replace);
                let mut changer = Changer { ask: &ask, ..changer() };
                changer.writes_down(folder.at("diary"));
                let start = std::time::Instant::now();
                let (_, problem) = brought(changer.run(job(&folder, moves), &never));
                let done = start.elapsed();
                changer.run(Job::Undo, &never);
                println!("moves {moves}, taken {taken}: {done:?}, undone in {:?}, {problem:?}", start.elapsed() - done);
            }
        }
    }
}
