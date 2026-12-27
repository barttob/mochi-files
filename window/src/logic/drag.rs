//! Dragging files: from here by their names, and over the window wherever they come from. What letting go would do is always
//! said, and nothing is dropped where that would change nothing or make no sense.

use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use files_core::{bin, names};
use files_services::Job;
use mochi_ui::edit::Modifiers;

use super::{Area, Ask, DRAG, State, Target, question};

/// How long files rest on a folder or a tab before it opens under them.
const REST: Duration = Duration::from_millis(800);

/// The name of an entry held by the pointer, which drags all that is chosen once it has moved.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lift {
    index: usize,
    from: (f32, f32),
    /// It was one of several that are chosen: those stay so for the drag, and a click means this one only once it is over.
    late: Option<Modifiers>,
}

/// What letting go does.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Goal {
    Into {
        folder: PathBuf,
        moves: bool,
    },
    /// A folder is kept in the sidebar, before the favourite with this number.
    Keep(usize),
}

/// Files over the window.
#[derive(Clone, Debug)]
pub struct Drag {
    paths: Vec<PathBuf>,
    /// Where the pointer is, DIPs.
    pub at: (f32, f32),
    /// What they would go into, as far as that is something in the window.
    pub on: Option<Target>,
    goal: Option<Goal>,
    /// What the pointer is on, and since when.
    rests: Option<(Target, Instant)>,
}

/// What another program lets be done with its files, and what the user holds.
#[derive(Clone, Copy, Debug, Default)]
pub struct Wants {
    pub ctrl: bool,
    pub shift: bool,
    pub copy: bool,
    pub moves: bool,
}

/// Files that are dragged out of here.
#[derive(Clone, Debug)]
pub(super) struct Lifted {
    paths: Vec<PathBuf>,
    /// They are one folder, which can be kept in the sidebar.
    folder: bool,
}

/// Whether `path` is `folder` or in it.
fn within(path: &Path, folder: &Path) -> bool {
    names::rebase(path, folder, folder).is_some()
}

fn same(a: &Path, b: &Path) -> bool {
    within(a, b) && within(b, a)
}

/// Whether both are on the same drive or share, by their names alone: asking would take time. When that is wrong, as with a
/// drive that is shown in a folder, a move copies first and is as safe.
fn beside(a: &Path, b: &Path) -> bool {
    let root = |path: &Path| match path.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.as_os_str().to_ascii_lowercase()),
        _ => None,
    };
    root(a).is_some() && root(a) == root(b)
}

fn name(path: &Path) -> String {
    if bin::is(path) {
        return bin::NAME.into();
    }
    path.file_name().map_or(path.as_os_str(), OsStr::new).to_string_lossy().trim_end_matches('\\').to_string()
}

impl State {
    /// The left button came down at `at` on the name of what is at `target`, before that is pressed. True when it is one of
    /// several that are chosen: then they stay so, and it is not to be pressed.
    pub fn lift_chosen(&mut self, target: &Target, at: (f32, f32), held: Modifiers) -> bool {
        let (there, inner) = if let Target::There(inner) = target { (true, &**inner) } else { (false, target) };
        let Target::Row(index) = *inner else { return false };
        let state = if there { self.other() } else { Some(&*self) };
        let Some(state) = state.filter(|state| !state.arriving) else { return false };
        let chosen = state.entries.get(index).is_some_and(|entry| entry.chosen);
        // One alone is pressed as always, which changes nothing.
        let late = held.ctrl || state.chosen.count > 1;
        if !chosen || !late || held.shift || self.tabs.taken.is_some() || (there && !self.switch()) {
            return false;
        }
        self.notice = None;
        self.end_naming();
        (self.typing, self.picking, self.menu, self.question, self.tabs.looking) = (None, None, None, None, None);
        self.area = Area::List;
        self.lift = Some(Lift { index, from: at, late: Some(held) });
        true
    }

    /// The same after it was pressed. False when it is not chosen by that.
    pub fn lift(&mut self, index: usize, at: (f32, f32)) -> bool {
        let may =
            !self.arriving && self.renaming.is_none() && self.entries.get(index).is_some_and(|entry| entry.chosen);
        if may {
            self.lift = Some(Lift { index, from: at, late: None });
        }
        may
    }

    pub fn holds_name(&self) -> bool {
        self.lift.is_some()
    }

