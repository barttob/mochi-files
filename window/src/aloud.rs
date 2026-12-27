//! The window in words, for a screen reader: what is in it, and what the reader's wishes mean. Pure, like `view`;
//! `files_windows::reader` gives it to Windows.

use std::collections::HashMap;
use std::ffi::OsString;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use files_core::entry::{Column, Counted, Entry};
use files_core::history::Step;
use files_core::sizes;
use files_services::{Group, Seen};
use files_windows::reader::{Act, Node, Role, Scene};
use mochi_ui::RectF;

use crate::logic::{Action, Area, Ask, At, Part, State, Taken, Target, Tool};
use crate::view::{self, Frame, Look, Pane};

/// So many lines of a text are read from where it is scrolled to.
const LINES_READ: usize = 40;

/// What a node stands for, by name rather than by place, since places change until a reader's wish arrives.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Subject {
    Window,
    Tabs,
    /// By `Shown::id`.
    Tab(u64),
    TabName,
    CloseTab,
    NewTab,
    Places,
    /// A drive may be among the favourites too.
    Place(Group, PathBuf),
    PlaceName,
    /// The name of a file while it is typed.
    NewName,
    /// What entries are chosen by.
    ChooseBy,
    /// The menu of a place or a button, and a line in it.
    Menu,
    Line(usize),
    /// The list of actions, the field to find one in, and one in it.
    Actions,
    FindAction,
    Act(Action),
    /// The programs for a file, and one in that list.
    Programs,
    Program(usize),
    /// What is in a file, a line of that, and what can be done there.
    Preview,
    PreviewLine(usize),
    PreviewOpen,
    PreviewPage(bool),
    PreviewPlay,
    PreviewClose,
    /// The panel for renaming many files, something in it, and a file there.
    Many,
    ManyPart(Part),
    ManyFile(OsString),
    /// Whether to delete for good, and an answer.
    Question,
    Answer(usize),
    /// What to do where a name is taken, and a line of that.
    Taken,
    Settle(usize),
    Bar,
    Step(Step),
    Crumb(PathBuf),
    Path,
    /// The field to find files with, or the button for it; and what ends that.
    Search,
    SearchClose,
    Offers,
    Offer(String),
    Columns,
    Column(Column),
    /// Opens the panel in which columns are chosen, that panel, and a line in it; None is the one for the usual ones.
    PickColumns,
    Picker,
    Pick(Option<Column>),
    /// The list of this folder: another folder is another list, whose name is then read.
    List(PathBuf),
    /// The folder too, for the same reason.
    Row(PathBuf, OsString),
    /// The same for a folder in another column than the one in use.
    Near(PathBuf),
    NearRow(PathBuf, OsString),
    Footer,
    Count,
    /// What the footer offers in the Recycle Bin and among duplicates.
    Offered,
    /// Of the job with this number.
    Pause(u64),
    Stop(u64),
    ShowJobs,
    /// The list of jobs, and one in it.
    Jobs,
    Job(u64),
    Again,
    Tool(Tool),
    ClosePane,
    /// One of two folders side by side.
    Pane,
    /// Something in the one on the right (true) or on the left, whichever is in use.
    In(bool, Box<Subject>),
}

/// The window's scene, and what each node in it stands for.
#[derive(Default)]
pub struct Aloud {
    subjects: HashMap<u64, Subject>,
    remark: Option<String>,
}

struct Draft<'a> {
    nodes: Vec<Node>,
    subjects: HashMap<u64, Subject>,
    look: &'a Look,
    scale: f32,
    /// Which of two folders is being described, and whether it is the one not in use.
    side: Option<bool>,
    there: bool,
}

