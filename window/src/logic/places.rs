//! The places in the sidebar: moving them and taking them away, and adding and naming the user's favourites among them, by
//! dragging, from a small menu and with the keyboard.

use std::path::{Path, PathBuf};

use files_core::arranged::{Arranged, Kept, with_new};
use files_core::bin;
use files_core::favourites::{Favourite, Favourites, usual_name};
use files_services::{Group, Place};
use mochi_ui::edit::{Editor, Modifiers};

use super::{Action, Ask, At, DRAG, Menu, State, Target, Tool, vk};

/// A place held by the pointer, which carries it once it has moved.
#[derive(Clone, Debug)]
pub struct Carry {
    pub name: String,
    /// It stays among those.
    pub group: Group,
    path: PathBuf,
    /// Where it was taken hold of and where it is, DIPs in the window.
    from: (f32, f32),
    pub at: (f32, f32),
    pub moved: bool,
    /// Before which of its group it would go, were it let go of here.
    pub slot: Option<usize>,
}

/// What the menu is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Of {
    /// By its folder.
    Place(PathBuf),
    Tool(Tool),
}

/// What can be done with that.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Deletes what is in the Recycle Bin for good, after a question.
    Empty,
    Rename,
    Remove,
    /// Shows the places again that were taken away.
    ShowAll,
    /// Shows the actions, to drag others onto the bar.
    Others,
    /// The buttons there are at first.
    Usual,
}

impl Line {
    fn key(self) -> Option<u16> {
        match self {
            Self::Rename => Some(vk::F2),
            Self::Remove => Some(vk::DELETE),
            _ => None,
        }
    }
}

impl State {
    pub fn favourites(&self) -> Favourites {
        let own = self.places.iter().filter(|place| place.group == Group::Favourite);
        Favourites(own.map(|place| Favourite { name: place.name.clone(), path: place.path.clone() }).collect())
    }

    /// What the user has put where, to be kept.
    pub fn arranged(&self) -> Arranged {
        let (places, bar) = (self.tabs.kept.clone(), self.tool_names());
        Arranged { favourites: self.favourites(), places, bar, preview: self.tabs.aside }
    }

    pub fn set_arranged(&mut self, arranged: Arranged) {
        self.tabs.kept = arranged.places;
        self.set_aside(arranged.preview);
        self.set_tools(arranged.bar);
        self.set_favourites(arranged.favourites);
    }

    /// The user's folders and drives have been looked for. The favourites stay.
    pub fn set_places(&mut self, found: Vec<Place>) {
        self.tabs.found = found;
        self.set_favourites(self.favourites());
    }

    fn kept(&self) -> Vec<Kept> {
        let found: Vec<PathBuf> = self.tabs.found.iter().map(|place| place.path.clone()).collect();
        with_new(&self.tabs.kept, &found)
    }

    /// Puts the favourites between the user's own folders and the drives. The keyboard stays on its place.
    pub fn set_favourites(&mut self, favourites: Favourites) {
        let on = self.places.get(self.place).map(|place| place.path.clone());
        let kept = self.kept();
        let found = &self.tabs.found;
        let of = |group: Group| {
            let shown = kept.iter().filter(|(_, shown)| *shown);
            shown.filter_map(move |(path, _)| found.iter().find(|place| place.path == *path && place.group == group))
        };
        let place = |Favourite { name, path }| Place { name, path, group: Group::Favourite };
        let own = of(Group::Own).cloned().chain(favourites.0.into_iter().map(place));
        self.places = own.chain(of(Group::Drive).cloned()).collect();
        let found = self.places.iter().position(|place| Some(&place.path) == on.as_ref());
        self.place = found.unwrap_or(self.place).min(self.places.len().saturating_sub(1));
    }

    /// Everything is where it is at first. The favourites stay.
    pub(super) fn tidy(&mut self) {
        (self.tabs.kept, self.tabs.tools) = (Vec::new(), None);
        self.set_aside(None);
        self.set_favourites(self.favourites());
    }

