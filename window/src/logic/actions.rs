//! Everything that can be done, as a list to find it in by typing (Ctrl+K), and a short menu of it for the pointer.
//! What an action does is what its key does, so the two cannot differ.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use files_core::bin;
use files_core::entry::{Column, Entry};
use files_core::history::Step;
use files_core::keys;
use files_core::views::Kind;
use files_services::Job;
use files_services::shell::Wish;
use mochi_core::hotkey::{self, Hotkey};
use mochi_ui::edit::{Editor, Modifiers};

use super::{Area, Ask, Of, Programs, State, Target, vk};

/// How far Page Up and Page Down go in the list.
const PAGE: usize = 8;

/// What Box starts as it is.
const PROGRAMS: [&str; 2] = ["exe", "lnk"];

const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

/// Something that can be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Open,
    /// Out of the Recycle Bin, to where it was.
    PutBack,
    Preview,
    OpenTab,
    OpenWith,
    Cut,
    Copy,
    CopyPath,
    /// Into the folder beside this one.
    CopyOver,
    MoveOver,
    Unpack,
    Pack,
    Rename,
    Delete,
    DeleteForGood,
    EmptyBin,
    /// Mochi Shell's shelf for files, and its start menu.
    Pocket,
    Pin,
    Keep,
    Count,
    /// The window that shows how much room everything takes.
    Sizes,
    Terminal,
    Properties,
    /// Windows' own menu.
    More,
    Paste,
    NewFolder,
    NewFile,
    Undo,
    Redo,
    ChooseAll,
    /// By what is typed.
    ChooseBy,
    /// What is not chosen, in place of what is.
    ChooseOthers,
    /// Of duplicates, all but one of each.
    ChooseCopies,
    Refresh,
    Find,
    /// Files that are there more than once.
    Duplicates,
    Path,
    Up,
    Back,
    Forward,
    /// Goes to the Recycle Bin.
    Bin,
    Sort(Column),
    Rows,
    Grid,
    InColumns,
    Columns,
    /// Shows hidden files, or no longer.
    Hidden,
    Split,
    PreviewBeside,
    PreviewWider,
    PreviewNarrower,
    NextPage,
    PageBefore,
    Play,
    NewTab,
    CloseTab,
    ReopenTab,
    PinTab,
    NameTab,
    NewWindow,
    Jobs,
    /// Sees to what was cut off.
    Finish,
    Update,
    Settings,
    /// The sidebar and the bar are arranged as at first.
    Tidy,
    /// This program opens folders, and not Explorer.
    Instead,
    /// The whole list, from the short menu.
    All,
}

/// In the order in which they are listed: about what is chosen, the folder, how it is shown, tabs and the window.
const ALL: [Action; 69] = [
    Action::Open,
    Action::PutBack,
    Action::Preview,
    Action::OpenTab,
    Action::OpenWith,
    Action::Cut,
    Action::Copy,
    Action::CopyPath,
    Action::CopyOver,
    Action::MoveOver,
    Action::Unpack,
    Action::Pack,
    Action::Rename,
    Action::Delete,
    Action::DeleteForGood,
    Action::EmptyBin,
    Action::Pocket,
    Action::Pin,
    Action::Keep,
    Action::Count,
    Action::Sizes,
    Action::Terminal,
    Action::Properties,
    Action::More,
    Action::Paste,
    Action::NewFolder,
    Action::NewFile,
    Action::Undo,
    Action::Redo,
    Action::ChooseAll,
    Action::ChooseBy,
    Action::ChooseOthers,
    Action::ChooseCopies,
    Action::Refresh,
    Action::Find,
    Action::Duplicates,
    Action::Path,
    Action::Up,
    Action::Back,
    Action::Forward,
    Action::Bin,
    Action::Sort(Column::Name),
    Action::Sort(Column::Modified),
    Action::Sort(Column::Kind),
    Action::Sort(Column::Size),
    Action::Rows,
    Action::Grid,
    Action::InColumns,
    Action::Columns,
    Action::Hidden,
    Action::Split,
    Action::PreviewBeside,
    Action::PreviewWider,
    Action::PreviewNarrower,
    Action::NextPage,
    Action::PageBefore,
    Action::Play,
    Action::NewTab,
    Action::CloseTab,
    Action::ReopenTab,
    Action::PinTab,
    Action::NameTab,
    Action::NewWindow,
    Action::Jobs,
    Action::Finish,
    Action::Settings,
    Action::Tidy,
    Action::Update,
    Action::Instead,
];

/// The short menu, when something is chosen and when nothing is.
const FOR_CHOSEN: [Action; 18] = [
    Action::Open,
    Action::Preview,
    Action::OpenTab,
    Action::OpenWith,
    Action::Cut,
    Action::Copy,
    Action::CopyPath,
    Action::CopyOver,
    Action::MoveOver,
    Action::Unpack,
    Action::Pack,
    Action::Rename,
    Action::Delete,
    Action::Pocket,
    Action::Terminal,
    Action::Properties,
    Action::More,
    Action::All,
];
const FOR_FOLDER: [Action; 10] = [
    Action::ChooseCopies,
    Action::Paste,
    Action::NewFolder,
    Action::NewFile,
    Action::Undo,
    Action::CopyPath,
    Action::Terminal,
    Action::Properties,
    Action::More,
    Action::All,
];
/// The same in the Recycle Bin.
const FOR_BINNED: [Action; 5] =
    [Action::PutBack, Action::Preview, Action::CopyPath, Action::DeleteForGood, Action::All];
const FOR_BIN: [Action; 3] = [Action::EmptyBin, Action::Undo, Action::All];