impl Draft<'_> {
    fn add(&mut self, parent: usize, role: Role, subject: Subject, name: impl Into<String>) -> usize {
        let subject = match self.side {
            Some(right) => Subject::In(right, Box::new(subject)),
            None => subject,
        };
        // Always the same for the same subject; never 0.
        let mut hasher = DefaultHasher::new();
        subject.hash(&mut hasher);
        let id = hasher.finish().max(1);
        self.subjects.insert(id, subject);
        self.nodes.push(Node { id, parent, role, name: name.into(), ..Node::default() });
        self.nodes.len() - 1
    }

    fn pixels(&self, rect: RectF) -> Option<[f64; 4]> {
        let place = [rect.x, rect.y, rect.w, rect.h].map(|at| f64::from(at * self.scale));
        (rect.w > 0.0 && rect.h > 0.0).then_some(place)
    }

    /// Where `target` takes clicks.
    fn hit(&self, target: &Target) -> Option<[f64; 4]> {
        let same = |hit: &Target| hit.inner() == target && matches!(hit, Target::There(_)) == self.there;
        let rect = self.look.hits.iter().rev().find(|(_, hit)| same(hit)).map(|(rect, _)| *rect)?;
        self.pixels(rect)
    }

    /// A folder with everything of its own. Gives its list, the field in which its path is typed and the row with the
    /// cursor.
    fn pane(&mut self, window: usize, state: &State, parts: &Pane, frame: &Frame) -> [Option<usize>; 3] {
        let (mut typed, mut row) = (None, None);
        let bar = self.add(window, Role::Group, Subject::Bar, "Path");
        self.nodes[bar].rect = self.pixels(parts.path);
        for (step, name) in [(Step::Back, "Back"), (Step::Forward, "Forward"), (Step::Up, "Up")] {
            let node = self.add(bar, Role::Button, Subject::Step(step), name);
            self.nodes[node].rect = self.hit(&Target::Step(step));
            self.nodes[node].acts = true;
            self.nodes[node].disabled = !state.can_go(step);
        }
        if let Some(typing) = &state.typing {
            let field = self.add(bar, Role::Field, Subject::Path, "Path");
            self.nodes[field].rect = self.pixels(parts.path);
            self.nodes[field].focusable = true;
            self.nodes[field].text = Some(typing.text.to_string());
            typed = Some(field);
        } else if let Some(choosing) = &state.choosing {
            let field = self.add(bar, Role::Field, Subject::ChooseBy, format!("Choose in {} by name", state.title()));
            self.nodes[field].rect = self.pixels(parts.path);
            self.nodes[field].focusable = true;
            self.nodes[field].text = Some(choosing.text.to_string());
            let help = "Also by type:, size: and date:. Enter keeps the choice, Escape brings back the last";
            self.nodes[field].help = choosing.problem.clone().unwrap_or(help.into());
            typed = Some(field);
        } else if let Some(search) = &state.search {
            let field = self.add(bar, Role::Field, Subject::Search, format!("Find in {} and below", state.title()));
            self.nodes[field].rect = self.hit(&Target::Search);
            self.nodes[field].focusable = true;
            self.nodes[field].text = Some(search.text.to_string());
            self.nodes[field].help = search.problem.clone().unwrap_or("Also by text:, type:, size: and date:".into());
            typed = search.typing.then_some(field);
        } else {
            let crumbs = state.crumbs();
            let last = crumbs.len() - 1;
            for (i, (name, path)) in crumbs.into_iter().enumerate() {
                if i == last {
                    let node = self.add(bar, Role::Button, Subject::Path, name);
                    self.nodes[node].help = "Type another path".into();
                    self.nodes[node].rect = self.hit(&Target::Path);
                    self.nodes[node].acts = true;
                } else {
                    let node = self.add(bar, Role::Button, Subject::Crumb(path.clone()), name);
                    self.nodes[node].rect = self.hit(&Target::Crumb(path));
                    self.nodes[node].acts = true;
                }
            }
        }
        // As they are drawn, from right to left.
        let mut tools: Vec<(RectF, Tool)> = self
            .look
            .hits
            .iter()
            .filter_map(|(rect, hit)| {
                let here = matches!(hit, Target::There(_)) == self.there;
                Some((*rect, Tool::of_target(hit.inner()).filter(|_| here)?))
            })
            .collect();
        tools.sort_by(|a, b| a.0.x.total_cmp(&b.0.x));
        for (rect, tool) in
            tools.into_iter().filter(|(_, tool)| state.search.is_none() || *tool != Tool::Does(Action::Find))
        {
            let node = self.add(bar, Role::Button, Subject::Tool(tool), state.tool_words(tool));
            self.nodes[node].rect = self.pixels(rect);
            self.nodes[node].acts = true;
            self.nodes[node].disabled = !self.there && !state.may(tool);
        }
        for (target, subject, name) in [
            (Target::SearchClose, Subject::SearchClose, "End the search"),
            (Target::ClosePane, Subject::ClosePane, "Close this folder"),
        ] {
            let Some(rect) = self.hit(&target) else { continue };
            let node = self.add(bar, Role::Button, subject, name);
            self.nodes[node].rect = Some(rect);
            self.nodes[node].acts = true;
        }

        let columns = self.add(window, Role::Group, Subject::Columns, "Columns");
        self.nodes[columns].rect = self.pixels(parts.columns);
        // From left to right, as they were drawn.
        let heads = self.look.hits.iter().filter(|(_, hit)| matches!(hit, Target::There(_)) == self.there);
        let heads: Vec<Column> = heads
            .filter_map(|(_, hit)| if let Target::Column(column) = hit.inner() { Some(*column) } else { None })
            .collect();
        for column in heads {
            let node = self.add(columns, Role::Heading, Subject::Column(column), state.heading(column));
            self.nodes[node].rect = self.hit(&Target::Column(column));
            self.nodes[node].acts = true;
            if state.order.column == column {
                let way = if state.order.descending { "Sorted descending" } else { "Sorted ascending" };
                self.nodes[node].help = way.into();
            }
        }

        let pick = self.add(columns, Role::Button, Subject::PickColumns, "Choose columns");
        self.nodes[pick].acts = true;

        let here = state.here().to_path_buf();
        let list = self.add(window, Role::List, Subject::List(here.clone()), state.title());
        self.nodes[list].rect = self.pixels(parts.list);
        self.nodes[list].focusable = true;
        self.nodes[list].help = state.problem.clone().unwrap_or_else(|| items(state));
        if state.end() > 0.0 {
            let seen = f64::from(parts.list.h);
            self.nodes[list].scroll = Some((state.scroll / state.end() * 100.0, seen / (seen + state.end()) * 100.0));
        }
        // The cursor may be out of sight, and is what a reader wants most.
        let shown = state.in_view();
        let cursor = state.cursor.filter(|cursor| *cursor < state.entries.len());
        let before = cursor.filter(|cursor| *cursor < shown.start);
        let after = cursor.filter(|cursor| *cursor >= shown.end);
        for i in before.into_iter().chain(shown).chain(after) {
            let entry = &state.entries[i];
            let subject = Subject::Row(here.clone(), entry.file_name().to_os_string());
            let node = self.add(list, Role::Item, subject, &entry.name);
            self.nodes[node].help = about(entry, frame);
            if let Some((which, count)) = state.copy_of(i) {
                self.nodes[node].help.push_str(&format!(", copy {which} of {count}"));
            }
            self.nodes[node].rect = self.hit(&Target::Row(i));
            self.nodes[node].acts = true;
            self.nodes[node].focusable = true;
            self.nodes[node].chosen = Some(entry.chosen);
            self.nodes[node].place = Some((i + 1, state.entries.len()));
            if cursor == Some(i) {
                row = Some(node);
            }
        }

        for (slot, near) in state.neighbours() {
            let folder = near.here().to_path_buf();
            let before = slot < state.slot();
            let list = self.add(window, Role::List, Subject::Near(folder.clone()), near.title());
            self.nodes[list].help = if before { "Holds this folder" } else { "In the folder under the cursor" }.into();
            for i in near.in_view() {
                let entry = &near.entries[i];
                let subject = Subject::NearRow(folder.clone(), entry.file_name().to_os_string());
                let node = self.add(list, Role::Item, subject, &entry.name);
                self.nodes[node].help = about(entry, frame);
                self.nodes[node].rect = self.hit(&Target::Near(slot, Box::new(Target::Row(i))));
                self.nodes[node].acts = true;
                self.nodes[node].chosen = Some(entry.chosen);
                self.nodes[node].place = Some((i + 1, near.entries.len()));
            }
        }

        let says = state.notice.clone().unwrap_or_else(|| words(state));
        let footer = self.add(window, Role::Text, Subject::Footer, says);
        self.nodes[footer].rect = self.pixels(parts.footer);
        if let Some(rect) = self.hit(&Target::Count) {
            let node = self.add(window, Role::Button, Subject::Count, "Count size");
            self.nodes[node].rect = Some(rect);
            self.nodes[node].acts = true;
        }
        let offered = state.footer_action().filter(|_| state.actions().is_none());
        if let Some((action, rect)) = offered.and_then(|action| Some((action, self.hit(&Target::Act(action))?))) {
            let node = self.add(window, Role::Button, Subject::Offered, state.action_words(action));
            self.nodes[node].rect = Some(rect);
            self.nodes[node].acts = true;
        }
        let several = state.going().count() > 1;
        let mut buttons = vec![
            (Target::Again, Subject::Again, state.again_words().to_string()),
            (Target::ShowJobs, Subject::ShowJobs, "Show all jobs".into()),
        ];
        for going in state.going() {
            let Some(number) = going.number else { continue };
            // Of several each says which it is about.
            let what = if several { format!(" {}", going.what) } else { String::new() };
            let pause = if going.paused { "Go on" } else { "Pause" };
            buttons.push((Target::Pause(number), Subject::Pause(number), format!("{pause}{what}")));
            buttons.push((
                Target::Stop(number),
                Subject::Stop(number),
                format!("Stop {}{what}", going.words.to_lowercase()),
            ));
        }
        for (target, subject, words) in buttons {
            if let Some(rect) = self.hit(&target) {
                let node = self.add(window, Role::Button, subject, words);
                self.nodes[node].rect = Some(rect);
                self.nodes[node].acts = true;
            }
        }

        // Last, since they lie over the rest.
        if let Some(line) = state.looking() {
            let panel = self.add(window, Role::List, Subject::Jobs, "What is going on");
            self.nodes[panel].rect = self.hit(&Target::Jobs);
            let count = state.going().count();
            for (i, going) in state.going().enumerate() {
                let Some(number) = going.number else { continue };
                let name = format!("{} {}, {}", going.words, going.what, going.state());
                let node = self.add(panel, Role::Item, Subject::Job(number), name);
                self.nodes[node].rect = self.hit(&Target::Job(i));
                self.nodes[node].acts = going.may_pause();
                self.nodes[node].focusable = true;
                self.nodes[node].place = Some((i + 1, count));
                if line == Some(i) {
                    typed = Some(node);
                }
            }
            if line.is_none() {
                self.nodes[panel].focusable = true;
                typed = Some(panel);
            }
        }
        if let Some(line) = state.picking {
            let panel = self.add(window, Role::List, Subject::Picker, "Columns to show");
            self.nodes[panel].rect = self.hit(&Target::Picker);
            let shapes = state.columns();
            let lines = shapes.all().iter().map(Some).chain([None]);
            for (i, shape) in lines.enumerate() {
                let name = shape.map_or("The usual columns", |shape| state.heading(shape.column));
                let node = self.add(panel, Role::Item, Subject::Pick(shape.map(|shape| shape.column)), name);
                self.nodes[node].rect = self.hit(&Target::Pick(i));
                self.nodes[node].acts = true;
                self.nodes[node].focusable = true;
                self.nodes[node].chosen = shape.map(|shape| shape.shown);
                self.nodes[node].place = Some((i + 1, shapes.all().len() + 1));
                if line == i {
                    typed = Some(node);
                }
            }
        }
        if let Some(typing) = state.typing.as_ref().filter(|typing| !typing.offers.is_empty()) {
            let offers = self.add(window, Role::List, Subject::Offers, "Folders");
            for (i, name) in typing.offers.iter().enumerate() {
                let node = self.add(offers, Role::Item, Subject::Offer(name.clone()), name);
                self.nodes[node].rect = self.hit(&Target::Offer(i));
                self.nodes[node].acts = true;
                self.nodes[node].chosen = Some(typing.offer == Some(i));
                self.nodes[node].place = Some((i + 1, typing.offers.len()));
            }
        }
        [Some(list), typed, row]
    }
}

