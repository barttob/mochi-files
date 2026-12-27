//! Finding files in the folder shown and everything below it, while the words are typed. What is found is the list then: a
//! file from a folder below has the way there as its real name, so everything can be done with it as anywhere else.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::changes::Change;
use files_core::search::Query;
use files_core::views::Kind;
use files_services::search::MOST;
use files_services::{Brought, Searched};
use mochi_ui::edit::{self, Clipboard, Editor, Modifiers};

use super::{Area, Ask, State, vk};

#[derive(Clone, Debug, Default)]
pub struct Search {
    pub text: Editor,
    /// The keyboard is in the field, and not in the list.
    pub typing: bool,
    /// What the list shows, or will show. None while nothing is asked for: then it is the folder.
    query: Option<Query>,
    /// The text it was made of.
    asked: String,
    /// What is wrong with the text. The list stays that of the last one that was right.
    pub problem: Option<String>,
    /// Another text than the last was asked for: the list begins anew with it.
    anew: bool,
    end: Searched,
    /// The folder was in columns, which have no place for this.
    in_columns: bool,
}

impl State {
    /// What the list is to show in place of the folder.
    pub fn query(&self) -> Option<&Query> {
        self.search.as_ref()?.query.as_ref()
    }

    /// The same as it was written.
    pub fn asked(&self) -> Option<&str> {
        self.query().and(self.search.as_ref()).map(|search| search.asked.as_str())
    }

    /// Goes to the field, which is there from now on.
    pub(super) fn find(&mut self) {
        self.end_naming();
        self.let_go();
        self.close_preview();
        (self.typing, self.picking, self.menu) = (None, None, None);
        self.area = Area::List;
        self.typed.clear();
        if let Some(search) = &mut self.search {
            search.typing = true;
            search.text = Editor::selected(&search.text);
        } else if !self.arriving {
            self.begin_search(Editor::default(), true);
        }
    }

    fn begin_search(&mut self, text: Editor, typing: bool) {
        let in_columns = self.coming == Kind::Columns;
        if in_columns {
            self.show_kind(Kind::Details);
        }
        self.search = Some(Search { text, typing, in_columns, ..Search::default() });
    }

    /// Shows the folder again. The cursor is on what it was on, or on the folder that is in.
    pub(super) fn end_search(&mut self) -> Option<Ask> {
        let search = self.search.take()?;
        if search.query.is_some() {
            let on = self.cursor.and_then(|cursor| self.entries.get(cursor));
            let first = |entry: &files_core::entry::Entry| -> Option<OsString> {
                let name = Path::new(entry.file_name());
                // In the bin it is a whole path, and in no folder below.
                let first = if entry.home.is_some() { name.as_os_str() } else { name.components().next()?.as_os_str() };
                Some(first.to_os_string())
            };
            self.wanted = on.and_then(first);
            self.begin_anew();
        }
        if search.in_columns && self.coming == Kind::Details {
            self.show_kind(Kind::Columns);
        }
        search.query.map(|_| self.refresh())
    }

    /// Nothing of the list is chosen any more, since another takes its place.
    fn begin_anew(&mut self) {
        self.choose_none();
        (self.cursor, self.anchor) = (None, None);
        self.scroll_to(0.0);
        self.bring = true;
    }

    /// Another folder is gone to. What was looked for is kept for the way back.
    pub(super) fn leave_search(&mut self) {
        let Some(search) = self.search.take() else { return };
        if search.in_columns && self.coming == Kind::Details {
            self.coming = Kind::Columns;
        }
        if search.query.is_some() {
            self.searched_before = Some((self.of.clone(), search.asked));
        }
    }

    /// Back in the folder that a search was left from, what it found is there again, with the cursor on `from`.
    pub(super) fn search_again(&mut self, from: &Path) {
        let Some((_, text)) = self.searched_before.take_if(|(folder, _)| folder == self.history.here()) else { return };
        let Ok(query) = Query::parse(&text) else { return };
        let in_columns = self.coming == Kind::Columns;
        if in_columns {
            self.coming = Kind::Details;
        }
        let (text, asked) = (Editor::from(text.as_str()), text);
        self.search = Some(Search { text, query: Some(query), asked, in_columns, ..Search::default() });
        self.wanted = self.name_of(from);
    }

