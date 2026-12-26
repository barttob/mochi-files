//! The settings window: files.toml for people who would rather not write one. What it shows and what keys and clicks mean, without
//! Windows; `page` lays its rows out, `shell` holds the window.

mod page;
mod shell;

use files_core::config::Config;
use files_core::keys::{self, COMMANDS};
use files_core::settings::{self, Change, Kind, Setting};
use files_services::settings::Heard;
use mochi_core::command::{Action, Invocation};
use mochi_core::hotkey::{self, Hotkey};
use mochi_glaze::Theme;
use mochi_ui::edit::Modifiers;
use mochi_ui::{DrawOp, Laid, ListItem, Measure, Node, Tone, glyph};

use crate::logic::command_words;
use page::{Page, Row};

pub use shell::run;

pub(crate) const TITLE: &str = "Mochi Files settings";
/// The window's size and the least it may have, DIPs.
pub const SIZE: (f32, f32) = (820.0, 640.0);
const LEAST: (f32, f32) = (620.0, 400.0);
/// The widest a page gets, DIPs.
const WIDEST: f32 = 640.0;
const SEARCH: f32 = 200.0;

mod vk {
    pub const BACKSPACE: u16 = 0x08;
    pub const ESCAPE: u16 = 0x1B;
    pub const F: u16 = 0x46;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Everyday,
    Shortcuts,
}

const PAGES: [(Shown, &str, &str, char); 2] = [
    (Shown::Everyday, "Everyday", "Changes apply at once, in every window", glyph::SETTINGS),
    (Shown::Shortcuts, "Shortcuts", "Press one to give it other keys", glyph::KEYBOARD),
];

/// What is to be done outside.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Do {
    Nothing,
    Change(Change),
    /// Show files.toml itself.
    File,
    Instead(bool),
    /// Put the keyboard into the field for finding one.
    Find,
    Close,
}

pub(crate) struct Settings {
    text: String,
    config: Config,
    /// Why nothing can be changed.
    broken: Option<String>,
    shown: Shown,
    /// What is typed to find an option by.
    query: String,
    /// The command whose new shortcut is waited for.
    taking: Option<&'static str>,
    /// What did not go, until the next thing is done.
    problem: Option<String>,
    /// Folders are opened with this program; None when this copy cannot do that.
    instead: Option<bool>,
}

fn command(name: &str, about: &str) -> Action {
    Action::Command(Invocation::with_arg(name, about))
}

/// An option by its place, as buttons name it.
fn place(setting: &Setting) -> String {
    format!("{}.{}", setting.table, setting.key)
}

fn button(words: impl Into<String>, tone: Tone, label: String, action: Action) -> Node {
    let content = Node::text(words).tone(tone).into();
    Node::raised(Node::button(content, label, action))
}

impl Settings {
    pub fn new() -> Self {
        Self {
            text: String::new(),
            config: Config::default(),
            broken: None,
            shown: Shown::Everyday,
            query: String::new(),
            taking: None,
            problem: None,
            instead: None,
        }
    }