impl Aloud {
    /// The window as it is, and what to say that no node tells.
    pub fn scene(&mut self, state: &State, look: &Look, frame: &Frame) -> (Scene, Option<String>) {
        let (nodes, subjects) = (Vec::new(), HashMap::new());
        let mut draft = Draft { nodes, subjects, look, scale: frame.scale, side: None, there: false };
        let window = draft.add(0, Role::Window, Subject::Window, "Mochi Files");
        draft.nodes[window].rect = draft.pixels(RectF::new(0.0, 0.0, frame.width, frame.height));
        let mut focus = None;

        let tabs = draft.add(window, Role::Tabs, Subject::Tabs, "Tabs");
        let shown = state.shown_tabs();
        for (i, tab) in shown.iter().enumerate() {
            let node = draft.add(tabs, Role::Tab, Subject::Tab(tab.id), &tab.title);
            draft.nodes[node].rect = draft.hit(&Target::Tab(i));
            draft.nodes[node].chosen = Some(i == state.tabs.at());
            draft.nodes[node].place = Some((i + 1, shown.len()));
            draft.nodes[node].help = if tab.pinned { "Pinned".into() } else { String::new() };
        }
        if let Some(name) = &state.tabs.naming {
            let node = draft.add(window, Role::Field, Subject::TabName, "Name of the tab");
            draft.nodes[node].rect = draft.hit(&Target::Tab(state.tabs.at()));
            draft.nodes[node].focusable = true;
            draft.nodes[node].text = Some(name.to_string());
            focus = Some(node);
        }
        for (target, subject, name) in [
            (Target::CloseTab(state.tabs.at()), Subject::CloseTab, "Close this tab"),
            (Target::NewTab, Subject::NewTab, "New tab"),
        ] {
            let node = draft.add(window, Role::Button, subject, name);
            draft.nodes[node].rect = draft.hit(&target);
            draft.nodes[node].acts = true;
        }

        let places = draft.add(window, Role::List, Subject::Places, "Places");
        draft.nodes[places].rect = draft.pixels(look.parts.places);
        for (i, place) in state.places.iter().enumerate() {
            let node = draft.add(places, Role::Item, Subject::Place(place.group, place.path.clone()), &place.name);
            draft.nodes[node].help = if place.group == Group::Favourite { "Favourite".into() } else { String::new() };
            draft.nodes[node].rect = draft.hit(&Target::Place(i));
            draft.nodes[node].acts = true;
            draft.nodes[node].focusable = true;
            draft.nodes[node].chosen = Some(state.at_place() == Some(i));
            draft.nodes[node].place = Some((i + 1, state.places.len()));
            if focus.is_none() && state.area == Area::Places && state.place == i {
                focus = Some(node);
            }
        }
        if let Some((i, name)) = (0..state.places.len()).find_map(|i| Some((i, state.naming_at(i)?))) {
            let node = draft.add(window, Role::Field, Subject::PlaceName, "Name of the favourite");
            draft.nodes[node].rect = draft.hit(&Target::Place(i));
            draft.nodes[node].focusable = true;
            draft.nodes[node].text = Some(name.to_string());
            focus = Some(node);
        }

        if let Some((i, name)) = state.renaming() {
            let node = draft.add(window, Role::Field, Subject::NewName, "New name");
            draft.nodes[node].help = state.entries[i].name.clone();
            draft.nodes[node].rect = draft.hit(&Target::Row(i));
            draft.nodes[node].focusable = true;
            draft.nodes[node].text = Some(name.to_string());
            focus = Some(node);
        }

        let mut used = [None; 3];
        // From left to right.
        let mut panes = vec![(state, &look.parts.pane, false)];
        if let Some((other, parts)) = state.other().zip(look.parts.other.as_ref()) {
            panes.insert(usize::from(!state.is_right()), (other, parts, true));
        }
        for (pane, parts, there) in panes {
            let mut parent = window;
            if state.other().is_some() {
                draft.side = Some(pane.is_right());
                let name = if pane.is_right() { "Folder on the right" } else { "Folder on the left" };
                parent = draft.add(window, Role::Group, Subject::Pane, name);
                let (path, footer) = (parts.path, parts.footer);
                let whole = RectF::new(footer.x, path.y, footer.w, footer.bottom() - path.y);
                draft.nodes[parent].rect = draft.pixels(whole);
            }
            draft.there = there;
            let found = draft.pane(parent, pane, parts, frame);
            if !there {
                used = found;
            }
        }

        // Last, since it lies over the rest.
        let mut line = None;
        draft.side = None;
        draft.there = false;
        if let Some((name, _, on)) = state.menu_at() {
            let list = draft.add(window, Role::List, Subject::Menu, name);
            let lines = state.menu_lines();
            draft.nodes[list].rect = draft.hit(&Target::Menu);
            for (i, (_, words, _)) in lines.iter().enumerate() {
                let node = draft.add(list, Role::Item, Subject::Line(i), *words);
                draft.nodes[node].rect = draft.hit(&Target::Line(i));
                draft.nodes[node].acts = true;
                draft.nodes[node].focusable = true;
                draft.nodes[node].place = Some((i + 1, lines.len()));
                if on == i {
                    line = Some(node);
                }
            }
        }

        if let Some((preview, front)) = state.preview.as_ref().and_then(|preview| Some((preview, preview.front()?))) {
            let name = format!("Look into {}", front.entry.name);
            let group = draft.add(window, Role::Group, Subject::Preview, name);
            draft.nodes[group].rect = draft.hit(&Target::Preview);
            draft.nodes[group].help = state.preview_words().unwrap_or_default();
            if let Some(Seen::Text { lines, .. }) = &front.seen {
                let first = preview.first();
                let seen = lines.iter().enumerate().skip(first).take(LINES_READ);
                for (i, line) in seen.filter(|(_, line)| !line.trim().is_empty()) {
                    draft.add(group, Role::Text, Subject::PreviewLine(i), line);
                }
            }
            let plays = state.play().is_some_and(|play| play.plays());
            for (target, subject, words) in [
                (Target::PreviewOpen, Subject::PreviewOpen, state.enter_words()),
                (Target::PreviewPage(false), Subject::PreviewPage(false), "Page before"),
                (Target::PreviewPage(true), Subject::PreviewPage(true), "Next page"),
                (Target::PreviewPlay, Subject::PreviewPlay, if plays { "Pause" } else { "Play" }),
                (Target::PreviewClose, Subject::PreviewClose, "Close the preview"),
            ] {
                if matches!(target, Target::PreviewPage(next) if !state.may_turn(next))
                    || target == Target::PreviewPlay && !state.may_play()
                {
                    continue;
                }
                let node = draft.add(group, Role::Button, subject, words);
                draft.nodes[node].rect = draft.hit(&target);
                if target == Target::PreviewPlay {
                    draft.nodes[node].help = state.play_words().unwrap_or_default();
                }
                draft.nodes[node].acts = true;
            }
        }

        if let Some(actions) = state.actions() {
            let name = format!("What to do with {}", state.subject());
            let list = draft.add(window, Role::List, Subject::Actions, name);
            draft.nodes[list].rect = draft.hit(&Target::Actions);
            if actions.at == At::Middle {
                let node = draft.add(list, Role::Field, Subject::FindAction, "Find an action");
                draft.nodes[node].rect = draft.hit(&Target::Actions);
                draft.nodes[node].focusable = true;
                draft.nodes[node].text = Some(actions.text.to_string());
                // Nothing is called what was typed, or else one in the list has the keyboard.
                line = Some(node);
            }
            let all = state.listed_actions();
            for (i, action) in all.iter().enumerate() {
                let node = draft.add(list, Role::Item, Subject::Act(*action), state.action_words(*action));
                draft.nodes[node].help = state.key_words(*action);
                draft.nodes[node].rect = draft.hit(&Target::Act(*action));
                draft.nodes[node].acts = true;
                draft.nodes[node].focusable = true;
                draft.nodes[node].place = Some((i + 1, all.len()));
                if state.action_on() == Some(*action) {
                    line = Some(node);
                }
            }
        }

        if let Some(programs) = state.programs() {
            let list = draft.add(window, Role::List, Subject::Programs, format!("Open {} with", programs.name()));
            draft.nodes[list].rect = draft.hit(&Target::Programs);
            draft.nodes[list].focusable = true;
            let all = programs.lines();
            draft.nodes[list].help = if all.is_empty() { "Looking for programs…".into() } else { String::new() };
            line = Some(list);
            for (i, words) in all.iter().enumerate() {
                let node = draft.add(list, Role::Item, Subject::Program(i), *words);
                draft.nodes[node].rect = draft.hit(&Target::Program(i));
                draft.nodes[node].acts = true;
                draft.nodes[node].focusable = true;
                draft.nodes[node].place = Some((i + 1, all.len()));
                if programs.line == i {
                    line = Some(node);
                }
            }
        }

        if let Some(many) = &state.many {
            let list = draft.add(window, Role::List, Subject::Many, many.title());
            draft.nodes[list].rect = draft.hit(&Target::Many(Part::Panel));
            draft.nodes[list].help = many.state();
            let with = if many.find.is_empty() { "New name" } else { "What to put in its place" };
            for (part, name, text) in [
                (Part::Find, "Find in the names", Some(&many.find)),
                (Part::With, with, Some(&many.with)),
                (Part::Letters, &format!("Letters: {}", many.letters.words()), None),
                (Part::Extension, if many.extension { "Extensions too: on" } else { "Extensions too: off" }, None),
                (Part::Number, "Put in a number", None),
                (Part::Date, "Put in the date", None),
                (Part::Name, "Put in the old name", None),
                (Part::Go, "Rename", None),
                (Part::Cancel, "Cancel", None),
            ] {
                let role = if text.is_some() { Role::Field } else { Role::Button };
                let node = draft.add(list, role, Subject::ManyPart(part), name);
                draft.nodes[node].rect = draft.hit(&Target::Many(part));
                draft.nodes[node].acts = text.is_none();
                draft.nodes[node].disabled = part == Part::Go && !many.may_go();
                draft.nodes[node].focusable = !matches!(part, Part::Number | Part::Date | Part::Name);
                draft.nodes[node].text = text.map(|text| text.to_string());
                if part == Part::Go {
                    draft.nodes[node].help = many.state();
                }
                if many.on == part {
                    line = Some(node);
                }
            }
            let seen = view::many_fits(state, (frame.width, frame.height));
            for (i, new) in many.all.iter().enumerate().skip(many.first()).take(seen) {
                let place = new.folder().map_or(String::new(), |folder| format!(", in {}", folder.display()));
                let words = match &new.problem {
                    Some(problem) => format!("{} cannot become {}: {problem}", new.old, new.name),
                    None if new.changes() => format!("{} becomes {}", new.old, new.name),
                    None => format!("{} stays", new.old),
                };
                let node = draft.add(list, Role::Item, Subject::ManyFile(new.file.clone()), words + &place);
                draft.nodes[node].place = Some((i + 1, many.all.len()));
            }
        }

        if let Some(question) = &state.question {
            let words = format!("{} {}. {}", question.title(), question.what, question.more);
            let list = draft.add(window, Role::List, Subject::Question, words);
            draft.nodes[list].rect = draft.hit(&Target::Question);
            for (i, answer) in question.answers().into_iter().enumerate() {
                let node = draft.add(list, Role::Item, Subject::Answer(i), answer);
                draft.nodes[node].rect = draft.hit(&Target::Answer(i));
                draft.nodes[node].acts = true;
                draft.nodes[node].focusable = true;
                draft.nodes[node].place = Some((i + 1, question.answers().len()));
                if question.line == i {
                    line = Some(node);
                }
            }
        }

        if let Some(taken) = &state.tabs.taken {
            let list = draft.add(window, Role::List, Subject::Taken, both(taken, frame));
            let answers = taken.answers();
            let words = answers.iter().map(|(_, words)| words.to_string());
            let all: Vec<String> = words.chain(taken.others()).collect();
            for (i, words) in all.iter().enumerate() {
                let words = if i == answers.len() && taken.all { format!("{words}, chosen") } else { words.clone() };
                let node = draft.add(list, Role::Item, Subject::Settle(i), words);
                draft.nodes[node].rect = draft.hit(&Target::Settle(i));
                draft.nodes[node].acts = true;
                draft.nodes[node].focusable = true;
                draft.nodes[node].place = Some((i + 1, all.len()));
                if taken.line == i {
                    line = Some(node);
                }
            }
        }

        let [list, typed, row] = used;
        let focus = line.or(typed).or(focus).or(row).or(list).map_or(0, |node| draft.nodes[node].id);
        self.subjects = draft.subjects;
        let remark = remark(state, frame);
        let new = remark != self.remark;
        self.remark.clone_from(&remark);
        let scene = Scene { nodes: draft.nodes, focus: frame.active.then_some(focus) };
        (scene, remark.filter(|_| new && frame.active))
    }

