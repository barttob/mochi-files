//! Renaming many files at once: the rule while it is typed, and what each file would be called by it. Nothing is renamed
//! before every new name was there to be seen, nor while one of them cannot be.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::entry::Entry;
use files_core::rename::{Letters, New, Rule};
use files_services::Job;
use mochi_ui::edit::{Change, Clipboard, Edit, Editor, Modifiers};

use super::{State, vk};

/// Something in the panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Part {
    /// The panel, and all of the window behind it.
    Panel,
    #[default]
    Find,
    With,
    Letters,
    Extension,
    /// These put a sign into the new name.
    Number,
    Date,
    Name,
    Go,
    Cancel,
}

/// Those the keyboard goes through. What the signs do can be typed.
const STOPS: [Part; 6] = [Part::Find, Part::With, Part::Letters, Part::Extension, Part::Go, Part::Cancel];

/// The panel.
#[derive(Clone, Debug, Default)]
pub struct Many {
    /// What the files are called now.
    files: HashSet<OsString>,
    /// Of files that were found: the folders they are in, below the one shown, and what else is in each, once that is known.
    folders: Vec<PathBuf>,
    beside: Option<Vec<Vec<String>>>,
    /// These are still to be asked about.
    asks: bool,
    pub find: Editor,
    pub with: Editor,
    pub letters: Letters,
    pub extension: bool,
    /// The part with the keyboard.
    pub on: Part,
    /// What they would be called, those that cannot be first.
    pub all: Vec<New>,
    /// How many of these get another name, and how many cannot get theirs.
    pub changes: usize,
    pub wrong: usize,
    /// How many are above those in sight, and how many there is room for.
    above: f64,
    fits: usize,
}

impl Many {
    /// The index of the first one in sight.
    pub fn first(&self) -> usize {
        self.above.round() as usize
    }

    pub fn may_go(&self) -> bool {
        self.wrong == 0 && self.changes > 0 && !self.waits()
    }

    /// Whether it is not known yet which names are taken.
    fn waits(&self) -> bool {
        !self.folders.is_empty() && self.beside.is_none()
    }

    /// How it stands, in words.
    pub fn state(&self) -> String {
        match (self.wrong, self.changes, self.all.len()) {
            (1, ..) => "1 name cannot be used".into(),
            (wrong @ 2.., ..) => format!("{wrong} names cannot be used"),
            (_, 0, _) => "Nothing changes yet".into(),
            _ if self.waits() => "Looking which names are free…".into(),
            (_, changes, count) if changes == count => "All get another name".into(),
            (_, changes, count) => format!("{changes} of {count} get another name"),
        }
    }

    pub fn title(&self) -> String {
        format!("Rename {} items", self.all.len())
    }

    /// There is room for so many of them.
    pub fn fit(&mut self, fits: usize) {
        self.fits = fits;
        self.scroll(0.0);
    }

    pub fn scroll(&mut self, by: f64) {
        self.above = (self.above + by).clamp(0.0, self.all.len().saturating_sub(self.fits) as f64);
    }

    fn field(&mut self) -> Option<&mut Editor> {
        match self.on {
            Part::Find => Some(&mut self.find),
            Part::With => Some(&mut self.with),
            _ => None,
        }
    }
}

impl State {
    /// Shows the panel for what is chosen.
    pub(super) fn rename_many(&mut self) {
        let chosen: Vec<&Entry> = self.entries.iter().filter(|entry| entry.chosen).collect();
        let files = chosen.iter().map(|entry| entry.file_name().to_os_string()).collect();
        let mut folders: Vec<PathBuf> = Vec::new();
        if self.query().is_some() {
            // Not all that is there was found.
            let below = |entry: &&Entry| entry.folder_below().unwrap_or(Path::new("")).to_path_buf();
            folders = chosen.iter().map(below).collect();
            folders.sort_unstable();
            folders.dedup();
        }
        // The whole name first, since most want that; what to find is one Shift+Tab before.
        self.many = Some(Many { files, asks: !folders.is_empty(), folders, on: Part::With, ..Many::default() });
        self.plan();
    }

