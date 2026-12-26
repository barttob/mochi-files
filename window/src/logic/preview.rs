//! What is in the file under the cursor, over the list, for as long as the user wants to see it. It goes with the cursor.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::entry::Entry;
use files_services::Seen;
use mochi_ui::edit::Modifiers;

use super::{Area, State, vk};

/// The file whose contents are shown.
#[derive(Clone, Debug)]
pub struct Front {
    pub entry: Entry,
    /// None while it takes long to look into it.
    pub seen: Option<Seen>,
}

#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// What is to be shown, by its name and date: a file that changes is looked into again.
    on: Option<(OsString, i64)>,
    /// What is shown. The last one stays until the next is there, so that nothing flashes; none at first.
    front: Option<Front>,
    /// Of a text: how many lines are above those in sight, and how many there is room for.
    above: f64,
    fits: usize,
}

impl Preview {
    pub fn front(&self) -> Option<&Front> {
        self.front.as_ref()
    }

    fn lines(&self) -> usize {
        match self.front.as_ref().and_then(|front| front.seen.as_ref()) {
            Some(Seen::Text { lines, .. }) => lines.len(),
            _ => 0,
        }
    }

    /// The first line in sight.
    pub fn first(&self) -> usize {
        self.above.round() as usize
    }

    /// There is room for so many lines.
    pub fn fit(&mut self, fits: usize) {
        self.fits = fits;
        self.scroll(0.0);
    }

    pub fn scroll(&mut self, by: f64) {
        self.above = (self.above + by).clamp(0.0, self.lines().saturating_sub(self.fits) as f64);
    }

    fn show(&mut self, entry: Entry, seen: Option<Seen>) {
        // One that is written to while it is read stays where it was.
        if self.front.as_ref().is_none_or(|front| front.entry.file_name() != entry.file_name()) {
            self.above = 0.0;
        }
        self.front = Some(Front { entry, seen });
        self.scroll(0.0);
    }
}

impl State {
    /// Whether there is something to show: a file or folder under the cursor.
    pub(super) fn may_preview(&self) -> bool {
        !self.arriving && self.cursor.is_some_and(|cursor| cursor < self.entries.len())
    }

    /// Shows what is in the file under the cursor, or no longer.
    pub(super) fn turn_preview(&mut self) {
        self.preview = if self.preview.is_none() && self.may_preview() { Some(Preview::default()) } else { None };
        self.area = Area::List;
    }

    /// The file to look into when the cursor is on another than before, with its date. Each is given once.
    pub fn follow_preview(&mut self) -> Option<(PathBuf, i64)> {
        let mut preview = self.preview.take().filter(|_| self.may_preview())?;
        let entry = &self.entries[self.cursor?];
        let on = Some((entry.file_name().to_os_string(), entry.modified));
        let mut ask = None;
        if preview.on != on {
            preview.on = on;
            if entry.folder {
                preview.show(entry.clone(), Some(Seen::Nothing));
            } else {
                ask = Some((self.here().join(entry.file_name()), entry.modified));
            }
        }
        self.preview = Some(preview);
        ask
    }

    /// This is in the file at `path`, as it was at `modified`.
    pub fn previewed(&mut self, path: &Path, modified: i64, seen: Seen) {
        if path.parent() == Some(self.here()) {
            self.show_seen(Some((path.file_name().map(Into::into).unwrap_or_default(), modified)), Some(seen));
        }
    }

    /// It takes long: the user is to see that the key was heard.
    pub fn preview_is_late(&mut self) {
        let on = self.preview.as_ref().and_then(|preview| preview.on.clone());
        let front = self.preview.as_ref().and_then(|preview| preview.front.as_ref());
        if front.is_none_or(|front| Some((front.entry.file_name().into(), front.entry.modified)) != on) {
            self.show_seen(on, None);
        }
    }

