//! Changing files from the window: typing another name in place, asking for the jobs, and showing what came of them. The
//! jobs themselves are done in `files_services::change`.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::changes::Change;
use files_core::names;
use files_services::{Job, Manifest, Told};
use mochi_ui::edit::{Edit, Editor, Modifiers, To};

use super::{Area, Ask, State};

/// `name` with `chosen` bytes of it from the start selected, so that typing replaces those.
fn typed(name: &str, chosen: usize) -> Editor {
    let mut out = Editor::from(name);
    // Nothing here copies or pastes.
    let clipboard = RefCell::new(String::new());
    out.apply(Edit::Move { to: To::Start, select: false }, &clipboard);
    while out.selection().end < chosen {
        out.apply(Edit::Move { to: To::Right, select: true }, &clipboard);
    }
    out
}

/// What can be done about a notice, beside it.
#[derive(Clone, Debug, PartialEq)]
pub enum Again {
    Job(Job),
    /// Open this file.
    See(PathBuf),
    Update(Box<Manifest>),
}

impl State {
    /// The jobs asked for since the last time.
    pub fn jobs(&mut self) -> Vec<Job> {
        std::mem::take(&mut self.tabs.jobs)
    }

    /// `job` is what the last one left undone, and may go well when it is tried again.
    pub fn offer_again(&mut self, job: Option<Job>) {
        // Undoing would be about something else after the jobs that still wait.
        let last = self.tabs.going.is_empty();
        let job = job.filter(|job| last || !matches!(job.inner(), Job::Undo | Job::Redo));
        match job {
            Some(job) => self.tabs.again = self.notice.clone().zip(Some(Again::Job(job))),
            // What is offered beside another notice stays.
            None => _ = self.tabs.again.take_if(|(_, again)| matches!(again, Again::Job(_))),
        }
    }

    /// So many files wait beside their places since a copy or a move was cut off.
    pub fn cut_off(&mut self, count: usize) {
        self.tabs.unfinished = count;
        let what = if count == 1 { "1 file is".into() } else { format!("{count} files are") };
        self.notice = Some(format!("{what} not in place yet: a copy or move was cut off"));
        self.tabs.again = self.notice.clone().zip(Some(Again::Job(Job::Finish)));
    }

    /// This window ended by itself the last time, and `report` says what is known of it.
    pub fn crashed(&mut self, report: PathBuf) {
        let words = "Mochi Files ended by itself the last time. What is known of it is on this PC only";
        self.notice = Some(words.into());
        self.tabs.again = Some((words.into(), Again::See(report)));
    }

    /// There is this newer version, or none.
    pub fn newer(&mut self, new: Option<Box<Manifest>>) {
        let Some(new) = new else { return self.did("This is the newest version".into()) };
        self.did(format!("Version {} is there: {}", new.version, new.notes));
        self.tabs.again = self.notice.clone().zip(Some(Again::Update(new)));
    }

    /// Its setup program is there. Whether the window can close for it: not while files are being changed.
    pub fn may_update(&mut self, new: Box<Manifest>) -> bool {
        if self.tabs.going.is_empty() {
            return true;
        }
        self.notice = Some("Files are still being changed. Update once that is done".into());
        self.tabs.again = self.notice.clone().zip(Some(Again::Update(new)));
        false
    }

    /// Something went well that shows nowhere here.
    pub fn did(&mut self, words: String) {
        self.tabs.glad = Some(words.clone());
        self.notice = Some(words);
    }

    /// Whether the notice shown says that something went well.
    pub fn is_glad(&self) -> bool {
        self.notice.is_some() && self.notice == self.tabs.glad
    }

    /// Whether what is said to have gone wrong can be tried again.
    pub fn may_try_again(&self) -> bool {
        self.question.is_none()
            && self.tabs.again.as_ref().is_some_and(|(notice, _)| self.notice.as_ref() == Some(notice))
    }