    /// The pointer moved to `at` while it holds a name. Gives the files that are dragged from now on.
    pub fn pull(&mut self, at: (f32, f32)) -> Option<Vec<PathBuf>> {
        let from = self.lift?.from;
        if (at.0 - from.0).abs().max((at.1 - from.1).abs()) < DRAG {
            return None;
        }
        self.lift = None;
        // Out of the bin it would take the name that Windows gave it there.
        if self.is_bin() && self.is_closed() {
            return None;
        }
        let paths = self.chosen_paths();
        if paths.is_empty() {
            return None;
        }
        // One in an archive is no place to keep.
        let folder =
            !self.archived && self.chosen.count == 1 && self.entries.iter().any(|entry| entry.chosen && entry.folder);
        self.tabs.lifted = Some(Lifted { paths: paths.clone(), folder });
        Some(paths)
    }

    /// The button is up and nothing was dragged: what a click on a chosen one means.
    pub fn put_down(&mut self) {
        let Some(Lift { index, late: Some(held), .. }) = self.lift.take() else { return };
        if held.ctrl {
            self.toggle(index);
            self.cursor = Some(index);
        } else {
            self.choose(index, held);
        }
    }

    /// Files are over the window; none are given when they are those dragged from here.
    pub fn drag_enters(&mut self, paths: Vec<PathBuf>) {
        let paths = self.tabs.lifted.as_ref().map_or(paths, |lifted| lifted.paths.clone());
        self.menu = None;
        self.tabs.drag = Some(Drag { paths, at: (0.0, 0.0), on: None, goal: None, rests: None });
    }

    pub fn dragged(&self) -> Option<&Drag> {
        self.tabs.drag.as_ref()
    }

    /// The folder that something dropped on `target` goes into.
    pub(super) fn leads(&self, target: &Target) -> Option<PathBuf> {
        // Whatever is dropped on what is in the bin goes into that too.
        let here = || (self.problem.is_none() && !self.arriving && !self.archived).then(|| self.here().to_path_buf());
        match target {
            Target::There(inner) => self.other()?.leads(inner),
            Target::Near(slot, inner) => self.neighbour(*slot)?.leads(inner),
            Target::Row(index) => {
                let entry = self.entries.get(*index).filter(|_| !self.arriving)?;
                if entry.folder && !self.is_shut() { Some(self.here().join(entry.file_name())) } else { here() }
            }
            Target::Space => here(),
            Target::Crumb(path) => Some(path.clone()),
            Target::Place(index) => Some(self.places.get(*index)?.path.clone()),
            Target::Tab(index) | Target::CloseTab(index) => self.tab_folder(*index),
            Target::Pin => self.tab_folder(self.tabs.at()),
            _ => None,
        }
    }

    /// What of the window shows that something goes there: beside a folder that is the whole list.
    fn shown_for(&self, target: &Target) -> Target {
        match target {
            Target::There(inner) => {
                Target::There(Box::new(self.other().map_or(Target::Space, |other| other.shown_for(inner))))
            }
            Target::Near(slot, inner) => {
                let inner = self.neighbour(*slot).map_or(Target::Space, |near| near.shown_for(inner));
                Target::Near(*slot, Box::new(inner))
            }
            Target::Row(index) if self.is_bin() || !self.entries.get(*index).is_some_and(|entry| entry.folder) => {
                Target::Space
            }
            Target::CloseTab(index) => Target::Tab(*index),
            Target::Pin => Target::Tab(self.tabs.at()),
            target => target.clone(),
        }
    }

    /// The files are at `at` now, DIPs, on `target`, or between two favourites, before the one at `slot`. Gives whether
    /// letting go would move them, or None when it would do nothing.
    pub fn drag_over(
        &mut self,
        target: Option<&Target>,
        slot: Option<usize>,
        at: (f32, f32),
        wants: Wants,
        now: Instant,
    ) -> Option<bool> {
        let mut drag = self.tabs.drag.take()?;
        drag.at = at;
        if drag.rests.as_ref().map(|(on, _)| on) != target {
            drag.rests = target.map(|target| (target.clone(), now));
        }
        (drag.goal, drag.on) = (None, None);
        // While something is asked, nothing else is begun.
        if self.tabs.taken.is_none() && self.question.is_none() {
            let keeps = self.tabs.lifted.as_ref().is_some_and(|lifted| lifted.folder);
            if let Some(slot) = slot.filter(|_| keeps) {
                drag.goal = Some(Goal::Keep(slot));
            } else if let Some((target, folder)) = target.and_then(|target| Some((target, self.leads(target)?))) {
                drag.goal = goal(&drag.paths, folder, wants);
                drag.on = drag.goal.is_some().then(|| self.shown_for(target));
            }
        }
        let moves = match &drag.goal {
            Some(Goal::Into { moves, .. }) => Some(*moves),
            Some(Goal::Keep(_)) => Some(false),
            None => None,
        };
        self.tabs.drag = Some(drag);
        moves
    }