    fn show_seen(&mut self, of: Option<(OsString, i64)>, seen: Option<Seen>) {
        let Some(index) = of.as_ref().and_then(|(name, _)| self.position(name)) else { return };
        let entry = self.entries[index].clone();
        if let Some(preview) = self.preview.as_mut().filter(|preview| preview.on == of) {
            preview.show(entry, seen);
        }
    }

    /// What is shown, in words; None while nothing is.
    pub fn preview_words(&self) -> Option<String> {
        let front = self.preview.as_ref()?.front()?;
        Some(match &front.seen {
            None => "Looking into it…".into(),
            Some(Seen::Online) => "Only online: opening it downloads it".into(),
            Some(Seen::Nothing) if front.entry.folder => "Folder".into(),
            Some(Seen::Nothing) => "There is nothing to show of it".into(),
            Some(Seen::Text { lines, .. }) if lines.is_empty() => "Empty".into(),
            Some(Seen::Text { lines, cut: false }) if lines.len() == 1 => "1 line".into(),
            Some(Seen::Text { lines, cut: false }) => format!("{} lines", lines.len()),
            Some(Seen::Text { lines, .. }) => format!("The first {} lines", lines.len()),
            Some(Seen::Picture { pages: Some(1), .. }) => "1 page".into(),
            Some(Seen::Picture { pages: Some(pages), .. }) => format!("The first of {pages} pages"),
            Some(Seen::Picture { whole: (0, _), .. }) => "As Windows shows it".into(),
            Some(Seen::Picture { whole: (w, h), .. }) => format!("{w} × {h}"),
        })
    }

    /// A key while it is shown. False when it means what it always does.
    pub(super) fn preview_key(&mut self, key: u16, held: Modifiers) -> bool {
        let Some(preview) = &mut self.preview else { return false };
        let page = preview.fits.max(2) as f64 - 1.0;
        let reads = preview.lines() > preview.fits;
        match key {
            vk::ESCAPE => {
                self.preview = None;
                return true;
            }
            vk::PAGE_UP if reads => preview.scroll(-page),
            vk::PAGE_DOWN if reads => preview.scroll(page),
            // These go on to other files, or do something with this one.
            vk::PAGE_UP | vk::PAGE_DOWN | vk::END | vk::HOME | vk::LEFT | vk::UP | vk::RIGHT | vk::DOWN
                if !held.alt =>
            {
                return false;
            }
            vk::DELETE | vk::ENTER | vk::F5 if !held.alt => return false,
            vk::C | vk::X | vk::Y | vk::Z | vk::A | vk::P | vk::PERIOD if held.ctrl => return false,
            // Everything else shows something of its own.
            _ => {
                self.preview = None;
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Ask, Target};
    use files_core::changes::Change;
    use std::sync::Arc;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn entry(name: &str, modified: i64) -> Entry {
        Entry::new(name.into(), !name.contains('.'), 0, modified, false)
    }

    fn state() -> State {
        let mut s = State::new(r"C:\work".into());
        s.fit(320.0);
        s.widen(850.0);
        s.listed(Ok(["a", "b.txt", "c.jpg", "d.jpg"].map(|name| entry(name, 1)).into()));
        s
    }

    fn at(name: &str) -> PathBuf {
        PathBuf::from(r"C:\work").join(name)
    }

    fn space(s: &mut State) {
        s.type_char(' ', Instant::now());
    }

    fn text(lines: usize) -> Seen {
        Seen::Text { lines: Arc::new(vec!["x".into(); lines]), cut: false }
    }

    fn shown(s: &State) -> &str {
        s.preview.as_ref().and_then(|preview| preview.front()).map_or("", |front| &front.entry.name)
    }

    #[test]
    fn space_shows_the_chosen_file_and_arrows_go_on() {
        let mut s = state();
        s.press(&Target::Row(1), 1, NONE);
        space(&mut s);
        assert_eq!(s.follow_preview(), Some((at("b.txt"), 1)));
        assert_eq!((s.follow_preview(), shown(&s)), (None, ""), "asked once, and nothing is there yet");
        s.previewed(&at("b.txt"), 1, text(3));
        assert_eq!((shown(&s), s.preview_words().as_deref()), ("b.txt", Some("3 lines")));
        s.key(vk::DOWN, NONE);
        s.key(vk::DOWN, NONE);
        assert_eq!(s.follow_preview(), Some((at("d.jpg"), 1)));
        s.previewed(&at("c.jpg"), 1, Seen::Nothing);
        assert_eq!(shown(&s), "b.txt", "the last one stays until the next is there");
        s.preview_is_late();
        assert_eq!((shown(&s), s.preview_words().as_deref()), ("d.jpg", Some("Looking into it…")));
        s.previewed(&at("d.jpg"), 1, Seen::Online);
        s.preview_is_late();
        assert!(s.preview_words().unwrap().starts_with("Only online"));
        s.key(vk::HOME, NONE);
        assert_eq!((s.follow_preview(), shown(&s)), (None, "a"), "nobody looks into a folder");
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Read), "and Enter opens it");
        assert!(s.preview.is_none());
    }

