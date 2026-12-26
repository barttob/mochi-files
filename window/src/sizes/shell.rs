//! The window with sizes itself: paints, and turns Windows' events and what was counted into what `Sizes` knows.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};

use files_services::sizes::{self as service, Heard};
use files_windows::reader::{Act, Node, Reader, Role, Scene};
use mochi_core::geometry::Rect;
use mochi_glaze::{Scheme, Theme};
use mochi_look::LookWatch;
use mochi_ui::RectF;
use mochi_windows::composition::{self, Compositor, Fill, Layer, Panel};
use mochi_windows::monitors;
use mochi_windows::paint::{Painter, Surface};
use mochi_windows::window::{self, CaptionButton, Modifiers, MouseButton, Window, WindowEvent, WindowKind, WindowSpec};

use super::map::{self, Block};
use super::{Do, LEAST, Places, SHOW, SIZE, Sizes, Target, draw, find};
use crate::chrome::{buttons, fitted};

/// How many rows a notch of the wheel goes.
const NOTCH: f32 = 3.0;

/// The ids of what is there only once, for a screen reader; rows have others.
const WINDOW: u64 = 1;
const FOOTER: u64 = 2;
const UP: u64 = 3;
const AGAIN: u64 = 4;
const SHOWS: u64 = 5;
const LIST: u64 = 6;

fn id(sizes: &Sizes, row: usize) -> u64 {
    let mut hash = DefaultHasher::new();
    (sizes.here, sizes.rows[row].0).hash(&mut hash);
    hash.finish() | 1 << 63
}

/// The window in words. The picture says nothing that the list does not.
fn scene(sizes: &Sizes, places: &Places, scale: f32, active: bool) -> Scene {
    let on = |rect: RectF| Some([rect.x, rect.y, rect.w, rect.h].map(|at| f64::from(at * scale)));
    let window =
        Node { id: WINDOW, role: Role::Window, name: format!("Sizes in {}", sizes.title()), ..Node::default() };
    let words = sizes.empty().map_or_else(|| sizes.state(), Into::into);
    let footer = Node { id: FOOTER, role: Role::Text, name: words, rect: on(places.footer), ..Node::default() };
    let button = |id, name: &str, rect, disabled| Node {
        id,
        role: Role::Button,
        name: name.into(),
        rect: on(rect),
        disabled,
        acts: !disabled,
        ..Node::default()
    };
    let list = Node { id: LIST, role: Role::List, name: sizes.title(), rect: on(places.list), ..Node::default() };
    let mut nodes = vec![
        window,
        footer,
        button(UP, "The folder above", places.up, sizes.here == 0),
        button(AGAIN, "Count again", places.again, false),
        button(SHOWS, SHOW, places.show, false),
        list,
    ];
    let (parent, count) = (nodes.len() - 1, sizes.rows.len());
    for row in sizes.top..count.min(sizes.top + sizes.room) {
        let what = sizes.rows[row].0;
        nodes.push(Node {
            id: id(sizes, row),
            parent,
            role: Role::Item,
            name: sizes.about(sizes.here, what).replace(" · ", ", "),
            help: if matches!(what, super::What::Folder(_)) { "folder".into() } else { String::new() },
            rect: on(places.row(row - sizes.top)),
            focusable: true,
            chosen: Some(sizes.on == Some(what)),
            place: Some((row + 1, count)),
            acts: true,
            ..Node::default()
        });
    }
    let shown = sizes.row().filter(|row| (sizes.top..sizes.top + sizes.room).contains(row));
    Scene { nodes, focus: active.then(|| shown.map_or(WINDOW, |row| id(sizes, row))) }
}

