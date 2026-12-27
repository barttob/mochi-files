//! Copying, cutting and pasting files from the window, and showing where they went.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use files_core::changes::Change;
use files_core::entry::Entry;
use files_services::{Brought, Files, Job};

use super::{Ask, State};

/// Files that were cut here and wait to be pasted somewhere.
#[derive(Debug, PartialEq, Eq)]
pub struct Cut {
    /// The number of the clipboard with them.
    sequence: u32,
    paths: HashSet<PathBuf>,
}

impl State {
    /// Puts what is chosen on the clipboard, to be copied or, when `cut`, moved.
    pub(super) fn clip(&mut self, cut: bool) -> Option<Ask> {
        if self.arriving || ((cut || self.is_bin()) && self.is_closed()) {
            return None;
        }
        let chosen = self.entries.iter().filter(|entry| entry.chosen);
        let paths: Vec<PathBuf> = chosen.map(|entry| self.here().join(entry.file_name())).collect();
        if paths.is_empty() {
            self.notice = Some("Nothing is chosen".into());
            return None;
        }
        Some(Ask::Clip { paths, cut })
    }

    /// These are on the clipboard now, put there from here.
    pub fn clipped(&mut self, files: Files) {
        let cut = files.cut.then(|| Cut { sequence: files.sequence, paths: files.paths.into_iter().collect() });
        self.set_cut(cut.map(Arc::new));
    }

    /// Something else is on the clipboard by now, when its number is not the one of the files cut here.
    pub fn clipboard_is(&mut self, sequence: impl FnOnce() -> u32) {
        if self.cut.as_ref().is_some_and(|cut| cut.sequence != sequence()) {
            self.set_cut(None);
        }
    }

    fn set_cut(&mut self, cut: Option<Arc<Cut>>) {
        self.each(|state| {
            state.neighbours_mut().for_each(|near| near.cut.clone_from(&cut));
            state.cut.clone_from(&cut);
        });
        self.tabs.waiting().for_each(|state| state.cut.clone_from(&cut));
    }

    /// Whether `entry` is shown fainter than others: hidden files, and those that are cut and about to go.
    pub fn is_faint(&self, entry: &Entry) -> bool {
        let cut = |cut: &Arc<Cut>| cut.paths.contains(&self.here().join(entry.file_name()));
        entry.hidden || self.cut.as_ref().is_some_and(cut)
    }

    /// `files` are what was on the clipboard when it was to be pasted into the folder `into`.
    pub fn pasted(&mut self, into: PathBuf, files: Option<Files>) {
        match files {
            Some(Files { paths, cut, sequence }) if !paths.is_empty() => {
                self.ask_for(if cut {
                    Job::Move { paths, into, cut: Some(sequence) }
                } else {
                    Job::Copy { paths, into }
                });
            }
            _ => self.notice = Some("There are no files to paste".into()),
        }
    }

    /// These were copied or moved. Those here are chosen now.
    pub(super) fn brought(&mut self, files: Vec<Brought>) -> Option<Ask> {
        let from: Vec<PathBuf> = files.iter().filter_map(|file| file.from.clone()).collect();
        let gone = |path: &Path| Some(Change::Gone(path.file_name()?.to_os_string()));
        self.each(|state| state.found_elsewhere(&files));
        self.show_changes_in(&from, gone, |state| state.query().is_none());
        let folders = files.iter().filter(|file| file.entry.folder);
        let mut folders: Vec<_> = folders.filter_map(|file| Some((file.from.clone()?, file.to.clone()))).collect();
        // Of two that are in one another the inner one says where the rest of it is.
        folders.sort_by_key(|(from, _)| std::cmp::Reverse(from.components().count()));
        let seen = !folders.is_empty() && self.moved(&folders);
        let mut renamed: Vec<(PathBuf, PathBuf)> = Vec::new();
        for file in &files {
            renamed
                .extend(file.from.clone().filter(|from| from.parent() == file.to.parent()).zip(Some(file.to.clone())));
        }
        self.restored(files.into_iter().map(|file| (file.to, file.entry)).collect());
        self.each(|state| {
            state.neighbours_mut().for_each(|near| near.is_ahead(&renamed));
            state.is_ahead(&renamed);
        });
        seen.then(|| self.refresh_all())
    }