impl Action {
    /// Its name in files.toml.
    pub fn name(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::PutBack => "put_back",
            Self::Preview => "preview",
            Self::OpenTab => "open_tab",
            Self::OpenWith => "open_with",
            Self::Cut => "cut",
            Self::Copy => "copy",
            Self::CopyPath => "copy_path",
            Self::CopyOver => "copy_over",
            Self::MoveOver => "move_over",
            Self::Unpack => "unpack",
            Self::Pack => "pack",
            Self::Rename => "rename",
            Self::Delete => "delete",
            Self::DeleteForGood => "delete_for_good",
            Self::EmptyBin => "empty_bin",
            Self::Pocket => "add_to_pocket",
            Self::Pin => "pin_to_box",
            Self::Keep => "keep",
            Self::Count => "count",
            Self::Sizes => "sizes",
            Self::Terminal => "terminal",
            Self::Properties => "properties",
            Self::More => "windows_menu",
            Self::Paste => "paste",
            Self::NewFolder => "new_folder",
            Self::NewFile => "new_file",
            Self::Undo => "undo",
            Self::Redo => "redo",
            Self::ChooseAll => "choose_all",
            Self::ChooseBy => "choose_by",
            Self::ChooseOthers => "choose_others",
            Self::ChooseCopies => "choose_copies",
            Self::Duplicates => "duplicates",
            Self::Refresh => "refresh",
            Self::Find => "find",
            Self::Path => "path",
            Self::Up => "up",
            Self::Back => "back",
            Self::Forward => "forward",
            Self::Bin => "recycle_bin",
            Self::Sort(Column::Modified) => "sort_modified",
            Self::Sort(Column::Kind) => "sort_kind",
            Self::Sort(Column::Size) => "sort_size",
            Self::Sort(_) => "sort_name",
            Self::Rows => "rows",
            Self::Grid => "grid",
            Self::InColumns => "in_columns",
            Self::Columns => "columns",
            Self::Hidden => "show_hidden",
            Self::Split => "split",
            Self::PreviewBeside => "preview_beside",
            Self::PreviewWider => "preview_wider",
            Self::PreviewNarrower => "preview_narrower",
            Self::NextPage => "next_page",
            Self::PageBefore => "page_before",
            Self::Play => "play",
            Self::NewTab => "new_tab",
            Self::CloseTab => "close_tab",
            Self::ReopenTab => "reopen_tab",
            Self::PinTab => "pin_tab",
            Self::NameTab => "name_tab",
            Self::NewWindow => "new_window",
            Self::Jobs => "jobs",
            Self::Finish => "finish",
            Self::Update => "update",
            Self::Settings => "settings",
            Self::Tidy => "as_at_first",
            Self::Instead => "instead_of_explorer",
            Self::All => "actions",
        }
    }

    pub(super) fn of_name(name: &str) -> Option<Self> {
        ALL.into_iter().chain([Self::All]).find(|action| action.name() == name)
    }

    /// The key that does it unless the user wants another, if there is one.
    fn usual(self) -> Option<(u16, Modifiers)> {
        let Hotkey { modifiers, vk } = keys::usual(self.name())?;
        let held = |bit| modifiers & bit != 0;
        Some((vk, Modifiers { shift: held(hotkey::SHIFT), ctrl: held(hotkey::CTRL), alt: held(hotkey::ALT) }))
    }

    /// Other words that people look for it by.
    fn also(self) -> &'static str {
        match self {
            Self::Preview => "quick look peek see inside",
            Self::OpenTab => "beside",
            Self::OpenWith => "program application choose default",
            Self::Properties => "details information attributes permissions security",
            Self::More => "context shell explorer extensions send zip compress",
            Self::Cut => "move",
            Self::Copy => "duplicate",
            Self::CopyPath => "clipboard full name",
            Self::CopyOver | Self::MoveOver => "pane side beside across dual opposite",
            Self::Pack => "compress zip archive smaller",
            Self::Unpack => "extract decompress unzip zip archive",
            Self::Rename => "name replace number batch bulk",
            Self::Delete => "recycle bin remove trash",
            Self::DeleteForGood => "permanently remove erase",
            Self::PutBack => "restore recover undelete recycle",
            Self::EmptyBin => "clear trash delete all",
            Self::Bin => "trash deleted open restore",
            Self::Pocket => "mochi shell shelf collect",
            Self::Pin => "mochi shell start menu",
            Self::Keep => "favourite favorite pin bookmark",
            Self::Count => "folder size properties how much",
            Self::Sizes => "disk space usage treemap map largest biggest full what takes room",
            Self::Terminal => "command prompt powershell console shell",
            Self::Paste => "insert",
            Self::NewFolder => "create make directory",
            Self::NewFile => "create make document",
            Self::Redo => "redo",
            Self::ChooseAll => "select all",
            Self::ChooseBy => "select pattern wildcard extension type size date matching",
            Self::ChooseOthers => "select invert selection reverse",
            Self::Refresh => "refresh reload",
            Self::ChooseCopies => "select duplicates same extra",
            Self::Duplicates => "same identical copies twice double search space clean",
            Self::Find => "search look for filter where",
            Self::Path => "address location open folder",
            Self::Up => "parent",
            Self::Sort(Column::Modified) => "order date time newest oldest",
            Self::Sort(Column::Kind) => "order type extension",
            Self::Sort(Column::Size) => "order largest smallest",
            Self::Sort(_) => "order alphabet",
            Self::Rows => "view details list",
            Self::Grid => "view icons tiles large",
            Self::InColumns => "view miller",
            Self::Columns => "headings width",
            Self::Hidden => "invisible appdata",
            Self::PreviewBeside => "pane panel quick look inside right",
            Self::PreviewWider | Self::PreviewNarrower => "pane panel width resize larger smaller",
            Self::NextPage | Self::PageBefore => "pdf turn previous preview",
            Self::Play => "pause stop film video song music sound listen watch",
            Self::Split => "side by side split pane dual",
            Self::ReopenTab => "reopen undo closed",
            Self::PinTab => "pinned",
            Self::NameTab => "rename",
            Self::NewWindow => "open",
            Self::Update => "upgrade release online",
            Self::Tidy => "reset arrange order places buttons toolbar hidden show again",
            Self::Settings => "options preferences configure shortcuts keys toml",
            Self::Instead => "default file manager explorer replace win+e windows",
            Self::Finish => "crash interrupted leftover copying recover resume",
            Self::Jobs => "copying moving progress pause stop",
            _ => "",
        }
    }
}

/// Where the list of actions is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum At {
    /// In the middle, whole, with a field to find one by typing.
    Middle,
    /// The short one, where the pointer is, DIPs, or below the row with the cursor.
    Pointer(f32, f32),
    Cursor,
}

/// The list of actions, while it is shown.
#[derive(Clone, Debug)]
pub struct Actions {
    pub at: At,
    /// What is typed to find one.
    pub text: Editor,
    /// The one with the keyboard on it. It stays on that one when others come or go, and is on none when it goes itself:
    /// Enter pressed just then was not meant for another.
    on: Option<Action>,
    /// How far a touchpad has scrolled towards the next line.
    rolled: f64,
}

/// What a panel over the list has lines about.
#[derive(Clone, Debug)]
pub enum Menu {
    /// What can be done with a place or a button, and which line has the keyboard.
    Lines {
        of: Of,
        line: usize,
    },
    Actions(Actions),
    Programs(Programs),
}

/// How well `words` and `also` fit what was typed: the better, the lower. None when they do not.
fn fit(typed: &str, words: &str, also: &str) -> Option<u8> {
    let (words, typed) = (words.to_lowercase(), typed.trim().to_lowercase());
    if words.starts_with(&typed) {
        return Some(0);
    }
    let starts = |text: &str, part: &str| text.split([' ', ',']).any(|word| word.starts_with(part));
    if typed.split_whitespace().all(|part| starts(&words, part)) {
        return Some(1);
    }
    typed.split_whitespace().all(|part| starts(&words, part) || starts(also, part)).then_some(2)
}

/// What a command of files.toml does, as it is called in the list of actions.
pub(crate) fn command_words(name: &str) -> String {
    match Action::of_name(name) {
        // There it is at the end of the short menu.
        Some(Action::All) => "Everything that can be done".into(),
        Some(action) => State::new(PathBuf::new()).action_words(action),
        None => name.into(),
    }
}