struct Open {
    sizes: Sizes,
    /// That of the window with folders.
    config: Option<PathBuf>,
    theme: Theme,
    blocks: Vec<Block>,
    hover: Option<Target>,
    /// Where the pointer is, DIPs: what is below it changes while it is counted.
    pointer: Option<(f32, f32)>,
    caption: Option<CaptionButton>,
    active: bool,
    spoken: String,
    /// The number of the last look through it all, which comes with what that finds.
    asked: u64,
    count: Option<service::Sizes>,
    tell: Sender<(u64, Heard)>,
    heard: Receiver<(u64, Heard)>,
    failed: (Sender<String>, Receiver<String>),
    looks: LookWatch,
    themes: Receiver<Theme>,
    wishes: Receiver<(u64, Act)>,
    reader: Reader,
    panel: Panel,
    surface: Surface,
    layer: Layer,
    painter: Painter,
    /// Last, since the others draw through it.
    _compositor: Compositor,
    window: Window,
}

/// Shows the window for what is in `root` until it is closed.
pub fn run(root: PathBuf, config: Option<PathBuf>) -> Result<(), String> {
    show(root, config).map_err(|error| error.to_string())
}

fn show(root: PathBuf, config: Option<PathBuf>) -> mochi_windows::Result<()> {
    let compositor = Compositor::for_current_thread()?;
    let painter = Painter::new(&compositor)?;
    let slot: Rc<RefCell<Option<Open>>> = Rc::default();
    let handler = slot.clone();
    let screen = monitors::at_cursor();
    let scale = screen.as_ref().map_or(1.0, |screen| screen.scale());
    let work = screen.map_or(Rect::new(100, 100, 980, 640), |screen| screen.work);
    let (w, h) = (((SIZE.0 * scale) as i32).min(work.width), ((SIZE.1 * scale) as i32).min(work.height));
    let rect = Rect::new(work.x + (work.width - w) / 2, work.y + (work.height - h) / 2, w, h);
    let sizes = Sizes::new(root);
    let title = format!("Sizes in {}", sizes.title());
    let window = Window::create(&WindowSpec { title: &title, kind: WindowKind::App, rect }, move |window, event| {
        let Ok(mut slot) = handler.try_borrow_mut() else {
            if event == WindowEvent::Wake {
                window.waker().wake();
            }
            return;
        };
        let Some(open) = slot.as_mut() else { return };
        if !open.event(event) {
            window.destroy();
            window::quit();
        }
    })?;
    window.set_min_size(LEAST.0, LEAST.1);
    let theme = fitted(mochi_look::quick());
    window.set_dark_caption(theme.palette.scheme == Scheme::Dark);
    let layer = Layer::attach(&compositor, &window)?;
    let panel = layer.add_panel(0.0, 0.0, 1.0, 1.0, 0.0, Fill::Solid(theme.palette.surface.with_alpha(255)))?;
    let surface = painter.surface(1, 1)?;
    layer.add_surface(&surface, 0.0, 0.0)?;
    let waker = window.waker();
    let ((tell, heard), (look, themes), (wish, wishes)) = (channel(), channel(), channel());
    let looks = LookWatch::start(move |theme| {
        if look.send(theme).is_ok() {
            waker.wake();
        }
    });
    let reader = Reader::start(
        window.id().raw(),
        move || waker.wake(),
        move |id, act| {
            if wish.send((id, act)).is_ok() {
                waker.wake();
            }
        },
    );
    let mut open = Open {
        sizes,
        config,
        theme,
        blocks: Vec::new(),
        hover: None,
        pointer: None,
        caption: None,
        active: true,
        spoken: String::new(),
        asked: 0,
        count: None,
        tell,
        heard,
        failed: channel(),
        looks,
        themes,
        wishes,
        reader,
        panel,
        surface,
        layer,
        painter,
        _compositor: compositor,
        window,
    };
    open.count();
    open.refresh();
    *slot.borrow_mut() = Some(open);
    window.activate();
    composition::wait_for_frame()?;
    // Whatever has come before there was somebody to hear it.
    waker.wake();
    window::run_message_loop();
    drop(slot.borrow_mut().take());
    Ok(())
}

impl Open {
    fn scale(&self) -> f32 {
        self.window.dpi() as f32 / 96.0
    }