    /// Does what a reader wants with the node `id`.
    pub fn act(&self, state: &mut State, id: u64, act: Act) -> Option<Ask> {
        Self::wish(state, self.subjects.get(&id)?, act)
    }

    fn wish(state: &mut State, subject: &Subject, act: Act) -> Option<Ask> {
        let target = match subject {
            Subject::In(right, inner) => {
                if *right != state.is_right() {
                    // Looking around there is not yet going there.
                    if matches!(act, Act::Show | Act::Page(_) | Act::Step(_) | Act::ScrollTo(_)) {
                        return Self::wish(state.other_mut()?, inner, act);
                    }
                    if !state.switch() {
                        return None;
                    }
                }
                return Self::wish(state, inner, act);
            }
            Subject::Row(folder, name) => {
                // The rows of a folder that is being left are not to be opened by their places in the next.
                let index = state.position(name).filter(|_| *folder == state.here() && !state.is_arriving())?;
                match act {
                    Act::Focus => state.move_to(index),
                    Act::Do => return state.open(index),
                    Act::Choose => state.choose_only(index),
                    Act::Add | Act::Remove => state.choose_too(index, act == Act::Add),
                    Act::Show => state.show_row(index),
                    _ => {}
                }
                return None;
            }
            Subject::NearRow(folder, name) => {
                let (slot, near) = state.neighbours().find(|(_, near)| near.here() == folder)?;
                Target::Near(slot, Box::new(Target::Row(near.position(name)?)))
            }
            Subject::List(_) => {
                match act {
                    Act::Focus => state.area = Area::List,
                    Act::Page(down) => state.page(down),
                    Act::Step(down) => state.scroll_by(if down { state.row() } else { -state.row() }, false),
                    Act::ScrollTo(percent) => state.scroll_to(state.end() * percent / 100.0),
                    _ => {}
                }
                return None;
            }
            Subject::Answer(line) => {
                // The question may be another by now, and the same answer would then mean something else.
                match (act, state.question.as_mut()) {
                    (Act::Focus, Some(question)) => question.line = *line,
                    (Act::Do, Some(question)) if question.line == *line => {
                        return state.press(&Target::Answer(*line), 1, Default::default());
                    }
                    _ => {}
                }
                return None;
            }
            Subject::Settle(line) => {
                // As above: only where the keyboard is, since the question may be about another file by now.
                match (act, state.tabs.taken.as_mut()) {
                    (Act::Focus, Some(taken)) => taken.line = *line,
                    (Act::Do, Some(taken)) if taken.line == *line => {
                        return state.press(&Target::Settle(*line), 1, Default::default());
                    }
                    _ => {}
                }
                return None;
            }
            Subject::Line(line) => {
                if act == Act::Do && state.menu_at().is_some() {
                    return state.press(&Target::Line(*line), 1, Default::default());
                }
                return None;
            }
            Subject::Act(action) => {
                state.actions()?;
                if act == Act::Focus {
                    state.put_on_action(*action);
                    return None;
                }
                Target::Act(*action)
            }
            Subject::Program(line) => {
                state.programs()?;
                if act == Act::Focus {
                    state.put_on_program(*line);
                    return None;
                }
                Target::Program(*line)
            }
            Subject::ManyPart(part) => {
                let many = state.many.as_mut()?;
                match act {
                    Act::Focus => many.on = *part,
                    Act::Type(text) => {
                        many.on = *part;
                        return state.type_over(&text);
                    }
                    Act::Do => return state.press(&Target::Many(*part), 1, Default::default()),
                    _ => {}
                }
                return None;
            }
            Subject::PlaceName | Subject::NewName | Subject::FindAction | Subject::ChooseBy => match act {
                Act::Type(text) => return state.type_over(&text),
                _ => return None,
            },
            Subject::Place(group, path) => {
                let index = state.places.iter().position(|place| place.group == *group && place.path == *path)?;
                if act == Act::Focus {
                    (state.area, state.place) = (Area::Places, index);
                    return None;
                }
                Target::Place(index)
            }
            Subject::Path => match act {
                Act::Type(text) => return state.type_over(&text),
                _ if state.typing.is_some() => return None,
                _ => Target::Path,
            },
            Subject::Offer(name) => {
                Target::Offer(state.typing.as_ref()?.offers.iter().position(|offer| offer == name)?)
            }
            Subject::PickColumns => {
                if act == Act::Do {
                    state.pick_columns(None);
                }
                return None;
            }
            Subject::Pick(column) => {
                state.picking?;
                let shapes = state.columns();
                let index = shapes.all().iter().position(|shape| Some(shape.column) == *column);
                let shown = index.map(|index| shapes.all()[index].shown);
                let line = index.unwrap_or(shapes.all().len());
                match act {
                    Act::Focus => state.picking = Some(line),
                    Act::Do => state.pick(line),
                    Act::Choose | Act::Add if shown == Some(false) => state.pick(line),
                    Act::Remove if shown == Some(true) => state.pick(line),
                    _ => {}
                }
                return None;
            }
            Subject::Tab(id) => {
                let index = state.shown_tabs().iter().position(|tab| tab.id == *id)?;
                return if matches!(act, Act::Do | Act::Choose) { state.turn_to(index) } else { None };
            }
            Subject::TabName => match act {
                Act::Type(text) => return state.type_over(&text),
                _ => return None,
            },
            Subject::CloseTab => Target::CloseTab(state.tabs.at()),
            Subject::NewTab => Target::NewTab,
            Subject::Step(step) => Target::Step(*step),
            Subject::Crumb(path) => Target::Crumb(path.clone()),
            Subject::Column(column) => Target::Column(*column),
            Subject::Count => Target::Count,
            Subject::Offered => Target::Act(state.footer_action()?),
            Subject::Pause(number) => Target::Pause(*number),
            Subject::ShowJobs => Target::ShowJobs,
            Subject::Job(number) => {
                let line = state.going().position(|going| going.number == Some(*number))?;
                match act {
                    Act::Focus if state.looking().is_some() => state.look_at(line),
                    Act::Do => return state.press(&Target::Pause(*number), 1, Default::default()),
                    _ => {}
                }
                return None;
            }
            Subject::PreviewOpen => Target::PreviewOpen,
            Subject::PreviewPage(next) => Target::PreviewPage(*next),
            Subject::PreviewPlay => Target::PreviewPlay,
            Subject::PreviewClose => Target::PreviewClose,
            Subject::Again => Target::Again,
            Subject::Stop(number) => Target::Stop(*number),
            Subject::Tool(tool) => tool.target(),
            Subject::Search => Target::Search,
            Subject::SearchClose => Target::SearchClose,
            Subject::ClosePane => Target::ClosePane,
            Subject::Window
            | Subject::Near(_)
            | Subject::Pane
            | Subject::Tabs
            | Subject::Places
            | Subject::Bar
            | Subject::Offers
            | Subject::Columns
            | Subject::Picker
            | Subject::Jobs
            | Subject::Menu
            | Subject::Actions
            | Subject::Programs
            | Subject::Preview
            | Subject::PreviewLine(_)
            | Subject::Many
            | Subject::ManyFile(_)
            | Subject::Question
            | Subject::Taken
            | Subject::Footer => {
                return None;
            }
        };
        matches!(act, Act::Do | Act::Choose).then(|| state.press(&target, 1, Default::default())).flatten()
    }
}