impl State {
    /// The only entry that is chosen, with the cursor on it: what opens or gets another name.
    fn only(&self) -> Option<&Entry> {
        let entry = self.entries.get(self.cursor?)?;
        (self.chosen.count == 1 && entry.chosen && !self.arriving).then_some(entry)
    }

    /// Whether `action` means something now.
    pub(super) fn can(&self, action: Action) -> bool {
        let any = self.chosen.count > 0;
        let folder = || self.entries.iter().any(|entry| entry.chosen && entry.folder);
        // Nothing is changed in an archive, and nobody else knows a path in one.
        let closed = [
            Action::OpenWith,
            Action::Cut,
            Action::MoveOver,
            Action::Pack,
            Action::Rename,
            Action::Delete,
            Action::DeleteForGood,
            Action::Pocket,
            Action::Pin,
            Action::Sizes,
            Action::Terminal,
            Action::Properties,
            Action::More,
            Action::Paste,
            Action::NewFolder,
            Action::NewFile,
        ];
        // What is in the bin is under names of Windows' own there, which mean nothing anywhere else.
        let binned = [Action::Open, Action::OpenTab, Action::Copy, Action::CopyOver, Action::Unpack, Action::Keep];
        if self.is_shut() && closed.contains(&action) && !(self.is_bin() && action == Action::DeleteForGood)
            || self.is_bin() && binned.contains(&action)
        {
            return false;
        }
        match action {
            Action::Open => self.only().is_some(),
            Action::PutBack => self.is_bin() && any,
            Action::EmptyBin => self.is_bin() && !self.entries.is_empty() && self.query().is_none(),
            Action::Bin => !self.is_bin(),
            Action::Rename => self.only().is_some() || self.chosen.count > 1,
            Action::Preview => self.may_preview() && any,
            Action::OpenTab => self.only().is_some_and(|entry| self.leads_on(entry)),
            Action::Unpack => {
                any && self.entries.iter().filter(|entry| entry.chosen).all(|entry| self.is_archive(entry))
            }
            Action::OpenWith => self.only().is_some_and(|entry| !entry.folder),
            Action::Pack => any,
            Action::CopyOver | Action::MoveOver => any && self.other_takes().is_some(),
            Action::Cut | Action::Copy | Action::Delete | Action::DeleteForGood => any,
            // A change under way can be undone once it is over.
            Action::Undo => self.tabs.steps.0 || !self.tabs.going.is_empty(),
            Action::Redo => self.tabs.steps.1 || !self.tabs.going.is_empty(),
            Action::Update => self.tabs.updates,
            Action::Finish => self.tabs.unfinished > 0,
            Action::Instead => self.tabs.instead.is_some(),
            Action::PreviewWider => self.looks_beside() && self.tabs.aside_now.0 < self.tabs.aside_now.1,
            Action::PreviewNarrower => self.looks_beside() && self.tabs.aside_now.0 > super::ASIDE_LEAST,
            Action::NextPage => self.may_turn(true),
            Action::PageBefore => self.may_turn(false),
            Action::Play => self.may_play(),
            Action::Tidy => self.tabs.tools.is_some() || !self.tabs.kept.is_empty() || self.tabs.aside.is_some(),
            Action::Pocket => self.tabs.shell && any,
            Action::Pin => self.tabs.shell && self.to_pin().is_some(),
            Action::Keep => !any || folder(),
            Action::Count => self.chosen.uncounted > 0,
            Action::Up => self.can_go(Step::Up),
            Action::Back => self.can_go(Step::Back),
            Action::Forward => self.can_go(Step::Forward),
            Action::ChooseAll => self.chosen.count < self.entries.len(),
            Action::ChooseBy => !self.arriving && !self.entries.is_empty(),
            Action::ChooseCopies => self.has_copies(),
            Action::Duplicates => !self.is_shut() && !self.arriving,
            Action::ChooseOthers => any && self.chosen.count < self.entries.len(),
            // Everything in the bin is shown.
            Action::Hidden => !self.is_bin(),
            Action::Rows => self.kind() != Kind::Details,
            Action::Grid => self.kind() != Kind::Grid,
            Action::InColumns => self.kind() != Kind::Columns && self.search.is_none(),
            Action::Split => self.wide || self.other().is_some(),
            Action::ReopenTab => self.tabs.may_reopen(),
            _ => true,
        }
    }

    /// What `action` does now, in words.
    pub fn action_words(&self, action: Action) -> String {
        let several = self.chosen.count > 1;
        match action {
            Action::Open => "Open",
            Action::PutBack if several => "Put them back",
            Action::PutBack => "Put it back",
            Action::EmptyBin => "Empty the Recycle Bin…",
            Action::Bin => "Show the Recycle Bin",
            Action::Preview => "Look into it",
            Action::OpenTab => "Open in a new tab",
            Action::OpenWith => "Open with…",
            Action::Properties if self.chosen.count == 0 => "Properties of this folder",
            Action::Properties => "Properties",
            Action::More => "More from Windows…",
            Action::Cut => "Cut",
            Action::Copy => "Copy",
            Action::CopyPath if several => "Copy the paths",
            Action::CopyPath => "Copy the path",
            Action::CopyOver => "Copy to the other folder",
            Action::MoveOver => "Move to the other folder",
            Action::Pack if several => "Pack them into a ZIP file",
            Action::Pack => "Pack it into a ZIP file",
            Action::Unpack if several => "Unpack them here",
            Action::Unpack => "Unpack it here",
            Action::Rename if several => return format!("Rename {} items…", self.chosen.count),
            Action::Rename => "Rename",
            Action::Delete => "Delete",
            Action::DeleteForGood => "Delete for good…",
            Action::Pocket => "Add to Pocket",
            Action::Pin if self.chosen.count == 0 => "Pin this folder to Box",
            Action::Pin => "Pin to Box",
            Action::Keep if self.chosen.count == 0 => "Keep this folder in the sidebar",
            Action::Keep => "Keep in the sidebar",
            Action::Count => "Count the size",
            Action::Sizes if self.only().is_some_and(|entry| entry.folder) => "Show what takes room in it",
            Action::Sizes => "Show what takes room here",
            Action::Terminal if self.only().is_some_and(|entry| entry.folder) => "Open a terminal in it",
            Action::Terminal => "Open a terminal here",
            Action::Paste => "Paste",
            Action::NewFolder => "New folder",
            Action::NewFile => "New text file",
            Action::Undo => "Undo",
            Action::Redo => "Do again what was undone",
            Action::ChooseAll => "Choose everything",
            Action::ChooseBy => "Choose by name, type, size or date…",
            Action::ChooseOthers => "Choose the others instead",
            Action::ChooseCopies => "Choose all but one of each",
            Action::Duplicates => "Find duplicates here and below",
            Action::Refresh => "Read the folder again",
            Action::Find => "Find here and below…",
            Action::Path => "Go to a path…",
            Action::Up => "Go to the folder above",
            Action::Back => "Back",
            Action::Forward => "Forward",
            Action::Sort(column) => {
                let turned = if self.order.column == column { ", the other way round" } else { "" };
                return format!("Sort by {}{turned}", self.heading(column).to_lowercase());
            }
            Action::Rows => "Show as rows",
            Action::Grid => "Show as a grid",
            Action::InColumns => "Show in columns",
            Action::Columns => "Choose the columns of the list…",
            Action::Hidden if self.config.view.hidden => "Do not show hidden files",
            Action::Hidden => "Show hidden files",
            Action::Split if self.other().is_some() => "One folder again",
            Action::Split => "Two folders side by side",
            Action::PreviewBeside if self.config.view.preview => "No preview beside the list",
            Action::PreviewBeside => "Preview beside the list",
            Action::PreviewWider => "Wider preview",
            Action::PreviewNarrower => "Narrower preview",
            Action::NextPage => "Next page in the preview",
            Action::PageBefore => "Page before in the preview",
            Action::Play if self.play().is_some_and(|play| play.plays()) => "Let it wait",
            Action::Play => "Play it",
            Action::NewTab => "New tab",
            Action::CloseTab => "Close this tab",
            Action::ReopenTab => "Bring back the last closed tab",
            Action::PinTab if self.tabs.is_pinned() => "Unpin this tab",
            Action::PinTab => "Pin this tab",
            Action::NameTab => "Name this tab",
            Action::NewWindow => "New window on this folder",
            Action::Jobs => "Show what is going on",
            Action::Finish => "Put files into place that were cut off",
            Action::Update => "Look for a newer version",
            Action::Settings => "Settings",
            Action::Tidy => "Sidebar and bar as at first",
            Action::Instead if self.tabs.instead == Some(true) => "Open folders as before, not with Mochi Files",
            Action::Instead => "Open folders with Mochi Files, not Explorer",
            Action::All => "Everything else",
        }
        .into()
    }

