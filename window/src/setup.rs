//! The window that installs, updates and removes Mochi Files: one question, the work on a thread, then what came of it.
//! What it shows and what keys mean is `Setup`, without Windows; `view::setup` draws it.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::mpsc::channel;

use files_fresh::install;
use files_windows::reader::{Act, Node, Reader, Role, Scene};
use mochi_core::geometry::Rect;
use mochi_glaze::{Scheme, Theme};
use mochi_ui::RectF;
use mochi_windows::composition::{self, Compositor, Fill, Layer};
use mochi_windows::monitors;
use mochi_windows::paint::Painter;
use mochi_windows::window::{self, CaptionButton, MouseButton, Window, WindowEvent, WindowKind, WindowSpec};

use crate::view::setup::{SIZE, look};

mod vk {
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESCAPE: u16 = 0x1B;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Install,
    /// The user has asked for it in the window already.
    Update,
    Uninstall,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Ask,
    Working,
    Done,
    Failed(String),
}

/// Something in the window that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Whether the settings stay.
    Keep,
    Go,
    /// Opens Mochi Files.
    Open,
    Close,
}

/// What is to be done outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    Nothing,
    Work,
    Open,
    Close,
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub kind: Kind,
    pub step: Step,
    /// Settings, tabs and favourites stay when the program goes.
    pub keep: bool,
    /// The part with the keyboard.
    pub on: Part,
    folder: String,
}

impl Setup {
    pub fn new(kind: Kind, folder: String) -> Self {
        // Enter pressed too early removes nothing.
        let on = if kind == Kind::Uninstall { Part::Close } else { Part::Go };
        Self { kind, step: Step::Ask, keep: true, on, folder }
    }