    #[test]
    fn space_or_escape_closes_it_and_what_is_chosen_stays() {
        let mut s = state();
        s.press(&Target::Row(2), 1, NONE);
        for close in [vk::ESCAPE, vk::F2] {
            space(&mut s);
            assert!(s.preview.is_some());
            s.key(close, NONE);
            assert!(s.preview.is_none() && s.chosen.count == 1);
        }
        s.key(vk::ESCAPE, NONE);
        space(&mut s);
        space(&mut s);
        assert!(s.preview.is_none() && s.chosen.count == 1);
    }

    #[test]
    fn space_still_chooses_what_is_not_chosen_and_ctrl_space_either_way() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::DOWN, CTRL);
        space(&mut s);
        assert!(s.preview.is_none() && s.chosen.count == 2);
        s.key(vk::SPACE, CTRL);
        assert_eq!(s.chosen.count, 1);
        s.key(vk::SPACE, CTRL);
        assert_eq!(s.chosen.count, 2);
        space(&mut s);
        assert_eq!(s.follow_preview(), Some((at("b.txt"), 1)), "of several the one under the cursor");
    }

    #[test]
    fn a_text_is_read_by_pages_and_stays_where_it_is_when_the_file_changes() {
        let mut s = state();
        s.press(&Target::Row(1), 1, NONE);
        space(&mut s);
        s.follow_preview();
        s.previewed(&at("b.txt"), 1, text(100));
        s.preview.as_mut().unwrap().fit(10);
        s.key(vk::PAGE_DOWN, NONE);
        s.key(vk::PAGE_DOWN, NONE);
        let first = |s: &State| s.preview.as_ref().unwrap().first();
        assert_eq!((first(&s), s.cursor), (18, Some(1)));
        s.changed(vec![Change::Is(entry("b.txt", 2))]);
        assert_eq!(s.follow_preview(), Some((at("b.txt"), 2)));
        s.previewed(&at("b.txt"), 1, text(5));
        assert_eq!(s.preview_words().as_deref(), Some("100 lines"), "that was the old one");
        s.previewed(&at("b.txt"), 2, text(101));
        assert_eq!(first(&s), 18);
        s.preview.as_mut().unwrap().scroll(1000.0);
        assert_eq!(first(&s), 91);
        s.key(vk::DOWN, NONE);
        s.follow_preview();
        s.previewed(&at("c.jpg"), 1, text(100));
        assert_eq!(first(&s), 0);
        s.changed(["b.txt", "c.jpg", "d.jpg", "a"].map(|name| Change::Gone(name.into())).into());
        assert_eq!(s.follow_preview(), None);
        assert!(s.preview.is_none(), "there is nothing left");
    }
}