    pub fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Text(Ok(text)) => match Config::parse(&text) {
                Ok(config) => (self.text, self.config, self.broken) = (text, config, None),
                Err(error) => {
                    self.broken = Some(format!("Mend files.toml first, line {}: {}", error.line, error.message));
                }
            },
            Heard::Text(Err(problem)) => self.broken = Some(problem),
            Heard::Failed(problem) => self.problem = Some(problem),
            Heard::Instead(instead) => self.instead = instead,
        }
    }

    /// What there is to say below the page, and whether it is a mistake.
    pub fn footer(&self) -> (String, bool) {
        let problem = self.broken.as_ref().or(self.problem.as_ref());
        match (problem, self.taking) {
            (Some(problem), _) => (problem.clone(), true),
            (None, Some(name)) => {
                (format!("Press the keys for \"{}\". Backspace: none. Escape: as it was", command_words(name)), false)
            }
            (None, None) => ("Kept in files.toml, which you can also write yourself".into(), false),
        }
    }

    /// Makes the change here at once; the file follows.
    fn change(&mut self, change: Change) -> Do {
        if self.broken.is_some() {
            return Do::Nothing;
        }
        let made = change.make(&self.text).and_then(|text| {
            let config = Config::parse(&text).map_err(|error| error.message)?;
            Ok((text, config))
        });
        match made {
            Ok((text, config)) => {
                (self.text, self.config) = (text, config);
                Do::Change(change)
            }
            Err(problem) => {
                let mut letters = problem.chars();
                let first = letters.next().map(|letter| letter.to_uppercase().to_string()).unwrap_or_default();
                self.problem = Some(first + letters.as_str());
                Do::Nothing
            }
        }
    }

    /// A button was pressed, or something typed.
    pub fn act(&mut self, name: &str, about: &str) -> Do {
        self.problem = None;
        if name != "take" {
            self.taking = None;
        }
        let setting = settings::all().find(|setting| place(setting) == about);
        let known = COMMANDS.iter().map(|(name, _)| *name).find(|name| *name == about);
        match (name, setting, known) {
            ("page", ..) => {
                if let Some((shown, ..)) = PAGES.iter().find(|(_, title, ..)| *title == about) {
                    self.shown = *shown;
                    self.query.clear();
                }
                Do::Nothing
            }
            ("find", ..) => {
                self.query = about.into();
                Do::Nothing
            }
            ("file", ..) => Do::File,
            ("instead", ..) => self.instead.map_or(Do::Nothing, |on| Do::Instead(!on)),
            ("turn", Some(Setting { table, key, kind: Kind::Switch(get), .. }), _) => {
                self.change(Change { table, key, value: Some((!get(&self.config)).to_string()) })
            }
            ("less" | "more", Some(Setting { table, key, kind: Kind::Number { get, least, most, step }, .. }), _) => {
                let step = if name == "less" { -step } else { *step };
                let value = (get(&self.config) + step).clamp(*least, *most);
                self.change(Change { table, key, value: Some(value.to_string()) })
            }
            ("less" | "more", Some(Setting { table, key, kind: Kind::Choice { get, all }, .. }), _) => {
                let on = all.iter().position(|(value, _)| *value == get(&self.config));
                let to = match (on, name) {
                    (Some(on), "less") => on.checked_sub(1).unwrap_or(all.len() - 1),
                    (Some(on), _) => (on + 1) % all.len(),
                    // The user's own words, which are not among them.
                    (None, _) => 0,
                };
                let value = (to > 0).then(|| mochi_core::edit::string(all[to].0));
                self.change(Change { table, key, value })
            }
            ("reset", Some(Setting { table, key, .. }), _) => self.change(Change { table, key, value: None }),
            ("reset", None, Some(known)) => self.change(Change::shortcut(known, None)),
            ("take", None, Some(known)) => {
                self.taking = if self.taking == Some(known) { None } else { Some(known) };
                Do::Nothing
            }
            _ => Do::Nothing,
        }
    }

    /// A key, before the window's own use of it. None when it is not for this.
    pub fn key(&mut self, key: u16, held: Modifiers) -> Option<Do> {
        let Some(name) = self.taking else {
            return match key {
                vk::F if held.ctrl && !held.alt && !held.shift => Some(Do::Find),
                vk::ESCAPE if !self.query.is_empty() => Some(self.act("find", "")),
                vk::ESCAPE => Some(Do::Close),
                _ => None,
            };
        };
        self.problem = None;
        let none = held == Modifiers::default();
        // Ctrl, Shift, Alt and Win come as keys of their own first.
        if matches!(key, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return Some(Do::Nothing);
        }
        if key == vk::ESCAPE && none {
            self.taking = None;
            return Some(Do::Nothing);
        }
        if key == vk::BACKSPACE && none {
            return Some(self.give(name, Some("")));
        }
        let bits = [(held.ctrl, hotkey::CTRL), (held.alt, hotkey::ALT), (held.shift, hotkey::SHIFT)];
        let modifiers = bits.into_iter().filter(|(held, _)| *held).map(|(_, bit)| bit).sum();
        let hotkey = Hotkey { modifiers, vk: key };
        if let Some(other) = self.config.keys.command(hotkey).filter(|other| *other != name) {
            self.problem =
                Some(format!("{hotkey} is \"{}\" already. Give that other keys first", command_words(other)));
            return Some(Do::Nothing);
        }
        let text = hotkey.to_string();
        // Enter, Delete and Insert need nothing held, which only files.toml knows.
        if Hotkey::parse(&text).is_err() && !["Enter", "Delete", "Insert"].contains(&text.as_str()) {
            let words = match modifiers {
                0 => "A shortcut needs Ctrl or Alt, or is a key such as F8",
                _ => "That key cannot be a shortcut",
            };
            self.problem = Some(words.into());
            return Some(Do::Nothing);
        }
        let usual = keys::usual(name) == Some(hotkey);
        Some(self.give(name, (!usual).then_some(text.as_str())))
    }

    /// Gives a command this shortcut. It is still waited for when that cannot be.
    fn give(&mut self, name: &'static str, shortcut: Option<&str>) -> Do {
        // One that has none anyway needs no line that says so.
        let shortcut = shortcut.filter(|text| !(text.is_empty() && keys::usual(name).is_none()));
        let done = self.change(Change::shortcut(name, shortcut));
        if done != Do::Nothing {
            self.taking = None;
        }
        done
    }

    /// Whether the switch that this presses is on.
    pub fn is_on(&self, action: &Action) -> Option<bool> {
        let Action::Command(command) = action else { return None };
        match command.name.as_str() {
            "instead" => self.instead,
            "turn" => settings::all().find(|setting| Some(place(setting)) == command.arg).and_then(|setting| {
                match setting.kind {
                    Kind::Switch(get) => Some(get(&self.config)),
                    Kind::Number { .. } | Kind::Choice { .. } => None,
                }
            }),
            _ => None,
        }
    }

    fn row(&self, setting: &Setting) -> Row {
        let (title, place) = (setting.title, place(setting));
        let control = match setting.kind {
            Kind::Switch(get) => {
                Node::Switch { on: get(&self.config), action: command("turn", &place), label: title.into() }
            }
            Kind::Choice { get, all } => {
                let now = get(&self.config);
                let words = all.iter().find(|(value, _)| *value == now).map_or(now, |(_, words)| words);
                Node::row([
                    Node::text(words).tone(if now.is_empty() { Tone::Muted } else { Tone::Normal }).into(),
                    Node::icon_button(
                        glyph::CHEVRON_LEFT,
                        format!("{title}: {words}. The one before"),
                        command("less", &place),
                    ),
                    Node::icon_button(
                        glyph::CHEVRON_RIGHT,
                        format!("{title}: {words}. The next"),
                        command("more", &place),
                    ),
                ])
            }
            Kind::Number { get, .. } => Node::row([
                Node::icon_button(glyph::SUBTRACT, format!("{title}, less"), command("less", &place)),
                Node::text(get(&self.config).to_string()).into(),
                Node::icon_button(glyph::ADD, format!("{title}, more"), command("more", &place)),
            ]),
        };
        let written = settings::is_written(&self.text, setting.table, setting.key);
        Row {
            title: title.into(),
            help: setting.help.into(),
            words: format!("{} {}", setting.key.replace('_', " "), setting.table),
            reset: written.then(|| command("reset", &place)),
            control: Some(control),
        }
    }

    fn shortcut(&self, name: &'static str) -> Row {
        let words = command_words(name);
        let key = self.config.keys.of(name).map_or("None".into(), |key| key.to_string());
        let (shown, tone) = match (self.taking == Some(name), key.as_str()) {
            (true, _) => ("Press the keys…", Tone::Accent),
            (false, "None") => ("None", Tone::Muted),
            (false, key) => (key, Tone::Normal),
        };
        let control = button(shown, tone, format!("{words}: {key}"), command("take", name));
        let written = settings::is_written(&self.text, "keys", name);
        let usual = keys::usual(name).map_or("none".into(), |key| key.to_string());
        Row {
            title: words,
            help: if written { format!("Usually {usual}") } else { String::new() },
            words: format!("{} {} shortcut key", key.to_lowercase(), name.replace('_', " ")),
            reset: written.then(|| command("reset", name)),
            control: Some(control),
        }
    }

    /// The options that belong together, under their names: those of the page, or those that fit what is typed.
    fn groups(&self) -> Vec<(&'static str, Vec<Row>)> {
        let words: Vec<String> = self.query.split_whitespace().map(str::to_lowercase).collect();
        let all = !words.is_empty();
        let mut groups: Vec<(&'static str, Vec<Row>)> = Vec::new();
        if all || self.shown == Shown::Everyday {
            groups.extend(
                settings::GROUPS
                    .iter()
                    .map(|(title, settings)| (*title, settings.iter().map(|setting| self.row(setting)).collect())),
            );
            if let Some(on) = self.instead {
                let title = "Open folders here instead of in Explorer";
                let help = "Double clicks, shortcuts and other programs. Off is as it was before";
                let control = Node::Switch { on, action: command("instead", ""), label: title.into() };
                let (words, control) = ("win+e default file manager".into(), Some(control));
                groups.push((
                    "Windows",
                    vec![Row { title: title.into(), help: help.into(), words, reset: None, control }],
                ));
            }
        }
        if all || self.shown == Shown::Shortcuts {
            let title = if all { "Shortcuts" } else { "" };
            groups.push((title, COMMANDS.iter().map(|(name, _)| self.shortcut(name)).collect()));
        }
        for (title, rows) in &mut groups {
            rows.retain(|row| words.iter().all(|word| row.has(word) || title.to_lowercase().contains(word)));
        }
        groups.retain(|(_, rows)| !rows.is_empty());
        groups
    }

    pub fn sidebar(&self) -> Node {
        let item = |title: &str, icon: char, action: Action, selected: bool| ListItem {
            content: Node::row([Node::icon(icon), Node::text(title).into()]),
            action: Some(action),
            label: title.into(),
            selected,
        };
        let pages = PAGES.iter().map(|(shown, title, _, icon)| {
            item(title, *icon, command("page", title), self.query.is_empty() && self.shown == *shown)
        });
        let file = item("Open files.toml", glyph::FILE, command("file", ""), false);
        Node::column([Node::List(pages.collect()), Node::Spacer(10.0), Node::List(vec![file])])
    }

    pub fn body(&self, width: f32, theme: &Theme, measure: &dyn Measure) -> Laid {
        let mut page = Page::new(width.min(WIDEST), theme, measure);
        let (_, title, about, _) = PAGES[usize::from(self.shown == Shown::Shortcuts)];
        let (title, about) = if self.query.is_empty() { (title, about) } else { ("Found", "On all pages") };
        page.header(title, about, Node::input(&self.query, "Find a setting", "find", SEARCH));
        let groups = self.groups();
        if groups.is_empty() {
            page.line(&Node::text("Nothing is called so").tone(Tone::Muted).into());
        }
        for (title, rows) in &groups {
            page.group(title, rows);
        }
        page.finish()
    }
}