    /// The program or folder that is chosen, or else the folder shown: what Box can start.
    fn to_pin(&self) -> Option<PathBuf> {
        if self.chosen.count == 0 {
            return Some(self.here().into());
        }
        let program = |entry: &&Entry| {
            entry.folder
                || Path::new(entry.file_name())
                    .extension()
                    .is_some_and(|kind| PROGRAMS.iter().any(|p| kind.eq_ignore_ascii_case(p)))
        };
        self.only().filter(program).map(|entry| self.here().join(entry.file_name()))
    }

    /// The shortcut of `action`, for people.
    pub fn key_words(&self, action: Action) -> String {
        match self.config.keys.of(action.name()) {
            Some(key) => key.to_string(),
            // A letter and not a shortcut: in the middle of a name it is just that.
            None if action == Action::Preview => "Space".into(),
            None if action == Action::PutBack && self.is_bin() => self.key_words(Action::Open),
            None if action == Action::Play && self.looks_over() => "Ctrl+Space".into(),
            None => String::new(),
        }
    }

    /// The action whose shortcut this is. None in place of it for a key that has lost its action to another shortcut, and
    /// nothing at all for one that never had any.
    pub(super) fn shortcut(&self, key: u16, held: Modifiers) -> Option<Option<Action>> {
        let bits = [(held.ctrl, hotkey::CTRL), (held.alt, hotkey::ALT), (held.shift, hotkey::SHIFT)];
        let modifiers = bits.into_iter().filter(|(held, _)| *held).map(|(_, bit)| bit).sum();
        if let Some(name) = self.config.keys.command(Hotkey { modifiers, vk: key }) {
            return Some(Action::of_name(name));
        }
        ALL.into_iter().chain([Action::All]).any(|action| action.usual() == Some((key, held))).then_some(None)
    }

    /// A key with a shortcut, as that of the action it stands for.
    pub(super) fn by_shortcut(&mut self, key: u16, held: Modifiers) -> Option<Ask> {
        // Without Ctrl or Alt it means something else where a name is typed, in a panel or among the places.
        let named = self.name_field().is_some() || self.choosing.is_some();
        let typed = named || self.typing.is_some() || self.search_field().is_some();
        let busy = typed || self.picking.is_some() || self.menu.is_some() || self.area != Area::List;
        if busy && !held.ctrl && !held.alt {
            return self.usual_key(key, held);
        }
        match self.shortcut(key, held) {
            Some(Some(action)) => match action.usual() {
                Some((key, held)) => self.usual_key(key, held),
                None => {
                    self.end_naming();
                    self.act(action)
                }
            },
            // It does something else by now, or nothing.
            Some(None) => None,
            None => self.usual_key(key, held),
        }
    }

    /// What the actions are about: what is chosen, or else the folder.
    pub fn subject(&self) -> String {
        match self.chosen.count {
            0 => self.title(),
            1 => {
                let only = self.only().or_else(|| self.entries.iter().find(|entry| entry.chosen));
                only.map_or(String::new(), |entry| entry.name.clone())
            }
            count => format!("{count} items"),
        }
    }

    /// The list of actions, while it is shown.
    pub fn actions(&self) -> Option<&Actions> {
        if let Some(Menu::Actions(actions)) = &self.menu { Some(actions) } else { None }
    }

    pub(super) fn actions_mut(&mut self) -> Option<&mut Actions> {
        if let Some(Menu::Actions(actions)) = &mut self.menu { Some(actions) } else { None }
    }

    /// The actions in it, the best first when something is typed.
    pub fn listed_actions(&self) -> Vec<Action> {
        let Some(actions) = self.actions() else { return Vec::new() };
        let all: &[Action] = match actions.at {
            At::Middle => &ALL,
            _ if self.is_bin() => {
                if self.chosen.count > 0 {
                    &FOR_BINNED
                } else {
                    &FOR_BIN
                }
            }
            _ if self.chosen.count > 0 => &FOR_CHOSEN,
            _ => &FOR_FOLDER,
        };
        let can = all.iter().copied().filter(|action| self.can(*action));
        if actions.text.trim().is_empty() {
            return can.collect();
        }
        let fits = |action: Action| Some((fit(&actions.text, &self.action_words(action), action.also())?, action));
        let mut found: Vec<(u8, Action)> = can.filter_map(fits).collect();
        found.sort_by_key(|(fit, _)| *fit);
        found.into_iter().map(|(_, action)| action).collect()
    }

    /// The one with the keyboard on it.
    pub fn action_on(&self) -> Option<Action> {
        self.actions()?.on
    }

    pub fn put_on_action(&mut self, action: Action) {
        if let Some(actions) = self.actions_mut() {
            actions.on = Some(action);
        }
    }

    /// Shows the actions, with the keyboard on the first.
    pub(super) fn show_actions(&mut self, at: At) {
        self.end_naming();
        self.let_go();
        (self.typing, self.picking, self.question, self.tabs.looking) = (None, None, None, None);
        self.close_preview();
        if self.chosen.count == 1 && self.only().is_none() {
            // The cursor was moved away from it with Ctrl. What is said to be done is done to the chosen one.
            self.cursor = self.entries.iter().position(|entry| entry.chosen);
        }
        self.menu = Some(Menu::Actions(Actions { at, text: Editor::default(), on: None, rolled: 0.0 }));
        self.first_action();
    }