    /// Before which favourite a folder would be kept, were it let go of here.
    pub fn keeps_at(&self) -> Option<usize> {
        if let Some(Goal::Keep(slot)) = self.dragged()?.goal { Some(slot) } else { None }
    }

    /// What letting go would do, in words, and whether it does anything.
    pub fn drag_words(&self) -> Option<(String, bool)> {
        let drag = self.dragged()?;
        let what = question::what(&drag.paths);
        Some(match &drag.goal {
            Some(Goal::Into { folder, moves }) => {
                (format!("{} {what} to {}", if *moves { "Move" } else { "Copy" }, name(folder)), true)
            }
            Some(Goal::Keep(_)) => (format!("Keep {what} in the sidebar"), true),
            None => (what, false),
        })
    }

    /// Opens what the files have rested on for long enough.
    pub fn drag_rests(&mut self, now: Instant) -> Option<Ask> {
        let (target, _) = self.tabs.drag.as_mut()?.rests.take_if(|(_, since)| now.duration_since(*since) >= REST)?;
        if self.tabs.taken.is_some() || self.question.is_some() {
            return None;
        }
        // Not opened again and again.
        self.rest_on(&target)
    }

    fn rest_on(&mut self, target: &Target) -> Option<Ask> {
        match target {
            Target::There(inner) => {
                self.other()?.opens(inner).then_some(())?;
                if self.switch() { self.rest_on(inner) } else { None }
            }
            Target::Tab(index) | Target::CloseTab(index) => self.turn_to(*index),
            target if self.opens(target) => {
                let folder = self.leads(target)?;
                self.go(folder)
            }
            _ => None,
        }
    }

    /// Whether `target` is a folder that opens under files that rest on it.
    fn opens(&self, target: &Target) -> bool {
        match target {
            Target::Row(index) => !self.is_shut() && self.entries.get(*index).is_some_and(|entry| entry.folder),
            Target::Near(slot, inner) => self.neighbour(*slot).is_some_and(|near| near.opens(inner)),
            Target::Crumb(_) | Target::Place(_) => true,
            _ => false,
        }
    }

    /// The files have left the window, or the drag is over.
    pub fn drag_leaves(&mut self) {
        self.tabs.drag = None;
    }

    /// The drag that began here is over, wherever it went.
    pub fn drag_ends(&mut self) {
        (self.tabs.drag, self.tabs.lifted) = (None, None);
    }

    /// They were let go of. Gives what `drag_over` said.
    pub fn dropped(&mut self) -> Option<bool> {
        let Drag { paths, goal, .. } = self.tabs.drag.take()?;
        self.notice = None;
        match goal? {
            Goal::Keep(slot) => {
                self.add_favourite(paths.into_iter().next()?, slot);
                Some(false)
            }
            Goal::Into { folder, moves } if bin::is(&folder) => {
                self.end_naming();
                if self.finds_same() && self.chosen_paths() == paths {
                    // The last of each only after a question.
                    self.delete(false);
                } else {
                    self.ask_for(Job::Delete { paths, for_good: false });
                }
                Some(moves)
            }
            Goal::Into { folder: into, moves } => {
                self.end_naming();
                self.ask_for(if moves { Job::Move { paths, into, cut: None } } else { Job::Copy { paths, into } });
                Some(moves)
            }
        }
    }
}