    /// The window's size, DIPs.
    fn size(&self) -> (f32, f32) {
        let (scale, (w, h)) = (self.scale(), self.window.client_size());
        (w as f32 / scale, h as f32 / scale)
    }

    fn places(&self) -> Places {
        Places::of(self.size(), &self.theme, self.painter.measurer())
    }

    /// Looks through it all, from the first folder on.
    fn count(&mut self) {
        // The threads of the last one end by themselves.
        self.count = None;
        self.asked += 1;
        let (asked, tell, waker) = (self.asked, self.tell.clone(), self.window.waker());
        let begun = service::Sizes::start(self.sizes.root.clone(), move |heard| {
            if tell.send((asked, heard)).is_ok() {
                waker.wake();
            }
        });
        match begun {
            Ok(count) => self.count = Some(count),
            Err(error) => self.sizes.problem = Some(format!("Cannot count: {error}")),
        }
    }

    /// Makes the picture again and paints.
    fn refresh(&mut self) {
        let places = self.places();
        self.sizes.fit(places.rows());
        self.blocks = map::blocks(&self.sizes.tree, self.sizes.here, places.map);
        self.hover = self.pointer.and_then(|at| find(&self.sizes, &places, &self.blocks, at));
        self.paint();
    }

    fn paint(&mut self) {
        // A failed paint leaves the last frame; the next change tries again.
        let _ = self.draw();
        // How far it is would be said five times a second.
        let words = match &self.sizes.problem {
            Some(problem) => problem.clone(),
            None if self.sizes.done => self.sizes.state(),
            None => "Counting".into(),
        };
        let say = (words != self.spoken).then(|| words.clone());
        self.spoken = words;
        self.reader.show(scene(&self.sizes, &self.places(), self.scale(), self.active), say);
    }

    fn draw(&mut self) -> mochi_windows::Result<()> {
        let (size, scale) = (self.size(), self.scale());
        let (w, h) = self.window.client_size();
        self.surface.resize(w.max(1) as u32, h.max(1) as u32)?;
        self.panel.set_rect(0.0, 0.0, w as f32, h as f32)?;
        let measure = self.painter.measurer();
        let mut ops = draw(&self.sizes, &self.places(), &self.blocks, self.hover, size, &self.theme, measure);
        ops.extend(buttons(size.0, self.window.is_maximised(), self.caption, &self.theme));
        self.painter.draw(&self.surface, &ops, scale)
    }

    /// Does what `Sizes` says. False when the window is to close.
    fn follow(&mut self, what: Do) -> bool {
        match what {
            Do::Nothing => {}
            Do::Again => {
                self.sizes.begin_again();
                self.count();
            }
            Do::Show(path) => self.show(path),
            Do::Close => return false,
        }
        self.refresh();
        true
    }

    fn show(&self, path: PathBuf) {
        let (failed, waker, config) = (self.failed.0.clone(), self.window.waker(), self.config.clone());
        let _ = std::thread::Builder::new().name("files-show".into()).spawn(move || {
            if let Err(problem) = service::show(&path, config.as_deref().map(Path::new))
                && failed.send(problem).is_ok()
            {
                waker.wake();
            }
        });
    }

    fn hover_at(&mut self, at: Option<(f32, f32)>) {
        self.pointer = at;
        let hover = at.and_then(|at| find(&self.sizes, &self.places(), &self.blocks, at));
        if hover != self.hover {
            self.hover = hover;
            self.paint();
        }
    }

