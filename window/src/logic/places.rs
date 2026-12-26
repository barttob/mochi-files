//! The places in the sidebar and the user's favourites among them: adding, moving, naming and removing those, by
//! dragging, from a small menu and with the keyboard.

use std::path::{Path, PathBuf};

use files_core::favourites::{Favourite, Favourites, usual_name};
use files_services::{Group, Place};
use mochi_ui::edit::{Editor, Modifiers};

use super::{DRAG, Menu, State, Target, vk};

/// A folder held by the pointer, which carries it once it has moved.
#[derive(Clone, Debug)]
pub struct Carry {
    pub name: String,
    path: PathBuf,
    /// It is a favourite already.
    favourite: bool,
    /// Where it was taken hold of and where it is, DIPs in the window.
    from: (f32, f32),
    pub at: (f32, f32),
    pub moved: bool,
    /// Before which favourite it would go, were it let go of here.
    pub slot: Option<usize>,
}

/// What can be done with a favourite, each with the key that does the same.
pub const FAVOURITE_LINES: [(&str, &str); 2] = [("Rename in the sidebar", "F2"), ("Remove from the sidebar", "Delete")];

impl State {
    pub fn favourites(&self) -> Favourites {
        let own = self.places.iter().filter(|place| place.group == Group::Favourite);
        Favourites(own.map(|place| Favourite { name: place.name.clone(), path: place.path.clone() }).collect())
    }

    /// The user's folders and drives have been looked for. The favourites stay.
    pub fn set_places(&mut self, found: Vec<Place>) {
        self.arrange(found, self.favourites());
    }

    pub fn set_favourites(&mut self, favourites: Favourites) {
        let found = self.places.iter().filter(|place| place.group != Group::Favourite).cloned().collect();
        self.arrange(found, favourites);
    }

    /// Puts the favourites between the user's own folders and the drives. The keyboard stays on its place.
    fn arrange(&mut self, mut found: Vec<Place>, favourites: Favourites) {
        let on = self.places.get(self.place).map(|place| place.path.clone());
        let at = found.iter().take_while(|place| place.group == Group::Own).count();
        let place = |Favourite { name, path }| Place { name, path, group: Group::Favourite };
        found.splice(at..at, favourites.0.into_iter().map(place));
        self.places = found;
        let found = self.places.iter().position(|place| Some(&place.path) == on.as_ref());
        self.place = found.unwrap_or(self.place).min(self.places.len().saturating_sub(1));
    }

