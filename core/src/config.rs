//! files.toml: Mochi Files' own settings. How things look is not among them: that is Mochi Shell's `[glaze]`.
//!
//! Every table refuses names it does not know and checks its values, so a mistake is shown with its line and the last
//! settings that worked stay.

use mochi_core::config::ConfigError;
use serde::Deserialize;
use toml::Spanned;

use crate::keys::Keys;
use crate::rules::Rules;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Config {
    pub view: View,
    pub rules: Rules,
    pub tabs: Tabs,
    pub find: Find,
    pub shell: Shell,
    pub updates: Updates,
    pub keys: Keys,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Updates {
    /// GitHub is asked once a day for a newer version. Without it only when the user asks.
    pub daily: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Find {
    /// The names on the drives are kept, so that finding files takes no time.
    pub index: bool,
}

/// Together with Mochi Shell, while it runs.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Shell {
    /// The Blob shows for a moment that a long job is over, when another window is in front.
    pub peek: bool,
    /// What is going on is kept in jobs.txt, for a Bit of the user's own.
    pub jobs: bool,
}

impl Default for Shell {
    fn default() -> Self {
        Self { peek: true, jobs: false }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Tabs {
    /// The tabs of the last window are there again in the next.
    pub restore: bool,
    /// They are in the sidebar, below one another, instead of in the title strip.
    pub sidebar: bool,
}

impl Default for Tabs {
    fn default() -> Self {
        Self { restore: true, sidebar: false }
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct View {
    /// Show hidden files and folders.
    pub hidden: bool,
    /// How tall a row is, DIPs.
    pub row_height: Spanned<f32>,
    /// Folders are shown the next time as they were shown last, and with the same columns.
    pub remember: bool,
    /// Pictures of what is in files, in a grid.
    pub thumbnails: bool,
    /// What is in the file under the cursor is shown beside the list.
    pub preview: bool,
    /// ZIP files open like folders.
    pub archives: bool,
}

impl Default for View {
    fn default() -> Self {
        let row_height = Spanned::new(0..0, 32.0);
        Self { hidden: false, row_height, remember: true, thumbnails: true, preview: false, archives: true }
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(text).map_err(|error| {
            let at = error.span().map_or(0, |span| span.start);
            ConfigError::at(text, at, error.message())
        })?;
        let height = *config.view.row_height.get_ref();
        if !(24.0..=64.0).contains(&height) {
            let at = config.view.row_height.span().start;
            return Err(ConfigError::at(text, at, format!("row_height must be from 24 to 64, not {height}")));
        }
        config.keys.check().map_err(|(at, problem)| ConfigError::at(text, at, problem))?;
        config.rules.check().map_err(|(at, problem)| ConfigError::at(text, at, problem))?;
        Ok(config)
    }
}

/// What a new files.toml holds: every option at its default and what it does, switched off.
pub const TEMPLATE: &str = r#"# files.toml: Mochi Files settings. Saved changes apply at once.
# Every option is here with its default. To change one, take away the # before it and before the [name] above it.
# The settings window (Ctrl+,) does that too. A mistake is shown with its line, and the last settings that worked stay.
# Colours, corners, fonts and motion are Mochi Shell's: [glaze] in mochi.toml, or Mochi Tune.

# How folders are shown.
# [view]
# hidden = false                # true shows hidden files and folders, paler; Ctrl+H does it for one window
# row_height = 32               # how tall a row is: 24 to 64 DIPs
# remember = true               # each folder's own view and order, and the columns, after a restart too; false forgets
# thumbnails = true             # in a grid, pictures, films, PDFs and songs with a cover show that instead of an icon
# preview = false               # what is in the file under the cursor, beside the list; Alt+P does it for one window
# archives = true               # ZIP and TAR files open like folders; false leaves them to their program

# Folders you have not shown in another way yourself, by what two of three files in them are, or by where they are.
# A rule has up to three parts, and "" is none:
#   rows or grid
#   by name, modified, kind or size, with down after it for the largest or newest first
#   with the columns to show: modified, kind, size, or only name for none beside it
# For one: "grid by modified down", "rows with size" or "rows by modified down with modified size"
# [rules]
# pictures = ""                 # folders with mostly pictures
# films = ""                    # folders with mostly films
# music = ""                    # folders with mostly music
# documents = ""                # folders with mostly documents
# "C:\\Scans" = ""              # this folder and those in it; the nearest one counts, and goes before what is in it

# [tabs]
# restore = true                # open the tabs of the last window again; false begins with one and keeps no list
# sidebar = false               # true shows the tabs in the sidebar, below the places, for those who have many

# Finding files with Ctrl+F.
# [find]
# Keeps the names of all files on your drives, on this PC only, and finds them at once. For each million files that is
# about 55 MB on the disk, and in memory while a window is open. false deletes them.
# index = false

# Together with Mochi Shell, while that runs.
# [shell]
# peek = true                   # the Blob says that a long job is over or waits for an answer, when you are elsewhere
# jobs = false                  # keep jobs.txt, which says what is going on, for a Bit of your own; see docs/config.md

# [updates]
# daily = false                 # ask GitHub once a day for a newer version, which is installed only after a click

# Shortcuts. Only what you write changes, and "" is none. Two cannot have the same one.
# One is Ctrl, Alt or Shift and a letter, a digit, F1 to F24, Enter, Delete, Insert, Comma, Minus, Plus, Period or
# Backtick, joined with +, for one "Ctrl+Shift+E". Letters need Ctrl or Alt. Arrows, Home, End, PageUp and PageDown
# need Alt alone. Win, and Ctrl+Alt with a letter, cannot be used.
# [keys]
# open = "Enter"                    # open what is chosen
# put_back = ""                     # in the Recycle Bin: put what is chosen back to where it was; Enter does it too
# preview = ""                      # show what is in the chosen file, or no longer; Space always does it too
# open_tab = "Ctrl+Enter"           # open the folder in a new tab
# open_with = ""                    # choose a program for the file
# cut = "Ctrl+X"                    # cut
# copy = "Ctrl+C"                   # copy
# copy_path = "Ctrl+Shift+C"        # copy the paths as text
# copy_over = "Shift+F5"            # copy what is chosen to the other of two folders side by side
# move_over = "Shift+F6"            # move what is chosen to the other of two folders side by side
# unpack = ""                       # unpack ZIP and TAR files beside themselves
# pack = ""                         # make a ZIP file of what is chosen
# rename = "F2"                     # another name, or names for several
# delete = "Delete"                 # into the Recycle Bin
# delete_for_good = "Shift+Delete"  # for good, after a question
# empty_bin = ""                    # in the Recycle Bin: delete everything in it for good, after a question
# add_to_pocket = ""                # put into Mochi Shell's Pocket
# pin_to_box = ""                   # pin a program or folder to Mochi Shell's Box
# keep = "Ctrl+Shift+D"             # keep the folder in the sidebar
# count = "Ctrl+I"                  # count the size of folders
# sizes = "Ctrl+Shift+I"            # show what takes room in a folder, as a picture
# terminal = ""                     # open a terminal
# properties = "Alt+Enter"          # Windows' properties
# windows_menu = ""                 # Windows' own menu
# paste = "Ctrl+V"                  # paste
# new_folder = "Ctrl+Shift+N"       # new folder
# new_file = "Ctrl+Shift+F"         # new text file
# undo = "Ctrl+Z"                   # undo
# redo = "Ctrl+Y"                   # do again
# choose_all = "Ctrl+A"             # choose everything
# choose_by = "Ctrl+Shift+A"        # choose what fits the words you type
# choose_others = ""                # choose everything that is not chosen, and nothing else
# choose_copies = ""                # among duplicates: choose all but one of each
# refresh = "F5"                    # read the folder again
# find = "Ctrl+F"                   # find files in the folder and below
# duplicates = ""                   # find files that are there more than once, in the folder and below
# path = "Ctrl+L"                   # type a path; Alt+D always does it too
# up = "Alt+Up"                     # the folder above
# back = "Alt+Left"                 # back
# forward = "Alt+Right"             # forward
# recycle_bin = ""                  # show the Recycle Bin
# sort_name = ""                    # sort by name; again turns the order round
# sort_modified = ""                # the same by date
# sort_kind = ""                    # the same by kind
# sort_size = ""                    # the same by size
# rows = "Ctrl+Shift+6"             # show as rows
# grid = "Ctrl+Shift+2"             # show as a grid
# in_columns = "Ctrl+Shift+3"       # show in columns, folders beside those that hold them
# columns = "Ctrl+Shift+H"          # choose the columns of the list
# show_hidden = "Ctrl+H"            # show hidden files, or no longer
# split = "Ctrl+Shift+S"            # two folders side by side, or one again
# preview_beside = "Alt+P"          # show what is in the file under the cursor beside the list, or no longer
# preview_wider = ""                # make the preview beside the list wider
# preview_narrower = ""             # make it narrower
# next_page = ""                    # the next page of a PDF in the preview
# page_before = ""                  # the page before
# play = ""                         # play the film or song in the preview, or let it wait
# new_tab = "Ctrl+T"                # new tab
# close_tab = "Ctrl+W"              # close the tab
# reopen_tab = "Ctrl+Shift+T"       # bring back the last closed tab
# pin_tab = "Ctrl+Shift+P"          # pin the tab, or no longer
# name_tab = "Ctrl+Shift+R"         # name the tab
# new_window = "Ctrl+N"             # new window
# jobs = "Ctrl+J"                   # what is going on
# finish = ""                       # put files into place that a copy or move which was cut off had left beside it
# actions = "Ctrl+K"                # the list of everything that can be done
# settings = "Ctrl+Comma"           # the settings window
# as_at_first = ""                  # the sidebar and the bar as they were at first; favourites stay
# update = ""                       # look for a newer version; only in the installed program
# instead_of_explorer = ""          # open folders here instead of in Explorer, or as before; only when installed
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_name_their_line() {
        let line = |text: &str| Config::parse(text).unwrap_err().line;
        assert_eq!(line("[view]\nhiden = true"), 2);
        assert_eq!(line("[view]\nhidden = true\nrow_height = 5"), 3);
        assert_eq!(line("[view]\nrow_height = nan"), 2);
        assert_eq!(line("[view]\nhidden = true\n[tabs]\nrestore = 1"), 4);
    }

    #[test]
    fn the_template_shows_the_defaults() {
        let switched_on = |line: &'static str| {
            let option = line.strip_prefix("# ")?;
            let is_key = option.split_once(" = ").is_some_and(|(key, _)| !key.contains(' '));
            (is_key || option.starts_with('[')).then_some(option)
        };
        let on: Vec<&str> = TEMPLATE.lines().map(|line| switched_on(line).unwrap_or(line)).collect();
        let on = on.join("\n");
        let (written, default) = (Config::parse(&on).unwrap(), Config::default());
        assert_eq!((written.view.hidden, &written.tabs), (default.view.hidden, &default.tabs));
        assert_eq!(written.view.remember, default.view.remember);
        assert_eq!((written.view.thumbnails, written.view.preview), (true, false));
        assert_eq!((&written.shell, &written.updates), (&default.shell, &default.updates));
        assert!(written.rules.is_empty() && !written.rules.look_inside());
        assert_eq!((&written.find, written.find.index), (&default.find, false));
        assert!(crate::keys::COMMANDS.iter().all(|(name, _)| written.keys.of(name) == default.keys.of(name)));
        assert_eq!(written.view.row_height.get_ref(), default.view.row_height.get_ref());
        assert_eq!(Config::parse(TEMPLATE).unwrap(), default);
        // Nothing that can be set is left out.
        let table = |name: &str| on.split_once(&format!("\n[{name}]\n")).unwrap().1.split("\n[").next().unwrap();
        let has = |name: &str, option: &str| table(name).lines().any(|line| line.starts_with(option));
        for setting in crate::settings::all() {
            assert!(has(setting.table, &format!("{} = ", setting.key)), "[{}] {}", setting.table, setting.key);
        }
        for (name, shortcut) in crate::keys::COMMANDS {
            assert!(has("keys", &format!("{name} = \"{shortcut}\" ")), "[keys] {name}");
        }
    }
}
