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

/// What a new files.toml holds: every option at its default, switched off.
pub const TEMPLATE: &str = "\
# files.toml: Mochi Files settings. Saved changes apply at once.
# Colours, corners, fonts and motion are Mochi Shell's: [glaze] in mochi.toml, or Mochi Tune.

# [view]
# hidden = false                # show hidden files and folders
# row_height = 32               # 24 to 64 DIPs
# remember = true               # each folder's own view and order, and the columns, also after a restart
# thumbnails = true             # in a grid, pictures, films and PDFs show what is in them
# preview = false               # what is in the file under the cursor, beside the list; Alt+P does it for one window
# archives = true               # ZIP and TAR files open like folders; false leaves them to their program

# [rules]                       # for folders you have not shown in another way; docs/config.md says what they can say
# pictures = \"\"               # when most files are that, for one \"grid\" or \"grid by modified down\"
# films = \"\"
# music = \"\"
# documents = \"\"
# \"C:\\\\Scans\" = \"\"           # a folder and those in it, for one \"rows by modified down with modified size\"

# [tabs]
# restore = true                # open the tabs of the last window again
# sidebar = false               # tabs below the places in the sidebar, for those who have many

# [find]
# index = false                 # keep the names of all files on your drives, on this PC only, and find them at once

# [shell]                       # only while Mochi Shell runs
# peek = true                   # the Blob says that a long job is over, when you are elsewhere
# jobs = false                  # keep jobs.txt, which says what is going on, for a Bit of your own

# [updates]
# daily = false                 # ask GitHub once a day whether there is a newer version; it is installed after a click

# [keys]                        # only what you write changes, and \"\" is none; docs/config.md has all names
# rename = \"F2\"
# terminal = \"\"               # for one, \"Ctrl+Shift+E\"
";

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
        let on = TEMPLATE
            .replace("# [", "[")
            .replace("# hidden", "hidden")
            .replace("# row", "row")
            .replace("# remember", "remember")
            .replace("# thumbnails", "thumbnails")
            .replace("# preview", "preview")
            .replace("# pictures", "pictures")
            .replace("# music", "music")
            .replace("# \"C:", "\"C:")
            .replace("# restore", "restore")
            .replace("# sidebar", "sidebar")
            .replace("# index", "index")
            .replace("# peek", "peek")
            .replace("# jobs", "jobs")
            .replace("# daily", "daily")
            .replace("# rename", "rename")
            .replace("# terminal", "terminal");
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
    }
}
