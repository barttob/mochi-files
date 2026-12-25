//! The window itself: turns Windows' events and the threads' news into changes of `State`, and paints. Built like
//! Mochi Tune's (reference/tools/tune/kit.rs): a solid panel, one painted surface on it, one handler that never waits.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};
use std::time::Instant;

use files_services::{Desk, News};
use mochi_core::geometry::Rect;
use mochi_glaze::{Scheme, Theme};
use mochi_look::LookWatch;
use mochi_windows::composition::{Compositor, Fill, Layer, Panel};
use mochi_windows::paint::{Painter, Surface};
use mochi_windows::window::{self, CaptionButton, Modifiers, MouseButton, Window, WindowEvent, WindowKind, WindowSpec};
use mochi_windows::{composition, locale, monitors, process};

use crate::logic::{Ask, Spot, State, Target};
use crate::view::{self, Frame, Look};

/// The window's size on its first start and the least it may have, DIPs.
const SIZE: (f32, f32) = (1080.0, 700.0);
const LEAST: (f32, f32) = (420.0, 320.0);
/// Rows a notch of the wheel moves.
const NOTCH: i32 = 3;
const EXIT_TIMER: usize = 1;
/// Scrolls while a frame is dragged past the rows in sight. It runs only then.
const ROLL_TIMER: usize = 2;
const ROLL_MS: u32 = 30;
const VK_CONTROL: u16 = 0x11;

pub struct Options {
    pub folder: PathBuf,
    /// files.toml, or None to run with the defaults.
    pub settings: Option<PathBuf>,
    /// Closes the window by itself, for measuring.
    pub exit_after_ms: Option<u32>,
}

struct Files {
    state: State,
    theme: Theme,
    look: Look,
    hover: Option<Target>,
    /// Where the pointer is, while it is over the window or drags a frame.
    pointer: Option<(i32, i32)>,
    /// `ROLL_TIMER` runs.
    rolling: bool,
    caption: Option<CaptionButton>,
    active: bool,
    /// The number of the read under way.
    asked: u64,
    /// Parts of a wheel notch not used yet: touchpads send small ones.
    wheel: i32,
    themes: Receiver<Theme>,
    looks: LookWatch,
    desk: Desk,
    panel: Panel,
    surface: Surface,
    /// Holds the panel and surface on the window.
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
    let spec = WindowSpec { title: "Mochi Files", kind: WindowKind::App, rect: centred() };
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
    let (tx, themes) = channel();
    let waker = window.waker();
    let looks = LookWatch::start(move |theme| {
        if tx.send(theme).is_ok() {
            waker.wake();
        }
    });
    let mut files = Files {
        state: State::new(options.folder),
        theme,
        look: Look::default(),
        hover: None,
        pointer: None,
        rolling: false,
        caption: None,
        active: true,
        asked: 0,
        wheel: 0,
        themes,
        looks,
        desk: Desk::new(waker, options.settings),
        panel,
        surface,
        layer,
        painter,
        _compositor: compositor,
        window,
    };
    files.ask(Some(Ask::Read));
    files.fit();
    files.paint();
    if let Some(ms) = options.exit_after_ms {
        window.set_timer(EXIT_TIMER, ms);
    }
    *slot.borrow_mut() = Some(files);
    window.activate();
    composition::wait_for_frame()?;
    println!("ready startup_ms={}", process::uptime_ms());
    window::run_message_loop();
    drop(slot.borrow_mut().take());
    Ok(())
}

/// In the middle of the screen under the pointer, no larger than its work area.
fn centred() -> Rect {
    let Some(screen) = monitors::at_cursor() else { return Rect::new(100, 100, SIZE.0 as i32, SIZE.1 as i32) };
    let (work, scale) = (screen.work, screen.scale());
    let w = ((SIZE.0 * scale).round() as i32).min(work.width);
    let h = ((SIZE.1 * scale).round() as i32).min(work.height);
    Rect::new(work.x + (work.width - w) / 2, work.y + (work.height - h) / 2, w, h)
}

impl Files {
    fn scale(&self) -> f32 {
        self.window.dpi() as f32 / 96.0
    }

    fn ask(&mut self, ask: Option<Ask>) {
        match ask {
            Some(Ask::Read) => {
                let state = &self.state;
                self.asked = self.desk.read(state.here().to_path_buf(), state.config.view.hidden, state.order);
            }
            Some(Ask::Open(path)) => self.desk.open(path),
            None => {}
        }
    }

