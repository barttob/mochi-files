//! The window itself: turns Windows' events and the threads' news into changes of `State`, and paints. Built like
//! Mochi Tune's (reference/tools/tune/kit.rs): a solid panel, painted surfaces on it, one handler that never waits.
//! The rows have a surface of their own, which cuts them off at the list's edges and is all that scrolling paints.

use std::cell::RefCell;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use files_core::arranged::Arranged;
use files_core::config::Config;
use files_core::session::Session;
use files_core::stands::Stands;
use files_core::views::Views;
use files_services::hand::{Post, Wish as Told};
use files_services::keep::Keep;
use files_services::play::{self, is_played};
use files_services::shell::{Question, Wish};
use files_services::{Desk, Group, News};
use files_windows::drag::{Effect, Hear, Over, Source, Starter};
use files_windows::reader::{Act, Reader};
use files_windows::strip::Strip;
use files_windows::win_e::WinE;
use files_windows::{dates, drag, place};
use mochi_core::events::Picture;
use mochi_glaze::{Scheme, TextSize, Theme};
use mochi_look::LookWatch;
use mochi_ui::{DrawOp, RectF, edit};
use mochi_windows::composition::{Compositor, Fill, Layer, Panel};
use mochi_windows::paint::{Painter, Surface};
use mochi_windows::window::{
    self, CAPTION_HEIGHT, CaptionButton, Modifiers, MouseButton, Window, WindowEvent, WindowKind, WindowSpec,
};
use mochi_windows::{composition, process, toplevel};

use crate::aloud::Aloud;
use crate::frames::Frames;
use crate::logic::{Ask, Spot, State, Target, Wants};
use crate::stand::Standing;
use crate::view::{self, Frame, Letters, Look};

/// The least size the window may have, DIPs.
const LEAST: (f32, f32) = (420.0, 320.0);
/// Rows a notch of the wheel moves, and what Windows calls one.
const NOTCH: f64 = 3.0;
const WHEEL_DELTA: i32 = 120;
const EXIT_TIMER: usize = 1;
/// Ends once the screens have not changed for so long. Windows moves windows about until then.
const SCREENS_TIMER: usize = 2;
const SCREENS_SETTLE_MS: u32 = 1000;
/// In columns: how long the cursor rests on a folder before it is looked into. Running past many reads none of them.
const AHEAD_TIMER: usize = 3;
const AHEAD_MS: u32 = 60;
/// How long a job may take before the window says that it is going on. Most are done sooner, and nothing is to blink.
const DOING_TIMER: usize = 4;
const DOING_MS: u32 = 300;
/// Whoever has gone elsewhere wants to hear of jobs that took so long.
const LONG: Duration = Duration::from_secs(5);
/// While files are over the window: how often it is looked whether they rest on something. Windows tells only of moves.
const DRAG_TIMER: usize = 5;
const DRAG_MS: u32 = 100;
/// How long a file may be looked into before that is said. Until then the last one stays.
const PREVIEW_TIMER: usize = 6;
const PREVIEW_MS: u32 = 300;
/// Pictures that the shared painter keeps. It cannot be told to forget any, and does when there are more.
const PAINTED: u8 = 16;
/// So many pictures of a film are painted before it is to forget them.
const KEPT: u8 = 4;
/// Icons are smaller, pixels each way.
const LARGE: u32 = 256;
const VK_SHIFT: u16 = 0x10;
const VK_CONTROL: u16 = 0x11;

pub struct Options {
    /// At least one tab.
    pub session: Session,
    /// Where the tabs are kept for the next time, if at all.
    pub tabs: Option<PathBuf>,
    /// How folders are shown, and where that is kept, if at all.
    pub views: Views,
    pub views_file: Option<PathBuf>,
    /// What the user keeps in the sidebar and on the bar, and where that is kept, if at all.
    pub arranged: Arranged,
    pub arranged_file: Option<PathBuf>,
    /// The settings as they are now. `settings` is followed from then on.
    pub config: Config,
    /// Where the window stood on each set of screens, and where that is kept, if at all.
    pub stands: Stands,
    pub stands_file: Option<PathBuf>,
    /// Where what is going on is kept, if the settings want that.
    pub jobs_file: Option<PathBuf>,
    /// The folder for the names on the drives, if the settings want them.
    pub names: Option<PathBuf>,
    /// Folders opened from elsewhere come here, when this is the window for them.
    pub post: Option<Post>,
    /// Opened beside another.
    pub new_window: bool,
    /// The arguments that open another window, before its folder.
    pub again: Vec<OsString>,
    /// files.toml, or None to run with the defaults.
    pub settings: Option<PathBuf>,
    /// Closes the window by itself, for measuring.
    pub exit_after_ms: Option<u32>,
}

/// The surface that a film is seen on, over everything else.
#[derive(Default)]
struct Screen {
    /// With its place, pixels.
    surface: Option<(Surface, (i32, i32))>,
    /// The picture on it.
    shown: Option<u64>,
    /// How many were painted since the painter forgot the last ones.
    kept: u8,
}

impl Screen {
    fn show(
        &mut self,
        painter: &Painter,
        layer: &Layer,
        film: Option<(RectF, &Picture)>,
        scale: f32,
    ) -> mochi_windows::Result<()> {
        let Some((rect, picture)) = film else {
            if self.shown.take().is_some()
                && let Some((surface, _)) = &self.surface
            {
                surface.resize(1, 1)?;
                painter.draw(surface, &[], scale)?;
                forget(painter)?;
                self.kept = 0;
            }
            return Ok(());
        };
        let pixels = |length: f32| (length * scale).round() as i32;
        let (at, side) = ((pixels(rect.x), pixels(rect.y)), pixels(rect.w).max(1) as u32);
        if self.surface.as_ref().is_none_or(|(_, has)| *has != at) {
            // A surface stays where it was put, as with that of the rows.
            if let Some((old, _)) = self.surface.take() {
                old.resize(1, 1)?;
                painter.draw(&old, &[], scale)?;
            }
            let new = painter.surface(side, side)?;
            layer.add_surface(&new, at.0 as f32, at.1 as f32)?;
            (self.surface, self.shown) = (Some((new, at)), None);
        }
        let Some((surface, _)) = &self.surface else { return Ok(()) };
        if surface.size() != (side, side) {
            surface.resize(side, side)?;
            self.shown = None;
        }
        if self.shown != Some(picture.id()) {
            let side = side as f32 / scale;
            let rect = RectF::new(0.0, 0.0, side, side);
            painter.draw(surface, &[DrawOp::Picture { rect, radius: 0.0, picture: picture.clone() }], scale)?;
            self.shown = Some(picture.id());
            self.kept += 1;
            if self.kept >= KEPT {
                self.kept = 0;
                forget(painter)?;
            }
        }
        Ok(())
    }
}

/// Has the painter forget the pictures it has painted: it would keep megabytes of each of the last ones.
fn forget(painter: &Painter) -> mochi_windows::Result<()> {
    let dot = |i: u8| DrawOp::Picture {
        rect: RectF::new(0.0, 0.0, 1.0, 1.0),
        radius: 0.0,
        picture: Picture::new(1, vec![i, 0, 0, 255], None),
    };
    let dots: Vec<DrawOp> = (0..PAINTED).map(dot).collect();
    painter.draw(&painter.surface(1, 1)?, &dots, 1.0)
}

