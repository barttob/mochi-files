//! Deleting from the window: into the Recycle Bin at once, and for good only after a question that says so.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::changes::Change;
use files_core::entry::Entry;
use files_services::Job;
use mochi_ui::edit::Modifiers;

use super::{Area, State, vk};

/// Whether files are to be deleted for good, or all there are of the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// What a yes does.
    job: Job,
    /// The name of the one, or how many there are.
    pub what: String,
    /// What else there is to know.
    pub more: &'static str,
    /// The answer with the keyboard on it.
    pub line: usize,
}

impl Question {
    fn for_good(&self) -> bool {
        matches!(self.job.inner(), Job::Delete { for_good: true, .. } | Job::DeleteCopies { for_good: true, .. })
    }

    pub fn title(&self) -> &'static str {
        if self.for_good() { "Delete for good?" } else { "Delete every copy?" }
    }

    /// The first changes nothing, and is where the keyboard is at first.
    pub fn answers(&self) -> [&'static str; 2] {
        ["Keep", if self.for_good() { "Delete for good" } else { "Delete" }]
    }
}

/// The name of the one, or how many there are.
pub(super) fn what(paths: &[PathBuf]) -> String {
    match paths {
        [one] => one.file_name().unwrap_or(one.as_os_str()).to_string_lossy().into_owned(),
        all => format!("{} items", all.len()),
    }
}

impl State {
    /// Deletes what is chosen: into the bin, or `for_good` after a question.
    pub(super) fn delete(&mut self, for_good: bool) {
        // What is in the bin can only go for good.
        let for_good = for_good || self.is_bin();
        if self.archived && self.is_closed() {
            return;
        }
        if self.arriving {
            return;
        }
        let chosen = self.entries.iter().filter(|entry| entry.chosen);
        let paths: Vec<PathBuf> = chosen.map(|entry| self.here().join(entry.file_name())).collect();
        if paths.is_empty() {
            self.notice = Some("Nothing is chosen".into());
        } else if self.finds_same() {
            match self.delete_copies(for_good) {
                (job, true) if for_good => {
                    self.ask_about(job, "Every copy of some of these is chosen. This cannot be undone.")
                }
                (job, true) => self.ask_about(job, "Every copy of some of these is chosen, so none would be left."),
                (job, false) if for_good => self.ask_about(job, "This cannot be undone."),
                (job, false) => self.ask_for(job),
            }
        } else if for_good {
            self.delete_for_good(paths);
        } else {
            self.ask_for(Job::Delete { paths, for_good: false });
        }
    }

    /// Deletes these for good, once the user has said so.
    fn delete_for_good(&mut self, paths: Vec<PathBuf>) {
        self.ask_about(Job::Delete { paths, for_good: true }, "This cannot be undone.");
    }

    /// Asks whether `job` is to delete what it is about.
    pub(super) fn ask_about(&mut self, job: Job, more: &'static str) {
        let (Job::Delete { paths, .. } | Job::DeleteCopies { paths, .. }) = job.inner() else { return };
        self.end_naming();
        self.let_go();
        (self.typing, self.picking, self.menu) = (None, None, None);
        self.question = Some(Question { what: self.called(paths), job, more, line: 0 });
    }

    /// Takes the answer: only the second one deletes.
    pub(super) fn answer(&mut self, line: usize) {
        if let Some(question) = self.question.take()
            && line == 1
        {
            self.ask_for(question.job);
        }
    }

    /// A key while there is a question: nothing else hears of any.
    pub(super) fn question_key(&mut self, key: u16) -> bool {
        let Some(question) = &mut self.question else { return false };
        match key {
            vk::ESCAPE => self.question = None,
            vk::ENTER => {
                let line = question.line;
                self.answer(line);
            }
            vk::TAB | vk::LEFT | vk::RIGHT | vk::UP | vk::DOWN => question.line = 1 - question.line,
            _ => {}
        }
        true
    }

    /// These are gone. `no_bin` could not go into the bin, and are still there.
    pub(super) fn deleted(&mut self, gone: &[PathBuf], no_bin: Vec<PathBuf>) {
        self.show_changes(gone, |path| Some(Change::Gone(path.file_name()?.to_os_string())));
        if !no_bin.is_empty() {
            let job = Job::Delete { paths: no_bin, for_good: true };
            self.ask_about(job, "Windows has no Recycle Bin for this. It cannot be undone.");
        }
    }

    /// These are back: they are chosen, as far as they are in sight.
    pub(super) fn restored(&mut self, back: Vec<(PathBuf, Entry)>) {
        let paths: Vec<PathBuf> = back.iter().map(|(path, _)| path.clone()).collect();
        let mut entries = back.into_iter();
        self.show_changes(&paths, |_| entries.next().map(|(_, entry)| Change::Is(entry)));
        let here: HashSet<OsString> = paths.iter().filter_map(|path| self.name_of(path)).collect();
        let back = self.entries.iter().enumerate().filter(|(_, entry)| here.contains(entry.file_name()));
        let here: Vec<usize> = back.map(|(index, _)| index).collect();
        if let (Some(&first), false) = (here.first(), self.is_about_chosen()) {
            self.area = Area::List;
            self.choose(first, Modifiers::default());
            here.into_iter().for_each(|index| self.entries[index].chosen = true);
            self.tally();
            self.reveal();
        }
    }