    /// The field, while the keyboard is in it.
    pub(super) fn search_field(&mut self) -> Option<&mut Editor> {
        let busy =
            self.picking.is_some() || self.menu.is_some() || self.question.is_some() || self.tabs.taken.is_some();
        self.search.as_mut().filter(|search| search.typing && !busy).map(|search| &mut search.text)
    }

    pub(super) fn edit_search(&mut self, edit: edit::Edit, clipboard: &dyn Clipboard) -> Option<Ask> {
        let changed = self.search_field()?.apply(edit, clipboard) == edit::Change::Text;
        changed.then(|| self.search_changed()).flatten()
    }

    /// The text is another: what it finds is to be shown.
    pub(super) fn search_changed(&mut self) -> Option<Ask> {
        let (archived, shut) = (self.archived, self.is_shut());
        let search = self.search.as_mut()?;
        let query = match Query::parse(&search.text) {
            Ok(query) if shut && query.finds_same() => {
                search.problem =
                    Some("Duplicates are found only in folders, not in archives or the Recycle Bin".into());
                return None;
            }
            Ok(query) if archived && query.looks_inside() => {
                search.problem = Some("Files in an archive are not read for text:. Unpack it first".into());
                return None;
            }
            Ok(query) => Some(query).filter(|query| !query.is_empty()),
            Err(problem) => {
                search.problem = Some(problem);
                return None;
            }
        };
        search.problem = None;
        if search.query == query {
            return None;
        }
        (search.query, search.anew, search.end) = (query, true, Searched::default());
        search.asked = search.text.to_string();
        Some(self.refresh())
    }

    /// The first of what was found is there, or the folder in place of it.
    pub(super) fn first_found(&mut self) {
        if self.search.as_mut().is_some_and(|search| std::mem::take(&mut search.anew)) {
            self.begin_anew();
        }
    }

    /// Everything is found.
    pub fn searched(&mut self, end: Searched) {
        let Some(search) = &mut self.search else { return };
        search.end = end;
        (self.reading, self.partial) = (false, false);
        let wanted = self.wanted.take().filter(|_| self.cursor.is_none());
        if let Some(index) = wanted.and_then(|name| self.position(&name)) {
            self.choose(index, Modifiers::default());
            self.reveal();
        }
    }

    /// A key while there is a search. False when it means what it always does.
    pub(super) fn search_key(&mut self, key: u16, held: Modifiers) -> (bool, Option<Ask>) {
        let Some(typing) = self.search.as_ref().map(|search| search.typing) else { return (false, None) };
        if !typing {
            let free = self.area == Area::List && self.chosen.count == 0 && !self.is_held() && self.carry.is_none();
            let ends = key == vk::ESCAPE && free;
            return (ends, ends.then(|| self.end_search()).flatten());
        }
        let function = (vk::F1..=vk::F24).contains(&key);
        match key {
            vk::ESCAPE => return (true, self.end_search()),
            vk::ENTER | vk::DOWN | vk::PAGE_DOWN | vk::TAB if !held.alt && !held.ctrl => {
                self.leave_field();
                if self.cursor.is_none() && !self.entries.is_empty() {
                    self.put(0, Modifiers::default());
                }
            }
            _ if held.alt || held.ctrl || (function && key != vk::F2) => return (false, None),
            _ => {}
        }
        (true, None)
    }

    /// The keyboard is in the list from now on.
    pub(super) fn leave_field(&mut self) {
        if let Some(search) = &mut self.search {
            search.typing = false;
        }
    }

    /// Whether what is chosen is in several folders, and says that Windows shows nothing for such files together.
    pub(super) fn is_spread(&mut self) -> bool {
        let mut folders = self.entries.iter().filter(|entry| entry.chosen).map(|entry| entry.folder_below());
        let first = folders.next();
        let spread = folders.any(|folder| Some(folder) != first);
        if spread {
            self.notice = Some("Windows shows this only for files that are in one folder".into());
        }
        spread
    }

    /// What the file at `path` is called in the list, if it is one that could be there.
    pub(super) fn name_of(&self, path: &Path) -> Option<OsString> {
        let name = path.strip_prefix(self.here()).ok()?.as_os_str();
        (!name.is_empty()).then(|| name.to_os_string())
    }

