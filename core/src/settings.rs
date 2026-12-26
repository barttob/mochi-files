//! The options of files.toml as the settings window shows them, and changing one of them in the text of the file: everything
//! else in it, the user's comments above all, stays as it is.

use mochi_core::edit;

use crate::config::{Config, TEMPLATE};

/// How an option is set.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Switch(fn(&Config) -> bool),
    Number {
        get: fn(&Config) -> f32,
        least: f32,
        most: f32,
        step: f32,
    },
    /// One of these texts, each with what it is to people; the first is the default. What the user wrote may be another.
    Choice {
        get: fn(&Config) -> &str,
        all: &'static [(&'static str, &'static str)],
    },
}

/// An option, where it is in files.toml and what it is to people.
#[derive(Clone, Copy, Debug)]
pub struct Setting {
    pub table: &'static str,
    pub key: &'static str,
    pub title: &'static str,
    pub help: &'static str,
    pub kind: Kind,
}

/// Those that belong together, with their name.
pub type Group = (&'static str, &'static [Setting]);

const fn switch(
    table: &'static str,
    key: &'static str,
    title: &'static str,
    help: &'static str,
    get: fn(&Config) -> bool,
) -> Setting {
    Setting { table, key, title, help, kind: Kind::Switch(get) }
}

const fn rule(key: &'static str, title: &'static str, help: &'static str, get: fn(&Config) -> &str) -> Setting {
    let all = &[
        ("", "As usual"),
        ("grid", "A grid"),
        ("grid by modified down", "A grid, newest first"),
        ("rows by modified down", "Rows, newest first"),
        ("rows by size down", "Rows, largest first"),
    ];
    Setting { table: "rules", key, title, help, kind: Kind::Choice { get, all } }
}

/// All but the shortcuts, which `keys::COMMANDS` lists, and rules for single folders.
pub const GROUPS: [Group; 6] = [
    (
        "Folders",
        &[
            switch("view", "hidden", "Hidden files", "Show them, paler than others", |c| c.view.hidden),
            switch(
                "view",
                "remember",
                "Remember each folder",
                "Its view, order and columns are there again the next time. Off deletes what was remembered",
                |c| c.view.remember,
            ),
            switch(
                "view",
                "archives",
                "ZIP and TAR files open like folders",
                "Off leaves them to their program",
                |c| c.view.archives,
            ),
            switch(
                "view",
                "thumbnails",
                "Pictures in grids",
                "Photos, films, PDFs and songs show what is in them",
                |c| c.view.thumbnails,
            ),
            switch(
                "view",
                "preview",
                "Preview beside the list",
                "What is in the file under the cursor, in every new window",
                |c| c.view.preview,
            ),
            Setting {
                table: "view",
                key: "row_height",
                title: "Height of rows",
                help: "32 is usual. Less shows more files at once",
                kind: Kind::Number { get: |c| *c.view.row_height.get_ref(), least: 24.0, most: 64.0, step: 2.0 },
            },
        ],
    ),
    (
        "Folders by what is in them",
        &[
            rule(
                "pictures",
                "Mostly pictures",
                "Holds for folders you have not shown in another way. files.toml can say more, also for single folders",
                |c| c.rules.written("pictures"),
            ),
            rule("films", "Mostly films", "", |c| c.rules.written("films")),
            rule("music", "Mostly music", "", |c| c.rules.written("music")),
            rule("documents", "Mostly documents", "", |c| c.rules.written("documents")),
        ],
    ),
    (
        "Tabs",
        &[
            switch(
                "tabs",
                "restore",
                "Bring back the tabs of last time",
                "Off begins with one tab, and deletes the list of the last ones",
                |c| c.tabs.restore,
            ),
            switch("tabs", "sidebar", "Tabs in the sidebar", "Below the places, for those who have many", |c| {
                c.tabs.sidebar
            }),
        ],
    ),
    (
        "Finding files",
        &[switch(
            "find",
            "index",
            "Find files at once, with an index",
            "Keeps the names of all files on this PC only: about 55 MB for each million, on the disk and in memory while a window is open. Off deletes them",
            |c| c.find.index,
        )],
    ),
    (
        "With Mochi Shell",
        &[
            switch(
                "shell",
                "peek",
                "The Blob tells of long jobs",
                "When one is over, or waits for an answer, and you are elsewhere",
                |c| c.shell.peek,
            ),
            switch(
                "shell",
                "jobs",
                "Keep jobs.txt",
                "What is going on, in one line, for a Bit of your own. docs/config.md says how",
                |c| c.shell.jobs,
            ),
        ],
    ),
    (
        "Updates",
        &[switch(
            "updates",
            "daily",
            "Look for a newer version once a day",
            "Asks GitHub. It is installed only after a click",
            |c| c.updates.daily,
        )],
    ),
];