    pub fn title(&self) -> &'static str {
        match (&self.step, self.kind) {
            (Step::Ask, Kind::Uninstall) => "Remove Mochi Files",
            (Step::Ask, _) => "Install Mochi Files",
            (Step::Working, Kind::Install) => "Installing…",
            (Step::Working, Kind::Update) => "Updating Mochi Files…",
            (Step::Working, Kind::Uninstall) => "Removing…",
            (Step::Done, Kind::Uninstall) => "Mochi Files is removed",
            (Step::Done, _) => "Mochi Files is installed",
            (Step::Failed(_), Kind::Uninstall) => "Mochi Files could not be removed",
            (Step::Failed(_), Kind::Update) => "Mochi Files could not be updated",
            (Step::Failed(_), Kind::Install) => "Mochi Files could not be installed",
        }
    }

    pub fn lines(&self) -> Vec<String> {
        match (&self.step, self.kind) {
            (Step::Ask, Kind::Uninstall) => vec!["Your own files and folders are not touched.".into()],
            (Step::Ask, _) => vec![
                "For you alone, without administrator rights. It goes to".into(),
                self.folder.clone(),
                "Explorer stays as it is.".into(),
            ],
            (Step::Working, Kind::Update) => vec!["It waits until all windows of Mochi Files are closed.".into()],
            (Step::Working, _) => vec!["This takes a moment.".into()],
            (Step::Done, Kind::Uninstall) if self.keep => {
                vec!["Your settings and favourites are still there, should you come back.".into()]
            }
            (Step::Done, Kind::Uninstall) => vec![],
            (Step::Done, _) => vec!["You find it in the Start menu.".into()],
            (Step::Failed(problem), _) => vec![problem.clone()],
        }
    }

    /// What can be pressed, in the order in which the keyboard goes through it.
    pub fn parts(&self) -> &'static [Part] {
        match (&self.step, self.kind) {
            (Step::Ask, Kind::Uninstall) => &[Part::Keep, Part::Close, Part::Go],
            (Step::Ask, _) => &[Part::Go, Part::Close],
            (Step::Working, _) => &[],
            (Step::Done, Kind::Uninstall) => &[Part::Close],
            (Step::Done, _) => &[Part::Open, Part::Close],
            // The old one is still there.
            (Step::Failed(_), Kind::Update) => &[Part::Go, Part::Open, Part::Close],
            (Step::Failed(_), _) => &[Part::Go, Part::Close],
        }
    }

    pub fn words(&self, part: Part) -> &'static str {
        match (part, &self.step, self.kind) {
            (Part::Keep, ..) => "Keep my settings, tabs and favourites",
            (Part::Go, Step::Failed(_), _) => "Try again",
            (Part::Go, _, Kind::Uninstall) => "Remove",
            (Part::Go, ..) => "Install",
            (Part::Open, ..) => "Open Mochi Files",
            (Part::Close, Step::Ask, _) => "Cancel",
            (Part::Close, ..) => "Close",
        }
    }

    pub fn press(&mut self, part: Part) -> Do {
        if !self.parts().contains(&part) {
            return Do::Nothing;
        }
        self.on = part;
        match part {
            Part::Keep => {
                self.keep = !self.keep;
                Do::Nothing
            }
            Part::Go => {
                self.step = Step::Working;
                Do::Work
            }
            Part::Open => Do::Open,
            Part::Close => Do::Close,
        }
    }

    pub fn key(&mut self, key: u16, shift: bool) -> Do {
        let parts = self.parts();
        let Some(at) = parts.iter().position(|part| *part == self.on) else { return Do::Nothing };
        let back = matches!(key, vk::LEFT | vk::UP) || (key == vk::TAB && shift);
        match key {
            vk::ESCAPE => return Do::Close,
            vk::ENTER => return self.press(self.on),
            _ if back => self.on = parts[(at + parts.len() - 1) % parts.len()],
            vk::TAB | vk::RIGHT | vk::DOWN => self.on = parts[(at + 1) % parts.len()],
            _ => {}
        }
        Do::Nothing
    }

    /// The work is over.
    pub fn worked(&mut self, done: Result<(), String>) -> Do {
        self.step = done.map_or_else(Step::Failed, |()| Step::Done);
        self.on = self.parts()[0];
        // Whoever updates wants the window back, not another question.
        if self.kind == Kind::Update && self.step == Step::Done { Do::Open } else { Do::Nothing }
    }

    /// The window in words, for a screen reader. `hits` say where the parts are.
    fn scene(&self, hits: &[(RectF, Part)], scale: f32, active: bool) -> Scene {
        let window = Node { id: 1, role: Role::Window, name: self.title().into(), ..Node::default() };
        let mut nodes = vec![window];
        for (i, line) in self.lines().into_iter().enumerate() {
            nodes.push(Node { id: 10 + i as u64, role: Role::Text, name: line, ..Node::default() });
        }
        for part in self.parts() {
            let place = hits.iter().find(|(_, hit)| hit == part);
            let rect = place.map(|(at, _)| [at.x, at.y, at.w, at.h].map(|at| f64::from(at * scale)));
            let chosen = (*part == Part::Keep).then_some(self.keep);
            let (id, name) = (Self::id(*part), self.words(*part).into());
            let role = if chosen.is_some() { Role::Item } else { Role::Button };
            nodes.push(Node { id, role, name, rect, chosen, focusable: true, acts: true, ..Node::default() });
        }
        let on = if self.parts().is_empty() { 1 } else { Self::id(self.on) };
        Scene { nodes, focus: active.then_some(on) }
    }

    fn id(part: Part) -> u64 {
        100 + part as u64
    }
}

/// Where what can be pressed is.
type Hits = Vec<(RectF, Part)>;

struct Shown {
    setup: Setup,
    theme: Theme,
    hits: Hits,
    hover: Option<Part>,
    caption: Option<CaptionButton>,
    active: bool,
    paint: Box<dyn Fn(&Self) -> Hits>,
    work: Box<dyn Fn(Kind, bool)>,
}

impl Shown {
    fn act(&mut self, what: Do) -> bool {
        match what {
            Do::Nothing => {}
            Do::Work => (self.work)(self.setup.kind, self.setup.keep),
            Do::Open => match install::launch() {
                Ok(()) => return false,
                Err(problem) => _ = self.setup.worked(Err(problem)),
            },
            Do::Close => return false,
        }
        true
    }
}