    /// Which of its group the place at `index` is.
    fn in_group(&self, index: usize) -> Option<usize> {
        let group = self.places.get(index)?.group;
        Some(self.places[..index].iter().filter(|place| place.group == group).count())
    }

    /// Which favourite the place at `index` is.
    fn favourite(&self, index: usize) -> Option<usize> {
        self.places.get(index).filter(|place| place.group == Group::Favourite)?;
        self.in_group(index)
    }

    /// Folders have other names now, as `now` says. A favourite that was called like its folder still is.
    pub(super) fn favourites_moved(&mut self, now: &dyn Fn(&Path) -> Option<PathBuf>) {
        for place in self.places.iter_mut().filter(|place| place.group == Group::Favourite) {
            let Some(path) = now(&place.path) else { continue };
            if place.name == usual_name(&place.path) {
                place.name = usual_name(&path);
            }
            place.path = path;
        }
    }

    fn change_favourites(&mut self, change: impl FnOnce(&mut Vec<Favourite>)) {
        let mut favourites = self.favourites();
        change(&mut favourites.0);
        self.set_favourites(favourites);
    }

    /// Keeps `path` in the sidebar, before the favourite at `slot`.
    pub(super) fn add_favourite(&mut self, path: PathBuf, slot: usize) {
        if let Some(place) = self.places.iter().find(|place| place.path == path) {
            self.notice = Some(format!("{} is in the sidebar already", place.name));
        } else if path.to_str().is_none() {
            self.notice = Some("The name of this folder is not valid text, so it cannot be kept".into());
        } else {
            self.change_favourites(|all| all.insert(slot.min(all.len()), Favourite::new(path)));
        }
    }

    /// Keeps the folders that are chosen in the sidebar, or without any the one shown.
    pub(super) fn add_chosen(&mut self) {
        if self.arriving || self.is_bin() && self.is_closed() {
            return;
        }
        let chosen = self.entries.iter().filter(|entry| entry.chosen && entry.folder);
        let mut paths: Vec<PathBuf> = chosen.map(|entry| self.here().join(entry.file_name())).collect();
        if paths.is_empty() {
            paths.push(self.here().to_path_buf());
        }
        for path in paths {
            self.add_favourite(path, usize::MAX);
        }
    }

    /// Moves the place at `index` to before the one at `slot` of its group. The keyboard goes with it.
    fn move_place(&mut self, index: usize, slot: usize) {
        let Some(from) = self.in_group(index) else { return };
        (self.place, self.bring_place) = (index, true);
        if self.favourite(index).is_some() {
            let mut favourites = self.favourites();
            favourites.put(from, slot);
            return self.set_favourites(favourites);
        }
        let Place { path, group, .. } = self.places[index].clone();
        let shown: Vec<&PathBuf> =
            self.places.iter().filter(|place| place.group == group).map(|place| &place.path).collect();
        let (other, after) = match shown.get(slot) {
            Some(before) => (*before, 0),
            None => (shown[shown.len() - 1], 1),
        };
        if *other == path {
            return;
        }
        let mut kept = self.kept();
        kept.retain(|(known, _)| *known != path);
        let at = kept.iter().position(|(known, _)| known == other).map_or(kept.len(), |at| at + after);
        kept.insert(at, (path, true));
        self.tabs.kept = kept;
        self.set_favourites(self.favourites());
    }

    /// Takes the place at `index` out of the sidebar. A favourite is then forgotten; the others come back when asked for.
    fn remove_place(&mut self, index: usize) {
        if let Some(at) = self.favourite(index) {
            return self.change_favourites(|all| drop(all.remove(at)));
        }
        let Some(Place { name, path, .. }) = self.places.get(index).cloned() else { return };
        let mut kept = self.kept();
        kept.iter_mut().filter(|(known, _)| *known == path).for_each(|(_, shown)| *shown = false);
        self.tabs.kept = kept;
        self.set_favourites(self.favourites());
        let words = self.action_words(Action::Tidy);
        self.did(format!(
            "{name} is out of the sidebar. A right click on another place, or \"{words}\" on Ctrl+K, brings it back"
        ));
    }