fn items(state: &State) -> String {
    match state.entries.len() {
        _ if state.partial => "Reading…".into(),
        _ if state.query().is_some() => state.found_words().unwrap_or_default(),
        0 => "Nothing in here".into(),
        1 => "1 item".into(),
        count => format!("{count} items"),
    }
}

/// The footer, without the signs that only look good.
fn words(state: &State) -> String {
    view::summary(state).replace("   ·   ", ", ")
}

/// What the columns say of an entry.
fn about(entry: &Entry, frame: &Frame) -> String {
    let mut out = entry.kind();
    if entry.hidden {
        out.push_str(", hidden");
    }
    if !entry.folder || matches!(entry.counted, Counted::Done | Counted::Partly) {
        out.push_str(if entry.counted == Counted::Partly { ", at least " } else { ", " });
        out.push_str(&sizes::words(entry.size));
    }
    let date = (frame.date)(entry.modified);
    if !date.is_empty() {
        out.push_str(if entry.home.is_some() { ", deleted " } else { ", changed " });
        out.push_str(&date);
    }
    if let Some(home) = &entry.home {
        out.push_str(&format!(", was in {}", home.display()));
    } else if let Some(folder) = entry.folder_below() {
        out.push_str(&format!(", in {}", folder.display()));
    }
    out
}