/// Shows the window until it is closed. Whether the program's folder is to be removed once this process has ended.
pub fn run(kind: Kind) -> mochi_windows::Result<bool> {
    let folder = install::install_dir().map_or_else(|problem| problem, |folder| folder.display().to_string());
    let compositor = Compositor::for_current_thread()?;
    let painter = Painter::new(&compositor)?;
    let slot: Rc<RefCell<Option<Shown>>> = Rc::default();
    let (tx, worked) = channel::<Result<(), String>>();
    let (wish, wishes) = channel::<(u64, Act)>();
    let handler = slot.clone();
    let screen = monitors::at_cursor();
    let scale = screen.as_ref().map_or(1.0, |screen| screen.scale());
    let (w, h) = ((SIZE.0 * scale) as i32, (SIZE.1 * scale) as i32);
    let work = screen.map_or(Rect::new(100, 100, w, h), |screen| screen.work);
    let rect = Rect::new(work.x + (work.width - w) / 2, work.y + (work.height - h) / 2, w, h);
    let title = if kind == Kind::Uninstall { "Remove Mochi Files" } else { "Install Mochi Files" };
    let window = Window::create(&WindowSpec { title, kind: WindowKind::App, rect }, move |window, event| {
        let Ok(mut slot) = handler.try_borrow_mut() else { return };
        let Some(shown) = slot.as_mut() else { return };
        let at = |x: i32, y: i32| (x as f32 * 96.0 / window.dpi() as f32, y as f32 * 96.0 / window.dpi() as f32);
        let part = |shown: &Shown, x, y| {
            let (x, y) = at(x, y);
            let mut hits = shown.hits.iter();
            hits.find(|(rect, _)| rect.contains(x, y)).map(|(_, part)| *part)
        };
        let stays = match event {
            // What is being done is done to its end.
            WindowEvent::CloseRequested => shown.setup.step == Step::Working,
            WindowEvent::Key { vk, modifiers } => {
                let what = shown.setup.key(vk, modifiers.shift);
                shown.act(what)
            }
            WindowEvent::Char(' ') => {
                let what = shown.setup.press(shown.setup.on);
                shown.act(what)
            }
            WindowEvent::MouseDown { button: MouseButton::Left, x, y, .. } => {
                let what = part(shown, x, y).map_or(Do::Nothing, |part| shown.setup.press(part));
                shown.act(what)
            }
            WindowEvent::MouseMove { x, y } => {
                shown.hover = part(shown, x, y);
                true
            }
            WindowEvent::MouseLeave => {
                shown.hover = None;
                true
            }
            WindowEvent::Wake => {
                let mut stays = true;
                for (id, act) in wishes.try_iter() {
                    let part = shown.setup.parts().iter().copied().find(|part| Setup::id(*part) == id);
                    match (part, act) {
                        (Some(part), Act::Do | Act::Choose) => {
                            let what = shown.setup.press(part);
                            stays &= shown.act(what);
                        }
                        (Some(part), Act::Focus) => shown.setup.on = part,
                        _ => {}
                    }
                }
                for done in worked.try_iter() {
                    let what = shown.setup.worked(done);
                    stays &= shown.act(what);
                }
                stays
            }
            WindowEvent::Caption(button) => {
                shown.caption = button;
                true
            }
            WindowEvent::Activated(active) => {
                shown.active = active;
                true
            }
            WindowEvent::DpiChanged { suggested, .. } => {
                let _ = window.set_rect(suggested);
                true
            }
            WindowEvent::Resized => true,
            _ => return,
        };
        if stays {
            shown.hits = (shown.paint)(shown);
        } else {
            window.destroy();
            window::quit();
        }
    })?;
    window.set_min_size(SIZE.0, SIZE.1);
    let theme = mochi_look::quick();
    window.set_dark_caption(theme.palette.scheme == Scheme::Dark);
    let layer = Layer::attach(&compositor, &window)?;
    let panel = layer.add_panel(0.0, 0.0, 1.0, 1.0, 0.0, Fill::Solid(theme.palette.surface.with_alpha(255)))?;
    let surface = painter.surface(1, 1)?;
    layer.add_surface(&surface, 0.0, 0.0)?;
    let waker = window.waker();
    let reader = RefCell::new(Reader::start(
        window.id().raw(),
        move || waker.wake(),
        move |id, act| {
            if wish.send((id, act)).is_ok() {
                waker.wake();
            }
        },
    ));
    let paint = move |shown: &Shown| {
        let (w, h) = window.client_size();
        let scale = window.dpi() as f32 / 96.0;
        let size = (w as f32 / scale, h as f32 / scale);
        let (setup, theme, hover) = (&shown.setup, &shown.theme, shown.hover);
        let (ops, hits) = look(setup, size, scale, hover, shown.caption, shown.active, theme, painter.measurer());
        // A failed paint leaves the last frame; the next change tries again.
        let _ = surface
            .resize(w.max(1) as u32, h.max(1) as u32)
            .and_then(|()| panel.set_rect(0.0, 0.0, w as f32, h as f32))
            .and_then(|()| painter.draw(&surface, &ops, scale));
        let _held = &layer;
        reader.borrow_mut().show(setup.scene(&hits, scale, shown.active), None);
        hits
    };
    let work = move |kind, keep| {
        let tx = tx.clone();
        let run = move || {
            let done = if kind == Kind::Uninstall { install::uninstall(keep) } else { install::install() };
            let _ = tx.send(done);
            waker.wake();
        };
        if let Err(error) = std::thread::Builder::new().name("files-setup".into()).spawn(run) {
            eprintln!("mochi-files: {error}");
        }
    };
    let setup = Setup::new(kind, folder);
    let (paint, work) = (Box::new(paint), Box::new(work));
    let mut shown = Shown { setup, theme, hits: Vec::new(), hover: None, caption: None, active: true, paint, work };
    if kind == Kind::Update {
        let what = shown.setup.press(Part::Go);
        shown.act(what);
    }
    shown.hits = (shown.paint)(&shown);
    *slot.borrow_mut() = Some(shown);
    window.activate();
    composition::wait_for_frame()?;
    // Whatever has come before there was somebody to hear it.
    waker.wake();
    window::run_message_loop();
    let shown = slot.borrow_mut().take();
    Ok(shown.is_some_and(|shown| shown.setup.kind == Kind::Uninstall && shown.setup.step == Step::Done))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup(kind: Kind) -> Setup {
        Setup::new(kind, r"C:\Users\mochi\AppData\Local\Programs\MochiFiles".into())
    }

    #[test]
    fn installing_takes_one_key_and_removing_two() {
        let mut s = setup(Kind::Install);
        assert_eq!(s.key(vk::ENTER, false), Do::Work);
        assert_eq!((s.key(vk::ENTER, false), s.key(vk::ESCAPE, false)), (Do::Nothing, Do::Nothing), "it is at work");
        assert_eq!(s.worked(Ok(())), Do::Nothing);
        assert_eq!(s.key(vk::ENTER, false), Do::Open);

        let mut s = setup(Kind::Uninstall);
        assert_eq!(s.clone().key(vk::ENTER, false), Do::Close, "Enter alone removes nothing");
        s.key(vk::TAB, true);
        s.key(vk::ENTER, false);
        assert!(!s.keep);
        s.key(vk::TAB, false);
        s.key(vk::RIGHT, false);
        assert_eq!(s.key(vk::ENTER, false), Do::Work);
    }

    #[test]
    fn a_failure_is_said_and_can_be_tried_again() {
        let mut s = setup(Kind::Update);
        s.press(Part::Go);
        assert_eq!(s.worked(Err("Mochi Files is open".into())), Do::Nothing);
        assert_eq!((s.lines(), s.words(s.on)), (vec!["Mochi Files is open".to_string()], "Try again"));
        assert_eq!(s.key(vk::ENTER, false), Do::Work);
        assert_eq!(s.worked(Ok(())), Do::Open, "the window comes back by itself");
    }

    #[test]
    fn every_step_is_read_with_the_keyboard_somewhere() {
        for kind in [Kind::Install, Kind::Update, Kind::Uninstall] {
            for step in [Step::Ask, Step::Working, Step::Done, Step::Failed("x".into())] {
                let mut s = setup(kind);
                s.step = step;
                s.on = s.parts().first().copied().unwrap_or(s.on);
                let scene = s.scene(&[], 1.0, true);
                assert!(scene.nodes.iter().any(|node| Some(node.id) == scene.focus), "{s:?}");
                assert!(scene.nodes.iter().all(|node| !node.name.is_empty()));
            }
        }
    }
}