    fn name_place(&mut self, index: usize) {
        if self.favourite(index).is_some() {
            let place = &self.places[index];
            self.naming_place = Some((place.path.clone(), Editor::selected(&place.name)));
            (self.place, self.bring_place) = (index, true);
        }
    }

    /// Takes the name that was typed; without one the favourite is called like its folder again.
    pub(super) fn end_naming_place(&mut self) {
        let Some((path, name)) = self.naming_place.take() else { return };
        let name = Some(name.trim()).filter(|name| !name.is_empty()).map_or_else(|| usual_name(&path), str::to_string);
        if let Some(place) = self.places.iter_mut().find(|p| p.group == Group::Favourite && p.path == path) {
            place.name = name;
        }
    }

    /// Whether the name of the place at `index` is being typed, with the field.
    pub fn naming_at(&self, index: usize) -> Option<&Editor> {
        let (path, name) = self.naming_place.as_ref()?;
        let place = self.places.get(index)?;
        (place.group == Group::Favourite && place.path == *path).then_some(name)
    }

    /// Opens the menu of the place at `index`.
    pub(super) fn open_menu(&mut self, index: usize) {
        if let Some(place) = self.places.get(index) {
            self.menu = Some(Menu::Lines { of: Of::Place(place.path.clone()), line: 0 });
        }
    }

    /// What the menu is about, the target that has it, and the line with the keyboard.
    pub fn menu_at(&self) -> Option<(String, Target, usize)> {
        let Some(Menu::Lines { of, line }) = &self.menu else { return None };
        Some(match of {
            Of::Place(path) => {
                let index = self.places.iter().position(|place| place.path == *path)?;
                (self.places[index].name.clone(), Target::Place(index), *line)
            }
            Of::Tool(tool) => (self.tool_words(*tool), tool.target(), *line),
        })
    }

    /// Its lines, each with its words and the key that does the same.
    pub fn menu_lines(&self) -> Vec<(Line, &'static str, &'static str)> {
        let mut out = Vec::new();
        match &self.menu {
            Some(Menu::Lines { of: Of::Place(path), .. }) => {
                if bin::is(path) {
                    out.push((Line::Empty, "Empty the Recycle Bin…", ""));
                }
                if self.places.iter().any(|place| place.group == Group::Favourite && place.path == *path) {
                    out.push((Line::Rename, "Rename in the sidebar", "F2"));
                }
                out.push((Line::Remove, "Take out of the sidebar", "Delete"));
                if self.tabs.kept.iter().any(|(_, shown)| !shown) {
                    out.push((Line::ShowAll, "Show all places again", ""));
                }
            }
            Some(Menu::Lines { of: Of::Tool(_), .. }) => {
                out.push((Line::Remove, "Take off the bar", "Delete"));
                out.push((Line::Others, "Others, to drag here…", ""));
                if self.tabs.tools.is_some() {
                    out.push((Line::Usual, "The usual buttons", ""));
                }
            }
            _ => {}
        }
        out
    }

    /// Does what this line of the menu says.
    pub(super) fn choose_line(&mut self, line: usize) -> Option<Ask> {
        let what = self.menu_lines().get(line).map(|(what, ..)| *what);
        let place =
            self.menu_at().and_then(|(_, target, _)| if let Target::Place(at) = target { Some(at) } else { None });
        let of = if let Some(Menu::Lines { of, .. }) = self.menu.take() { of } else { return None };
        match (what, of, place) {
            (Some(Line::Empty), ..) => return self.go_and_empty_bin(),
            (Some(Line::Rename), _, Some(index)) => self.name_place(index),
            (Some(Line::Remove), _, Some(index)) => self.remove_place(index),
            (Some(Line::Remove), Of::Tool(tool), _) => self.take_off(tool),
            (Some(Line::ShowAll), ..) => {
                self.tabs.kept.iter_mut().for_each(|(_, shown)| *shown = true);
                self.set_favourites(self.favourites());
            }
            (Some(Line::Others), ..) => self.show_actions(At::Middle),
            (Some(Line::Usual), ..) => self.tabs.tools = None,
            _ => {}
        }
        None
    }