    /// The folders to look into for names that are taken. Each is given once.
    pub fn beside_to_find(&mut self) -> Option<Vec<PathBuf>> {
        let many = self.many.as_mut()?;
        if !std::mem::take(&mut many.asks) {
            return None;
        }
        let here = self.history.here();
        Some(many.folders.iter().map(|folder| here.join(folder)).collect())
    }

    /// This is in these folders.
    pub fn beside_found(&mut self, folders: &[PathBuf], names: Vec<Vec<OsString>>) {
        let here = self.history.here();
        let Some(many) = &mut self.many else { return };
        if !many.waits() || !many.folders.iter().map(|folder| here.join(folder)).eq(folders.iter().cloned()) {
            return;
        }
        let others = |(folder, names): (&PathBuf, Vec<OsString>)| {
            let stays = names.into_iter().filter(|name| !many.files.contains(folder.join(name).as_os_str()));
            stays.map(|name| name.to_string_lossy().into_owned()).collect()
        };
        many.beside = Some(many.folders.iter().zip(names).map(others).collect());
        self.plan();
    }

    /// The rule or the files are others now.
    pub(super) fn plan(&mut self) {
        let Some(mut many) = self.many.take() else { return };
        let (files, others): (Vec<&Entry>, Vec<&Entry>) =
            self.entries.iter().partition(|entry| many.files.contains(entry.file_name()));
        if files.is_empty() {
            // All of them are gone.
            return;
        }
        let rule = Rule {
            find: many.find.to_string(),
            with: many.with.to_string(),
            letters: many.letters,
            extension: many.extension,
        };
        let others = others.into_iter().map(|entry| (entry.folder_below(), entry.name.as_str()));
        let beside = many.folders.iter().zip(many.beside.iter().flatten());
        let beside = beside.flat_map(|(folder, names)| {
            let folder = Some(folder.as_path()).filter(|folder| !folder.as_os_str().is_empty());
            names.iter().map(move |name| (folder, name.as_str()))
        });
        many.all = rule.names(&files, others.chain(beside), &self.tabs.day.0);
        many.all.sort_by_key(|new| new.problem.is_none());
        many.wrong = many.all.iter().filter(|new| new.problem.is_some()).count();
        many.changes = many.all.iter().filter(|new| new.changes()).count();
        many.scroll(0.0);
        self.many = Some(many);
    }

    /// The field in it with the keyboard.
    pub(super) fn many_field(&mut self) -> Option<&mut Editor> {
        self.many.as_mut()?.field()
    }

    /// An editing key for that.
    pub(super) fn edit_many(&mut self, edit: Edit, clipboard: &dyn Clipboard) {
        let change = self.many_field().map(|field| field.apply(edit, clipboard));
        if change == Some(Change::Text) {
            self.plan();
        }
    }

    /// Something in the panel was pressed, or chosen with the keyboard.
    pub(super) fn press_many(&mut self, part: Part) {
        let Some(many) = &mut self.many else { return };
        if STOPS.contains(&part) {
            many.on = part;
        }
        let sign = match part {
            Part::Panel | Part::Find | Part::With => return,
            Part::Letters => {
                many.letters = many.letters.next();
                return self.plan();
            }
            Part::Extension => {
                many.extension = !many.extension;
                return self.plan();
            }
            Part::Number => "{01}",
            Part::Date => "{date}",
            Part::Name => "{name}",
            Part::Go => return self.go_many(),
            Part::Cancel => {
                self.many = None;
                return;
            }
        };
        many.on = Part::With;
        sign.chars().for_each(|ch| _ = many.with.type_char(ch));
        self.plan();
    }