pub fn all() -> impl Iterator<Item = &'static Setting> {
    GROUPS.iter().flat_map(|(_, settings)| *settings)
}

/// A value to write into files.toml, as it is written there; None to take the option out, which gives it its default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub table: &'static str,
    pub key: &'static str,
    pub value: Option<String>,
}

impl Change {
    /// The shortcut of a command; None for its usual one.
    pub fn shortcut(command: &'static str, key: Option<&str>) -> Self {
        Self { table: "keys", key: command, value: key.map(edit::string) }
    }

    /// `text` with it, or why not. A file with a mistake in it is not changed: what it means is not known.
    pub fn make(&self, text: &str) -> Result<String, String> {
        Config::parse(text).map_err(|error| format!("files.toml line {}: {}", error.line, error.message))?;
        let text = if text.trim().is_empty() { TEMPLATE } else { text };
        let out = match &self.value {
            Some(value) => edit::set(text, self.table, self.key, value),
            None => edit::remove(text, self.table, self.key),
        };
        Config::parse(&out).map(|_| out).map_err(|error| error.message)
    }
}

/// Whether `text` says something about an option, be it the default.
pub fn is_written(text: &str, table: &str, key: &str) -> bool {
    edit::remove(text, table, key).lines().count() != text.lines().count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(table: &'static str, key: &'static str, value: Option<&str>) -> Change {
        Change { table, key, value: value.map(Into::into) }
    }

    #[test]
    fn every_option_is_there_and_does_what_it_says() {
        // The template has every option, commented out.
        let mut table = "";
        for line in TEMPLATE.lines().filter_map(|line| line.strip_prefix("# ")) {
            if let Some((name, _)) = line.strip_prefix('[').and_then(|line| line.split_once(']')) {
                table = name;
            } else if let Some((key, _)) = line.split_once(" = ").filter(|(key, _)| !key.contains(' ')) {
                let listed = all().any(|setting| (setting.table, setting.key) == (table, key));
                assert!(
                    listed || table == "keys" || key.starts_with('"'),
                    "[{table}] {key} is not in the settings window"
                );
            }
        }
        for setting in all() {
            let default = Config::default();
            match setting.kind {
                Kind::Switch(get) => {
                    let other = (!get(&default)).to_string();
                    let text = change(setting.table, setting.key, Some(&other)).make("").unwrap();
                    let config = Config::parse(&text).unwrap();
                    assert_eq!(get(&config), !get(&default), "{}", setting.key);
                    let others = all().filter(|other| other.key != setting.key || other.table != setting.table);
                    for other in others {
                        if let Kind::Switch(get) = other.kind {
                            assert_eq!(get(&config), get(&default), "{} changes {}", setting.key, other.key);
                        }
                    }
                }
                Kind::Choice { get, all } => {
                    assert_eq!(get(&default), all[0].0);
                    for (value, _) in &all[1..] {
                        let written = edit::string(value);
                        let text = change(setting.table, setting.key, Some(&written)).make("").unwrap();
                        assert_eq!(get(&Config::parse(&text).unwrap()), *value);
                    }
                }
                Kind::Number { get, least, most, .. } => {
                    for value in [least, most] {
                        let text = change(setting.table, setting.key, Some(&value.to_string())).make("").unwrap();
                        assert_eq!(get(&Config::parse(&text).unwrap()), value);
                    }
                    assert!(change(setting.table, setting.key, Some(&(most + 1.0).to_string())).make("").is_err());
                }
            }
        }
    }

    #[test]
    fn what_the_user_wrote_stays() {
        let text = "# mine\r\n[view]\r\nhidden = true   # for work\r\n\r\n[keys]\r\nrename = 'Ctrl+E' # as in vim\r\n";
        let off = change("view", "hidden", Some("false")).make(text).unwrap();
        assert_eq!(off, text.replace("hidden = true ", "hidden = false "));
        assert_eq!(
            change("view", "hidden", None).make(text).unwrap(),
            text.replace("hidden = true   # for work\r\n", "")
        );
        assert!(is_written(text, "view", "hidden") && !is_written(text, "view", "remember"));
        let keys = Change::shortcut("terminal", Some("Ctrl+Shift+E")).make(text).unwrap();
        assert!(keys.contains("# as in vim") && keys.contains("terminal = \"Ctrl+Shift+E\""));
    }

    #[test]
    fn nothing_is_written_that_would_not_work() {
        let taken = Change::shortcut("terminal", Some("F2")).make("").unwrap_err();
        assert!(taken.contains("that of rename already"), "{taken}");
        let broken = change("view", "hidden", Some("true")).make("[view]\nhiden = 1").unwrap_err();
        assert!(broken.starts_with("files.toml line 2: "), "{broken}");
    }
}