    /// `changes` in `folder` as they are in this list: of folders below only what a search has found, and with a folder all that
    /// was found in it.
    pub(super) fn changes_here(&self, folder: &Path, changes: &[Change]) -> Vec<Change> {
        if self.query().is_none() || !folder.starts_with(self.here()) {
            return if folder == self.here() { changes.to_vec() } else { Vec::new() };
        }
        let below = folder.strip_prefix(self.here()).unwrap_or(Path::new(""));
        let way = |name: &OsString| below.join(name).into_os_string();
        let inside = |name: &OsString| {
            let folder = PathBuf::from(name);
            let inside = move |entry: &&files_core::entry::Entry| {
                let path = Path::new(entry.file_name());
                path != folder && path.starts_with(&folder)
            };
            self.entries.iter().filter(inside)
        };
        let mut out = Vec::new();
        for change in changes {
            match change {
                Change::Is(entry) => {
                    let entry = entry.clone().below(below);
                    // What is new in the folder itself was made or put there just now.
                    if below.as_os_str().is_empty() || self.position(entry.file_name()).is_some() {
                        out.push(Change::Is(entry));
                    }
                }
                Change::Gone(name) => {
                    let name = way(name);
                    out.extend(inside(&name).map(|entry| Change::Gone(entry.file_name().into())));
                    out.push(Change::Gone(name));
                }
                Change::Renamed { from, to } => {
                    let (from, to) = (way(from), to.clone().below(below));
                    for entry in inside(&from) {
                        let rest = Path::new(entry.file_name()).strip_prefix(&from).ok().and_then(Path::parent);
                        let now = Path::new(to.file_name()).join(rest.unwrap_or(Path::new("")));
                        out.push(Change::Renamed { from: entry.file_name().into(), to: entry.clone().below(&now) });
                    }
                    if self.position(&from).is_some() {
                        out.push(Change::Renamed { from, to });
                    }
                }
            }
        }
        out
    }

    /// These were moved or got other names, and so did what is in them: what a search has found of that goes along, as far as it is
    /// still below the folder.
    pub(super) fn found_elsewhere(&mut self, files: &[Brought]) {
        if self.query().is_none() || self.arriving {
            return;
        }
        let from = files.iter().filter_map(|file| Some((file.from.as_deref()?, file)));
        let from: HashMap<&Path, &Brought> = from.collect();
        let here = self.here();
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        for found in &self.entries {
            let path = here.join(found.file_name());
            let moved = path.ancestors().find_map(|part| from.get(part));
            let Some(Brought { from: Some(from), to, entry }) = moved else { continue };
            gone.push(Change::Gone(found.file_name().into()));
            let rest = path.strip_prefix(from).unwrap_or(Path::new(""));
            // `join` with nothing would put a backslash after it.
            let (entry, to) = if rest.as_os_str().is_empty() { (entry, to.clone()) } else { (found, to.join(rest)) };
            if let Some(folder) = to.parent().and_then(|folder| folder.strip_prefix(here).ok()) {
                let mut entry = entry.clone().below(folder);
                entry.same = found.same;
                new.push(Change::Is(entry));
            }
        }
        if !gone.is_empty() {
            gone.append(&mut new);
            self.changed(gone);
        }
    }

    /// What is wrong with what is typed to choose or to find by.
    pub fn problem_typed(&self) -> Option<&String> {
        let choosing = self.choosing.as_ref().and_then(|choosing| choosing.problem.as_ref());
        choosing.or_else(|| self.search.as_ref()?.problem.as_ref())
    }

