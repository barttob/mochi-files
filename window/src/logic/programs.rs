//! "Open with": the programs that Windows has for a file, in a list of our own.

use std::path::{Path, PathBuf};

use files_services::shell::Program;
use mochi_ui::edit::Modifiers;

use super::{Ask, At, Menu, State, vk};

/// The programs to open a file with.
#[derive(Clone, Debug)]
pub struct Programs {
    path: PathBuf,
    pub at: At,
    /// None until Windows has said which.
    pub all: Option<Vec<Program>>,
    /// The one with the keyboard on it. After the last comes the choice of any other.
    pub line: usize,
}

impl Programs {
    /// What comes after the programs.
    pub const OTHER: &str = "Another program…";

    /// The name of the file.
    pub fn name(&self) -> String {
        self.path.file_name().unwrap_or(self.path.as_os_str()).to_string_lossy().into_owned()
    }

    /// The lines, none until it is known which there are.
    pub fn lines(&self) -> Vec<&str> {
        let Some(all) = &self.all else { return Vec::new() };
        all.iter().map(|program| program.name.as_str()).chain([Self::OTHER]).collect()
    }
}

impl State {
    /// The programs, while they are shown.
    pub fn programs(&self) -> Option<&Programs> {
        if let Some(Menu::Programs(programs)) = &self.menu { Some(programs) } else { None }
    }

    fn programs_mut(&mut self) -> Option<&mut Programs> {
        if let Some(Menu::Programs(programs)) = &mut self.menu { Some(programs) } else { None }
    }

    /// Shows the programs for `path`, once it is known which there are.
    pub(super) fn ask_for_programs(&mut self, path: PathBuf, at: At) -> Option<Ask> {
        self.menu = Some(Menu::Programs(Programs { path: path.clone(), at, all: None, line: 0 }));
        Some(Ask::Programs(path))
    }

    /// These are the programs for `path`.
    pub fn programs_found(&mut self, path: &Path, all: Vec<Program>) {
        if let Some(programs) = self.programs_mut().filter(|programs| programs.path == path) {
            programs.all = Some(all);
        }
    }

    pub fn put_on_program(&mut self, line: usize) {
        if let Some(programs) = self.programs_mut() {
            programs.line = line;
        }
    }

    /// Opens the file with the program on this line, or has Windows ask with which.
    pub(super) fn open_with(&mut self, line: usize) -> Option<Ask> {
        let Programs { path, all, .. } = self.programs()?.clone();
        let program = all?.get(line).map(|program| program.id.clone());
        self.menu = None;
        Some(Ask::OpenWith(path, program))
    }

    /// A key while the programs are shown. None when it means what it always does.
    pub(super) fn programs_key(&mut self, key: u16, held: Modifiers) -> Option<Option<Ask>> {
        let programs = self.programs_mut()?;
        let last = programs.lines().len().saturating_sub(1);
        match key {
            _ if held.ctrl || held.alt => {
                self.menu = None;
                return None;
            }
            vk::UP => programs.line = programs.line.saturating_sub(1),
            vk::DOWN => programs.line = (programs.line + 1).min(last),
            vk::HOME => programs.line = 0,
            vk::END => programs.line = last,
            vk::ENTER => {
                let line = programs.line;
                return Some(self.open_with(line));
            }
            vk::ESCAPE | vk::TAB => self.menu = None,
            _ => {}
        }
        Some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Action, Target};
    use files_core::entry::Entry;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };

    fn asked() -> (State, PathBuf) {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.listed(Ok(vec![Entry::new("c.txt".into(), false, 0, 0, false)]));
        state.right_click(Some(&Target::Row(0)), (300.0, 100.0));
        let path = PathBuf::from(r"C:\work\c.txt");
        assert_eq!(state.press(&Target::Act(Action::OpenWith), 1, NONE), Some(Ask::Programs(path.clone())));
        (state, path)
    }

    fn found() -> Vec<Program> {
        ["Notepad", "Code"].map(|name| Program { name: name.into(), id: format!("{name}.exe").into() }).into()
    }

    #[test]
    fn a_file_opens_with_the_program_chosen_or_windows_asks() {
        let (mut s, path) = asked();
        assert_eq!(s.key(vk::ENTER, NONE), None, "before it is known which there are");
        assert_eq!(s.programs().unwrap().at, At::Pointer(300.0, 100.0));
        s.programs_found(&path, found());
        s.key(vk::DOWN, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::OpenWith(path, Some("Code.exe".into()))));
        assert!(s.menu.is_none());

        let (mut s, path) = asked();
        s.programs_found(&path, found());
        s.key(vk::END, NONE);
        s.key(vk::DOWN, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::OpenWith(path, None)));
    }

    #[test]
    fn programs_that_come_late_open_nothing_again() {
        let (mut s, path) = asked();
        s.programs_found(Path::new(r"C:\work\other.txt"), found());
        assert!(s.programs().unwrap().all.is_none(), "of another file");
        s.key(vk::ESCAPE, NONE);
        s.programs_found(&path, found());
        assert!(s.menu.is_none());
    }
}