/// Named looks for `mochi-files render` and tests, each drawn in this theme.
pub fn samples(theme: &Theme, measure: &dyn Measure) -> Vec<(&'static str, Vec<DrawOp>)> {
    let mut settings = Settings::new();
    settings.hear(Heard::Instead(Some(false)));
    settings
        .hear(Heard::Text(Ok("[view]\nhidden = true\n[keys]\nopen_with = 'Ctrl+Shift+E'\ncopy_path = ''\n".into())));
    let look = |settings: &Settings, hover, focus| {
        let (laid, scroll) = shell::lay_out(settings, SIZE, theme, measure);
        shell::draw(settings, (&laid, &scroll), &Default::default(), SIZE, (hover, focus), theme, measure).flat(SIZE)
    };
    let everyday = look(&settings, None, Some(3));
    settings.act("page", "Shortcuts");
    settings.act("take", "preview");
    let shortcuts = look(&settings, None, None);
    settings.act("find", "tab");
    vec![("settings", everyday), ("settings-keys", shortcuts), ("settings-found", look(&settings, None, None))]
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_core::settings::GROUPS;
    use mochi_ui::{Font, HitTarget, RectF};

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn with(text: &str) -> Settings {
        let mut settings = Settings::new();
        settings.hear(Heard::Text(Ok(text.into())));
        settings
    }

    fn titles(settings: &Settings) -> Vec<String> {
        settings.groups().into_iter().flat_map(|(_, rows)| rows).map(|row| row.title).collect()
    }

    #[test]
    fn a_switch_is_turned_and_goes_back_to_its_default() {
        let mut s = with("");
        let turned = Do::Change(Change { table: "view", key: "hidden", value: Some("true".into()) });
        assert_eq!(s.act("turn", "view.hidden"), turned);
        assert_eq!(s.is_on(&command("turn", "view.hidden")), Some(true), "at once, before it is written");
        let hidden = |s: &Settings| s.groups()[0].1[0].reset.is_some();
        assert!(hidden(&s));
        assert_eq!(s.act("reset", "view.hidden"), Do::Change(Change { table: "view", key: "hidden", value: None }));
        assert!(!hidden(&s) && !s.config.view.hidden);
        for _ in 0..40 {
            s.act("more", "view.row_height");
        }
        assert_eq!((*s.config.view.row_height.get_ref(), s.footer().1), (64.0, false));
        s.act("instead", "");
        assert_eq!(s.act("instead", ""), Do::Nothing, "not in this copy");
        s.hear(Heard::Instead(Some(true)));
        assert_eq!(s.act("instead", ""), Do::Instead(false));
    }

    #[test]
    fn a_shortcut_is_what_is_pressed() {
        let mut s = with("");
        let written = |s: &Settings, name| s.config.keys.of(name).map(|key| key.to_string());
        s.act("take", "terminal");
        // Windows sends Ctrl alone first.
        assert_eq!(s.key(0x11, CTRL), Some(Do::Nothing));
        let key = u16::from(b'E');
        assert!(matches!(s.key(key, CTRL), Some(Do::Change(_))));
        assert_eq!((written(&s, "terminal").as_deref(), s.taking), (Some("Ctrl+E"), None));
        // Its usual one is not written.
        s.act("take", "copy");
        s.key(u16::from(b'B'), CTRL);
        s.act("take", "copy");
        assert_eq!(s.key(u16::from(b'C'), CTRL), Some(Do::Change(Change::shortcut("copy", None))));
        assert!(!settings::is_written(&s.text, "keys", "copy"));
        s.act("take", "copy");
        s.key(vk::BACKSPACE, NONE);
        assert_eq!(written(&s, "copy"), None);
        s.act("take", "undo");
        assert_eq!((s.key(vk::ESCAPE, NONE), written(&s, "undo").as_deref()), (Some(Do::Nothing), Some("Ctrl+Z")));
        assert_eq!(s.key(vk::ESCAPE, NONE), Some(Do::Close), "and only then the window");
    }

    #[test]
    fn a_shortcut_that_cannot_be_is_said_and_another_waited_for() {
        let mut s = with("");
        s.act("take", "terminal");
        for (key, held, words) in [
            (u16::from(b'X'), CTRL, "is \"Cut\" already"),
            (u16::from(b'E'), NONE, "Ctrl or Alt"),
            (0x20, CTRL, "cannot do anything else"),
            (0xDB, CTRL, "cannot be a shortcut"),
        ] {
            assert_eq!(s.key(key, held), Some(Do::Nothing));
            let (said, wrong) = s.footer();
            assert!(wrong && said.contains(words), "{said}");
        }
        assert_eq!(s.taking, Some("terminal"));
        assert!(s.text.is_empty());
    }

    #[test]
    fn typing_finds_options_on_both_pages() {
        let mut s = with("");
        s.act("find", "tab sidebar");
        assert_eq!(titles(&s), ["Tabs in the sidebar"]);
        s.act("find", "ctrl+t");
        assert_eq!(titles(&s), ["New tab"]);
        s.act("find", "nonsense");
        assert!(titles(&s).is_empty());
        assert_eq!(s.key(vk::ESCAPE, NONE), Some(Do::Nothing));
        assert_eq!(titles(&s).len(), GROUPS.iter().map(|(_, settings)| settings.len()).sum::<usize>());
        s.act("page", "Shortcuts");
        assert_eq!(titles(&s).len(), COMMANDS.len());
    }

    #[test]
    fn with_a_mistake_in_the_file_nothing_is_changed_until_it_is_mended() {
        let mut s = with("[view]\nhidden = true\n");
        s.hear(Heard::Text(Ok("[view]\nhiden = true\n".into())));
        assert!(s.footer().0.contains("line 2") && s.footer().1);
        assert_eq!(s.act("turn", "view.hidden"), Do::Nothing);
        s.hear(Heard::Text(Ok(String::new())));
        assert!(!s.footer().1 && !s.config.view.hidden);
    }

    struct Fixed;

    impl Measure for Fixed {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.55, font.size * 1.3)
        }
    }

    #[test]
    fn everything_has_a_name_and_a_place_of_its_own_in_the_smallest_window() {
        let theme = Theme::default();
        for shown in ["Everyday", "Shortcuts"] {
            let mut s = with("[view]\nhidden = true\nrow_height = 40\n[keys]\nrename = 'Ctrl+Shift+F12'\n");
            s.hear(Heard::Instead(Some(true)));
            s.act("page", shown);
            s.act("take", "rename");
            for size in [LEAST, SIZE] {
                let (laid, _) = shell::lay_out(&s, size, &theme, &Fixed);
                for (i, hit) in laid.hits.iter().enumerate() {
                    assert!(!hit.label.is_empty() || matches!(hit.target, HitTarget::Input { .. }));
                    let RectF { x, w, .. } = hit.rect;
                    assert!(x >= 0.0 && x + w <= size.0 - 2.0 * shell::PAD, "{} {:?}", hit.label, hit.rect);
                    let apart = |other: &RectF| {
                        let (a, b) = (hit.rect, *other);
                        a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y
                    };
                    assert!(laid.hits[i + 1..].iter().all(|other| apart(&other.rect)), "{}", hit.label);
                }
            }
        }
    }
}