    /// These are called like the second already, as far as they are here, and the watch has yet to tell of it.
    fn is_ahead(&mut self, renamed: &[(PathBuf, PathBuf)]) {
        if self.query().is_some() {
            // No watch tells of what a search has found.
            return;
        }
        for (from, to) in renamed {
            if let (Some(from), Some(name)) = (from.file_name(), to.file_name())
                && to.parent() == Some(self.here())
                && !self.arriving
            {
                self.ahead.insert(name.into(), from.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Area, Target, vk};
    use files_services::Told;
    use mochi_ui::edit::Modifiers;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn entry(name: &str) -> Entry {
        Entry::new(name.into(), !name.contains('.'), 0, 0, false)
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.listed(Ok(["a", "b", "c.txt"].map(entry).into()));
        state
    }

    fn at(path: &str) -> PathBuf {
        Path::new(r"C:\").join(path)
    }

    fn faint(state: &State) -> Vec<&str> {
        state.entries.iter().filter(|entry| state.is_faint(entry)).map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn what_is_chosen_is_copied_or_cut() {
        let mut s = state();
        assert_eq!((s.key(vk::C, CTRL), s.notice.is_some()), (None, true));
        s.press(&Target::Row(0), 1, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        let paths = vec![at(r"work\a"), at(r"work\c.txt")];
        assert_eq!(s.key(vk::C, CTRL), Some(Ask::Clip { paths: paths.clone(), cut: false }));
        assert_eq!(s.key(vk::X, CTRL), Some(Ask::Clip { paths: paths.clone(), cut: true }));
        assert!(faint(&s).is_empty(), "until they are there");
        s.clipped(Files { paths: paths.clone(), cut: true, sequence: 7 });
        assert_eq!(faint(&s), ["a", "c.txt"]);
        s.clipboard_is(|| 7);
        assert_eq!(faint(&s).len(), 2);
        s.go(at("else"));
        s.listed(Ok(vec![entry("a")]));
        assert!(faint(&s).is_empty(), "one elsewhere with the same name");
        s.go(at("work"));
        s.listed(Ok(vec![entry("a")]));
        s.clipboard_is(|| 8);
        assert!(faint(&s).is_empty(), "something else was copied");
        s.clipped(Files { paths: paths.clone(), cut: true, sequence: 9 });
        s.clipped(Files { paths, cut: false, sequence: 10 });
        assert!(faint(&s).is_empty());
        s.area = Area::Places;
        assert_eq!(s.key(vk::V, CTRL), Some(Ask::Paste(at("work"))), "into the folder shown, wherever the keyboard is");
    }

    #[test]
    fn pasting_copies_or_moves_and_chooses_what_came() {
        let mut s = state();
        let paths = vec![at(r"else\n.txt"), at(r"else\a")];
        s.pasted(at("work"), Some(Files { paths: paths.clone(), cut: false, sequence: 1 }));
        s.pasted(at("work"), Some(Files { paths: paths.clone(), cut: true, sequence: 2 }));
        let copy = Job::Copy { paths: paths.clone(), into: at("work") };
        assert_eq!(s.jobs(), [copy, Job::Move { paths: paths.clone(), into: at("work"), cut: Some(2) }]);
        for none in [None, Some(Files { paths: vec![], cut: false, sequence: 1 })] {
            s.notice = None;
            s.pasted(at("work"), none);
            assert!(s.jobs().is_empty() && s.notice.is_some());
        }
        let came = |from: Option<&str>, to: &str| {
            let to = at(to);
            let entry = entry(to.file_name().unwrap().to_str().unwrap());
            Brought { from: from.map(at), to, entry }
        };
        let files = vec![came(None, r"work\n.txt"), came(None, r"work\a (2)")];
        s.told(Told::Brought { files, problem: None });
        let chosen: Vec<_> = s.entries.iter().filter(|e| e.chosen).map(|e| e.name.as_str()).collect();
        assert_eq!((chosen, s.entries.len()), (vec!["a (2)", "n.txt"], 5));
        s.told(Told::Brought { files: vec![came(Some(r"work\c.txt"), r"else\c.txt")], problem: None });
        assert_eq!(s.entries.len(), 4);
    }

    #[test]
    fn whatever_shows_a_moved_folder_goes_with_it() {
        let mut s = state();
        s.press(&Target::Split, 1, NONE);
        s.go(at(r"work\a\deep"));
        s.listed(Ok(vec![]));
        assert!(s.switch());
        let files = vec![Brought { from: Some(at(r"work\a")), to: at(r"else\a"), entry: entry("a") }];
        assert_eq!(s.told(Told::Brought { files, problem: None }), Some(Ask::All));
        assert_eq!(s.other().unwrap().here(), at(r"else\a\deep"));
    }
}
