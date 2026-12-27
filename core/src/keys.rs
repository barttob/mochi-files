//! `[keys]`: everything that can be done by name, its usual shortcut, and the ones the user wants instead.

use std::collections::{BTreeMap, HashMap};

use mochi_core::hotkey::{ALT, CTRL, Hotkey, WIN};
use serde::Deserialize;
use toml::Spanned;

/// Names as in files.toml, each with its usual shortcut, or "" where there is none.
pub const COMMANDS: [(&str, &str); 70] = [
    ("open", "Enter"),
    // In the Recycle Bin, where nothing opens, Enter does it.
    ("put_back", ""),
    // Space, which is no shortcut but a letter.
    ("preview", ""),
    ("open_tab", "Ctrl+Enter"),
    ("open_with", ""),
    ("cut", "Ctrl+X"),
    ("copy", "Ctrl+C"),
    ("copy_path", "Ctrl+Shift+C"),
    // F5 and F6 copy and move in other programs with two folders; here they have had other meanings.
    ("copy_over", "Shift+F5"),
    ("move_over", "Shift+F6"),
    ("unpack", ""),
    ("pack", ""),
    ("rename", "F2"),
    ("delete", "Delete"),
    ("delete_for_good", "Shift+Delete"),
    ("empty_bin", ""),
    ("add_to_pocket", ""),
    ("pin_to_box", ""),
    ("keep", "Ctrl+Shift+D"),
    ("count", "Ctrl+I"),
    ("sizes", "Ctrl+Shift+I"),
    ("terminal", ""),
    ("properties", "Alt+Enter"),
    ("windows_menu", ""),
    ("paste", "Ctrl+V"),
    ("new_folder", "Ctrl+Shift+N"),
    ("new_file", "Ctrl+Shift+F"),
    ("undo", "Ctrl+Z"),
    ("redo", "Ctrl+Y"),
    ("choose_all", "Ctrl+A"),
    ("choose_by", "Ctrl+Shift+A"),
    ("choose_others", ""),
    ("choose_copies", ""),
    ("refresh", "F5"),
    ("find", "Ctrl+F"),
    ("duplicates", ""),
    ("path", "Ctrl+L"),
    ("up", "Alt+Up"),
    ("back", "Alt+Left"),
    ("forward", "Alt+Right"),
    ("recycle_bin", ""),
    ("sort_name", ""),
    ("sort_modified", ""),
    ("sort_kind", ""),
    ("sort_size", ""),
    ("rows", "Ctrl+Shift+6"),
    ("grid", "Ctrl+Shift+2"),
    ("in_columns", "Ctrl+Shift+3"),
    ("columns", "Ctrl+Shift+H"),
    ("show_hidden", "Ctrl+H"),
    ("split", "Ctrl+Shift+S"),
    ("preview_beside", "Alt+P"),
    ("preview_wider", ""),
    ("preview_narrower", ""),
    ("next_page", ""),
    ("page_before", ""),
    ("play", ""),
    ("new_tab", "Ctrl+T"),
    ("close_tab", "Ctrl+W"),
    ("reopen_tab", "Ctrl+Shift+T"),
    ("pin_tab", "Ctrl+Shift+P"),
    ("name_tab", "Ctrl+Shift+R"),
    ("new_window", "Ctrl+N"),
    ("jobs", "Ctrl+J"),
    ("finish", ""),
    ("actions", "Ctrl+K"),
    ("settings", "Ctrl+Comma"),
    ("as_at_first", ""),
    ("update", ""),
    ("instead_of_explorer", ""),
];

/// What these do is not in the list, and stays.
const FIXED: [(&str, &str); 8] = [
    ("Ctrl+P", "pauses what is being copied"),
    ("Ctrl+Period", "stops what is being copied"),
    ("Ctrl+R", "tries again what went wrong"),
    ("F6", "goes to the other folder"),
    ("Shift+F10", "opens the short menu"),
    ("Alt+D", "types a path, as in every browser"),
    ("Alt+Space", "opens Windows' menu of the window"),
    ("Alt+F4", "closes the window"),
];

/// Only the shortcuts the user has written.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct Keys(BTreeMap<String, Spanned<String>>);

const ENTER: u16 = 0x0D;
const DELETE: u16 = 0x2E;
const INSERT: u16 = 0x2D;

fn parse(text: &str) -> Result<Hotkey, String> {
    // These do not write anything, so they need nothing held.
    for (name, vk) in [("enter", ENTER), ("delete", DELETE), ("insert", INSERT)] {
        if text.trim().eq_ignore_ascii_case(name) {
            return Ok(Hotkey { modifiers: 0, vk });
        }
    }
    Hotkey::parse(text)
}