    /// Takes news from the threads.
    fn woke(&mut self) {
        if let Some(theme) = self.themes.try_iter().last() {
            self.set_theme(theme);
        }
        let news: Vec<News> = self.desk.news().collect();
        for news in news {
            match news {
                News::Folder { asked, entries } if asked == self.asked && self.desk.is_latest(asked) => {
                    self.state.listed(entries);
                }
                News::Changes { asked, changes } if asked == self.asked && self.desk.is_latest(asked) => {
                    self.state.changed(changes);
                }
                News::Folder { .. } | News::Changes { .. } => {}
                News::Places(places) => self.state.places = places,
                News::Settings(Ok(config)) => {
                    let ask = self.state.set_config(config);
                    self.ask(ask);
                    self.fit();
                }
                News::Settings(Err(problem)) | News::Failed(problem) => self.state.notice = Some(problem),
            }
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
        self.theme = theme;
    }

    /// Tells the state how many rows fit now.
    fn fit(&mut self) {
        let height = self.window.client_size().1 as f32 / self.scale();
        self.state.fit(view::rows(height, *self.state.config.view.row_height.get_ref()));
    }

    /// A failed paint leaves the last frame; the next change tries again.
    fn paint(&mut self) {
        let _ = self.try_paint();
    }

    fn try_paint(&mut self) -> mochi_windows::Result<()> {
        let scale = self.scale();
        let (w, h) = self.window.client_size();
        let (w, h) = (w.max(1) as u32, h.max(1) as u32);
        if self.surface.size() != (w, h) {
            self.surface.resize(w, h)?;
            self.panel.set_rect(0.0, 0.0, w as f32, h as f32)?;
        }
        let frame = Frame {
            width: w as f32 / scale,
            height: h as f32 / scale,
            maximised: self.window.is_maximised(),
            active: self.active,
            hover: self.hover.clone(),
            caption: self.caption,
            now: locale::now(),
        };
        self.look = view::look(&self.state, &frame, &self.theme, self.painter.measurer());
        self.painter.draw(&self.surface, &self.look.ops, scale)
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
        let (scale, (w, h)) = (self.scale(), self.window.client_size());
        view::spot(&self.state, (w as f32 / scale, h as f32 / scale), x as f32 / scale, y as f32 / scale)
    }

    /// The pointer moved, or the rows under it, while the button is down in the list. Whether to draw again.
    fn drag(&mut self) -> bool {
        let Some(pointer) = self.pointer else { return false };
        let (at, beyond) = self.spot(pointer);
        let changed = self.state.drag(at);
        self.roll(beyond != 0.0 && self.state.frame().is_some());
        changed
    }

    fn roll(&mut self, on: bool) {
        if on && !self.rolling {
            self.window.set_timer(ROLL_TIMER, ROLL_MS);
        } else if !on && self.rolling {
            self.window.kill_timer(ROLL_TIMER);
        }
        self.rolling = on;
    }

    fn target(&self, x: i32, y: i32) -> Option<Target> {
        let scale = self.scale();
        self.look.hit(x as f32 / scale, y as f32 / scale).cloned()
    }

    /// Handles one event; false closes the window.
    fn event(&mut self, event: WindowEvent) -> bool {
        match event {
            WindowEvent::CloseRequested | WindowEvent::Timer(EXIT_TIMER) => return false,
            WindowEvent::Wake => {
                self.woke();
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
            WindowEvent::Timer(ROLL_TIMER) => {
                let Some(pointer) = self.pointer.filter(|_| self.state.is_held()) else {
                    self.roll(false);
                    return true;
                };
                let beyond = self.spot(pointer).1;
                // Faster the further away.
                let rows = 1 + (beyond.abs() / 32.0) as isize;
                self.state.scroll(if beyond < 0.0 { -rows } else { rows });
                self.drag();
            }
            WindowEvent::Click { button: MouseButton::Left, x, y } if self.state.is_held() => {
                self.pointer = Some((x, y));
                self.state.let_go();
                self.roll(false);
                self.window.release_capture();
                self.point();
            }
            WindowEvent::CaptureLost if self.state.is_held() => {
                self.state.let_go();
                self.roll(false);
                self.pointer = None;
                self.hover = None;
            }
            WindowEvent::Caption(button) => self.caption = button,
            WindowEvent::MouseDown { button: MouseButton::Left, x, y, press } => {
                let Some(target) = self.target(x, y) else { return true };
                let held = Modifiers { shift: press.shift, ctrl: window::key_down(VK_CONTROL), alt: false };
                let ask = self.state.press(&target, press.clicks, held);
                if ask.is_none() && matches!(target, Target::Row(_) | Target::Space) {
                    self.pointer = Some((x, y));
                    self.state.hold(self.spot((x, y)).0, held);
                    self.window.capture();
                }
                self.ask(ask);
            }
            WindowEvent::Wheel { delta, x, y } => {
                self.wheel += delta * NOTCH;
                let rows = self.wheel / 120;
                self.wheel %= 120;
                self.state.scroll(-rows as isize);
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
            WindowEvent::Char(ch) => self.state.type_char(ch, Instant::now()),
            WindowEvent::Activated(active) => {
                let back = active && !self.active;
                self.active = active;
                if back {
                    // Some servers do not say when something changes.
                    let ask = self.state.refresh();
                    self.ask(Some(ask));
                    self.looks.refresh();
                }
            }
            WindowEvent::SettingChanged => self.looks.refresh(),
            WindowEvent::Drives { .. } => {
                self.desk.refresh_places();
                // The folder shown may have been on it.
                let ask = self.state.refresh();
                self.ask(Some(ask));
            }
            WindowEvent::DpiChanged { suggested, .. } => {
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