    /// A key while the menu is open. False when it means what it always does.
    pub(super) fn menu_key(&mut self, key: u16, held: Modifiers) -> (bool, Option<Ask>) {
        let lines = self.menu_lines();
        let Some(Menu::Lines { line, .. }) = &mut self.menu else { return (false, None) };
        match key {
            _ if held.ctrl || held.alt => {
                self.menu = None;
                return (false, None);
            }
            vk::UP => *line = line.saturating_sub(1),
            vk::DOWN => *line = (*line + 1).min(lines.len() - 1),
            vk::ENTER => {
                let line = *line;
                return (true, self.choose_line(line));
            }
            _ => match lines.iter().position(|(what, ..)| what.key() == Some(key)) {
                Some(line) => return (true, self.choose_line(line)),
                None => self.menu = None,
            },
        }
        (true, None)
    }

    /// A key while the keyboard is among the places. False when it is not for the one there.
    pub(super) fn place_key(&mut self, key: u16, held: Modifiers) -> bool {
        let Some(at) = self.in_group(self.place) else { return false };
        match key {
            vk::F2 => self.name_place(self.place),
            vk::DELETE => self.remove_place(self.place),
            vk::MENU => self.open_menu(self.place),
            vk::UP if held.ctrl => self.move_place(self.place, at.saturating_sub(1)),
            vk::DOWN if held.ctrl => self.move_place(self.place, at + 2),
            _ => return false,
        }
        true
    }

    /// The left button came down at `at` on a place, which opens once it is up again. False for anything else.
    pub fn hold_place(&mut self, target: &Target, at: (f32, f32)) -> bool {
        let Target::Place(index) = *target else { return false };
        let Some(place) = self.places.get(index).cloned() else { return false };
        self.notice = None;
        self.end_naming();
        self.typing = None;
        self.picking = None;
        self.menu = None;
        self.question = None;
        let Place { name, path, group } = place;
        self.carry = Some(Carry { name, group, path, from: at, at, moved: false, slot: None });
        true
    }

    /// The pointer moved to `at` while it holds a place, over that for one before the one at `slot` of its group.
    /// Whether that shows.
    pub fn drag_carry(&mut self, at: (f32, f32), slot: Option<usize>) -> bool {
        let Some(carry) = &mut self.carry else { return false };
        (carry.at, carry.slot) = (at, slot);
        carry.moved |= (at.0 - carry.from.0).abs().max((at.1 - carry.from.1).abs()) >= DRAG;
        carry.moved
    }