/// The question about a name that is taken, whole.
fn both(taken: &Taken, frame: &Frame) -> String {
    let (here, comes) = (&taken.clash.here, &taken.clash.comes);
    let [date, size] = view::sides(here, comes, frame.date);
    let [new_date, new_size] = view::sides(comes, here, frame.date);
    let (title, more) = (Taken::TITLE, taken.more().join(". "));
    format!("{title}: {}. Here now: {date}, {size}. To come: {new_date}, {new_size}. {more}", taken.name())
}

/// What is to be said as soon as it is so: something that went wrong, the folder a typed path would go on with, how much
/// is chosen, and how much is in what was counted.
fn remark(state: &State, frame: &Frame) -> Option<String> {
    if let Some(taken) = &state.tabs.taken {
        return Some(both(taken, frame));
    }
    if let Some(question) = &state.question {
        return Some(format!("{} {}. {}", question.title(), question.what, question.more));
    }
    if let Some(notice) = &state.notice {
        let more = if state.may_try_again() { format!(". {}: Ctrl+R", state.again_words()) } else { String::new() };
        return Some(format!("{notice}{more}"));
    }
    // Beside the list it can be read, but is not said at each step.
    if let Some(words) = state.preview_words().filter(|_| state.looks_over()) {
        return Some(words);
    }
    if let Some(many) = &state.many {
        return (many.wrong > 0).then(|| many.state());
    }
    if let Some(typing) = &state.typing {
        return typing.offers.get(typing.offer?).cloned();
    }
    if let Some(choosing) = &state.choosing {
        let said = state.chosen.count > 0 || state.fits_nothing();
        return choosing.problem.clone().or_else(|| said.then(|| words(state)));
    }
    if let Some(search) = state.search.as_ref().filter(|search| search.typing) {
        // How many there are, once that is known.
        return search.problem.clone().or_else(|| state.found_words().filter(|_| !state.reading));
    }
    let chosen = state.chosen;
    let counted = || state.cursor.and_then(|i| state.entries.get(i)).is_some_and(|e| e.counted != Counted::No);
    // One alone is read as the list's own; what is still being counted would never be silent.
    ((chosen.count > 1 || (chosen.count == 1 && counted())) && chosen.counting == 0).then(|| words(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochi_glaze::Theme;
    use mochi_ui::{Font, Measure};

    struct Fixed;

    impl Measure for Fixed {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.5, font.size * 1.3)
        }
    }

    fn sample(name: &str) -> State {
        view::samples().into_iter().find(|(sample, _)| *sample == name).unwrap().1
    }

    fn tell(aloud: &mut Aloud, state: &mut State, active: bool) -> (Scene, Option<String>) {
        let (width, height) = (1080.0, 700.0);
        state.fit(view::strip(width, height).h);
        let date = view::sample_date;
        let letters = Default::default();
        let (hover, caption) = (None, None);
        let frame = Frame { width, height, scale: 2.0, maximised: false, active, hover, caption, date, letters };
        let look = view::look(state, &frame, &Theme::default(), &Fixed);
        aloud.scene(state, &look, &frame)
    }

    fn node<'a>(scene: &'a Scene, name: &str) -> &'a Node {
        scene.nodes.iter().rfind(|node| node.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    fn focused(scene: &Scene) -> &str {
        scene.nodes.iter().find(|node| Some(node.id) == scene.focus).map_or("", |node| &node.name)
    }

    #[test]
    fn every_look_has_whole_scenes() {
        for (name, mut state) in view::samples() {
            let (scene, _) = tell(&mut Aloud::default(), &mut state, true);
            let mut ids: Vec<u64> = scene.nodes.iter().map(|node| node.id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), scene.nodes.len(), "{name}: each has an id of its own");
            for (i, node) in scene.nodes.iter().enumerate() {
                assert!(node.parent < i || i == 0, "{name}: {node:?}");
                assert!(!node.name.is_empty(), "{name}: {node:?} has nothing to say");
            }
            assert!(!focused(&scene).is_empty(), "{name}");
        }
    }

    #[test]
    fn a_row_says_what_its_columns_do() {
        let mut state = sample("list");
        let (scene, said) = tell(&mut Aloud::default(), &mut state, true);
        let row = node(&scene, "kyoto 1.jpg");
        assert_eq!(row.help, "JPG file, 2.9 MB, changed 2026-12-21 12:00");
        assert_eq!((row.place, row.chosen), (Some((5, 37)), Some(false)));
        let rect = row.rect.unwrap();
        assert_eq!((rect[1], rect[3]), (2.0 * (106.0 + 4.0 * 32.0), 64.0), "in pixels");
        assert!(node(&scene, ".thumbs").help.starts_with("File, hidden"));
        assert_eq!((focused(&scene), said), (".thumbs", None));
        let list = scene.nodes.iter().find(|node| node.role == Role::List && node.scroll.is_some()).unwrap();
        assert_eq!((list.name.as_str(), list.help.as_str()), ("Kyoto", "37 items"));
    }

    #[test]
    fn both_folders_are_there_and_stay_the_same_when_the_other_is_used() {
        let mut state = sample("two");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "README.md");
        let row = node(&scene, "kyoto 1.jpg").clone();
        let pane = &scene.nodes[scene.nodes[row.parent].parent];
        assert_eq!(pane.name, "Folder on the left");
        let list = scene.nodes[row.parent].id;
        aloud.act(&mut state, list, Act::Step(true));
        assert!(state.is_right() && state.other().unwrap().scroll > 0.0, "scrolled, but not gone to");
        aloud.act(&mut state, row.id, Act::Focus);
        assert!(!state.is_right());
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!((focused(&scene), scene.focus), ("kyoto 1.jpg", Some(row.id)));
        let close = scene.nodes.iter().rfind(|node| node.name == "Close this folder").unwrap().id;
        assert_eq!(aloud.act(&mut state, close, Act::Do), Some(Ask::Turn));
        assert!(state.other().is_none() && state.title() == "Kyoto", "the one it is in");
    }

    #[test]
    fn tabs_can_be_turned_to_and_named() {
        let mut state = sample("tabs");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        let tabs: Vec<_> = scene.nodes.iter().filter(|node| node.role == Role::Tab).cloned().collect();
        assert_eq!((tabs.len(), tabs[0].help.as_str(), tabs[1].chosen), (4, "Pinned", Some(true)));
        assert_eq!(aloud.act(&mut state, tabs[2].id, Act::Choose), Some(Ask::Turn));
        assert_eq!(state.tabs.at(), 2);
        assert!(!state.is_held(), "no pointer holds it");
        state.name_tab();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Name of the tab");
        aloud.act(&mut state, scene.focus.unwrap(), Act::Type("Mine".into()));
        state.key(0x0D, Default::default());
        assert_eq!(state.shown_tabs()[2].title, "Mine");
    }

    #[test]
    fn columns_can_be_chosen_and_are_read_in_their_order() {
        let mut state = sample("columns");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        let heads: Vec<&str> =
            scene.nodes.iter().filter(|node| node.role == Role::Heading).map(|node| node.name.as_str()).collect();
        assert_eq!((heads, focused(&scene)), (vec!["Name", "Size", "Modified"], "Size"));
        assert_eq!((node(&scene, "Kind").chosen, node(&scene, "Size").chosen), (Some(false), Some(true)));
        for (act, shown) in [(Act::Remove, false), (Act::Choose, true), (Act::Choose, true), (Act::Do, false)] {
            aloud.act(&mut state, node(&scene, "Size").id, act);
            assert_eq!(state.views().columns.all()[0].shown, shown);
        }
        aloud.act(&mut state, node(&scene, "The usual columns").id, Act::Do);
        assert!(state.views().is_empty());
        state.key(0x1B, Default::default());
        aloud.act(&mut state, node(&scene, "Choose columns").id, Act::Do);
        assert_eq!(state.picking, Some(0));
    }

    #[test]
    fn another_name_can_be_given_to_a_file() {
        let mut state = sample("renaming");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "New name");
        let field = scene.focus.unwrap();
        assert_eq!(aloud.act(&mut state, field, Act::Type("b.jpg".into())), None);
        state.key(0x0D, Default::default());
        assert!(matches!(&state.jobs()[..], [files_services::Job::Rename { to, .. }] if to.ends_with("b.jpg")));
    }

    #[test]
    fn a_taken_name_is_asked_about_aloud_with_both_files() {
        let mut state = sample("taken");
        let mut aloud = Aloud::default();
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Keep both");
        assert!(
            said.is_some_and(|said| said.contains("kyoto 1.jpg") && said.contains("newer") && said.contains("Bin"))
        );
        let replace = node(&scene, "Replace").id;
        assert_eq!(aloud.act(&mut state, replace, Act::Do), None, "not without going there");
        aloud.act(&mut state, replace, Act::Focus);
        assert!(matches!(aloud.act(&mut state, replace, Act::Do), Some(Ask::Reply(1, Some(_)))));
        let (scene, said) = tell(&mut Aloud::default(), &mut sample("taken-folder"), true);
        assert!(said.is_some_and(|said| said.contains("Merge adds") && said.contains("Bin")));
        node(&scene, "Merge");
        let mut copying = sample("copying");
        let (scene, _) = tell(&mut aloud, &mut copying, true);
        let pause = node(&scene, "Pause").id;
        assert_eq!(aloud.act(&mut copying, pause, Act::Do), Some(Ask::Pause(1, true)));
    }

    #[test]
    fn several_jobs_are_read_with_how_far_each_is() {
        let mut state = sample("jobs");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Copying Kyoto to Photos, 40%, 320 MB/s");
        let waits = node(&scene, "Copying train.mp4 to Photos, Waits for its turn").id;
        aloud.act(&mut state, waits, Act::Focus);
        assert_eq!(state.looking(), Some(Some(1)));
        let stop = node(&scene, "Stop copying train.mp4 to Photos").id;
        assert_eq!(aloud.act(&mut state, stop, Act::Do), Some(Ask::Stop(2)));
    }

    #[test]
    fn deleting_for_good_is_asked_aloud_and_keeping_comes_first() {
        let mut state = sample("question");
        let mut aloud = Aloud::default();
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Keep");
        assert!(said.is_some_and(|said| said.starts_with("Delete for good? Fushimi") && said.contains("undone")));
        let delete = node(&scene, "Delete for good").id;
        aloud.act(&mut state, delete, Act::Do);
        assert!(state.question.is_some() && state.jobs().is_empty(), "not without going there");
        aloud.act(&mut state, delete, Act::Focus);
        aloud.act(&mut state, delete, Act::Do);
        assert_eq!((state.question, state.tabs.count()), (None, 1));
    }

    #[test]
    fn the_other_columns_can_be_read_and_gone_to() {
        let mut state = sample("in-columns");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!((focused(&scene), node(&scene, "Kyoto").chosen), ("Food", Some(true)));
        let ramen = node(&scene, "Ramen");
        assert_eq!(scene.nodes[ramen.parent].help, "In the folder under the cursor");
        assert!(ramen.rect.is_some());
        assert_eq!(aloud.act(&mut state, ramen.id, Act::Do), Some(Ask::Read));
        assert_eq!(state.title(), "Food");
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Ramen");
    }

    #[test]
    fn actions_are_read_with_their_keys_and_found_by_typing() {
        let mut state = sample("actions");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!((focused(&scene), node(&scene, "Rename").help.as_str()), ("Open", "F2"));
        assert!(scene.nodes.iter().any(|node| node.name.starts_with("What to do with Fushimi")));
        let field = node(&scene, "Find an action").id;
        aloud.act(&mut state, field, Act::Type("zzz".into()));
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Find an action");
        aloud.act(&mut state, field, Act::Type("second".into()));
        aloud.act(&mut state, field, Act::Type("rename".into()));
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Rename");
        aloud.act(&mut state, scene.focus.unwrap(), Act::Do);
        assert!(state.menu.is_none() && state.renaming().is_some());
    }

    #[test]
    fn programs_are_read_and_one_is_chosen() {
        let mut state = sample("programs");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Photos");
        let gimp = node(&scene, "GIMP").id;
        aloud.act(&mut state, gimp, Act::Focus);
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "GIMP");
        let Some(Ask::OpenWith(_, program)) = aloud.act(&mut state, gimp, Act::Do) else { panic!() };
        assert_eq!(program, Some("GIMP".into()));
    }

    #[test]
    fn what_is_in_a_file_is_read_and_the_keyboard_stays_in_the_list() {
        let mut state = sample("text");
        let mut aloud = Aloud::default();
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!((focused(&scene), said.as_deref()), ("packing list.txt", Some("63 lines")));
        assert_eq!(node(&scene, "Look into packing list.txt").help, "63 lines");
        assert!(scene.nodes.iter().any(|node| node.name == "[ ] Passport"));
        aloud.act(&mut state, node(&scene, "Close the preview").id, Act::Do);
        assert!(state.preview.is_none());
        let (scene, said) = tell(&mut Aloud::default(), &mut sample("photo"), true);
        assert_eq!(said.as_deref(), Some("6000 × 4000"), "{:?}", focused(&scene));
    }

    #[test]
    fn a_search_is_a_field_that_says_how_many_it_has_found_and_where() {
        let mut state = sample("search");
        let mut aloud = Aloud::default();
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Find in Kyoto and below");
        assert_eq!(said.as_deref(), Some("5 found, 1 folder could not be looked into"));
        assert!(node(&scene, "tram to kyoto.mp4").help.ends_with(", in Food"));
        aloud.act(&mut state, node(&scene, "End the search").id, Act::Do);
        assert!(state.search.is_none());
    }

    #[test]
    fn duplicates_say_how_many_there_are_and_which_one_this_is() {
        let mut state = sample("duplicates");
        let (scene, said) = tell(&mut Aloud::default(), &mut state, true);
        assert!(said.unwrap().starts_with("3 copies more than needed of 2 files"));
        assert!(node(&scene, "kyoto 1 (2).jpg").help.ends_with(", copy 1 of 3"));
        assert!(node(&scene, "Choose all but one of each").acts);
    }

    #[test]
    fn choosing_by_typing_is_a_field_that_says_how_many_it_has_chosen() {
        let mut state = sample("choosing");
        let mut aloud = Aloud::default();
        let (scene, said) = tell(&mut aloud, &mut state, true);
        let field = focused(&scene);
        assert!(field.starts_with("Choose in ") && said.unwrap().contains("chosen"), "{field}");
        let wrong = aloud.act(&mut state, node(&scene, field).id, Act::Type("size:big".into()));
        assert_eq!(wrong, None);
        assert!(tell(&mut aloud, &mut state, true).1.unwrap().starts_with("A size is like"));
    }

    #[test]
    fn many_new_names_are_read_and_what_is_wrong_with_them_said() {
        let mut state = sample("many");
        let mut aloud = Aloud::default();
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!((focused(&scene), said), ("New name", None));
        let all: Vec<&str> = scene.nodes.iter().map(|node| node.name.as_str()).collect();
        assert!(all.iter().any(|name| name.ends_with(" becomes 2026-12-21 Kyoto 01.jpg")), "{all:?}");
        aloud.act(&mut state, scene.focus.unwrap(), Act::Type("same".into()));
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!(said.as_deref(), Some("18 names cannot be used"));
        assert!(node(&scene, "Rename").disabled);
        aloud.act(&mut state, node(&scene, "Rename").id, Act::Do);
        assert!(state.jobs().is_empty() && state.many.is_some());
        aloud.act(&mut state, node(&scene, "Cancel").id, Act::Do);
        assert!(state.many.is_none());
    }

    #[test]
    fn a_favourite_is_named_and_removed_from_its_menu() {
        let mut state = sample("menu");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!((focused(&scene), node(&scene, "Films").help.as_str()), ("Rename in the sidebar", "Favourite"));
        aloud.act(&mut state, scene.focus.unwrap(), Act::Do);
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Name of the favourite");
        aloud.act(&mut state, scene.focus.unwrap(), Act::Type("Mine".into()));
        state.key(0x0D, Default::default());
        assert_eq!(state.favourites().0[0].name, "Mine");
        state.press_right(Some(&Target::Place(5)));
        let (scene, _) = tell(&mut aloud, &mut state, true);
        aloud.act(&mut state, node(&scene, "Take out of the sidebar").id, Act::Do);
        assert_eq!(state.favourites().0.len(), 2);
    }

    #[test]
    fn the_cursor_is_there_out_of_sight_and_the_keyboard_only_in_front() {
        let mut state = sample("list");
        let mut aloud = Aloud::default();
        let (id, rows) = {
            let (scene, _) = tell(&mut aloud, &mut state, true);
            (scene.focus, scene.nodes.len())
        };
        state.scroll_to(state.end());
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!((scene.focus, node(&scene, ".thumbs").rect), (id, None), "the same as before");
        assert!(scene.nodes.len() <= rows + 2);
        assert_eq!(tell(&mut aloud, &mut state, false).0.focus, None);
    }

    #[test]
    fn remarks_are_made_once() {
        let mut state = sample("list");
        let mut aloud = Aloud::default();
        assert_eq!(tell(&mut aloud, &mut state, true).1, None);
        state.key(0x41, mochi_ui::edit::Modifiers { ctrl: true, ..Default::default() });
        assert_eq!(tell(&mut aloud, &mut state, true).1.as_deref(), Some("37 items, 37 chosen"));
        assert_eq!(tell(&mut aloud, &mut state, true).1, None);
        state.notice = Some("Cannot open it".into());
        assert_eq!(tell(&mut aloud, &mut state, true).1.as_deref(), Some("Cannot open it"));
    }

    #[test]
    fn wishes_reach_what_was_meant_even_when_it_has_moved() {
        let mut state = sample("list");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        let id = |name: &str| node(&scene, name).id;
        state.changed(vec![files_core::changes::Change::Gone("Food".into())]);
        aloud.act(&mut state, id("kyoto 3.jpg"), Act::Choose);
        aloud.act(&mut state, id("kyoto 5.jpg"), Act::Add);
        aloud.act(&mut state, id("kyoto 5.jpg"), Act::Add);
        let chosen = |state: &State| {
            state.entries.iter().filter(|e| e.chosen).map(|e| e.name.clone()).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(chosen(&state), "kyoto 3.jpg, kyoto 5.jpg");
        aloud.act(&mut state, id("kyoto 3.jpg"), Act::Remove);
        assert_eq!(chosen(&state), "kyoto 5.jpg");
        aloud.act(&mut state, id("kyoto 9.jpg"), Act::Focus);
        assert_eq!(
            (chosen(&state).as_str(), &*state.entries[state.cursor.unwrap()].name),
            ("kyoto 5.jpg", "kyoto 9.jpg")
        );
        assert_eq!(aloud.act(&mut state, id("Food"), Act::Do), None, "gone");
        let file = r"C:\Users\mochi\Pictures\Kyoto\tickets.pdf";
        state.scroll_to(state.end());
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(aloud.act(&mut state, node(&scene, "tickets.pdf").id, Act::Do), Some(Ask::Open(file.into())));
        assert_eq!(aloud.act(&mut state, node(&scene, "Downloads").id, Act::Do), Some(Ask::Read));
        assert_eq!(aloud.act(&mut state, node(&scene, "tickets.pdf").id, Act::Do), None, "of the folder just left");
    }

    #[test]
    fn a_path_can_be_given_as_a_whole() {
        let mut state = sample("list");
        let mut aloud = Aloud::default();
        let (scene, _) = tell(&mut aloud, &mut state, true);
        aloud.act(&mut state, scene.nodes.iter().find(|node| node.help == "Type another path").unwrap().id, Act::Do);
        let (scene, _) = tell(&mut aloud, &mut state, true);
        assert_eq!(focused(&scene), "Path");
        let field = scene.focus.unwrap();
        assert_eq!(aloud.act(&mut state, field, Act::Type(r"D:\a".into())), Some(Ask::Folders(r"D:\".into())));
        state.offered(r"D:\", vec!["abc".into()]);
        state.key(0x28, Default::default());
        let (scene, said) = tell(&mut aloud, &mut state, true);
        assert_eq!((said.as_deref(), node(&scene, "abc").chosen), (Some("abc"), Some(true)));
        assert_eq!(aloud.act(&mut state, node(&scene, "abc").id, Act::Do), Some(Ask::Find(r"D:\abc".into())));
    }
}