    /// What is typed is another now: the best action has the keyboard.
    pub(super) fn first_action(&mut self) {
        let first = self.listed_actions().first().copied();
        if let Some(actions) = self.actions_mut() {
            actions.on = first;
        }
    }

    /// Moves the keyboard by so many lines, as far as there are any.
    fn move_action(&mut self, by: isize) {
        let all = self.listed_actions();
        let Some(last) = all.len().checked_sub(1) else { return };
        let on = self.action_on().and_then(|on| all.iter().position(|action| *action == on));
        let to = on.map_or(if by < 0 { last } else { 0 }, |on| on.saturating_add_signed(by).min(last));
        self.put_on_action(all[to]);
    }

    /// The wheel turned by so many notches over the window, up when above 0.
    pub fn roll_actions(&mut self, notches: f64) {
        let Some(actions) = self.actions_mut() else { return };
        actions.rolled -= notches * 2.0;
        let whole = actions.rolled.trunc();
        actions.rolled -= whole;
        self.move_action(whole as isize);
    }

    /// Does it, if it still can be done, and closes the list.
    pub(super) fn act(&mut self, action: Action) -> Option<Ask> {
        let at = self.actions().map(|actions| actions.at);
        self.menu = None;
        if !self.can(action) {
            return None;
        }
        self.area = Area::List;
        match (action.usual(), action) {
            (Some((key, held)), _) => self.usual_key(key, held),
            (None, Action::Sort(column)) => self.press(&Target::Column(column), 1, NONE),
            (None, Action::OpenWith) => {
                let path = self.here().join(self.only()?.file_name());
                self.ask_for_programs(path, at.unwrap_or(At::Cursor))
            }
            (None, Action::More) => {
                if self.is_spread() {
                    return None;
                }
                let at = if let Some(At::Pointer(x, y)) = at { Some((x, y)) } else { None };
                Some(Ask::Shell { wish: Wish::Menu, paths: self.chosen_paths(), at })
            }
            (None, Action::PutBack) => {
                self.put_back();
                None
            }
            (None, Action::EmptyBin) => {
                self.empty_bin();
                None
            }
            (None, Action::Bin) => self.go(bin::PLACE.into()),
            (None, Action::ChooseOthers) => {
                self.choose_others();
                None
            }
            (None, Action::ChooseCopies) => {
                self.choose_copies();
                None
            }
            (None, Action::Duplicates) => self.find_same(),
            (None, Action::Preview) => {
                self.turn_preview();
                None
            }
            (None, Action::PreviewWider | Action::PreviewNarrower) => {
                self.widen_aside(action == Action::PreviewWider);
                None
            }
            (None, Action::NextPage | Action::PageBefore) => {
                self.turn_page(if action == Action::NextPage { 1 } else { -1 });
                None
            }
            (None, Action::Play) => {
                self.turn_play();
                None
            }
            (None, Action::Update) => Some(Ask::LookForUpdate),
            (None, Action::Finish) => {
                self.ask_for(Job::Finish);
                None
            }
            (None, Action::Tidy) => {
                self.tidy();
                None
            }
            (None, Action::Unpack) => {
                self.ask_for(Job::Unpack(self.chosen_paths()));
                None
            }
            (None, Action::Pack) => {
                self.ask_for(Job::Pack { paths: self.chosen_paths(), into: self.here().into() });
                None
            }
            (None, Action::Instead) => Some(Ask::Instead(self.tabs.instead != Some(true))),
            (None, Action::Pocket) => Some(Ask::Pocket(self.chosen_paths())),
            (None, Action::Pin) => self.to_pin().map(Ask::Pin),
            (None, _) => Some(Ask::Terminal(self.folder_meant())),
        }
    }

    /// The only folder that is chosen, or else the one shown.
    pub(super) fn folder_meant(&self) -> PathBuf {
        let folder = self.only().filter(|entry| entry.folder);
        folder.map_or(self.here().into(), |entry| self.here().join(entry.file_name()))
    }

    pub(super) fn chosen_paths(&self) -> Vec<PathBuf> {
        let chosen = self.entries.iter().filter(|entry| entry.chosen);
        chosen.map(|entry| self.here().join(entry.file_name())).collect()
    }

    /// Asks for the properties of what is chosen, or of the folder.
    pub(super) fn properties(&mut self) -> Option<Ask> {
        if self.is_spread() || self.is_closed() {
            return None;
        }
        let mut paths = self.chosen_paths();
        if paths.is_empty() {
            paths.push(self.here().into());
        }
        Some(Ask::Shell { wish: Wish::Properties, paths, at: None })
    }

    /// In Windows' own menu for `paths` in `folder` the line `verb` was chosen, which is done here: so it can be undone,
    /// and asks where it has to.
    pub fn chosen_there(&mut self, verb: &str, folder: &Path, paths: &[PathBuf]) -> Option<Ask> {
        if self.tabs.taken.is_some() || self.question.is_some() || self.many.is_some() {
            return None;
        }
        self.end_naming();
        (self.typing, self.picking, self.menu, self.tabs.looking) = (None, None, None, None);
        if self.here() != folder || self.chosen_paths() != paths {
            // The menu was open for a while, and jobs that end choose what they brought.
            self.notice = Some("Something else is chosen by now, so nothing was done".into());
            return None;
        }
        self.act(match verb {
            "open" => Action::Open,
            "cut" => Action::Cut,
            "copy" => Action::Copy,
            "copyaspath" => Action::CopyPath,
            "delete" => Action::Delete,
            "rename" => Action::Rename,
            "undo" => Action::Undo,
            "redo" => Action::Redo,
            // On a folder it means into that one.
            "paste" => return Some(Ask::Paste(paths.first().cloned().unwrap_or_else(|| folder.into()))),
            _ => return None,
        })
    }

    /// The paths of what is chosen, or that of the folder, each on a line.
    pub(super) fn copy_path(&self) -> Ask {
        let mut out = OsString::new();
        for entry in self.entries.iter().filter(|entry| entry.chosen) {
            if !out.is_empty() {
                out.push("\r\n");
            }
            // Of one in the bin where it was: where it is means nothing to anybody.
            out.push(match &entry.home {
                Some(home) => home.join(&entry.name),
                None => self.here().join(entry.file_name()),
            });
        }
        Ask::Text(if out.is_empty() { self.here().into() } else { out })
    }