    /// What `try_again` does, in words.
    pub fn again_words(&self) -> &'static str {
        match self.tabs.again {
            Some((_, Again::Job(Job::AsAdmin(_)))) => "Do it as administrator",
            Some((_, Again::Job(Job::Finish))) => "Put into place",
            Some((_, Again::See(_))) => "Look at the report",
            Some((_, Again::Update(_))) => "Update",
            _ => "Try again",
        }
    }

    pub(super) fn try_again(&mut self) -> Option<Ask> {
        if !self.may_try_again() {
            return None;
        }
        let (_, again) = self.tabs.again.take()?;
        self.notice = None;
        let job = match again {
            Again::Job(job) => job,
            Again::See(report) => return Some(Ask::Open(report)),
            Again::Update(new) => {
                self.did(format!("Downloading version {}…", new.version));
                return Some(Ask::Update(new));
            }
        };
        // The name typed goes with the job.
        self.renaming = None;
        match job.inner() {
            // There may be others with these names by now.
            Job::Delete { for_good: true, .. } => self.ask_about(job, "This cannot be undone."),
            _ => self.ask_for(job),
        }
        None
    }

    /// Begins to type another name for the entry under the cursor, in place, or one for all when several are chosen.
    pub(super) fn rename(&mut self) {
        if self.is_closed() {
            return;
        }
        if self.chosen.count > 1 && !self.arriving {
            return self.rename_many();
        }
        let Some(entry) = self.cursor.and_then(|cursor| self.entries.get(cursor)).filter(|_| !self.arriving) else {
            return;
        };
        let name = typed(&entry.name, names::stem(&entry.name, entry.folder));
        self.renaming = Some((entry.file_name().to_os_string(), name));
        self.reveal();
    }

    /// Asks for the name that was typed. One that cannot be is said, and given back.
    pub(super) fn end_renaming(&mut self) -> Option<(OsString, Editor)> {
        let (old, name) = self.renaming.take()?;
        let entry = &self.entries[self.position(&old)?];
        if *name == *entry.name {
            return None;
        }
        match names::check(&name) {
            Ok(new) if new == entry.name => {}
            Ok(new) => {
                let from = self.here().join(&old);
                let to = from.with_file_name(new);
                self.ask_for(Job::Rename { from, to });
            }
            Err(problem) => {
                self.notice = Some(problem);
                return Some((old, name));
            }
        }
        None
    }

    /// The row whose name is being typed, with the field.
    pub fn renaming(&self) -> Option<(usize, &Editor)> {
        let (old, name) = self.renaming.as_ref()?;
        Some((self.position(old)?, name))
    }

    /// Something came of a job.
    pub fn told(&mut self, told: Told) -> Option<Ask> {
        match told {
            Told::Stopped => None,
            Told::Brought { files, problem } => {
                if std::mem::take(&mut self.tabs.finished) && problem.is_none() {
                    // They may be in folders that nobody sees now.
                    let what = if files.len() == 1 { "1 file is".into() } else { format!("{} files are", files.len()) };
                    self.did(format!("{what} in place now. What had not begun to move is still where it was"));
                }
                self.notice = problem.or(self.notice.take());
                self.brought(files)
            }
            Told::Deleted { gone, no_bin, back, problem } => {
                self.notice = problem.or(self.notice.take());
                self.deleted(&gone, no_bin);
                if !back.is_empty() {
                    self.restored(back);
                }
                None
            }
            Told::Restored { back, problem } => {
                self.notice = problem.or(self.notice.take());
                self.say_back(&back.iter().map(|(path, _)| path.clone()).collect::<Vec<_>>());
                self.restored(back);
                // Those further down are not shown again by that.
                self.query().is_some().then(|| self.refresh())
            }
            Told::Made { path, entry, fresh } => {
                self.show_change(&path, Change::Is(entry));
                // Whoever has begun to type something else is not to be interrupted.
                if self.put_on(&path) && fresh && self.field().is_none() {
                    self.rename();
                }
                None
            }
            Told::Removed(path) => {
                let name = path.file_name()?.to_os_string();
                self.show_change(&path, Change::Gone(name));
                None
            }
            Told::Renamed { from, to, entry } => {
                let (name, folder) = (from.file_name()?.to_os_string(), entry.folder);
                self.show_change(&from, Change::Renamed { from: name, to: entry });
                self.put_on(&to);
                (folder && self.moved(&[(from, to)])).then(|| self.refresh_all())
            }
            Told::Refused { job, problem } => {
                self.notice = Some(problem);
                if let Job::Rename { from, to } = job
                    && self.field().is_none()
                    && self.put_on(&from)
                {
                    // The name typed is there again, to be changed a little.
                    let new = to.file_name()?.to_string_lossy().into_owned();
                    let folder = self.entries[self.cursor?].folder;
                    self.renaming = Some((self.name_of(&from)?, typed(&new, names::stem(&new, folder))));
                }
                None
            }
        }
    }

    /// Shows the change of `path` wherever its folder is in sight, before the watch tells of it.
    fn show_change(&mut self, path: &Path, change: Change) {
        let mut change = Some(change);
        self.show_changes(&[path.to_path_buf()], |_| change.take());
    }

    /// Chooses the entry with this path and nothing else, when its folder is the one in use.
    fn put_on(&mut self, path: &Path) -> bool {
        if self.is_about_chosen() {
            return false;
        }
        let Some(index) = self.name_of(path).and_then(|name| self.position(&name)) else { return false };
        self.area = Area::List;
        self.choose(index, Modifiers::default());
        self.reveal();
        true
    }

    /// Whether something shown is about what is chosen, or that is about to go: nothing else must be chosen meanwhile.
    pub(super) fn is_about_chosen(&self) -> bool {
        self.arriving || self.actions().is_some() || self.many.is_some()
    }

    /// Each first folder is called like the second now, all at the same time: whatever leads there goes with it, in all
    /// tabs. Whether a folder in sight is in one of them.
    pub(super) fn moved(&mut self, pairs: &[(PathBuf, PathBuf)]) -> bool {
        let now = |path: &Path| pairs.iter().find_map(|(from, to)| names::rebase(path, from, to));
        let seen = self.other().is_some_and(|other| now(other.here()).is_some()) || now(self.here()).is_some();
        self.views.rebase(&now);
        self.favourites_moved(&now);
        self.each_folder(&now);
        for state in self.tabs.waiting() {
            state.each_folder(&now);
        }
        seen
    }

    fn each_folder(&mut self, now: &dyn Fn(&Path) -> Option<PathBuf>) {
        self.each(|state| {
            let lead = |state: &mut State| {
                state.history.rebase(now);
                if let Some(path) = now(&state.of) {
                    state.of = path;
                }
            };
            state.neighbours_mut().for_each(lead);
            lead(state);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::Action;
    use crate::logic::{Target, vk};
    use files_core::entry::Entry;
    use files_core::favourites::{Favourite, Favourites};
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };

    fn entry(name: &str) -> Entry {
        Entry::new(name.into(), !name.contains('.'), 0, 0, false)
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.widen(850.0);
        state.listed(Ok(["a", "b", "c.tar.gz", "d.txt"].map(entry).into()));
        state
    }

    fn write(s: &mut State, text: &str) {
        text.chars().for_each(|ch| _ = s.type_char(ch, Instant::now()));
    }

    fn rename(from: &str, to: &str) -> Job {
        Job::Rename { from: Path::new(r"C:\work").join(from), to: Path::new(r"C:\work").join(to) }
    }

    fn renamed(from: &str, to: &str) -> Told {
        let Job::Rename { from, to } = rename(from, to) else { unreachable!() };
        let entry = entry(to.file_name().unwrap().to_str().unwrap());
        Told::Renamed { from, to, entry }
    }

    #[test]
    fn undo_is_offered_while_there_is_something_to_undo() {
        let mut s = state();
        let offered = |s: &State| [Action::Undo, Action::Redo].map(|action| s.can(action));
        assert_eq!(offered(&s), [false, false]);
        s.ask_for(rename("a", "x"));
        s.jobs();
        assert_eq!(offered(&s), [true, true], "by the time it is over");
        s.numbered(1);
        s.over(1);
        s.tabs.steps = (true, false);
        assert_eq!(offered(&s), [true, false]);
        s.tabs.steps = (false, true);
        assert_eq!(offered(&s), [false, true]);
    }

    #[test]
    fn a_mistake_in_the_settings_is_said_until_it_is_gone() {
        let mut s = state();
        s.settings_wrong("line 2: invalid".into());
        s.settings_wrong("line 3: invalid".into());
        assert_eq!(s.notice.as_deref(), Some("line 3: invalid"));
        s.settings_right();
        assert_eq!(s.notice, None);
        s.settings_wrong("line 2: invalid".into());
        s.notice = Some("a is open in Word".into());
        s.settings_right();
        assert_eq!(s.notice.as_deref(), Some("a is open in Word"), "that is still so");
    }

    #[test]
    fn a_newer_version_is_installed_only_after_a_click_and_never_while_files_are_changed() {
        let new = Box::new(Manifest {
            version: "9.0".into(),
            url: String::new(),
            size: 1,
            sha256: [0; 32],
            notes: "Faster".into(),
        });
        let mut s = state();
        s.newer(Some(new.clone()));
        assert_eq!(
            (s.again_words(), s.is_glad(), s.notice.as_deref()),
            ("Update", true, Some("Version 9.0 is there: Faster"))
        );
        s.offer_again(None);
        assert!(s.may_try_again(), "a job that ends takes away its own offer only");
        assert_eq!(s.key(vk::R, CTRL), Some(Ask::Update(new.clone())));
        s.ask_for(rename("a", "x"));
        assert!(!s.may_update(new.clone()));
        assert_eq!(s.key(vk::R, CTRL), Some(Ask::Update(new.clone())));
        s.jobs();
        s.numbered(1);
        s.over(1);
        assert!(s.may_update(new));
        s.crashed("report.txt".into());
        assert_eq!(s.press(&Target::Again, 1, NONE), Some(Ask::Open("report.txt".into())));
    }

    #[test]
    fn what_was_cut_off_is_finished_from_the_notice_or_the_list_of_actions() {
        let mut s = state();
        assert!(!s.can(Action::Finish));
        s.cut_off(2);
        assert!(
            s.may_try_again() && s.again_words() == "Put into place" && s.notice.as_ref().unwrap().contains("2 files")
        );
        s.press(&Target::Row(0), 1, NONE);
        assert!(!s.may_try_again() && s.can(Action::Finish), "it is not lost with the notice");
        s.act(Action::Finish);
        assert_eq!((s.jobs(), s.can(Action::Finish)), (vec![Job::Finish], false));
        s.numbered(1);
        s.over(1);
        let file = files_services::Brought { from: None, to: r"D:\elsewhere\x.txt".into(), entry: entry("x.txt") };
        s.told(Told::Brought { files: vec![file], problem: None });
        assert!(s.is_glad() && s.notice.as_ref().unwrap().starts_with("1 file is in place now"));
    }

    #[test]
    fn what_did_not_go_can_be_tried_again_as_long_as_it_is_said() {
        let path = PathBuf::from(r"C:\work\d.txt");
        let failed = |s: &mut State, for_good| {
            let job = Job::Delete { paths: vec![path.clone()], for_good };
            s.ask_for(job.clone());
            s.jobs();
            s.numbered(1);
            s.over(1);
            let problem = Some("d.txt is open in Word".into());
            s.told(Told::Deleted { gone: vec![], no_bin: vec![], back: vec![], problem });
            s.offer_again(Some(job.clone()));
            job
        };
        let mut s = state();
        let job = failed(&mut s, false);
        assert!(s.may_try_again());
        s.key(vk::R, CTRL);
        assert_eq!((s.jobs(), s.notice.is_none(), s.may_try_again()), (vec![job], true, false));
        s.numbered(1);
        s.over(1);

        failed(&mut s, false);
        s.key(vk::DOWN, NONE);
        s.notice = Some("something else".into());
        s.key(vk::R, CTRL);
        assert!(s.jobs().is_empty(), "nobody knows by now what that would do");

        let job = failed(&mut s, true);
        s.press(&Target::Again, 1, NONE);
        assert!(s.jobs().is_empty() && s.question.is_some(), "for good only after another yes");
        s.key(vk::RIGHT, NONE);
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [job]);

        let admin = |job| Job::AsAdmin(Box::new(job));
        s.over(1);
        s.numbered(1);
        s.over(1);
        for for_good in [false, true] {
            let job = failed(&mut s, for_good);
            s.offer_again(Some(admin(job.clone())));
            assert_eq!(s.again_words(), "Do it as administrator");
            s.key(vk::R, CTRL);
            if for_good {
                assert!(s.jobs().is_empty(), "asked first here, then by Windows");
                s.key(vk::RIGHT, NONE);
                s.key(vk::ENTER, NONE);
            }
            assert_eq!(s.jobs(), [admin(job)]);
            s.numbered(1);
            s.over(1);
        }
        let Job::Rename { from, to } = rename("a", "z") else { unreachable!() };
        s.told(Told::Refused { job: rename("a", "z"), problem: "no right".into() });
        s.offer_again(Some(admin(Job::Rename { from, to })));
        assert!(s.renaming().is_some());
        s.key(vk::R, CTRL);
        assert!(s.renaming().is_none() && s.jobs() == [admin(rename("a", "z"))]);
        s.numbered(1);
        s.over(1);

        s.ask_for(Job::NewFolder(r"C:\work".into()));
        s.notice = Some("not undone".into());
        s.offer_again(Some(Job::Undo));
        assert!(!s.may_try_again(), "it would be about the job that is still to come");
    }

    fn on(s: &State) -> &str {
        s.cursor.map_or("", |cursor| &s.entries[cursor].name)
    }

    #[test]
    fn typing_replaces_the_name_and_not_the_extension() {
        let mut s = state();
        assert!(s.key(vk::F2, NONE).is_none() && s.renaming().is_none(), "nothing is under the cursor");
        s.press(&Target::Row(2), 1, NONE);
        s.key(vk::F2, NONE);
        write(&mut s, "zażółć 🍡");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [rename("c.tar.gz", "zażółć 🍡.gz")]);
        assert!(s.jobs().is_empty() && s.renaming().is_none());
        assert_eq!(on(&s), "c.tar.gz", "until it is so");
        s.told(renamed("c.tar.gz", "zażółć 🍡.gz"));
        assert_eq!((on(&s), s.entries.len()), ("zażółć 🍡.gz", 4));
        // The watch tells the same once more.
        s.changed(vec![Change::Renamed { from: "c.tar.gz".into(), to: entry("zażółć 🍡.gz") }]);
        assert_eq!((on(&s), s.entries.len(), s.chosen.count), ("zażółć 🍡.gz", 4, 1));
    }

    #[test]
    fn nothing_is_asked_for_without_a_new_name() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        for end in [vk::ENTER, vk::ESCAPE] {
            s.key(vk::F2, NONE);
            if end == vk::ESCAPE {
                write(&mut s, "x");
            }
            s.key(end, NONE);
            assert!(s.renaming().is_none() && s.jobs().is_empty());
        }
        s.key(vk::F2, NONE);
        write(&mut s, "a?");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.notice.as_deref(), Some("A name cannot have ? in it"));
        assert!(s.renaming().is_some_and(|(_, name)| *name == "a?"), "to be put right");
        s.press(&Target::Space, 1, NONE);
        assert!(s.renaming().is_none() && s.jobs().is_empty() && s.notice.is_some(), "given up, and it says why");
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::F2, NONE);
        write(&mut s, "aa");
        s.press(&Target::Row(1), 1, NONE);
        assert_eq!((s.jobs(), on(&s)), (vec![rename("a", "aa")], "b"), "a click elsewhere takes it");
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::F2, NONE);
        s.changed(vec![Change::Gone("a".into())]);
        assert!(s.field().is_none(), "it is gone");
    }

    #[test]
    fn a_name_that_is_taken_can_be_changed_a_little() {
        let mut s = state();
        s.press(&Target::Row(3), 1, NONE);
        let refused = |job| Told::Refused { job, problem: "b.txt is here already".into() };
        s.told(refused(rename("d.txt", "b.txt")));
        assert_eq!(s.notice.as_deref(), Some("b.txt is here already"));
        assert!(s.renaming().is_some_and(|(at, name)| at == 3 && *name == "b.txt"));
        write(&mut s, "b2");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [rename("d.txt", "b2.txt")]);
        s.go(r"C:\else".into());
        s.listed(Ok(vec![entry("d.txt")]));
        s.told(refused(rename("d.txt", "b.txt")));
        assert!(s.notice.is_some() && s.renaming().is_none(), "that was in another folder");
    }

    #[test]
    fn a_new_folder_is_named_at_once_unless_something_else_is_typed() {
        let mut s = state();
        s.key(vk::N, BOTH);
        s.key(vk::F, BOTH);
        assert_eq!(s.jobs(), [Job::NewFolder(r"C:\work".into()), Job::NewFile(r"C:\work".into())]);
        let made = |fresh| Told::Made { path: r"C:\work\New folder".into(), entry: entry("New folder"), fresh };
        s.told(made(true));
        assert_eq!((on(&s), s.renaming().map(|(at, _)| at)), ("New folder", Some(2)));
        s.key(vk::ESCAPE, NONE);
        s.told(Told::Removed(r"C:\work\New folder".into()));
        assert_eq!(s.entries.len(), 4);
        s.told(made(false));
        assert!(s.renaming().is_none() && s.entries.len() == 5, "done again, with the name it has");
        s.key(vk::L, CTRL);
        s.told(made(true));
        assert!(s.renaming().is_none() && s.typing.is_some());
        s.key(vk::ESCAPE, NONE);
        s.key(vk::Z, CTRL);
        s.key(vk::Y, CTRL);
        s.key(vk::Z, BOTH);
        assert_eq!(s.jobs(), [Job::Undo, Job::Redo, Job::Redo]);
    }

    #[test]
    fn whatever_leads_into_a_renamed_folder_leads_there_still() {
        let mut s = state();
        s.set_favourites(Favourites(vec![
            Favourite::new(r"C:\work\a".into()),
            Favourite { name: "Mine".into(), path: r"C:\work\a\x".into() },
        ]));
        s.open_tab(r"C:\work\a\deep".into(), false);
        s.press(&Target::Split, 1, NONE);
        s.go(r"C:\work\a".into());
        s.go(r"C:\work\a\x".into());
        s.listed(Ok(vec![entry("in it")]));
        assert!(s.switch());
        assert_eq!(s.told(renamed("a", "new")), Some(Ask::All), "they are read again there");
        assert_eq!(s.other().unwrap().here(), Path::new(r"C:\work\new\x"));
        assert_eq!(s.shown_tabs()[0].title, "work | x");
        let kept: Vec<_> = s.favourites().0.into_iter().map(|f| (f.name, f.path)).collect();
        assert_eq!(kept, [("new".into(), r"C:\work\new".into()), ("Mine".into(), r"C:\work\new\x".into())]);
        s.switch();
        s.step(files_core::history::Step::Back);
        assert_eq!(s.here(), Path::new(r"C:\work\new"));
        s.turn_to(1);
        assert_eq!(s.here(), Path::new(r"C:\work\new\deep"));
        s.turn_to(0);
        s.go(r"C:\work".into());
        s.listed(Ok(vec![entry("b")]));
        assert_eq!(s.told(renamed("b", "bb")), None, "nothing in sight is in it");
    }
}