    /// Which favourite the place at `index` is.
    fn favourite(&self, index: usize) -> Option<usize> {
        let place = self.places.get(index).filter(|place| place.group == Group::Favourite)?;
        self.favourites().0.iter().position(|favourite| favourite.path == place.path)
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
    fn add_favourite(&mut self, path: PathBuf, slot: usize) {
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
        if self.arriving {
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

    /// Moves the favourite at the place `index` to before the one at `slot`. The keyboard goes with it.
    fn move_favourite(&mut self, index: usize, slot: usize) {
        if let Some(from) = self.favourite(index) {
            self.place = index;
            let mut favourites = self.favourites();
            favourites.put(from, slot);
            self.set_favourites(favourites);
            self.bring_place = true;
        }
    }

    fn remove_favourite(&mut self, index: usize) {
        if let Some(at) = self.favourite(index) {
            self.change_favourites(|all| drop(all.remove(at)));
        }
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

    /// Opens the menu of the place at `index`, when it is a favourite.
    pub(super) fn open_menu(&mut self, index: usize) {
        if self.favourite(index).is_some() {
            self.menu = Some(Menu::Favourite { path: self.places[index].path.clone(), line: 0 });
        }
    }

    /// The place the menu is of, and the line of it with the keyboard.
    pub fn menu_at(&self) -> Option<(usize, usize)> {
        let Some(Menu::Favourite { path, line }) = &self.menu else { return None };
        let found = self.places.iter().position(|place| place.group == Group::Favourite && place.path == *path);
        found.map(|index| (index, *line))
    }

    /// Does what this line of the menu says.
    pub(super) fn choose_line(&mut self, line: usize) {
        let at = self.menu_at();
        self.menu = None;
        match (at, line) {
            (Some((index, _)), 0) => self.name_place(index),
            (Some((index, _)), 1) => self.remove_favourite(index),
            _ => {}
        }
    }

    /// A key while the menu is open. False when it means what it always does.
    pub(super) fn menu_key(&mut self, key: u16, held: Modifiers) -> bool {
        let Some(Menu::Favourite { line, .. }) = &mut self.menu else { return false };
        match key {
            _ if held.ctrl || held.alt => {
                self.menu = None;
                return false;
            }
            vk::UP => *line = line.saturating_sub(1),
            vk::DOWN => *line = (*line + 1).min(FAVOURITE_LINES.len() - 1),
            vk::ENTER => {
                let line = *line;
                self.choose_line(line);
            }
            vk::F2 => self.choose_line(0),
            vk::DELETE => self.choose_line(1),
            _ => self.menu = None,
        }
        true
    }

    /// A key while the keyboard is among the places. False when it is not for the favourite there.
    pub(super) fn favourite_key(&mut self, key: u16, held: Modifiers) -> bool {
        let Some(at) = self.favourite(self.place) else { return false };
        match key {
            vk::F2 => self.name_place(self.place),
            vk::DELETE => self.remove_favourite(self.place),
            vk::MENU => self.open_menu(self.place),
            vk::UP if held.ctrl => self.move_favourite(self.place, at.saturating_sub(1)),
            vk::DOWN if held.ctrl => self.move_favourite(self.place, at + 2),
            _ => return false,
        }
        true
    }

    /// The left button came down at `at` on a favourite, which opens once it is up again. False for anything else.
    pub fn hold_place(&mut self, target: &Target, at: (f32, f32)) -> bool {
        let Target::Place(index) = *target else { return false };
        if self.favourite(index).is_none() {
            return false;
        }
        self.notice = None;
        self.end_naming();
        self.typing = None;
        self.picking = None;
        self.menu = None;
        self.question = None;
        let place = &self.places[index];
        self.carry = Some(Carry {
            name: place.name.clone(),
            path: place.path.clone(),
            favourite: true,
            from: at,
            at,
            moved: false,
            slot: None,
        });
        true
    }

    /// The left button came down at `at` on the name of the entry at `index`. False when that is no folder.
    pub fn hold_folder(&mut self, index: usize, at: (f32, f32)) -> bool {
        let Some(entry) = self.entries.get(index).filter(|entry| entry.folder && !self.arriving) else { return false };
        let (name, path) = (entry.name.clone(), self.here().join(entry.file_name()));
        self.carry = Some(Carry { name, path, favourite: false, from: at, at, moved: false, slot: None });
        true
    }

    /// The pointer moved to `at` while it holds a folder, over the place for a favourite before that at `slot`.
    /// Whether that shows.
    pub fn drag_carry(&mut self, at: (f32, f32), slot: Option<usize>) -> bool {
        let Some(carry) = &mut self.carry else { return false };
        (carry.at, carry.slot) = (at, slot);
        carry.moved |= (at.0 - carry.from.0).abs().max((at.1 - carry.from.1).abs()) >= DRAG;
        carry.moved
    }

    /// The button is up: the folder goes where it was carried. Gives the place that was only clicked.
    pub fn drop_carry(&mut self) -> Option<usize> {
        let carry = self.carry.take()?;
        let index = self.places.iter().position(|p| p.group == Group::Favourite && p.path == carry.path);
        if !carry.moved {
            return index.filter(|_| carry.favourite);
        }
        match (carry.slot, index) {
            (Some(slot), Some(index)) if carry.favourite => self.move_favourite(index, slot),
            (Some(slot), _) if !carry.favourite => self.add_favourite(carry.path, slot),
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::logic::{Area, Ask};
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
        assert!(state.hold_folder(index, (300.0, 100.0)));
        assert!(!state.drag_carry((301.0, 101.0), None), "a hand that trembles carries nothing");
        assert!(state.drag_carry((50.0, 100.0), slot));
        assert_eq!(state.drop_carry(), None);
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
        assert!(!s.hold_folder(3, (0.0, 0.0)), "a file");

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
        assert!(!s.hold_place(&Target::Place(0), (0.0, 0.0)), "Home opens at once");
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
        for key in [vk::DELETE, vk::F2, vk::MENU] {
            s.key(key, NONE);
        }
        assert!(all(&s) == "Home a b c Disk" && s.field().is_none() && s.menu.is_none(), "Home is no favourite");
    }

    #[test]
    fn the_menu_is_of_one_favourite_and_goes_with_whatever_else_is_done() {
        let mut s = state();
        s.key(vk::A, CTRL);
        s.key(vk::D, BOTH);
        s.press_right(Some(&Target::Place(0)));
        assert!(s.menu_at().is_none());
        s.press_right(Some(&Target::Place(2)));
        assert_eq!(s.menu_at(), Some((2, 0)));
        // The drives are looked for again, and there is one more folder of the user's.
        let mut more = found();
        more.insert(1, Place { name: "Music".into(), path: r"C:\me\Music".into(), group: Group::Own });
        s.set_places(more);
        assert_eq!(s.menu_at(), Some((3, 0)));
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