    /// The right button came down on `target` at `at`, DIPs: in a list, what can be done there is shown.
    pub fn right_click(&mut self, target: Option<&Target>, at: (f32, f32)) -> Option<Ask> {
        if self.tabs.taken.is_some() || self.many.is_some() {
            return None;
        }
        match target {
            Some(Target::There(inner))
                if matches!(inner.inner(), Target::Row(_) | Target::Space | Target::Near(..)) =>
            {
                return if self.switch() { self.right_click(Some(inner), at) } else { None };
            }
            Some(Target::Near(slot, inner)) => {
                let ask = self.visit(*slot);
                self.right_click(Some(inner), at);
                return ask;
            }
            Some(Target::Row(index)) if !self.arriving => {
                self.notice = None;
                self.end_naming();
                self.area = Area::List;
                match self.entries.get(*index) {
                    // All that is chosen is meant.
                    Some(entry) if entry.chosen => self.cursor = Some(*index),
                    _ => self.choose(*index, NONE),
                }
                self.show_actions(At::Pointer(at.0, at.1));
            }
            Some(Target::Space) => {
                self.notice = None;
                self.area = Area::List;
                self.choose_none();
                self.show_actions(At::Pointer(at.0, at.1));
            }
            Some(Target::Actions | Target::Act(_)) => {}
            Some(Target::Preview | Target::PreviewOpen | Target::PreviewClose) => {}
            target => self.press_right(target),
        }
        None
    }

    /// A character typed while the actions are shown. In the short menu, it begins to look among all of them.
    pub(super) fn type_action(&mut self, ch: char) -> Option<Ask> {
        let on = self.action_on();
        let actions = self.actions_mut()?;
        let short = actions.at != At::Middle;
        if short && ch == ' ' {
            return on.and_then(|on| self.act(on));
        }
        if actions.text.type_char(ch) {
            actions.at = At::Middle;
            self.first_action();
        }
        None
    }