/// The shortcut in `text` for the user's own use, or why it cannot be one.
fn allowed(text: &str) -> Result<Hotkey, String> {
    let key = parse(text)?;
    let function = (0x70..=0x87).contains(&key.vk);
    if key.modifiers & WIN != 0 {
        return Err("shortcuts with Win belong to Windows and Mochi Shell".into());
    }
    if let Some((fixed, does)) = FIXED.iter().find(|(fixed, _)| parse(fixed) == Ok(key)) {
        return Err(format!("{fixed} always {does}"));
    }
    match key.vk {
        ENTER | DELETE | INSERT => return Ok(key),
        _ if function => return Ok(key),
        // Tab, Escape, Backspace and Space.
        0x09 | 0x1B | 0x08 | 0x20 => {
            return Err(format!("{key} moves the keyboard, chooses or gives up, and cannot do anything else"));
        }
        // Arrows and what is beside them.
        0x21..=0x28 if key.modifiers & (ALT | CTRL) == ALT => return Ok(key),
        0x21..=0x28 => return Err(format!("{key} moves about in the list; with Alt alone it is free")),
        _ => {}
    }
    match key.modifiers & (ALT | CTRL) {
        0 => Err("a shortcut needs Ctrl or Alt, or it would be a letter that finds a name".into()),
        both if both == ALT | CTRL => {
            Err(format!("{key} is a letter on many keyboards, where Ctrl+Alt is the same as AltGr"))
        }
        _ => Ok(key),
    }
}

/// The usual shortcut of a command.
pub fn usual(name: &str) -> Option<Hotkey> {
    let (_, shortcut) = COMMANDS.iter().find(|(command, _)| *command == name)?;
    parse(shortcut).ok()
}

impl Keys {
    /// The shortcut of a command: the user's, or else the usual one.
    pub fn of(&self, name: &str) -> Option<Hotkey> {
        match self.0.get(name) {
            Some(written) => parse(written.get_ref()).ok(),
            None => usual(name),
        }
    }

    /// The command that `key` stands for.
    pub fn command(&self, key: Hotkey) -> Option<&'static str> {
        COMMANDS.iter().map(|(name, _)| *name).find(|name| self.of(name) == Some(key))
    }

    /// The first mistake, with its place in the file.
    pub fn check(&self) -> Result<(), (usize, String)> {
        for (name, written) in &self.0 {
            let at = |problem: String| (written.span().start, problem);
            if !COMMANDS.iter().any(|(command, _)| command == name) {
                return Err(at(format!("there is nothing called {name} to do")));
            }
            if !written.get_ref().trim().is_empty() {
                allowed(written.get_ref()).map_err(at)?;
            }
        }
        let mut taken: HashMap<Hotkey, &str> = HashMap::new();
        for (name, _) in COMMANDS {
            let Some(key) = self.of(name) else { continue };
            if let Some(other) = taken.insert(key, name) {
                // One of the two is written, since the usual ones differ.
                let (ours, theirs) = if self.0.contains_key(name) { (name, other) } else { (other, name) };
                let problem = format!("{key} is that of {theirs} already; give that one another, or \"\" for none");
                return Err((self.0[ours].span().start, problem));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn keys(text: &str) -> Result<Keys, String> {
        Config::parse(&format!("[keys]\n{text}"))
            .map(|config| config.keys)
            .map_err(|e| format!("{}: {}", e.line, e.message))
    }

    fn command(keys: &Keys, key: &str) -> Option<&'static str> {
        keys.command(parse(key).unwrap())
    }

    #[test]
    fn only_what_is_written_changes() {
        let keys = keys("terminal = 'ctrl + shift + E'\nrename = 'Ctrl+F2'\nundo = ''").unwrap();
        assert_eq!(command(&keys, "Ctrl+Shift+E"), Some("terminal"));
        assert_eq!((command(&keys, "Ctrl+F2"), command(&keys, "F2")), (Some("rename"), None));
        assert_eq!((command(&keys, "Ctrl+Z"), keys.of("undo")), (None, None));
        assert_eq!(command(&keys, "Ctrl+C"), Some("copy"));
    }

    #[test]
    fn two_may_change_places() {
        let keys = keys("copy = 'Ctrl+X'\ncut = 'Ctrl+C'").unwrap();
        assert_eq!((command(&keys, "Ctrl+X"), command(&keys, "Ctrl+C")), (Some("copy"), Some("cut")));
    }

    #[test]
    fn mistakes_name_their_line_and_say_why() {
        for (text, line, words) in [
            ("dance = 'Ctrl+D'", 2, "nothing called dance"),
            ("rename = 'F2'\nterminal = 'Ctrl+J'", 3, "that of jobs already"),
            ("actions = 'F2'", 2, "that of rename already"),
            ("terminal = 'F9'\nrows = 'f9'", 3, "that of terminal already"),
            ("terminal = 'Win+E'", 2, "belong to Windows"),
            ("terminal = 'E'", 2, "needs"),
            ("terminal = 'Shift+E'", 2, "finds a name"),
            ("terminal = 'Ctrl+Alt+E'", 2, "AltGr"),
            ("terminal = 'Ctrl+R'", 2, "always tries again"),
            ("terminal = 'Ctrl+Down'", 2, "moves about"),
            ("terminal = 'Ctrl+Tab'", 2, "cannot do anything else"),
            ("terminal = 'Ctrl+Banana'", 2, "not a key"),
        ] {
            let problem = keys(text).unwrap_err();
            assert!(problem.starts_with(&format!("{line}: ")) && problem.contains(words), "{text}: {problem}");
        }
    }

    #[test]
    fn the_usual_ones_could_be_written_too() {
        for (name, shortcut) in COMMANDS {
            assert_eq!(usual(name).map_or(String::new(), |key| key.to_string()), shortcut);
            assert!(shortcut.is_empty() || allowed(shortcut).is_ok(), "{name}");
        }
        Keys::default().check().unwrap();
    }
}