    /// The button is up: the place goes where it was carried. Gives the place that was only clicked.
    pub fn drop_carry(&mut self) -> Option<usize> {
        let carry = self.carry.take()?;
        let index = self.places.iter().position(|p| p.group == carry.group && p.path == carry.path);
        if !carry.moved {
            return index;
        }
        if let (Some(slot), Some(index)) = (carry.slot, index) {
            self.move_place(index, slot);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::logic::{Area, Ask, Wants};
    use files_core::entry::Entry;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };

    fn found() -> Vec<Place> {
        let place = |name: &str, path: &str, group| Place { name: name.into(), path: path.into(), group };
        vec![place("Home", r"C:\me", Group::Own), place("Disk", r"C:\", Group::Drive)]
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.set_places(found());
        let entry = |name: &str| Entry::new(name.into(), !name.contains('.'), 0, 0, false);
        state.listed(Ok(["a", "b", "c", "d.txt"].map(entry).into()));
        state
    }

    fn all(state: &State) -> String {
        state.places.iter().map(|place| place.name.as_str()).collect::<Vec<_>>().join(" ")
    }

    fn carry(state: &mut State, index: usize, slot: Option<usize>) {
        state.press(&Target::Row(index), 1, NONE);
        assert!(state.lift(index, (300.0, 100.0)) && state.pull((50.0, 100.0)).is_some());
        state.drag_enters(Vec::new());
        let wants = Wants { copy: true, moves: true, ..Wants::default() };
        state.drag_over(None, slot, (50.0, 100.0), wants, Instant::now());
        assert_eq!(state.dropped(), slot.map(|_| false));
        state.drag_ends();
    }

    #[test]
    fn folders_are_dragged_into_the_sidebar_and_about_in_it() {
        let mut s = state();
        carry(&mut s, 0, Some(0));
        carry(&mut s, 1, Some(0));
        carry(&mut s, 2, Some(9));
        assert_eq!(all(&s), "Home b a c Disk");
        carry(&mut s, 0, None);
        carry(&mut s, 0, Some(0));
        assert_eq!((all(&s).as_str(), s.notice.as_deref()), ("Home b a c Disk", Some("a is in the sidebar already")));
        carry(&mut s, 0, None);
        s.press(&Target::Row(3), 1, NONE);
        assert!(s.lift(3, (300.0, 100.0)) && s.pull((50.0, 100.0)).is_some());
        s.drag_enters(Vec::new());
        let wants = Wants { copy: true, moves: true, ..Wants::default() };
        assert_eq!(s.drag_over(None, Some(0), (50.0, 100.0), wants, Instant::now()), None, "a file is no favourite");
        s.drag_ends();

        assert!(s.hold_place(&Target::Place(1), (50.0, 50.0)) && s.is_held());
        s.drag_carry((50.0, 150.0), Some(3));
        assert_eq!((s.drop_carry(), all(&s).as_str()), (None, "Home a c b Disk"));
        assert!(s.hold_place(&Target::Place(1), (50.0, 50.0)));
        s.drag_carry((900.0, 50.0), None);
        assert_eq!((s.drop_carry(), all(&s).as_str()), (None, "Home a c b Disk"), "nothing goes by accident");
        assert!(s.hold_place(&Target::Place(1), (50.0, 50.0)));
        s.drag_carry((50.0, 150.0), Some(3));
        s.key(vk::ESCAPE, NONE);
        assert!(!s.is_held() && s.drop_carry().is_none() && all(&s) == "Home a c b Disk");

        assert!(s.hold_place(&Target::Place(2), (50.0, 50.0)));
        let clicked = s.drop_carry().unwrap();
        assert_eq!(s.press(&Target::Place(clicked), 1, NONE), Some(Ask::Read));
        assert_eq!(s.here(), Path::new(r"C:\work\c"));
        assert!(!s.hold_place(&Target::Row(0), (0.0, 0.0)));
    }

    #[test]
    fn the_keyboard_adds_moves_names_and_removes() {
        let mut s = state();
        s.key(vk::D, BOTH);
        assert_eq!(all(&s), "Home work Disk", "the folder shown");
        s.key(vk::A, CTRL);
        s.key(vk::D, BOTH);
        assert_eq!(all(&s), "Home work a b c Disk", "those chosen, but no files");
        s.key(vk::TAB, NONE);
        assert_eq!((s.area, s.place), (Area::Places, 1));
        s.key(vk::DOWN, CTRL);
        s.key(vk::DOWN, CTRL);
        assert_eq!((all(&s).as_str(), s.place), ("Home a b work c Disk", 3));
        s.key(vk::UP, CTRL);
        s.key(vk::F2, NONE);
        "Mine".chars().for_each(|ch| _ = s.type_char(ch, Instant::now()));
        s.key(vk::ENTER, NONE);
        assert_eq!((all(&s).as_str(), s.here()), ("Home a Mine b c Disk", Path::new(r"C:\work")));
        s.key(vk::F2, NONE);
        s.type_char('x', Instant::now());
        s.key(vk::ESCAPE, NONE);
        assert_eq!(all(&s), "Home a Mine b c Disk");
        s.key(vk::F2, NONE);
        s.type_over("  ");
        s.key(vk::ENTER, NONE);
        assert_eq!(all(&s), "Home a work b c Disk", "called like its folder again");
        s.key(vk::DELETE, NONE);
        assert_eq!((all(&s).as_str(), s.place), ("Home a b c Disk", 2), "on what took its place");
        s.key(vk::HOME, NONE);
        s.key(vk::F2, NONE);
        assert!(s.field().is_none(), "Home has its own name");
    }

    #[test]
    fn the_menu_is_of_one_favourite_and_goes_with_whatever_else_is_done() {
        let mut s = state();
        s.key(vk::A, CTRL);
        s.key(vk::D, BOTH);
        let at = |s: &State| s.menu_at().map(|(_, target, line)| (target, line));
        s.press_right(Some(&Target::Place(2)));
        assert_eq!(at(&s), Some((Target::Place(2), 0)));
        // The drives are looked for again, and there is one more folder of the user's.
        let mut more = found();
        more.insert(1, Place { name: "Music".into(), path: r"C:\me\Music".into(), group: Group::Own });
        s.set_places(more);
        assert_eq!(at(&s), Some((Target::Place(3), 0)));
        s.key(vk::DOWN, NONE);
        s.key(vk::ENTER, NONE);
        assert_eq!((all(&s).as_str(), s.menu.is_none()), ("Home Music a c Disk", true));
        s.press_right(Some(&Target::Place(2)));
        s.press(&Target::Line(0), 1, NONE);
        assert!(s.menu.is_none() && s.naming_at(2).is_some());
        s.press(&Target::Space, 1, NONE);
        assert!(s.naming_at(2).is_none());
        for end in [Target::Space, Target::Row(0), Target::Path] {
            s.press_right(Some(&Target::Place(2)));
            s.press(&end, 1, NONE);
            assert!(s.menu.is_none(), "{end:?}");
        }
    }

    #[test]
    fn every_place_moves_in_its_group_and_goes_and_comes_back() {
        let mut s = state();
        let more = |s: &mut State, drives: &[&str]| {
            let own = [("Home", r"C:\me"), ("Music", r"C:\m"), ("Videos", r"C:\v")].map(|(n, p)| (n, p, Group::Own));
            let drives = drives.iter().map(|name| (*name, *name, Group::Drive));
            let place =
                |(name, path, group): (&str, &str, Group)| Place { name: name.into(), path: path.into(), group };
            s.set_places(own.into_iter().chain(drives).map(place).collect());
        };
        more(&mut s, &["C", "E"]);
        assert!(s.arranged().is_usual());
        assert!(s.hold_place(&Target::Place(2), (0.0, 0.0)));
        s.drag_carry((0.0, 50.0), Some(0));
        assert_eq!((s.drop_carry(), all(&s).as_str()), (None, "Videos Home Music C E"));
        s.key(vk::TAB, NONE);
        s.place = 4;
        s.key(vk::UP, CTRL);
        s.key(vk::UP, CTRL);
        assert_eq!((all(&s).as_str(), s.place), ("Videos Home Music E C", 3), "not past its group");
        s.place = 1;
        s.key(vk::DELETE, NONE);
        assert!(all(&s) == "Videos Music E C" && s.notice.is_some());
        more(&mut s, &["C", "D"]);
        assert_eq!(all(&s), "Videos Music C D");
        // Another window, and the drive is there again.
        let mut other = state();
        other.set_arranged(Arranged::read(&s.arranged().write()).unwrap());
        more(&mut other, &["C", "D", "E"]);
        assert_eq!(all(&other), "Videos Music E C D");
        other.press_right(Some(&Target::Place(0)));
        assert_eq!(other.menu_lines().len(), 2);
        other.press(&Target::Line(1), 1, NONE);
        assert_eq!(all(&other), "Videos Home Music E C D");
        other.act(Action::Tidy);
        assert!(all(&other) == "Home Music Videos C D E" && other.arranged().is_usual());
    }

    #[test]
    fn favourites_belong_to_the_window() {
        let mut s = state();
        s.key(vk::D, BOTH);
        s.key(vk::T, CTRL);
        assert_eq!(s.here(), Path::new(r"C:\me"));
        s.key(vk::S, BOTH);
        assert_eq!(all(&s), "Home work Disk");
        let kept = s.favourites();
        s.set_favourites(Favourites::default());
        assert_eq!(all(&s), "Home Disk");
        s.set_places(Vec::new());
        s.set_favourites(kept);
        assert_eq!(all(&s), "work", "before the others are known");
    }
}