    fn go_many(&mut self) {
        let Some(many) = self.many.take_if(|many| many.may_go()) else { return };
        let here = self.here();
        let new = many.all.iter().filter(|new| new.changes());
        let pair = |new: &New| {
            let from = here.join(&new.file);
            let to = from.with_file_name(&new.name);
            (from, to)
        };
        let pairs = new.map(pair).collect();
        self.ask_for(Job::RenameAll(pairs));
    }

    pub(super) fn type_many(&mut self, ch: char) {
        let Some(many) = &mut self.many else { return };
        let on = many.on;
        match many.field() {
            Some(field) => {
                if field.type_char(ch) {
                    self.plan();
                }
            }
            None if ch == ' ' => self.press_many(on),
            None => {}
        }
    }

    /// A key while the panel is shown: nothing else hears of any.
    pub(super) fn many_key(&mut self, key: u16, held: Modifiers) -> bool {
        let Some(many) = &mut self.many else { return false };
        let page = many.fits.max(2) as f64 - 1.0;
        match key {
            vk::ESCAPE => self.many = None,
            vk::ENTER if many.on == Part::Cancel => self.many = None,
            vk::ENTER => self.go_many(),
            vk::TAB => {
                let at = STOPS.iter().position(|part| *part == many.on).unwrap_or(0);
                many.on = STOPS[(at + if held.shift { STOPS.len() - 1 } else { 1 }) % STOPS.len()];
            }
            vk::UP => many.scroll(-1.0),
            vk::DOWN => many.scroll(1.0),
            vk::PAGE_UP => many.scroll(-page),
            vk::PAGE_DOWN => many.scroll(page),
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::Target;
    use files_core::changes::Change as Changed;
    use files_services::{Brought, Told};
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

    fn entry(name: &str) -> Entry {
        Entry::new(name.into(), !name.contains('.'), 0, 0, false)
    }

    /// With the first three chosen and the panel shown.
    fn state() -> State {
        let mut s = State::new(r"C:\work".into());
        s.fit(320.0);
        s.widen(850.0);
        s.listed(Ok(["a.jpg", "b.jpg", "c.jpg", "d.jpg", "x 02.jpg"].map(entry).into()));
        s.press(&Target::Row(0), 1, NONE);
        s.press(&Target::Row(2), 1, SHIFT);
        s.key(vk::F2, NONE);
        s
    }

    fn write(s: &mut State, text: &str) {
        text.chars().for_each(|ch| _ = s.type_char(ch, Instant::now()));
    }

    fn at(name: &str) -> PathBuf {
        PathBuf::from(r"C:\work").join(name)
    }

    fn new(s: &State) -> String {
        s.many.as_ref().unwrap().all.iter().map(|new| new.name.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_new_name_is_typed_for_all_and_asked_for_at_once() {
        let mut s = state();
        assert_eq!(s.many.as_ref().unwrap().state(), "Nothing changes yet");
        s.key(vk::ENTER, NONE);
        assert!(s.many.is_some() && s.jobs().is_empty(), "there is nothing to do");
        write(&mut s, "y ");
        s.press(&Target::Many(Part::Number), 1, NONE);
        assert_eq!(new(&s), "y 01.jpg y 02.jpg y 03.jpg");
        s.key(vk::ENTER, NONE);
        let pairs = [("a.jpg", "y 01.jpg"), ("b.jpg", "y 02.jpg"), ("c.jpg", "y 03.jpg")];
        assert_eq!(s.jobs(), [Job::RenameAll(pairs.map(|(from, to)| (at(from), at(to))).into())]);
        assert!(s.many.is_none());
    }

    #[test]
    fn a_name_that_cannot_be_comes_first_and_stops_all() {
        let mut s = state();
        write(&mut s, "x {01}");
        let many = s.many.as_ref().unwrap();
        assert_eq!((many.all[0].name.as_str(), many.state()), ("x 02.jpg", "1 name cannot be used".into()));
        s.key(vk::ENTER, NONE);
        assert!(s.jobs().is_empty() && s.many.is_some());
        // The one with that name goes, and then it can be.
        s.changed(vec![Changed::Gone("x 02.jpg".into())]);
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs().len(), 1);
    }

    #[test]
    fn it_works_with_the_keyboard_alone_and_nothing_else_hears_of_it() {
        let mut s = state();
        s.key(vk::TAB, SHIFT);
        write(&mut s, "B");
        s.key(vk::TAB, NONE);
        write(&mut s, "2");
        assert_eq!(new(&s), "a.jpg 2.jpg c.jpg");
        s.key(vk::TAB, NONE);
        write(&mut s, "  x");
        assert_eq!(new(&s), "A.jpg 2.jpg C.jpg");
        s.key(vk::TAB, NONE);
        write(&mut s, " ");
        assert_eq!(new(&s), "A.JPG 2.JPG C.JPG");
        for (key, held) in [(vk::DELETE, NONE), (vk::A, CTRL), (vk::W, CTRL), (vk::K, CTRL), (vk::F6, NONE)] {
            s.key(key, held);
        }
        s.press(&Target::Row(4), 1, NONE);
        s.right_click(Some(&Target::Row(4)), (300.0, 100.0));
        assert!(s.jobs().is_empty() && s.many.is_some() && s.menu.is_none() && s.chosen.count == 3);
        s.key(vk::ESCAPE, NONE);
        assert!(s.many.is_none() && s.chosen.count == 3);
    }

    #[test]
    fn it_stays_about_its_files_whatever_happens_meanwhile() {
        let mut s = state();
        write(&mut s, "y {1}");
        let back = vec![(at("e.jpg"), entry("e.jpg"))];
        s.told(Told::Restored { back, problem: None });
        s.changed(vec![Changed::Gone("b.jpg".into())]);
        assert_eq!((new(&s).as_str(), s.chosen.count), ("y 1.jpg y 2.jpg", 2));
        s.changed(vec![Changed::Gone("a.jpg".into()), Changed::Gone("c.jpg".into())]);
        assert!(s.many.is_none(), "there is nothing left to rename");
    }

    #[test]
    fn the_watch_tells_the_same_later_and_changes_nothing() {
        let mut s = state();
        s.key(vk::ESCAPE, NONE);
        let all = [("a.jpg", "b.jpg"), ("b.jpg", "c.jpg"), ("c.jpg", "e.jpg")];
        let files = all.map(|(from, to)| Brought { from: Some(at(from)), to: at(to), entry: entry(to) });
        s.told(Told::Brought { files: files.into(), problem: None });
        let names = |s: &State| {
            let one = |entry: &Entry| format!("{}{}", if entry.chosen { "*" } else { "" }, entry.name);
            s.entries.iter().map(one).collect::<Vec<_>>().join(" ")
        };
        let then = "*b.jpg *c.jpg d.jpg *e.jpg x 02.jpg";
        assert_eq!(names(&s), then);
        s.press(&Target::Row(1), 1, CTRL);
        s.press(&Target::Row(1), 1, CTRL);
        let on = s.cursor;
        // One by one as they were done, and perhaps in several parts.
        for (from, to) in all.into_iter().rev() {
            s.changed(vec![Changed::Renamed { from: from.into(), to: entry(to) }]);
            assert_eq!((names(&s).as_str(), s.cursor), (then, on), "{from}");
        }
        s.changed(vec![Changed::Renamed { from: "b.jpg".into(), to: entry("a.jpg") }]);
        assert_eq!(names(&s), "*a.jpg *c.jpg d.jpg *e.jpg x 02.jpg", "what comes after that is new");
    }

    #[test]
    fn folders_that_change_names_with_one_another_are_followed() {
        let mut s = State::new(at("a"));
        s.widen(850.0);
        s.listed(Ok(vec![]));
        let brought = |from, to| Brought { from: Some(at(from)), to: at(to), entry: entry(to) };
        let ask = s.told(Told::Brought { files: vec![brought("a", "b"), brought("b", "a")], problem: None });
        assert_eq!((s.here(), ask.is_some()), (at("b").as_path(), true));
    }
}