    /// False when the window is to close.
    fn event(&mut self, event: WindowEvent) -> bool {
        let scale = self.scale();
        let dips = |x: i32, y: i32| (x as f32 / scale, y as f32 / scale);
        match event {
            WindowEvent::MouseDown { button: MouseButton::Left, x, y, press } => {
                self.hover_at(Some(dips(x, y)));
                if let Some(target) = self.hover {
                    let what = self.sizes.press(target, &self.blocks, press.clicks);
                    return self.follow(what);
                }
            }
            WindowEvent::MouseMove { x, y } => self.hover_at(Some(dips(x, y))),
            WindowEvent::MouseLeave => self.hover_at(None),
            WindowEvent::Wheel { delta, .. } => {
                self.sizes.scroll(-(delta as f32 / 120.0 * NOTCH).round() as isize);
                self.refresh();
            }
            WindowEvent::Key { vk, modifiers } => return self.key(vk, modifiers),
            WindowEvent::Wake => return self.woke(),
            WindowEvent::Activated(active) => {
                if active && !self.active {
                    self.looks.refresh();
                }
                self.active = active;
                self.paint();
            }
            WindowEvent::SettingChanged => self.looks.refresh(),
            WindowEvent::Caption(button) => {
                self.caption = button;
                self.paint();
            }
            WindowEvent::DpiChanged { suggested, .. } => {
                let _ = self.window.set_rect(suggested);
                self.refresh();
            }
            WindowEvent::Resized => self.refresh(),
            WindowEvent::CloseRequested => return false,
            _ => {}
        }
        true
    }

    fn key(&mut self, key: u16, held: Modifiers) -> bool {
        // The footer says what the keyboard is on, until the pointer moves again.
        self.pointer = None;
        let what = self.sizes.key(key, held);
        self.follow(what)
    }

    fn woke(&mut self) -> bool {
        if let Some(theme) = self.themes.try_iter().last() {
            let theme = fitted(theme);
            self.window.set_dark_caption(theme.palette.scheme == Scheme::Dark);
            if theme.palette.surface != self.theme.palette.surface {
                let (w, h) = self.window.client_size();
                let fill = Fill::Solid(theme.palette.surface.with_alpha(255));
                let _ = self.layer.clear_panels();
                if let Ok(panel) = self.layer.add_panel(0.0, 0.0, w as f32, h as f32, 0.0, fill) {
                    self.panel = panel;
                }
            }
            self.theme = theme;
        }
        let news: Vec<(u64, Heard)> = self.heard.try_iter().collect();
        for (_, heard) in news.into_iter().filter(|(asked, _)| *asked == self.asked) {
            self.sizes.hear(heard);
        }
        if let Some(problem) = self.failed.1.try_iter().last() {
            self.sizes.problem = Some(problem);
        }
        self.refresh();
        let wishes: Vec<(u64, Act)> = self.wishes.try_iter().collect();
        for (wanted, act) in wishes {
            let target = match wanted {
                UP => Target::Up,
                AGAIN => Target::Again,
                SHOWS => Target::Show,
                _ => match (0..self.sizes.rows.len()).find(|row| id(&self.sizes, *row) == wanted) {
                    Some(row) => Target::Row(row),
                    None => continue,
                },
            };
            let clicks = match act {
                Act::Do => 2,
                Act::Choose | Act::Focus | Act::Show => 1,
                _ => continue,
            };
            if clicks == 1 && !matches!(target, Target::Row(_)) {
                continue;
            }
            let what = self.sizes.press(target, &self.blocks, clicks);
            self.sizes.reveal();
            if !self.follow(what) {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mochi_ui::{Font, Measure};

    struct Fixed;

    impl Measure for Fixed {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.55, font.size * 1.3)
        }
    }

    #[test]
    fn rows_are_said_with_their_size_and_place() {
        let mut sizes = super::super::sample();
        let places = Places::of(SIZE, &Theme::default(), &Fixed);
        sizes.fit(places.rows());
        sizes.key(super::super::vk::DOWN, Modifiers::default());
        let scene = scene(&sizes, &places, 1.0, true);
        let row = scene.nodes.iter().find(|node| Some(node.id) == scene.focus).unwrap();
        assert!(row.name.starts_with("Videos, 40 GB, 51% of mochi, "), "{}", row.name);
        assert_eq!((row.place, row.chosen, row.help.as_str()), (Some((1, 7)), Some(true), "folder"));
        assert!(scene.nodes.iter().skip(1).all(|node| !node.name.is_empty() && node.id != 0));
    }
}