struct Files {
    state: State,
    theme: Theme,
    look: Look,
    hover: Option<Target>,
    /// Where the pointer is, while it is over the window or drags a frame.
    pointer: Option<(i32, i32)>,
    /// How far past the rows in sight a frame is dragged, DIPs, or how near to their edge files are, which scrolls them.
    beyond: f32,
    /// Where files are over the window.
    over: Option<Over>,
    /// Begins to drag files from here.
    starter: Option<Starter>,
    frames: Frames,
    letters: Rc<Letters>,
    caption: Option<CaptionButton>,
    active: bool,
    /// The last tab was closed.
    closing: bool,
    /// Folders in sight are not watched until a rename has come to its end.
    let_go: bool,
    keep: Option<Keep<Session>>,
    keep_views: Option<Keep<Views>>,
    keep_arranged: Option<Keep<Arranged>>,
    arranged_file: Option<PathBuf>,
    /// What it had when it was last asked for.
    arranged_then: Arranged,
    /// What is going on, for Mochi Shell, once that is wanted.
    keep_jobs: Option<Keep<String>>,
    jobs_file: Option<PathBuf>,
    names: Option<PathBuf>,
    standing: Standing,
    /// Win+E is taken from Windows, and was pressed since it was looked at last.
    win_e: Option<WinE>,
    called: Arc<AtomicBool>,
    /// Dropped after `keep`: whoever is the first window next reads what that has written.
    post: Option<Post>,
    again: Vec<OsString>,
    /// Where the title strip has tabs.
    strip: Strip,
    /// Answers screen readers.
    reader: Reader,
    /// What it answers, made only once somebody has asked.
    aloud: Aloud,
    /// What readers want done, with which node.
    wishes: Receiver<(u64, Act)>,
    themes: Receiver<Theme>,
    looks: LookWatch,
    desk: Desk,
    panel: Panel,
    surface: Surface,
    rows: Surface,
    /// Where `rows` is, pixels from the top.
    rows_at: i32,
    /// What is on the two surfaces; None when that is not known.
    drawn: [Option<Vec<DrawOp>>; 2],
    /// The large picture that is painted, by its id.
    painted: Option<u64>,
    /// The film that is played, and what was asked for of it last.
    film: Screen,
    wished: Option<play::Wish>,
    /// Holds the panel and surfaces on the window.
    layer: Layer,
    painter: Painter,
    /// Kept for the painter and layer, which draw through it; dropped last.
    _compositor: Compositor,
    window: Window,
}