    /// How many were found, in words; None without a search.
    pub fn found_words(&self) -> Option<String> {
        self.query()?;
        let Searched { missed, more, closed } = self.search.as_ref()?.end;
        let mut out = match self.entries.len() {
            _ if self.finds_same() && more => format!("{}, and there are more", self.same_words()),
            _ if self.finds_same() => self.same_words(),
            0 if self.reading => return Some("Searching…".into()),
            count if self.reading => format!("{count} found so far…"),
            0 => "Nothing found".into(),
            _ if more => format!("The first {MOST} found"),
            count => format!("{count} found"),
        };
        match missed {
            0 => {}
            1 => out.push_str(", 1 folder could not be looked into"),
            missed => out.push_str(&format!(", {missed} folders could not be looked into")),
        }
        match closed {
            0 => {}
            1 => out.push_str(", 1 file is only online or cannot be read"),
            closed => out.push_str(&format!(", {closed} files are only online or cannot be read")),
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Action, Target};
    use files_core::entry::Entry;
    use files_services::{Job, Told};
    use std::ffi::OsStr;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    /// `a\b.txt` is a file in a folder below.
    fn entry(path: &str) -> Entry {
        let (folder, name) = path.rsplit_once('\\').unwrap_or(("", path));
        Entry::new(name.into(), !name.contains('.'), 0, 0, false).below(Path::new(folder))
    }

    fn entries(names: &[&str]) -> Vec<Entry> {
        let mut out: Vec<Entry> = names.iter().map(|name| entry(name)).collect();
        files_core::entry::sort(&mut out, Default::default());
        out
    }

    fn at(path: &str) -> PathBuf {
        Path::new(r"C:\work").join(path)
    }

    fn state() -> State {
        let mut s = State::new(r"C:\work".into());
        s.fit(320.0);
        s.widen(850.0);
        s.listed(Ok(entries(&["a", "z", "b.txt", "c.txt"])));
        s
    }

    fn write(s: &mut State, text: &str) -> Option<Ask> {
        text.chars().map(|ch| s.type_char(ch, Instant::now())).last().flatten()
    }

    /// With `text` looked for and these found.
    fn found(text: &str, names: &[&str]) -> State {
        let mut s = state();
        s.key(vk::F, CTRL);
        assert_eq!(write(&mut s, text), Some(Ask::Read));
        s.part(entries(names));
        s.searched(Searched::default());
        s
    }

    fn list(s: &State) -> String {
        let one =
            |entry: &Entry| entry.file_name().to_string_lossy().into_owned() + if entry.chosen { "+" } else { "" };
        s.entries.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn words_in_files_are_asked_for_but_not_in_an_archive() {
        let mut s = state();
        s.key(vk::F, CTRL);
        assert_eq!(s.type_over("text:"), None, "nothing is said yet");
        assert_eq!(write(&mut s, "a"), Some(Ask::Read));
        s.part(entries(&["b.txt"]));
        s.searched(Searched { closed: 2, ..Searched::default() });
        assert_eq!(s.found_words().unwrap(), "1 found, 2 files are only online or cannot be read");
        s.key(vk::ESCAPE, NONE);
        s.archived = true;
        s.key(vk::F, CTRL);
        assert_eq!(s.type_over("text:a"), None);
        assert!(s.problem_typed().is_some_and(|words| words.contains("Unpack")) && s.query().is_none());
    }

    #[test]
    fn it_finds_while_typing_and_escape_leads_back() {
        let mut s = state();
        s.key(vk::DOWN, NONE);
        s.key(vk::F, CTRL);
        assert!(s.field().is_some() && s.query().is_none() && list(&s).starts_with("a+"), "still the folder");
        assert_eq!(write(&mut s, " "), None, "asks for nothing");
        assert_eq!(write(&mut s, "t"), Some(Ask::Read));
        assert!(s.query().is_some() && s.reading && list(&s).starts_with("a+"), "until something is found");
        s.part(entries(&[r"a\t.txt", "b.txt"]));
        assert_eq!((list(&s).as_str(), s.found_words().as_deref()), (r"b.txt a\t.txt", Some("2 found so far…")));
        s.found_more(entries(&[r"a\deep\at.md"]));
        s.searched(Searched { missed: 2, ..Searched::default() });
        assert_eq!(s.found_words().unwrap(), "3 found, 2 folders could not be looked into");
        assert_eq!(s.key(vk::ENTER, NONE), None);
        assert_eq!((list(&s).as_str(), s.field().is_none()), (r"a\deep\at.md+ b.txt a\t.txt", true));
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Open(at(r"a\deep\at.md"))));
        assert_eq!((s.key(vk::ESCAPE, NONE), s.search.is_some()), (None, true), "first nothing is chosen");
        assert_eq!((s.key(vk::ESCAPE, NONE), s.search.is_some()), (Some(Ask::Read), false));
        s.listed(Ok(entries(&["a", "z", "b.txt", "c.txt"])));
        assert_eq!(list(&s), "a+ z b.txt c.txt", "the folder it was in");
    }