/// What letting go of `paths` over `folder` would do. Within a drive they move, elsewhere they are copied, as in Explorer;
/// Shift always moves and Ctrl always copies.
fn goal(paths: &[PathBuf], folder: PathBuf, wants: Wants) -> Option<Goal> {
    if bin::is(&folder) {
        // Nothing is copied into it, and what is in it stays.
        let goes = wants.moves && !wants.ctrl && !paths.is_empty() && !paths.iter().any(|path| bin::holds(path));
        return goes.then_some(Goal::Into { folder, moves: true });
    }
    let moves = wants.shift || paths.iter().all(|path| beside(path, &folder));
    let moves = moves && !wants.ctrl;
    // The other program may allow only one of them.
    let moves = if moves { wants.moves } else { !wants.copy };
    let allowed = if moves { wants.moves } else { wants.copy };
    let into_itself = paths.iter().any(|path| within(&folder, path));
    let there = moves && paths.iter().all(|path| path.parent().is_some_and(|parent| same(parent, &folder)));
    (allowed && !paths.is_empty() && !into_itself && !there).then_some(Goal::Into { folder, moves })
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::entry::Entry;
    use files_services::{Group, Place};

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const ALL: Wants = Wants { ctrl: false, shift: false, copy: true, moves: true };

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect()
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.widen(850.0);
        let place = |name: &str, path: &str| Place { name: name.into(), path: path.into(), group: Group::Own };
        state.places = vec![place("Home", r"C:\me"), place("Other", r"D:\")];
        state.listed(Ok(entries(&["a", "b", "c.txt", "d.txt"])));
        state
    }

    fn at(path: &str) -> PathBuf {
        PathBuf::from(r"C:\").join(path)
    }

    /// Presses on the name of the row at `index` and pulls it.
    fn pull(s: &mut State, index: usize) -> Option<Vec<PathBuf>> {
        let target = Target::Row(index);
        if !s.lift_chosen(&target, (300.0, 100.0), NONE) {
            s.press(&target, 1, NONE);
            assert!(s.lift(index, (300.0, 100.0)));
        }
        assert_eq!(s.pull((301.0, 102.0)), None, "a hand that trembles drags nothing");
        let paths = s.pull((310.0, 100.0));
        s.drag_enters(Vec::new());
        paths
    }

    fn over(s: &mut State, target: Target, wants: Wants) -> Option<bool> {
        s.drag_over(Some(&target), None, (5.0, 5.0), wants, Instant::now())
    }

    fn words(s: &State) -> String {
        s.drag_words().unwrap().0
    }

    #[test]
    fn what_is_chosen_goes_along_and_a_click_still_chooses_one() {
        let mut s = state();
        s.press(&Target::Row(1), 1, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        assert!(s.lift_chosen(&Target::Row(2), (0.0, 0.0), NONE) && s.is_held());
        s.put_down();
        assert_eq!((s.chosen.count, s.cursor), (1, Some(2)), "only clicked");
        s.press(&Target::Row(1), 1, CTRL);
        assert_eq!(pull(&mut s, 2), Some(vec![at(r"work\b"), at(r"work\c.txt")]));
        assert_eq!(over(&mut s, Target::Row(0), ALL), Some(true));
        assert_eq!(words(&s), "Move 2 items to a");
        assert_eq!(s.dropped(), Some(true));
        let paths = vec![at(r"work\b"), at(r"work\c.txt")];
        assert_eq!(s.jobs(), [Job::Move { paths, into: at(r"work\a"), cut: None }]);
        s.drag_ends();
        assert!(!s.lift_chosen(&Target::Row(0), (0.0, 0.0), NONE), "not chosen: pressed as always");
        assert!(s.lift_chosen(&Target::Row(2), (0.0, 0.0), CTRL));
        s.put_down();
        assert_eq!(s.chosen.count, 1, "Ctrl and a click take it out");
    }

    #[test]
    fn within_a_drive_they_move_elsewhere_they_are_copied_and_keys_decide() {
        let mut s = state();
        pull(&mut s, 2);
        assert_eq!(over(&mut s, Target::Place(0), ALL), Some(true));
        assert_eq!(over(&mut s, Target::Place(1), ALL), Some(false));
        assert_eq!(words(&s), "Copy c.txt to D:");
        assert_eq!(over(&mut s, Target::Place(1), Wants { shift: true, ..ALL }), Some(true));
        assert_eq!(over(&mut s, Target::Place(0), Wants { ctrl: true, ..ALL }), Some(false));
        assert_eq!(over(&mut s, Target::Place(0), Wants { moves: false, ..ALL }), Some(false), "it may not");
        assert_eq!(over(&mut s, Target::Place(1), Wants { copy: false, ..ALL }), Some(true));
    }

    #[test]
    fn nothing_goes_into_itself_or_where_it_is() {
        let mut s = state();
        pull(&mut s, 0);
        assert_eq!(over(&mut s, Target::Row(0), ALL), None, "into itself");
        assert_eq!(over(&mut s, Target::Space, ALL), None, "it is there");
        assert_eq!(over(&mut s, Target::Row(3), ALL), None, "nor on a file there");
        assert_eq!(s.dropped(), None);
        assert!(s.jobs().is_empty());
        s.drag_enters(Vec::new());
        let copies = Wants { ctrl: true, ..ALL };
        assert_eq!(over(&mut s, Target::Row(3), copies), Some(false), "a second one beside it");
        assert_eq!(s.dragged().unwrap().on, Some(Target::Space));
        s.drag_ends();
        s.drag_enters(vec![at("")]);
        assert_eq!(over(&mut s, Target::Space, copies), None, "the drive into a folder on it");
    }

    #[test]
    fn a_folder_opens_under_files_that_rest_on_it() {
        let mut s = state();
        pull(&mut s, 2);
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        let rest = |s: &mut State, target: Target, ms| {
            s.drag_over(Some(&target), None, (5.0, 5.0), ALL, after(ms));
            s.drag_rests(after(ms))
        };
        assert_eq!(rest(&mut s, Target::Row(0), 0), None);
        assert_eq!(rest(&mut s, Target::Row(0), 700), None);
        assert_eq!(rest(&mut s, Target::Row(1), 900), None, "on another by now");
        assert_eq!(rest(&mut s, Target::Row(1), 1800), Some(Ask::Read));
        assert_eq!(s.here(), at(r"work\b"));
        assert_eq!(s.drag_over(Some(&Target::Space), None, (5.0, 5.0), ALL, after(1810)), None, "not read yet");
        s.listed(Ok(Vec::new()));
        assert_eq!(rest(&mut s, Target::Space, 1900), None);
        assert_eq!(rest(&mut s, Target::Space, 5000), None, "only folders and tabs open");
        assert_eq!(s.dropped(), Some(true));
        assert_eq!(s.jobs(), [Job::Move { paths: vec![at(r"work\c.txt")], into: at(r"work\b"), cut: None }]);
    }

    #[test]
    fn tabs_and_the_other_folder_take_files_and_turn_up() {
        let mut s = state();
        s.open_tab(r"D:\photos".into(), false);
        pull(&mut s, 2);
        assert_eq!(over(&mut s, Target::Tab(1), ALL), Some(false));
        assert_eq!(words(&s), "Copy c.txt to photos");
        assert_eq!(over(&mut s, Target::Tab(0), ALL), None, "it is in that one");
        let later = Instant::now() + Duration::from_secs(1);
        over(&mut s, Target::Tab(1), ALL);
        assert_eq!(s.drag_rests(later), Some(Ask::Turn));
        s.listed(Ok(Vec::new()));
        assert_eq!(over(&mut s, Target::Space, ALL), Some(false), "the files are still held");
        s.drag_ends();

        let mut s = state();
        s.press(&Target::Split, 1, NONE);
        s.go(r"D:\photos".into());
        s.listed(Ok(entries(&["old"])));
        s.press(&Target::There(Box::new(Target::Row(1))), 1, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        s.switch();
        let there = Target::There(Box::new(Target::Row(2)));
        assert!(s.lift_chosen(&there, (300.0, 100.0), NONE), "all that is chosen there");
        assert_eq!(s.pull((320.0, 100.0)).unwrap().len(), 2);
        s.drag_enters(Vec::new());
        assert_eq!(over(&mut s, Target::There(Box::new(Target::Row(0))), ALL), Some(false));
        assert_eq!(words(&s), "Copy 2 items to old");
    }

    #[test]
    fn nothing_begins_while_something_is_asked() {
        let mut s = state();
        s.press(&Target::Row(2), 1, NONE);
        s.key(super::super::vk::DELETE, Modifiers { shift: true, ..NONE });
        s.drag_enters(vec![r"D:\x.txt".into()]);
        assert_eq!(over(&mut s, Target::Space, ALL), None);
        assert_eq!(s.dropped(), None);
        assert!(s.jobs().is_empty());
    }
}