    /// Shows a change for each of `paths` wherever its folder is in sight, before the watch tells of it.
    pub(super) fn show_changes(&mut self, paths: &[PathBuf], change: impl FnMut(&Path) -> Option<Change>) {
        self.show_changes_in(paths, change, |_| true);
    }

    /// The same only in the lists that `shows` says.
    pub(super) fn show_changes_in(
        &mut self,
        paths: &[PathBuf],
        mut change: impl FnMut(&Path) -> Option<Change>,
        shows: impl Fn(&Self) -> bool,
    ) {
        // Those in one folder together, since each time the whole list is gone through.
        let mut folders: Vec<(&Path, Vec<Change>)> = Vec::new();
        for path in paths {
            let (Some(folder), Some(change)) = (path.parent(), change(path)) else { continue };
            match folders.last_mut().filter(|(last, _)| *last == folder) {
                Some((_, changes)) => changes.push(change),
                None => folders.push((folder, vec![change])),
            }
        }
        self.each(|state| {
            for (folder, changes) in &folders {
                let near = state.neighbours_mut().filter(|near| near.here() == *folder && !near.arriving);
                near.for_each(|near| near.changed(changes.clone()));
                let here =
                    if state.arriving || !shows(state) { Vec::new() } else { state.changes_here(folder, changes) };
                if !here.is_empty() {
                    state.changed(here);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Ask, Target};
    use files_services::Told;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

    fn entry(name: &str) -> Entry {
        Entry::new(name.into(), !name.contains('.'), 0, 0, false)
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.listed(Ok(["a", "b", "c.txt", "d.txt"].map(entry).into()));
        state
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|name| Path::new(r"C:\work").join(name)).collect()
    }

    fn delete(names: &[&str], for_good: bool) -> Job {
        Job::Delete { paths: paths(names), for_good }
    }

    fn told(gone: &[&str], no_bin: &[&str]) -> Told {
        Told::Deleted { gone: paths(gone), no_bin: paths(no_bin), back: vec![], problem: None }
    }

    #[test]
    fn what_is_chosen_goes_into_the_bin_and_comes_back_chosen() {
        let mut s = state();
        s.key(vk::DELETE, NONE);
        assert!(s.jobs().is_empty() && s.notice.is_some());
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        s.key(vk::DELETE, NONE);
        assert_eq!(s.jobs(), [delete(&["b", "c.txt"], false)]);
        assert_eq!(s.entries.len(), 4, "until it is so");
        s.told(told(&["b", "c.txt"], &[]));
        assert_eq!((s.entries.len(), s.cursor, s.chosen.count), (2, Some(1), 0));
        s.key(vk::DELETE, NONE);
        assert!(s.jobs().is_empty(), "held down, it does not go on with what took their place");
        let back = |name: &str| (Path::new(r"C:\work").join(name), entry(name));
        s.told(Told::Restored { back: vec![back("c.txt"), back("b")], problem: None });
        assert_eq!((s.entries.len(), s.cursor, s.chosen.count), (4, Some(1), 2));
    }

    #[test]
    fn nothing_is_deleted_for_good_but_by_the_second_answer() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        let ask = |s: &mut State| {
            s.key(vk::DELETE, SHIFT);
            let question = s.question.clone().unwrap();
            assert_eq!((question.what.as_str(), question.line), ("a", 0));
        };
        for keys in [&[vk::ENTER][..], &[vk::ESCAPE], &[vk::TAB, vk::LEFT, vk::ENTER], &[vk::DELETE, vk::ENTER]] {
            ask(&mut s);
            keys.iter().for_each(|key| _ = s.key(*key, NONE));
            assert!(s.jobs().is_empty() && s.question.is_none(), "{keys:?}");
        }
        for end in [Target::Space, Target::Row(1), Target::Answer(0)] {
            s.press(&Target::Row(0), 1, NONE);
            ask(&mut s);
            s.press(&end, 1, NONE);
            assert!(s.jobs().is_empty() && s.question.is_none(), "{end:?}");
        }
        s.press(&Target::Row(0), 1, NONE);
        ask(&mut s);
        s.type_char(' ', Instant::now());
        assert!(s.question.is_none() && s.jobs().is_empty() && s.chosen.count == 1, "space takes the answer it is on");
        ask(&mut s);
        assert_eq!((s.key(vk::T, CTRL), s.tabs.count()), (None::<Ask>, 1), "nothing else goes on");
        s.press(&Target::Question, 1, NONE);
        s.key(vk::RIGHT, NONE);
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [delete(&["a"], true)]);
        ask(&mut s);
        s.press(&Target::Answer(1), 1, NONE);
        assert_eq!(s.jobs(), [delete(&["a"], true)]);
    }

    #[test]
    fn without_a_bin_it_asks_about_those_that_are_left() {
        let mut s = state();
        s.key(vk::A, CTRL);
        s.key(vk::DELETE, NONE);
        s.jobs();
        s.told(told(&["a"], &["b", "c.txt"]));
        let question = s.question.clone().unwrap();
        assert_eq!((question.what.as_str(), question.more.contains("no Recycle Bin")), ("2 items", true));
        assert_eq!(s.entries.len(), 3);
        s.key(vk::RIGHT, NONE);
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [delete(&["b", "c.txt"], true)]);
    }

    #[test]
    fn delete_among_the_places_is_not_for_files() {
        let mut s = state();
        s.key(vk::A, CTRL);
        s.area = Area::Places;
        s.key(vk::DELETE, NONE);
        s.key(vk::DELETE, SHIFT);
        assert!(s.jobs().is_empty() && s.question.is_none());
    }
}