    #[test]
    fn several_from_different_folders_get_other_names_together() {
        let mut s = found("t", &["t", r"t\1t.txt", r"t\2t.txt", "b t.txt", r"a\t.txt"]);
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::A, CTRL);
        s.toggle(s.position(OsStr::new(r"t\2t.txt")).unwrap());
        s.key(vk::F2, NONE);
        write(&mut s, "x");
        let state = |s: &State| s.many.as_ref().unwrap().state();
        assert_eq!(state(&s), "Looking which names are free…");
        s.key(vk::ENTER, NONE);
        assert!(s.many.is_some() && s.jobs().is_empty(), "not before that is known");
        let folders = s.beside_to_find().unwrap();
        assert_eq!((folders.clone(), s.beside_to_find()), (vec![at(""), at("a"), at("t")], None));
        let beside = |names: [&[&str]; 3]| names.map(|names| names.iter().map(OsString::from).collect()).into();
        s.beside_found(&[at("a")], vec![vec!["x.txt".into()]]);
        assert!(state(&s).starts_with("Looking"), "that was asked for another time");
        // No search has found it, but it is there.
        s.beside_found(&folders, beside([&["t", "a", "b t.txt"], &["t.txt", "X.TXT"], &["1t.txt", "2t.txt"]]));
        assert_eq!(state(&s), "1 name cannot be used");
        write(&mut s, "y");
        s.key(vk::ENTER, NONE);
        let to = |from: &str, to: &str| (at(from), at(to));
        let pairs =
            vec![to("t", "xy"), to("b t.txt", "xy.txt"), to(r"t\1t.txt", r"t\xy.txt"), to(r"a\t.txt", r"a\xy.txt")];
        let mut jobs = s.jobs();
        let Some(Job::RenameAll(asked)) = jobs.pop() else { panic!() };
        let sorted = |mut pairs: Vec<(PathBuf, PathBuf)>| {
            pairs.sort();
            pairs
        };
        assert_eq!(sorted(asked), sorted(pairs));
    }

    #[test]
    fn what_was_found_goes_along_with_other_names_and_places() {
        let mut s = found("t", &["t", r"t\1t.txt", r"t\2t.txt", "b t.txt", r"a\t.txt"]);
        let brought = |from: &str, to: &str| {
            let name = to.rsplit('\\').next().unwrap();
            Brought { from: Some(at(from)), to: at(to), entry: entry(name) }
        };
        let files = vec![brought(r"t\1t.txt", r"u\1.txt"), brought("t", "u"), brought(r"a\t.txt", r"a\u.txt")];
        s.told(Told::Brought { files, problem: None });
        let mut now: Vec<String> = list(&s).replace("b t", "b_t").split(' ').map(String::from).collect();
        now.sort();
        assert_eq!(now, [r"a\u.txt+", "b_t.txt", "u+", r"u\1.txt+", r"u\2t.txt"]);
        // Two that change names, and one that goes where this search does not look.
        let away = Brought { from: Some(at("b t.txt")), to: r"D:\b t.txt".into(), entry: entry("b t.txt") };
        let files = vec![brought(r"u\1.txt", r"u\2t.txt"), brought(r"u\2t.txt", r"u\1.txt"), away];
        s.told(Told::Brought { files, problem: None });
        let mut now: Vec<String> = list(&s).split(' ').map(String::from).collect();
        now.sort();
        assert_eq!(now, [r"a\u.txt", "u", r"u\1.txt+", r"u\2t.txt+"]);
    }

    #[test]
    fn what_is_wrong_is_said_and_what_was_found_stays() {
        let mut s = found("b", &["b.txt"]);
        assert_eq!(s.type_over("b size:"), None, "not said yet");
        assert_eq!(write(&mut s, "x"), None);
        assert!(s.search.as_ref().unwrap().problem.as_ref().unwrap().starts_with("A size is"));
        assert_eq!((list(&s).as_str(), s.reading), ("b.txt", false));
        assert_eq!(s.type_over("b size:1kb"), Some(Ask::Read));
        assert_eq!(s.search.as_ref().unwrap().problem, None);
        assert_eq!(s.type_over(""), Some(Ask::Read), "the folder again");
        assert!(s.query().is_none() && s.search.is_some());
        assert_eq!((s.key(vk::ESCAPE, NONE), s.search.is_none()), (None, true));
    }

    #[test]
    fn keys_that_write_do_nothing_to_files_while_the_field_has_them() {
        let mut s = found("t", &[r"a\t.txt", "b.txt"]);
        s.press(&Target::Row(0), 1, NONE);
        assert!(s.field().is_none(), "a click goes to the list");
        s.key(vk::F, CTRL);
        for key in [vk::DELETE, vk::F2, vk::HOME, vk::BACKSPACE] {
            assert_eq!(s.key(key, NONE), None);
        }
        assert!(s.jobs().is_empty() && s.renaming().is_none() && s.here() == Path::new(r"C:\work"));
        s.key(vk::ESCAPE, NONE);
        assert!(s.search.is_none());
    }

    #[test]
    fn files_below_are_changed_where_they_are() {
        let mut s = found("t", &[r"a\t", r"a\t\t.txt", r"a\u.txt", "b.txt"]);
        s.press(&Target::Row(3), 1, NONE);
        assert_eq!(list(&s), r"a\t b.txt a\t\t.txt a\u.txt+");
        s.key(vk::F2, NONE);
        s.type_over("v.txt");
        s.key(vk::ENTER, NONE);
        let rename = Job::Rename { from: at(r"a\u.txt"), to: at(r"a\v.txt") };
        assert_eq!(s.jobs(), std::slice::from_ref(&rename));
        s.told(Told::Refused { job: rename, problem: "taken".into() });
        assert_eq!(s.renaming().map(|(row, name)| (row, name.to_string())), Some((3, "v.txt".into())));
        s.key(vk::ESCAPE, NONE);
        s.told(Told::Renamed { from: at(r"a\u.txt"), to: at(r"a\v.txt"), entry: entry("v.txt") });
        assert_eq!(list(&s), r"a\t b.txt a\t\t.txt a\v.txt+");
        // A folder takes with it what was found in there.
        s.told(Told::Renamed { from: at(r"a\t"), to: at(r"a\s"), entry: entry("s") });
        assert_eq!(list(&s), r"a\s+ b.txt a\s\t.txt a\v.txt");
        s.key(vk::DELETE, NONE);
        assert_eq!(s.jobs(), [Job::Delete { paths: vec![at(r"a\s")], for_good: false }]);
        s.told(Told::Deleted { gone: vec![at(r"a\s")], no_bin: vec![], back: vec![], problem: None });
        assert_eq!(list(&s).replace('+', ""), r"b.txt a\v.txt");
        // Undone: whether it fits the search is for the search to say.
        let back = Told::Restored { back: vec![(at(r"a\s"), entry("s"))], problem: None };
        assert_eq!(s.told(back), Some(Ask::Read));
    }

    #[test]
    fn windows_shows_nothing_for_several_from_different_folders() {
        let mut s = found("t", &[r"a\t.txt", "b.txt"]);
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::A, CTRL);
        assert_eq!(s.key(vk::ENTER, Modifiers { alt: true, ..NONE }), None);
        assert!(s.notice.as_ref().unwrap().starts_with("Windows shows this only"));
        s.press(&Target::Row(0), 1, NONE);
        assert!(matches!(s.key(vk::ENTER, Modifiers { alt: true, ..NONE }), Some(Ask::Shell { .. })));
    }

    #[test]
    fn back_from_a_folder_that_was_found_leads_to_the_search() {
        let mut s = found("t", &[r"a\t", "b.txt"]);
        s.press(&Target::Row(0), 1, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Read));
        assert!(s.search.is_none() && s.here() == at(r"a\t") && s.query().is_none());
        s.listed(Ok(entries(&["x"])));
        assert_eq!(s.key(vk::LEFT, Modifiers { alt: true, ..NONE }), Some(Ask::Read));
        assert!(s.query().is_some() && s.field().is_none());
        s.part(entries(&["b.txt"]));
        s.found_more(entries(&[r"a\t"]));
        s.searched(Searched::default());
        assert_eq!(list(&s), r"a\t+ b.txt");
        // Elsewhere there is none.
        s.go(at("z"));
        assert!(s.search.is_none());
    }

    #[test]
    fn columns_become_rows_for_it_and_come_back() {
        let mut s = state();
        s.press(&Target::Kind, 1, NONE);
        s.press(&Target::Kind, 1, NONE);
        assert_eq!(s.kind(), Kind::Columns);
        s.act(Action::Find);
        assert_eq!((s.kind(), s.field().is_some()), (Kind::Details, true));
        write(&mut s, "t");
        s.part(entries(&[r"a\t"]));
        s.searched(Searched::default());
        s.press(&Target::Kind, 1, NONE);
        s.press(&Target::Kind, 1, NONE);
        assert_eq!(s.kind(), Kind::Details, "round without columns");
        s.press(&Target::SearchClose, 1, NONE);
        assert_eq!((s.kind(), s.search.is_none()), (Kind::Columns, true));
    }

    #[test]
    fn a_tab_keeps_its_search() {
        let mut s = found("t", &[r"a\t", "b.txt"]);
        s.key(vk::T, CTRL);
        assert!(s.search.is_none() && s.field().is_none());
        s.turn_to(0);
        assert!(s.query().is_some() && s.field().is_none());
    }
}