/// Shows the window until it is closed.
pub fn run(options: Options) -> mochi_windows::Result<()> {
    let compositor = Compositor::for_current_thread()?;
    let painter = Painter::new(&compositor)?;
    let slot: Rc<RefCell<Option<Files>>> = Rc::default();
    let handler = slot.clone();
    let standing = Standing::new(options.stands, options.stands_file.map(|file| Keep::start(file, Stands::write)));
    let stand = standing.first(options.new_window);
    let spec = WindowSpec { title: "Mochi Files", kind: WindowKind::App, rect: stand.rect };
    let window = Window::create(&spec, move |window, event| {
        let Ok(mut slot) = handler.try_borrow_mut() else {
            // Busy further up this thread's stack: try again from the queue.
            if event == WindowEvent::Wake {
                window.waker().wake();
            }
            return;
        };
        let Some(files) = slot.as_mut() else { return };
        if !files.event(event) {
            // The handler does not hear the WM_DESTROY its own `destroy` sends, so it ends the loop itself.
            window.destroy();
            window::quit();
        }
    })?;
    window.set_min_size(LEAST.0, LEAST.1);
    let theme = mochi_look::quick();
    window.set_dark_caption(theme.palette.scheme == Scheme::Dark);
    let layer = Layer::attach(&compositor, &window)?;
    let panel = layer.add_panel(0.0, 0.0, 1.0, 1.0, 0.0, Fill::Solid(theme.palette.surface.with_alpha(255)))?;
    let surface = painter.surface(1, 1)?;
    layer.add_surface(&surface, 0.0, 0.0)?;
    let rows = painter.surface(1, 1)?;
    let (tx, themes) = channel();
    let waker = window.waker();
    let looks = LookWatch::start(move |theme| {
        if tx.send(theme).is_ok() {
            waker.wake();
        }
    });
    let (tx, wishes) = channel();
    let asked = slot.clone();
    let first = move || {
        // Busy, or not there yet: the question comes again.
        if let Ok(mut slot) = asked.try_borrow_mut()
            && let Some(files) = slot.as_mut()
        {
            files.tell();
        }
    };
    let wish = move |id, act| {
        if tx.send((id, act)).is_ok() {
            waker.wake();
        }
    };
    let reader = Reader::start(window.id().raw(), first, wish);
    let mut files = Files {
        state: State::of_session(options.session, options.views, options.config)
            .unwrap_or_else(|| State::new(r"C:\".into())),
        theme,
        look: Look::default(),
        hover: None,
        pointer: None,
        beyond: 0.0,
        over: None,
        starter: None,
        frames: Frames::new(waker),
        letters: Rc::default(),
        caption: None,
        active: true,
        closing: false,
        let_go: false,
        keep: options.tabs.map(|file| Keep::start(file, Session::write)),
        keep_views: options.views_file.map(|file| Keep::start(file, Views::write)),
        keep_arranged: options.arranged_file.clone().map(|file| {
            let known = options.arranged.clone();
            Keep::shared(file, Arranged::write, Some(known).filter(|known| !known.is_usual()))
        }),
        arranged_file: options.arranged_file,
        arranged_then: Arranged::default(),
        keep_jobs: None,
        jobs_file: options.jobs_file,
        names: options.names,
        standing,
        post: options.post,
        win_e: None,
        called: Arc::default(),
        again: options.again,
        strip: Strip::start(window.id().raw()),
        reader,
        aloud: Aloud::default(),
        wishes,
        themes,
        looks,
        desk: Desk::new(waker, options.settings),
        panel,
        surface,
        rows,
        rows_at: -1,
        drawn: [None, None],
        painted: None,
        film: Screen::default(),
        wished: None,
        layer,
        painter,
        _compositor: compositor,
        window,
    };
    files.state.set_glides(files.theme.motion);
    files.state.tabs.day.0 = dates::day;
    files.state.set_arranged(options.arranged);
    files.ask(Some(Ask::Turn));
    files.fit();
    if !stand.maximised {
        files.paint();
    }
    if let Some(ms) = options.exit_after_ms {
        window.set_timer(EXIT_TIMER, ms);
    }
    if let Some(post) = &files.post {
        post.serve(waker, window.id());
    }
    *slot.borrow_mut() = Some(files);
    if stand.maximised {
        // It hears of its new size, and paints for that, before it is seen.
        place::maximise(window.id().raw());
    }
    window.activate();
    composition::wait_for_frame()?;
    println!("ready startup_ms={}", process::uptime_ms());
    if let Some(files) = slot.borrow().as_ref() {
        files.desk.look_for_shell();
        files.desk.begun();
        files.desk.look_whether_instead();
    }
    // After the first frame, which does not have to wait for it. Without them files are cut and pasted all the same.
    let _drags = (take_files(&slot, window.id().raw()), give_files(&slot, window.id().raw()));
    window::run_message_loop();
    drop(slot.borrow_mut().take());
    Ok(())
}

type Slot = Rc<RefCell<Option<Files>>>;

/// Has files dropped into the window, as long as this lives.
fn take_files(slot: &Slot, window: isize) -> Option<drag::Target> {
    let slot = slot.clone();
    let hear = move |hear, over| slot.try_borrow_mut().ok()?.as_mut()?.files_over(hear, over);
    drag::Target::start(window, hear).ok()
}

/// Has files dragged from the window, as long as this lives.
fn give_files(slot: &Slot, window: isize) -> Option<Source> {
    let ends = slot.clone();
    let ended = move || {
        if let Ok(mut slot) = ends.try_borrow_mut()
            && let Some(files) = slot.as_mut()
        {
            files.state.drag_ends();
            files.no_files_over();
        }
    };
    let source = Source::start(window, ended).ok()?;
    if let Some(files) = slot.borrow_mut().as_mut() {
        files.starter = Some(source.starter());
    }
    Some(source)
}

impl Files {
    fn scale(&self) -> f32 {
        self.window.dpi() as f32 / 96.0
    }

    fn ask(&mut self, ask: Option<Ask>) {
        match ask {
            Some(Ask::Read) => {
                if self.state.is_arriving() {
                    self.desk.stop_counting();
                }
                self.read(self.state.is_right());
            }
            Some(ask @ (Ask::All | Ask::Turn)) => {
                if ask == Ask::Turn {
                    self.desk.stop_counting();
                }
                self.read(false);
                self.read(true);
            }
            Some(Ask::Open(path)) => {
                // Both at once would be too much to hear.
                self.state.pause_play();
                self.desk.open(path);
            }
            Some(Ask::Find(text)) => self.desk.find(text, self.state.here().to_path_buf()),
            Some(Ask::Folders(text)) => {
                self.desk.folders(text, self.state.here().to_path_buf(), self.state.config.view.hidden);
            }
            Some(Ask::Choose(query)) => self.state.choose_fitting(&files_services::search::filter(query)),
            Some(Ask::Count(names)) => self.desk.count(self.state.here().to_path_buf(), names),
            Some(Ask::Window) => {
                let mut arguments = self.again.clone();
                arguments.push(self.state.here().into());
                self.desk.open_window(arguments);
            }
            Some(Ask::Clip { paths, cut }) => self.desk.clip(paths, cut),
            Some(Ask::Paste(into)) => self.desk.paste(into),
            Some(Ask::Text(text)) => self.desk.clip_text(text),
            Some(Ask::Terminal(folder)) => self.desk.open_terminal(folder),
            Some(Ask::Shell { wish, paths, at }) => {
                let (x, y) =
                    at.unwrap_or_else(|| view::beside_cursor(&self.look.hits, &self.state, self.look.parts.pane.list));
                let (scale, window) = (self.scale(), self.window.id().raw());
                let at = place::on_screen(window, ((x * scale) as i32, (y * scale) as i32));
                let folder = self.state.here().to_path_buf();
                let (more, program) = (window::key_down(VK_SHIFT), PathBuf::new());
                self.desk.show(Question { wish, folder, paths, at, more, window, program });
            }
            Some(Ask::Programs(path)) => self.desk.programs(path),
            Some(Ask::OpenWith(path, program)) => {
                let (folder, window) = (self.state.here().to_path_buf(), self.window.id().raw());
                let (wish, program) = (Wish::OpenWith, program.unwrap_or_default());
                let at = place::on_screen(window, (0, 0));
                self.desk.show(Question { wish, folder, paths: vec![path], at, more: false, window, program });
            }
            Some(Ask::Settings) => {
                self.desk.open_window(std::iter::once("settings".into()).chain(self.settings_again()).collect());
            }
            Some(Ask::Sizes(folder)) => {
                let words = ["sizes".into(), folder.into()];
                self.desk.open_window(words.into_iter().chain(self.settings_again()).collect());
            }
            Some(Ask::LookForUpdate) => self.desk.look_for_update(true),
            Some(Ask::Instead(on)) => self.desk.open_folders_here(on),
            Some(Ask::Update(new)) => self.desk.fetch(new),
            Some(Ask::Pocket(paths)) => self.desk.pocket(paths),
            Some(Ask::Pin(path)) => self.desk.pin(path),
            Some(Ask::Reply(job, reply)) => self.desk.reply(job, reply),
            Some(Ask::Pause(job, paused)) => self.desk.pause(job, paused),
            Some(Ask::Stop(job)) => self.desk.stop(job),
            Some(Ask::Close) => self.closing = self.state.may_close(),
            None => {}
        }
    }

    /// What gives another window the settings of this one, and not what makes another one of it.
    fn settings_again(&self) -> impl Iterator<Item = OsString> + '_ {
        self.again.iter().skip_while(|word| *word != "--config").cloned()
    }

    /// Reads the folder on the right or on the left. Without one there, the last is not followed any more.
    fn read(&mut self, right: bool) {
        let pane = usize::from(right);
        match self.state.pane(right) {
            Some(state) => {
                let (hidden, parts) = (state.config.view.hidden, state.is_arriving());
                if let Some(text) = state.asked().map(String::from) {
                    return self.desk.search(pane, state.here().to_path_buf(), text, hidden, state.order);
                }
                self.desk.read(pane, state.here().to_path_buf(), hidden, state.order, parts, state.rules());
            }
            None => self.desk.leave(pane),
        }
    }

    /// Has the icons found that are in sight and not known yet.
    fn find_icons(&mut self) {
        let scale = self.scale();
        for right in [false, true] {
            let Some(state) = self.state.pane(right) else { continue };
            for (names, inside) in state.icons_to_find().into_iter().zip([false, true]) {
                if !names.is_empty() {
                    let side = if inside { view::THUMBNAIL } else { view::icon(state.kind()) };
                    let (folder, side) = (state.here().to_path_buf(), (side * scale).round() as u32);
                    self.desk.find_icons(usize::from(right), folder, names, side, inside);
                }
            }
        }
    }

    /// The folder that the answer number `asked` is about; None when it is out of date.
    fn answered(&mut self, asked: u64) -> Option<&mut State> {
        match self.desk.pane_of(asked) {
            Some(pane) => self.state.pane(pane == 1),
            None => self.state.near_of(asked),
        }
    }

    /// Reads the folders in columns that are not read yet, and follows those that are gone no longer.
    fn read_beside(&mut self) {
        let mut shown = Vec::new();
        for right in [false, true] {
            let Some(state) = self.state.pane(right) else { continue };
            let hidden = state.config.view.hidden;
            for near in state.neighbours_mut() {
                if near.asked == 0 {
                    near.asked = self.desk.read_beside(near.here().to_path_buf(), hidden, near.order);
                }
                shown.push(near.asked);
            }
        }
        self.desk.keep_beside(&shown);
    }

    /// Something is dragged over the window. Gives what letting go does.
    fn files_over(&mut self, hear: Hear, over: Over) -> Option<Effect> {
        let drops = hear == Hear::Drop;
        match hear {
            Hear::Enter(paths) => {
                self.state.drag_enters(paths);
                self.window.set_timer(DRAG_TIMER, DRAG_MS);
            }
            Hear::Leave => {
                self.state.drag_leaves();
                self.no_files_over();
                return None;
            }
            Hear::Over | Hear::Drop => {}
        }
        // Windows asks again and again while nothing moves.
        let moved = self.over.replace(over) != Some(over);
        let moves = self.look_under();
        if drops {
            self.state.dropped();
            self.no_files_over();
        } else if moved {
            self.paint();
        }
        moves.map(|moves| if moves { Effect::Move } else { Effect::Copy })
    }

    /// Looks what is under the files over the window by now. Whether letting go would move them; None when it does nothing.
    fn look_under(&mut self) -> Option<bool> {
        let over = self.over?;
        let (x, y) = (over.at.0 as f32 / self.scale(), over.at.1 as f32 / self.scale());
        self.beyond = view::edge(self.look.parts.pane.list, x, y);
        let (target, slot) = (self.look.hit(x, y).cloned(), view::keep_slot(&self.state, self.size(), x, y));
        let wants = Wants { ctrl: over.ctrl, shift: over.shift, copy: over.copy, moves: over.moves };
        self.state.drag_over(target.as_ref(), slot, (x, y), wants, Instant::now())
    }

    /// There are no files over the window any more.
    fn no_files_over(&mut self) {
        self.window.kill_timer(DRAG_TIMER);
        (self.over, self.beyond) = (None, 0.0);
        self.paint();
        // What was dropped is begun as after any other event.
        self.window.waker().wake();
    }

    /// Shows readers the window as it is.
    fn tell(&mut self) {
        let (scene, say) = self.aloud.scene(&self.state, &self.look, &self.frame());
        self.reader.show(scene, say);
    }

    /// Takes news from the threads. Whether there was any, but for films.
    fn woke(&mut self) -> bool {
        let wishes: Vec<(u64, Act)> = self.wishes.try_iter().collect();
        let mut any = !wishes.is_empty();
        for (id, act) in wishes {
            let ask = self.aloud.act(&mut self.state, id, act);
            self.ask(ask);
        }
        let handed: Vec<Told> = self.post.iter().flat_map(Post::handed).collect();
        any |= !handed.is_empty();
        for wish in handed {
            let ask = match wish {
                Told::Front => None,
                Told::Folder(folder) => self.state.show_folder(folder),
                Told::File(file) => self.state.show_file(&file),
            };
            self.ask(ask);
        }
        if self.called.swap(false, Ordering::Relaxed) {
            any = true;
            toplevel::force_to_front(self.window.id());
        }
        if let Some(theme) = self.themes.try_iter().last() {
            any = true;
            self.set_theme(theme);
        }
        let news: Vec<News> = self.desk.news().filter(|news| !matches!(news, News::Film)).collect();
        any |= !news.is_empty();
        for news in news {
            match news {
                News::Folder { asked, entries, archived, rule } => {
                    let listed = |state: &mut State| {
                        state.archived = archived;
                        if entries.is_ok() {
                            state.ruled(rule);
                        }
                        state.listed(entries)
                    };
                    if let Some(old) = self.answered(asked).map(listed) {
                        self.desk.discard(old);
                    }
                }
                News::Part { asked, entries, rule } => {
                    let part = |state: &mut State| {
                        state.ruled(rule);
                        state.part(entries)
                    };
                    if let Some(old) = self.answered(asked).map(part) {
                        self.desk.discard(old);
                    }
                }
                News::Changes { asked, changes } => {
                    if let Some(state) = self.answered(asked) {
                        state.changed(changes);
                    }
                }
                News::More { asked, entries } => {
                    if let Some(state) = self.answered(asked) {
                        state.found_more(entries);
                    }
                }
                News::Searched { asked, end } => {
                    if let Some(state) = self.answered(asked) {
                        state.searched(end);
                    }
                }
                News::Found { text, found } => {
                    let ask = self.state.found(&text, found);
                    self.ask(ask);
                }
                News::Folders { text, names } => self.state.offered(&text, names),
                News::Icon { folder, name, modified, picture } => {
                    self.state.icon_found(&folder, &name, modified, picture);
                }
                News::Seen { path, modified, seen } => {
                    self.window.kill_timer(PREVIEW_TIMER);
                    self.state.previewed(path, modified, seen);
                }
                News::Film => {}
                News::Beside { folders, names } => self.state.beside_found(&folders, names),
                News::Counted { folder, name, count, done } => self.state.counted(&folder, &name, count, done),
                News::Places(places) => self.state.set_places(places),
                // Something changed here meanwhile is newer than what the file had.
                News::Arranged(arranged) if self.state.arranged() == self.arranged_then => {
                    if let Some(keep) = &mut self.keep_arranged {
                        keep.knows(Some(arranged.clone()).filter(|known| !known.is_usual()));
                    }
                    self.state.set_arranged(arranged);
                }
                News::Arranged(_) => {}
                News::LetGo { below, answer } => {
                    let any = self.desk.let_go(&below);
                    self.let_go |= any;
                    let _ = answer.send(any);
                }
                News::Told(job, told, again) => {
                    if self.desk.took(job) >= LONG {
                        self.peek(self.state.done_words(job, &told));
                    }
                    self.state.over(job);
                    self.state.tabs.steps = self.desk.steps();
                    let ask = self.state.told(told);
                    self.state.offer_again(again);
                    let ask = if std::mem::take(&mut self.let_go) { Some(self.state.refresh_all()) } else { ask };
                    self.ask(ask);
                }
                News::Waits(job) => self.state.waits(job),
                News::Step(job, step) => self.state.gone_on(job, step),
                News::Clash(job, clash) => {
                    self.peek(Some(format!("Mochi Files asks: {} is there already", clash.here.name)));
                    self.state.clash(job, clash);
                }
                News::Begun { unfinished, crash, updates } => {
                    self.state.tabs.updates = updates;
                    if unfinished > 0 {
                        self.state.cut_off(unfinished);
                    }
                    if let Some(report) = crash {
                        self.state.crashed(report);
                    }
                    self.look_daily();
                }
                News::Newer(new) => self.state.newer(new),
                News::Fetched(new, setup) => {
                    if self.state.may_update(new) {
                        self.desk.launch(setup);
                    }
                }
                News::Launched => self.closing = self.state.may_close(),
                News::Shell(runs) => self.state.tabs.shell = runs,
                News::Instead(instead) => {
                    self.state.tabs.instead = instead;
                    self.take_win_e(instead == Some(true));
                }
                News::Did(words) => self.state.did(words),
                News::Clipped(files) => self.state.clipped(files),
                News::Pasted { into, files } => self.state.pasted(into, files),
                News::Programs { path, all } => self.state.programs_found(&path, all),
                News::Menu { verb, folder, paths } => {
                    let ask = self.state.chosen_there(&verb, &folder, &paths);
                    self.ask(ask);
                }
                News::Settings(Ok(config)) => {
                    self.desk.keep_index(config.find.index, self.names.clone());
                    self.state.settings_right();
                    let ask = self.state.set_config(config);
                    self.ask(ask);
                    self.fit();
                    self.look_daily();
                }
                News::Settings(Err(problem)) => self.state.settings_wrong(problem),
                News::Failed(problem) => self.state.notice = Some(problem),
            }
        }
        any
    }

    /// Has Win+E bring this window to the front, or leaves it to Windows. Only the first window does.
    fn take_win_e(&mut self, take: bool) {
        if !take || self.post.is_none() {
            self.win_e = None;
        } else if self.win_e.is_none() {
            let (called, waker) = (self.called.clone(), self.window.waker());
            let pressed = move || {
                called.store(true, Ordering::Relaxed);
                waker.wake();
            };
            // Without it Win+E does what Windows has for it.
            self.win_e = WinE::start(pressed).ok();
        }
    }

    /// Has a newer version looked for, when the user wants that daily and it was not done today.
    fn look_daily(&self) {
        if self.state.tabs.updates && self.state.config.updates.daily {
            self.desk.look_for_update(false);
        }
    }

    /// Has the Blob say this, when another window is in front.
    fn peek(&self, words: Option<String>) {
        if let Some(words) = words.filter(|_| !self.active && self.state.config.shell.peek) {
            self.desk.peek(words);
        }
    }

    /// Keeps what is going on in a file, if the user wants that.
    fn keep_jobs(&mut self, stays: bool) {
        let wanted = self.state.config.shell.jobs;
        if self.keep_jobs.is_none() && wanted {
            // It is all of the file, so that a Bit has nothing else to read.
            self.keep_jobs = self.jobs_file.clone().map(|file| Keep::shared(file, String::clone, None));
        }
        let status = if stays { self.state.status() } else { String::new() };
        if let Some(keep) = &mut self.keep_jobs {
            keep.set(wanted.then_some(&status));
        }
    }

    fn set_theme(&mut self, theme: Theme) {
        self.window.set_dark_caption(theme.palette.scheme == Scheme::Dark);
        if theme.palette.surface != self.theme.palette.surface {
            let (w, h) = self.window.client_size();
            let fill = Fill::Solid(theme.palette.surface.with_alpha(255));
            let _ = self.layer.clear_panels();
            if let Ok(panel) = self.layer.add_panel(0.0, 0.0, w as f32, h as f32, 0.0, fill) {
                self.panel = panel;
            }
        }
        self.state.set_glides(theme.motion);
        self.theme = theme;
    }

    /// The window's size, DIPs.
    fn size(&self) -> (f32, f32) {
        let (scale, (w, h)) = (self.scale(), self.window.client_size());
        (w as f32 / scale, h as f32 / scale)
    }

    /// Tells the state how much of the list is in sight now.
    fn fit(&mut self) {
        let (width, height) = self.size();
        self.state.fit(view::strip(width, height).h);
        if let Some(preview) = &mut self.state.preview {
            preview.look_again();
        }
    }

    /// The window apart from its state.
    fn frame(&self) -> Frame {
        let (width, height) = self.size();
        Frame {
            width,
            height,
            scale: self.scale(),
            maximised: self.window.is_maximised(),
            active: self.active,
            hover: self.hover.clone(),
            caption: self.caption,
            date: dates::words,
            letters: self.letters.clone(),
        }
    }

    /// A failed paint leaves the last frame; the next change tries again.
    fn paint(&mut self) {
        let _ = self.try_paint();
    }

    fn try_paint(&mut self) -> mochi_windows::Result<()> {
        if let Some(room) = view::tab_room(&self.state, self.size()) {
            self.state.tabs.fit(room);
        }
        self.state.above = view::places_above(&self.state, self.size());
        self.state.bring_place = false;
        self.state.beside_fits = view::preview::fits_beside(self.size().0);
        self.state.tabs.aside_now = view::preview::widths(&self.state, self.size().0);
        self.state.wide = view::room_for_two(&self.state, self.size().0);
        self.follow_preview();
        self.follow_play();
        let fits = view::many_fits(&self.state, self.size());
        if let Some(many) = &mut self.state.many {
            many.fit(fits);
        }
        self.state.widen(view::list_width(&self.state, self.size()));
        let rests = [false, true].map(|right| self.state.pane(right).is_some_and(State::follow_cursor));
        if rests.contains(&true) {
            self.window.set_timer(AHEAD_TIMER, AHEAD_MS);
        }
        let scale = self.scale();
        let (w, h) = self.window.client_size();
        let (w, h) = (w.max(1) as u32, h.max(1) as u32);
        let frame = self.frame();
        if self.surface.size() != (w, h) {
            self.drawn[0] = None;
            self.surface.resize(w, h)?;
            self.panel.set_rect(0.0, 0.0, w as f32, h as f32)?;
        }
        let strip = view::strip(frame.width, frame.height);
        let (top, bottom) = ((strip.y * scale).round() as i32, (strip.bottom() * scale).round() as i32);
        if self.rows_at != top {
            // A surface stays where it was put, so another scale takes a new one. The old one shows nothing.
            self.rows.resize(1, 1)?;
            self.painter.draw(&self.rows, &[], scale)?;
            self.rows = self.painter.surface(1, 1)?;
            self.layer.add_surface(&self.rows, 0.0, top as f32)?;
            self.rows_at = top;
        }
        let strip_size = (w, (bottom - top).max(1) as u32);
        if self.rows.size() != strip_size {
            self.drawn[1] = None;
            self.rows.resize(strip_size.0, strip_size.1)?;
        }
        let mut look = view::look(&self.state, &frame, &self.theme, self.painter.measurer());
        let large = look.over.iter().chain(&look.ops).find_map(|op| match op {
            DrawOp::Picture { picture, .. } if picture.side() > LARGE => Some(picture.id()),
            _ => None,
        });
        let mut all = std::mem::take(&mut look.ops);
        all.extend(look.over.iter().cloned());
        let up = -top as f32 / scale;
        let rows = std::mem::take(&mut look.rows).into_iter().chain(std::mem::take(&mut look.over));
        let rows = rows.map(|op| op.offset(0.0, up)).collect();
        self.look = look;
        let in_strip = self.look.hits.iter().filter(|(rect, _)| rect.y < CAPTION_HEIGHT);
        let pixels = |at: f32| (at * scale).round() as i32;
        let places = in_strip.map(|(rect, _)| [rect.x, rect.y, rect.right(), rect.bottom()].map(pixels));
        self.strip.set(places.collect());
        for ((surface, ops), drawn) in [(&self.surface, all), (&self.rows, rows)].into_iter().zip(&mut self.drawn) {
            if drawn.as_ref() != Some(&ops) {
                *drawn = None;
                self.painter.draw(surface, &ops, scale)?;
                *drawn = Some(ops);
            }
        }
        self.painted_large(large)?;
        self.show_film()
    }

    /// Has what is played follow the state.
    fn follow_play(&mut self) {
        let (size, scale) = (self.size(), self.scale());
        let body = view::preview::body(&self.state, size, true);
        let pixels = |length: f32| ((length * scale) as u32).clamp(1, play::LARGEST);
        let wish = self.state.play_wish((pixels(body.w), pixels(body.h)));
        // While the edge is dragged the picture is only drawn in another size.
        if wish != self.wished && !self.state.holds_aside() {
            self.wished.clone_from(&wish);
            self.desk.play(wish);
        }
    }

    /// Shows the newest picture of a film where the last `look` has put it, or takes it away.
    fn show_film(&mut self) -> mochi_windows::Result<()> {
        let film = self.state.play().and_then(|play| play.film()).and_then(|film| film.picture.as_ref());
        let shown = match (&self.look.film, film) {
            (Some(DrawOp::Picture { rect, .. }), Some((picture, _))) => Some((*rect, picture)),
            _ => None,
        };
        self.film.show(&self.painter, &self.layer, shown, self.window.dpi() as f32 / 96.0)
    }

    /// Has the file under the cursor looked into while there is a preview.
    fn follow_preview(&mut self) {
        let (size, scale) = (self.size(), self.scale());
        if let Some((path, modified)) = self.state.follow_preview() {
            let plays = path.extension().is_some_and(|kind| is_played(&kind.to_string_lossy().to_lowercase()));
            let body = view::preview::body(&self.state, size, plays);
            let (page, words) = self.state.preview.as_ref().map_or((0, Vec::new()), |it| (it.page(), it.words()));
            self.desk.preview(path, modified, page, ((body.w * scale) as u32, (body.h * scale) as u32), words);
            self.window.set_timer(PREVIEW_TIMER, PREVIEW_MS);
        }
        let lines = view::preview::lines(&self.state, size, self.theme.text_size(TextSize::Body) * 0.93);
        if let Some(preview) = &mut self.state.preview {
            preview.fit(lines);
        }
    }

    /// Has the painter forget a large picture that is not shown any more: it would keep megabytes of each of the last ones.
    fn painted_large(&mut self, shown: Option<u64>) -> mochi_windows::Result<()> {
        if self.painted != shown && self.painted.is_some() {
            forget(&self.painter)?;
        }
        self.painted = shown;
        Ok(())
    }

    /// Looks what is under the pointer now that something was drawn elsewhere. Whether that is another thing.
    fn point(&mut self) -> bool {
        let hover = self.pointer.filter(|_| !self.state.is_held()).and_then(|(x, y)| self.target(x, y));
        let other = hover != self.hover;
        self.hover = hover;
        other
    }

    /// Where in the list the pointer is, and how far past the rows in sight, DIPs.
    fn spot(&self, (x, y): (i32, i32)) -> (Spot, f32) {
        let scale = self.scale();
        view::spot(&self.state, self.size(), x as f32 / scale, y as f32 / scale)
    }

    /// The pointer moved, or the rows under it, while it holds the list or the scroll bar. Whether to draw again.
    fn drag(&mut self) -> bool {
        let Some(pointer) = self.pointer else { return false };
        if self.state.tabs.held {
            let (x, y) = (pointer.0 as f32 / self.scale(), pointer.1 as f32 / self.scale());
            let to = view::tab_at(&self.state, self.size(), x, y);
            let before = self.state.tabs.at();
            self.state.move_tab(to);
            return self.state.tabs.at() != before;
        }
        if self.state.holds_name() {
            let at = (pointer.0 as f32 / self.scale(), pointer.1 as f32 / self.scale());
            if let Some(paths) = self.state.pull(at) {
                // From here on Windows has the pointer.
                self.window.release_capture();
                (self.pointer, self.hover) = (None, None);
                match self.starter {
                    Some(starter) => self.desk.drag(starter, paths),
                    None => self.state.drag_ends(),
                }
            }
            return true;
        }
        if self.state.carry.is_some() {
            let at = (pointer.0 as f32 / self.scale(), pointer.1 as f32 / self.scale());
            let group = self.state.carry.as_ref().map_or(Group::Favourite, |carry| carry.group);
            let slot = view::place_slot(&self.state, self.size(), group, at.0, at.1);
            return self.state.drag_carry(at, slot);
        }
        if self.state.hand.is_some() {
            let at = (pointer.0 as f32 / self.scale(), pointer.1 as f32 / self.scale());
            return self.state.drag_tool(at, view::tool_slot(&self.look, at.0, at.1));
        }
        if self.state.holds_play() {
            let share = self.play_share(pointer.0);
            return self.state.drag_play(share);
        }
        if self.state.holds_aside() {
            let right = view::preview::edges(&self.state, self.size()).1;
            return self.state.drag_aside(pointer.0 as f32 / self.scale(), right);
        }
        if self.state.holds_head() {
            let places = view::column_places(&self.state, self.size());
            return self.state.drag_head(pointer.0 as f32 / self.scale(), &places);
        }
        if let Some(grip) = self.state.grip {
            if let Some(at) = view::pulled(&self.state, self.size(), grip, pointer.1 as f32 / self.scale()) {
                self.state.scroll_to(at);
            }
            return true;
        }
        let (at, beyond) = self.spot(pointer);
        let changed = self.state.drag(at);
        self.beyond = if self.state.frame().is_some() { beyond } else { 0.0 };
        changed
    }

    /// How far along the time bar this is.
    fn play_share(&self, x: i32) -> f64 {
        let bar = self.look.hits.iter().find(|(_, target)| *target == Target::PreviewBar);
        bar.map_or(0.0, |(bar, _)| f64::from((x as f32 / self.scale() - bar.x) / bar.w.max(1.0)))
    }

    /// The pointer lets go of what it held.
    fn let_go(&mut self) {
        self.state.let_go();
        self.beyond = 0.0;
    }

    /// Moves what is in motion on for `seconds`.
    fn advance(&mut self, seconds: f64) {
        self.state.glide(seconds);
        if self.beyond != 0.0 {
            // Faster the further away: from two rows a second to a hundred.
            let speed = f64::from(self.beyond) * 24.0;
            self.state.scroll_by(speed.signum() * speed.abs().clamp(64.0, 3200.0) * seconds, false);
            // Where files are over it, `DRAG_TIMER` looks what is under them now.
            if self.over.is_none() {
                self.drag();
            }
        }
    }

    /// The left button came down on the scroll bar.
    fn press_bar(&mut self, y: i32) {
        match view::grip(&self.state, self.size(), y as f32 / self.scale()) {
            Some(Ok(grip)) => {
                self.state.scroll_to(self.state.scroll);
                self.state.grip = Some(grip);
                self.window.capture();
            }
            Some(Err(below)) => self.state.page(below),
            None => {}
        }
    }

    /// Gives an event to the field being typed in first. False when it is not for that.
    fn typing(&mut self, event: &WindowEvent) -> bool {
        let scale = self.scale();
        let Some(field) = self.state.field() else { return false };
        let measure = self.painter.measurer();
        if let Some(changed) = self.window.text_mouse(field, event, scale, (0.0, 0.0), measure) {
            if changed {
                self.paint();
            }
            return true;
        }
        let WindowEvent::Key { vk, modifiers } = *event else { return false };
        let Some(edit) = edit::key(vk, modifiers) else { return false };
        let ask = self.state.edit(edit, &self.window);
        self.ask(ask);
        self.paint();
        true
    }

    fn target(&self, x: i32, y: i32) -> Option<Target> {
        let scale = self.scale();
        self.look.hit(x as f32 / scale, y as f32 / scale).cloned()
    }

    /// Whether the pointer at `x`, `y` is on the name or the icon of the row at `index` of `state`.
    fn on_name(&self, state: &State, index: usize, (x, y): (f32, f32)) -> bool {
        let Some(entry) = state.entries.get(index) else { return false };
        view::on_name(&self.look, entry, state.kind(), &self.theme, self.painter.measurer(), x, y)
    }

    /// The same for `target`, in whichever of two folders it is.
    fn names(&self, target: &Target, at: (f32, f32)) -> bool {
        let state = if matches!(target, Target::There(_)) { self.state.other() } else { Some(&self.state) };
        let Target::Row(index) = target.inner() else { return false };
        state.is_some_and(|state| self.on_name(state, *index, at))
    }

    /// Handles one event; false closes the window.
    fn event(&mut self, event: WindowEvent) -> bool {
        let (typed, held) = (self.state.field().is_some(), self.state.is_held());
        let stays = (self.typing(&event) || self.handle(event)) && !self.closing;
        if held && !self.state.is_held() && matches!(event, WindowEvent::Key { .. }) {
            // Escape gave up what was held, with the button still down.
            self.window.release_capture();
        }
        if typed && self.state.field().is_none() {
            self.window.set_text_cursor(false);
        }
        if !self.frames.run(self.state.is_gliding() || self.beyond != 0.0) {
            // Without a beat it is there at once.
            self.state.glide(f64::INFINITY);
            self.paint();
        }
        let edge = |target: &Target| matches!(target.inner(), Target::Edge(_));
        self.strip.show_widens(self.state.widening().is_some() || self.hover.as_ref().is_some_and(edge));
        self.desk.discard(self.state.spent());
        if let Some(folders) = self.state.beside_to_find() {
            self.desk.look_beside(folders);
        }
        for job in self.state.jobs() {
            let number = self.desk.change(job);
            self.state.numbered(number);
            self.window.set_timer(DOING_TIMER, DOING_MS);
        }
        // Moving the pointer changes nothing that is kept, and is what comes most.
        if !matches!(event, WindowEvent::MouseMove { .. }) {
            self.keep_jobs(stays);
            let config = &self.state.config;
            if let Some(keep) = &mut self.keep {
                // Closing the last tab closes the window, which has it again next time.
                keep.set(config.tabs.restore.then(|| self.state.session()).as_ref());
            }
            if let Some(keep) = &mut self.keep_views {
                let views = self.state.views();
                keep.set((config.view.remember && !views.is_empty()).then_some(views));
            }
            if let Some(keep) = &mut self.keep_arranged {
                keep.set(Some(self.state.arranged()).filter(|all| !all.is_usual()).as_ref());
            }
        }
        // Moving the window is over by the time another one or the button that closes it is used.
        if !stays || matches!(event, WindowEvent::Activated(_) | WindowEvent::Resized) {
            self.standing.note(&self.window);
        }
        if stays {
            self.read_beside();
            self.find_icons();
            // Not while rows are in motion, nor while those of a folder already left are shown.
            let still = !self.state.is_gliding() && self.beyond == 0.0 && !self.state.is_arriving();
            if still && self.reader.is_asked() {
                self.tell();
            }
        }
        stays
    }

    fn handle(&mut self, event: WindowEvent) -> bool {
        self.state.clipboard_is(files_windows::clip::sequence);
        match event {
            WindowEvent::Timer(EXIT_TIMER) => return false,
            WindowEvent::CloseRequested => {
                if self.state.may_close() {
                    return false;
                }
            }
            WindowEvent::Wake => {
                if let Some(seconds) = self.frames.due() {
                    self.advance(seconds);
                }
                let film = self.desk.film().and_then(|film| self.state.film_is(film));
                let quiet = !self.woke() && !self.state.is_gliding() && self.beyond == 0.0;
                if film == Some(false) && quiet && self.look.film.is_some() {
                    // Many times a second nothing but the picture is another.
                    let _ = self.show_film();
                    return true;
                }
                self.paint();
                if !self.point() {
                    return true;
                }
            }
            WindowEvent::MouseMove { x, y } => {
                self.pointer = Some((x, y));
                let changed = if self.state.is_held() { self.drag() } else { self.point() };
                if !changed {
                    return true;
                }
            }
            // While a frame is dragged the window still hears of the pointer.
            WindowEvent::MouseLeave if self.state.is_held() => return true,
            WindowEvent::MouseLeave => {
                self.pointer = None;
                self.hover = None;
            }
            WindowEvent::Click { button: MouseButton::Left, x, y } if self.state.is_held() => {
                self.pointer = Some((x, y));
                // A heading that was not dragged sorts, a place opens, and a button does what it does.
                let clicked = self.state.clicked_head().map(Target::Column);
                let clicked = self.state.drop_carry().map(Target::Place).or(clicked);
                let clicked = self.state.drop_tool().or(clicked);
                self.state.put_down();
                self.let_go();
                self.window.release_capture();
                if let Some(target) = clicked {
                    let ask = self.state.press(&target, 1, Modifiers::default());
                    self.ask(ask);
                }
                self.paint();
                self.point();
            }
            WindowEvent::CaptureLost if self.state.is_held() => {
                self.let_go();
                self.pointer = None;
                self.hover = None;
            }
            WindowEvent::Caption(button) => self.caption = button,
            WindowEvent::MouseDown { button: MouseButton::Left, x, y, press } => {
                let Some(target) = self.target(x, y) else { return true };
                let at = (x as f32 / self.scale(), y as f32 / self.scale());
                let held = Modifiers { shift: press.shift, ctrl: window::key_down(VK_CONTROL), alt: false };
                let share = self.play_share(x);
                if self.state.hold_tool(&target, at, press.clicks, held)
                    || self.state.hold_head(&target, at.0, press.clicks)
                    || self.state.hold_place(&target, at)
                    || self.state.hold_play(&target, share)
                    || self.state.hold_aside(
                        &target,
                        at.0,
                        view::preview::edges(&self.state, self.size()).0,
                        press.clicks,
                    )
                {
                    self.pointer = Some((x, y));
                    // What is held shows that itself, and nothing else is pointed at meanwhile.
                    self.hover = None;
                    if self.state.is_held() {
                        self.window.capture();
                    }
                    self.paint();
                    return true;
                }
                self.pointer = Some((x, y));
                if press.clicks == 1 && self.names(&target, at) && self.state.lift_chosen(&target, at, held) {
                    self.window.capture();
                    self.paint();
                    return true;
                }
                let ask = self.state.press(&target, press.clicks, held);
                // One in the other folder, or in another column, is in the one in use by now.
                let (inner, near) = match target.inner() {
                    Target::Near(_, inner) => (&**inner, true),
                    inner => (inner, false),
                };
                match inner {
                    // By its name something is dragged; beside it a frame begins.
                    Target::Row(index)
                        if (ask.is_none() || near)
                            && !held.shift
                            && self.on_name(&self.state, *index, at)
                            && self.state.lift(*index, at) =>
                    {
                        self.window.capture();
                    }
                    Target::Row(_) | Target::Space if ask.is_none() => {
                        self.state.hold(self.spot((x, y)).0, held);
                        self.window.capture();
                    }
                    Target::Bar => self.press_bar(y),
                    Target::Tab(_) if self.state.tabs.held => self.window.capture(),
                    _ => {}
                }
                self.ask(ask);
            }
            WindowEvent::MouseDown { button: MouseButton::Middle, x, y, .. } => {
                let Some(target) = self.target(x, y) else { return true };
                let ask = self.state.press_middle(&target);
                self.ask(ask);
            }
            WindowEvent::MouseDown { button: MouseButton::Right, x, y, .. } => {
                let target = self.target(x, y);
                let at = (x as f32 / self.scale(), y as f32 / self.scale());
                let ask = self.state.right_click(target.as_ref(), at);
                self.ask(ask);
                self.pointer = Some((x, y));
                self.paint();
                self.point();
            }
            WindowEvent::Wheel { delta, x, y } if matches!(self.target(x, y), Some(target) if target.is_preview()) => {
                if let Some(preview) = &mut self.state.preview {
                    preview.roll(f64::from(delta) / f64::from(WHEEL_DELTA), NOTCH);
                }
                self.pointer = Some((x, y));
                self.paint();
            }
            WindowEvent::Wheel { delta, x, y } if self.state.many.is_some() => {
                if let Some(many) = &mut self.state.many {
                    many.scroll(-f64::from(delta) / f64::from(WHEEL_DELTA) * NOTCH);
                }
                self.pointer = Some((x, y));
                self.paint();
                self.point();
            }
            WindowEvent::Wheel { delta, x, y } if self.state.actions().is_some() => {
                self.state.roll_actions(f64::from(delta) / f64::from(WHEEL_DELTA));
                self.pointer = Some((x, y));
                self.paint();
                self.point();
            }
            WindowEvent::Wheel { delta, x, y }
                if view::over_tabs(&self.state, self.size(), x as f32 / self.scale(), y as f32 / self.scale()) =>
            {
                self.state.tabs.scroll(-f64::from(delta) / f64::from(WHEEL_DELTA) * NOTCH);
                self.pointer = Some((x, y));
                self.paint();
                self.point();
            }
            WindowEvent::Wheel { delta, x, y }
                if view::over_places(&self.state, self.size(), x as f32 / self.scale(), y as f32 / self.scale()) =>
            {
                self.state.above -= f64::from(delta) / f64::from(WHEEL_DELTA) * NOTCH;
                self.pointer = Some((x, y));
                self.paint();
                self.point();
            }
            WindowEvent::Wheel { delta, x, y } => {
                // As far in a grid as in rows.
                let row = f64::from(*self.state.config.view.row_height.get_ref());
                let dips = -f64::from(delta) / f64::from(WHEEL_DELTA) * NOTCH * row;
                let (at_x, at_y) = (x as f32 / self.scale(), y as f32 / self.scale());
                let over = !self.state.is_held() && view::over_other(&self.state, self.size(), at_x, at_y);
                let slot = view::near_at(&self.state, self.size(), at_x, over).filter(|_| !self.state.is_held());
                let state = match self.state.other_mut() {
                    Some(other) if over => other,
                    _ => &mut self.state,
                };
                let state = match slot {
                    Some(slot) if state.neighbour(slot).is_some() => state.neighbour_mut(slot).expect("just seen"),
                    _ => state,
                };
                // Touchpads send small steps, already smooth and right under the fingers.
                state.scroll_by(dips, delta % WHEEL_DELTA == 0);
                self.pointer = Some((x, y));
                if self.state.is_held() {
                    self.drag();
                } else {
                    self.paint();
                    self.point();
                }
            }
            WindowEvent::Key { vk, modifiers } => {
                let ask = self.state.key(vk, modifiers);
                self.ask(ask);
            }
            // The key before it has chosen something.
            WindowEvent::Char(' ') if window::key_down(VK_CONTROL) => return true,
            WindowEvent::Char(ch) => {
                let ask = self.state.type_char(ch, Instant::now());
                self.ask(ask);
            }
            WindowEvent::Activated(active) => {
                let back = active && !self.active;
                self.active = active;
                // Whatever may have been lost while away is painted again.
                self.drawn = [None, None];
                if back {
                    // Some servers do not say when something changes.
                    let ask = self.state.refresh_all();
                    self.ask(Some(ask));
                    self.looks.refresh();
                    self.desk.look_for_shell();
                    self.desk.look_whether_instead();
                    self.look_daily();
                    if let Some(file) = &self.arranged_file {
                        self.arranged_then = self.state.arranged();
                        self.desk.refresh_arranged(file.clone());
                    }
                }
            }
            WindowEvent::SettingChanged => self.looks.refresh(),
            WindowEvent::Drives { .. } => {
                self.desk.refresh_places();
                // The folder shown may have been on it.
                let ask = self.state.refresh_all();
                self.ask(Some(ask));
            }
            WindowEvent::DisplayChanged => {
                self.standing.unsettle();
                self.window.set_timer(SCREENS_TIMER, SCREENS_SETTLE_MS);
                return true;
            }
            WindowEvent::Timer(DOING_TIMER) => {
                self.window.kill_timer(DOING_TIMER);
                self.state.say_doing();
            }
            WindowEvent::Timer(PREVIEW_TIMER) => {
                self.window.kill_timer(PREVIEW_TIMER);
                self.state.preview_is_late();
            }
            WindowEvent::Timer(DRAG_TIMER) => {
                self.look_under();
                let ask = self.state.drag_rests(Instant::now());
                self.ask(ask);
            }
            WindowEvent::Timer(AHEAD_TIMER) => {
                self.window.kill_timer(AHEAD_TIMER);
                for right in [false, true] {
                    if let Some(state) = self.state.pane(right) {
                        state.look_ahead();
                    }
                }
            }
            WindowEvent::Timer(SCREENS_TIMER) => {
                self.window.kill_timer(SCREENS_TIMER);
                if !self.standing.settle(&self.window) {
                    return true;
                }
                // The window is busy here and has not heard of its new size and scale.
                self.state.forget_icons();
                self.fit();
            }
            WindowEvent::DpiChanged { suggested, .. } => {
                self.state.forget_icons();
                let _ = self.window.set_rect(suggested);
                self.fit();
            }
            WindowEvent::Resized => self.fit(),
            _ => return true,
        }
        self.paint();
        true
    }
}