    /// A key while the actions are shown. None when it means what it always does.
    pub(super) fn actions_key(&mut self, key: u16, held: Modifiers) -> Option<Option<Ask>> {
        let short = self.actions()?.at != At::Middle;
        // The list's own key, whichever that is.
        let ours = held.ctrl || held.alt || matches!(key, vk::F1..=vk::F24);
        let (key, held) = match self.shortcut(key, held) {
            Some(Some(Action::All)) if ours => (vk::K, CTRL),
            _ => (key, held),
        };
        match key {
            vk::K if held.ctrl && short => self.show_actions(At::Middle),
            vk::K if held.ctrl => self.menu = None,
            vk::ESCAPE | vk::TAB | vk::MENU => self.menu = None,
            vk::B if held == CTRL => self.turn_tool(),
            _ if held.ctrl || held.alt => {
                self.menu = None;
                return None;
            }
            vk::UP => self.move_action(-1),
            vk::DOWN => self.move_action(1),
            vk::PAGE_UP => self.move_action(-(PAGE as isize)),
            vk::PAGE_DOWN => self.move_action(PAGE as isize),
            vk::HOME => self.move_action(-(ALL.len() as isize)),
            vk::END => self.move_action(ALL.len() as isize),
            vk::ENTER => {
                let on = self.action_on().filter(|on| self.listed_actions().contains(on));
                return Some(on.and_then(|on| self.act(on)));
            }
            // As the lines say.
            vk::DELETE | vk::F1..=vk::F24 => {
                self.menu = None;
                return None;
            }
            _ => {}
        }
        Some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use files_services::{Job, Told};
    use mochi_ui::edit::{Edit, To};
    use std::cell::RefCell;
    use std::time::Instant;

    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };
    const ALT: Modifiers = Modifiers { alt: true, ..NONE };

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.widen(850.0);
        let entry = |name: &str| Entry::new(name.into(), !name.contains('.'), 0, 0, false);
        state.listed(Ok(["a", "b", "c.txt", "d.txt"].map(entry).into()));
        state
    }

    fn write(s: &mut State, text: &str) -> Option<Ask> {
        text.chars().filter_map(|ch| s.type_char(ch, Instant::now())).last()
    }

    fn at(name: &str) -> PathBuf {
        PathBuf::from(r"C:\work").join(name)
    }

    #[test]
    fn an_action_is_found_by_typing_and_done_as_by_its_key() {
        let mut s = state();
        s.press(&Target::Row(2), 1, NONE);
        s.key(vk::K, CTRL);
        assert_eq!((s.subject().as_str(), s.action_on()), ("c.txt", Some(Action::Open)));
        write(&mut s, "trash");
        assert_eq!(s.listed_actions(), [Action::Delete, Action::Bin], "by what others call it");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs(), [Job::Delete { paths: vec![at("c.txt")], for_good: false }]);
        assert!(s.menu.is_none());

        s.key(vk::K, CTRL);
        write(&mut s, "sort siz");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.order.column, Column::Size);
        s.key(vk::K, CTRL);
        write(&mut s, "sort size");
        assert_eq!(s.action_words(s.action_on().unwrap()), "Sort by size, the other way round");
        s.edit(Edit::Erase(To::Start), &RefCell::default());
        assert_eq!(s.action_on(), Some(Action::Open), "from the first again");
        write(&mut s, "zzz");
        assert_eq!((s.listed_actions().len(), s.key(vk::ENTER, NONE)), (0, None));
        s.key(vk::ESCAPE, NONE);
        assert!(s.menu.is_none() && s.chosen.count == 1);
    }

    #[test]
    fn what_starts_with_the_letters_comes_first() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::K, CTRL);
        write(&mut s, "re");
        assert_eq!(s.listed_actions()[..2], [Action::Rename, Action::Refresh]);
        assert!(s.listed_actions().contains(&Action::Delete), "recycle, remove");
    }

    #[test]
    fn every_action_has_words_and_a_key_that_does_something() {
        let s = state();
        let mut words: Vec<String> = ALL.iter().map(|action| s.action_words(*action)).collect();
        words.sort();
        words.dedup();
        assert_eq!(words.len(), ALL.len());
        let mut keys: Vec<String> = ALL.iter().map(|a| s.key_words(*a)).filter(|key| !key.is_empty()).collect();
        assert!(keys.contains(&"Ctrl+Shift+N".into()) && keys.contains(&"Alt+Left".into()), "{keys:?}");
        let count = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), count);
    }

    fn with_keys(text: &str) -> State {
        let mut s = state();
        s.set_config(files_core::config::Config::parse(&format!("[keys]\n{text}")).unwrap());
        s
    }

    #[test]
    fn a_shortcut_of_the_users_does_what_the_usual_one_did() {
        let mut s =
            with_keys("rename = 'Ctrl+E'\ndelete = 'Ctrl+Shift+X'\nnew_tab = 'F3'\ncopy = 'Ctrl+X'\ncut = 'Ctrl+C'");
        s.press(&Target::Row(2), 1, NONE);
        s.key(vk::F2, NONE);
        s.key(vk::DELETE, NONE);
        assert!(s.renaming().is_none() && s.jobs().is_empty(), "they mean nothing now");
        let e = u16::from(b'E');
        s.key(e, CTRL);
        assert!(s.renaming().is_some());
        s.key(vk::ESCAPE, NONE);
        s.key(vk::X, BOTH);
        assert_eq!(s.jobs(), [Job::Delete { paths: vec![at("c.txt")], for_good: false }]);
        let clip = |cut| Some(Ask::Clip { paths: vec![at("c.txt")], cut });
        assert_eq!((s.key(vk::X, CTRL), s.key(vk::C, CTRL)), (clip(false), clip(true)));
        assert_eq!((s.key_words(Action::Rename).as_str(), s.key_words(Action::NewTab).as_str()), ("Ctrl+E", "F3"));
        // From the list it is done all the same.
        s.key(vk::K, CTRL);
        write(&mut s, "rename");
        s.key(vk::ENTER, NONE);
        assert!(s.renaming().is_some());
        s.key(vk::ESCAPE, NONE);
        s.key(vk::F1 + 2, NONE);
        assert_eq!(s.tabs.count(), 2);
    }

    #[test]
    fn what_had_no_shortcut_can_have_one_and_the_list_closes_by_its_own() {
        let mut s = with_keys("terminal = 'Ctrl+Shift+E'\nsort_size = 'Alt+S'\nactions = 'F1'\nopen = 'Ctrl+O'");
        assert_eq!(s.key(u16::from(b'E'), BOTH), Some(Ask::Terminal(r"C:\work".into())));
        s.key(vk::S, ALT);
        assert_eq!(s.order.column, Column::Size);
        s.key(vk::K, CTRL);
        assert!(s.menu.is_none());
        s.key(vk::F1, NONE);
        assert!(s.menu.is_some());
        s.key(vk::F1, NONE);
        assert!(s.menu.is_none());
        // Enter opens nothing any more, but still ends what is typed.
        s.press(&Target::Row(2), 1, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), None);
        s.key(vk::F2, NONE);
        write(&mut s, "z.txt");
        s.key(vk::ENTER, NONE);
        assert_eq!(s.jobs().len(), 1);
        assert_eq!(s.key(u16::from(b'O'), CTRL), Some(Ask::Open(at("c.txt"))));
    }

    #[test]
    fn an_archive_opens_like_a_folder_in_which_nothing_can_be_changed() {
        let mut s = state();
        let file = |name: &str| Entry::new(name.into(), false, 5, 0, false);
        s.listed(Ok(vec![file("a.zip"), file("b.txt")]));
        s.press(&Target::Row(0), 1, NONE);
        assert!(s.can(Action::Unpack) && s.can(Action::OpenTab));
        s.press(&Target::Row(1), 1, CTRL);
        assert!(!s.can(Action::Unpack), "a text is chosen too");
        s.press(&Target::Row(0), 1, NONE);
        s.act(Action::Unpack);
        assert_eq!(s.jobs(), [Job::Unpack(vec![at("a.zip")])]);
        s.press(&Target::Row(1), 1, CTRL);
        s.act(Action::Pack);
        assert_eq!(s.jobs(), [Job::Pack { paths: vec![at("a.zip"), at("b.txt")], into: r"C:\work".into() }]);
        s.press(&Target::Row(0), 1, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Read));
        assert_eq!(s.here(), at("a.zip"));
        s.archived = true;
        s.listed(Ok(vec![Entry::new("dir".into(), true, 0, 0, false), file("in.zip"), file("b.txt")]));
        s.press(&Target::Row(2), 1, NONE);
        for (key, held) in
            [(vk::F2, NONE), (vk::DELETE, NONE), (vk::X, CTRL), (vk::V, CTRL), (vk::N, BOTH), (vk::ENTER, ALT)]
        {
            s.notice = None;
            assert_eq!(s.key(key, held), None);
            assert_eq!(s.notice.as_deref(), Some(files_services::CLOSED));
        }
        assert!(s.jobs().is_empty() && s.renaming().is_none() && s.question.is_none());
        let out = vec![at("a.zip").join("b.txt")];
        assert_eq!(s.key(vk::C, CTRL), Some(Ask::Clip { paths: out, cut: false }));
        assert!(s.lift(2, (0.0, 0.0)));
        assert_eq!(s.pull((50.0, 0.0)), Some(vec![at("a.zip").join("b.txt")]));
        s.drag_enters(vec![]);
        let only_copied = super::super::Wants { copy: true, ..Default::default() };
        let now = Instant::now();
        assert_eq!(s.drag_over(Some(&Target::Space), None, (0.0, 0.0), only_copied, now), None, "not into the archive");
        s.drag_ends();
        // One in another is opened like any file.
        assert_eq!(s.open(1), Some(Ask::Open(at("a.zip").join("in.zip"))));
        assert_eq!(s.key(vk::BACKSPACE, NONE), Some(Ask::Read));
        assert!(!s.archived, "out again");
        s.config.view.archives = false;
        s.listed(Ok(vec![file("a.zip")]));
        assert_eq!(s.open(0), Some(Ask::Open(at("a.zip"))));
    }

    #[test]
    fn opening_folders_for_explorer_is_offered_where_it_can_be_had_and_taken_back() {
        let mut s = state();
        assert!(!s.can(Action::Instead));
        for (now, words) in [(false, "with Mochi Files, not Explorer"), (true, "as before")] {
            s.tabs.instead = Some(now);
            s.key(vk::K, CTRL);
            write(&mut s, "open folders");
            assert!(s.action_words(s.action_on().unwrap()).contains(words));
            assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Instead(!now)));
        }
    }

    #[test]
    fn pocket_and_box_are_offered_only_while_the_shell_runs() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::K, CTRL);
        assert!(!s.listed_actions().iter().any(|action| matches!(action, Action::Pocket | Action::Pin)));
        s.key(vk::ESCAPE, NONE);
        s.tabs.shell = true;
        s.press(&Target::Row(2), 1, CTRL);
        s.right_click(Some(&Target::Row(0)), (300.0, 100.0));
        assert_eq!(s.press(&Target::Act(Action::Pocket), 1, NONE), Some(Ask::Pocket(vec![at("a"), at("c.txt")])));
        s.press(&Target::Row(2), 1, NONE);
        assert!(!s.can(Action::Pin), "a text is nothing to start");
        s.press(&Target::Row(0), 1, NONE);
        assert_eq!(s.act(Action::Pin), Some(Ask::Pin(at("a"))));
        s.did("a is pinned to Box".into());
        assert!(s.is_glad());
        s.notice = Some("Cannot open it".into());
        assert!(!s.is_glad());
    }

    #[test]
    fn a_right_click_chooses_what_it_is_on_unless_that_is_chosen() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.press(&Target::Row(2), 1, CTRL);
        s.right_click(Some(&Target::Row(0)), (300.0, 100.0));
        assert_eq!((s.subject().as_str(), s.chosen.count), ("2 items", 2));
        assert!(!s.listed_actions().contains(&Action::Open), "of several");
        assert_eq!(s.action_words(Action::Rename), "Rename 2 items…");
        s.right_click(Some(&Target::Row(3)), (300.0, 100.0));
        assert_eq!((s.subject().as_str(), s.action_on()), ("d.txt", Some(Action::Open)));
        assert!(!s.listed_actions().contains(&Action::OpenTab), "a file");
        s.right_click(Some(&Target::Space), (300.0, 300.0));
        assert_eq!((s.subject().as_str(), s.action_on()), ("work", Some(Action::Paste)));
        s.press(&Target::Act(Action::NewFolder), 1, NONE);
        assert_eq!((s.jobs(), s.menu.is_none()), (vec![Job::NewFolder(r"C:\work".into())], true));
    }

    #[test]
    fn letters_in_the_short_menu_look_among_all_and_its_keys_work() {
        let mut s = state();
        s.right_click(Some(&Target::Row(1)), (300.0, 100.0));
        write(&mut s, "pin");
        assert_eq!((s.actions().unwrap().at, s.action_on()), (At::Middle, Some(Action::PinTab)));
        s.right_click(Some(&Target::Row(1)), (300.0, 100.0));
        s.key(vk::F2, NONE);
        assert!(s.menu.is_none() && s.renaming().is_some());
        s.key(vk::ESCAPE, NONE);
        s.key(vk::MENU, NONE);
        assert_eq!(s.actions().unwrap().at, At::Cursor);
        s.key(vk::K, CTRL);
        assert_eq!(s.actions().unwrap().at, At::Middle);
        s.key(vk::K, CTRL);
        assert!(s.menu.is_none());
    }

    #[test]
    fn a_job_that_ends_meanwhile_does_not_change_what_the_actions_are_about() {
        let mut s = state();
        s.press(&Target::Row(2), 1, NONE);
        s.key(vk::K, CTRL);
        s.key(vk::DOWN, NONE);
        let on = s.action_on();
        let new = Entry::new("New folder".into(), true, 0, 0, false);
        s.told(Told::Made { path: at("New folder"), entry: new.clone(), fresh: true });
        s.told(Told::Restored {
            back: vec![(at("x.txt"), Entry::new("x.txt".into(), false, 0, 0, false))],
            problem: None,
        });
        assert_eq!((s.subject().as_str(), s.action_on(), s.renaming().is_none()), ("c.txt", on, true));
        assert_eq!(s.entries.len(), 6);

        s.changed(vec![files_core::changes::Change::Gone("c.txt".into())]);
        assert_eq!(s.key(vk::ENTER, NONE), None, "what it was about is gone, and nothing takes its place");
        assert!(s.jobs().is_empty());
    }

    #[test]
    fn the_chosen_one_is_meant_wherever_the_cursor_is() {
        let mut s = state();
        s.press(&Target::Row(2), 1, NONE);
        s.key(vk::UP, CTRL);
        s.key(vk::K, CTRL);
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Open(at("c.txt"))));
    }

    #[test]
    fn paths_and_a_terminal_are_of_what_is_chosen_or_the_folder() {
        let mut s = state();
        assert_eq!(s.key(vk::C, BOTH), Some(Ask::Text(r"C:\work".into())));
        assert_eq!(s.key(vk::I, BOTH), Some(Ask::Sizes(r"C:\work".into())));
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::K, CTRL);
        write(&mut s, "terminal");
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Terminal(at("a"))));
        assert_eq!(s.key(vk::I, BOTH), Some(Ask::Sizes(at("a"))));
        s.press(&Target::Row(2), 1, CTRL);
        assert_eq!(s.key(vk::C, BOTH), Some(Ask::Text("C:\\work\\a\r\nC:\\work\\c.txt".into())));
        s.key(vk::K, CTRL);
        write(&mut s, "powershell");
        assert_eq!(s.key(vk::ENTER, NONE), Some(Ask::Terminal(r"C:\work".into())));
    }

    #[test]
    fn windows_menu_is_for_what_is_chosen_and_comes_where_the_short_one_was() {
        let mut s = state();
        s.right_click(Some(&Target::Row(2)), (300.0, 100.0));
        let menu = |paths, at| Some(Ask::Shell { wish: Wish::Menu, paths, at });
        assert_eq!(s.press(&Target::Act(Action::More), 1, NONE), menu(vec![at("c.txt")], Some((300.0, 100.0))));
        s.right_click(Some(&Target::Space), (300.0, 300.0));
        assert_eq!(s.press(&Target::Act(Action::More), 1, NONE), menu(vec![], Some((300.0, 300.0))));
        let folder = Ask::Shell { wish: Wish::Properties, paths: vec![r"C:\work".into()], at: None };
        assert_eq!(s.key(vk::ENTER, ALT), Some(folder), "of the folder when nothing is chosen");
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::K, CTRL);
        assert!(!s.listed_actions().contains(&Action::OpenWith), "a folder");
    }

    #[test]
    fn what_is_chosen_in_windows_menu_is_done_here_to_the_same_files() {
        let mut s = state();
        let work = Path::new(r"C:\work");
        s.press(&Target::Row(2), 1, NONE);
        let paths = [at("c.txt")];
        assert_eq!(s.chosen_there("delete", work, &paths), None);
        assert_eq!(s.jobs(), [Job::Delete { paths: paths.to_vec(), for_good: false }], "into the bin, and undone here");
        s.chosen_there("rename", work, &paths);
        assert!(s.renaming().is_some());
        s.key(vk::ESCAPE, NONE);
        s.press(&Target::Row(3), 1, NONE);
        s.chosen_there("delete", work, &paths);
        assert!(s.jobs().is_empty() && s.notice.is_some(), "another one is chosen by now");
        s.press(&Target::Row(0), 1, NONE);
        assert_eq!(s.chosen_there("paste", work, &[at("a")]), Some(Ask::Paste(at("a"))), "into the folder it was for");
        s.press(&Target::Space, 1, NONE);
        assert_eq!(s.chosen_there("paste", work, &[]), Some(Ask::Paste(work.into())));
        assert_eq!(s.chosen_there("paste", Path::new(r"C:\"), &[]), None);
    }

    #[test]
    fn a_key_that_is_only_held_does_nothing_by_itself() {
        // Windows sends Ctrl alone before every Ctrl with something.
        let press = |s: &mut State, key: u16, held: Modifiers| {
            for (is, alone, before) in [(held.ctrl, vk::CONTROL, CTRL), (held.shift, vk::SHIFT, held)] {
                if is {
                    s.key(alone, before);
                }
            }
            s.key(key, held)
        };
        let mut s = state();
        s.notice = Some("c.txt is open in Word".into());
        let job = Job::Delete { paths: vec![at("c.txt")], for_good: false };
        s.offer_again(Some(job.clone()));
        press(&mut s, vk::R, CTRL);
        assert_eq!(s.jobs(), [job], "it is still said, so it can be tried again");
        press(&mut s, vk::H, BOTH);
        press(&mut s, vk::DOWN, CTRL);
        assert_eq!(s.picking, Some(1), "the panel stays");
        s.key(vk::ESCAPE, NONE);
        s.press(&Target::Row(2), 1, NONE);
        s.key(vk::F2, NONE);
        s.key(vk::CONTROL, CTRL);
        assert!(s.renaming().is_some());
        s.key(vk::ESCAPE, NONE);
        press(&mut s, vk::K, CTRL);
        press(&mut s, vk::K, CTRL);
        assert!(s.menu.is_none(), "closed, not opened anew");
    }
}
