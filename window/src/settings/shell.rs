//! The settings window itself: lays the pages out beside the list of them, paints, scrolls, and turns Windows' events into
//! what `Settings` knows. Made after Mochi Tune's (reference/tools/tune/kit.rs).

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, channel};

use files_services::settings::{Heard, Store};
use files_windows::reader::{Act, Node as Heading, Reader, Role, Scene};
use mochi_core::command::Action;
use mochi_core::geometry::Rect;
use mochi_glaze::{Rgba, Scheme, TextSize, Theme};
use mochi_look::LookWatch;
use mochi_ui::{DrawOp, Font, Hit, HitTarget, Laid, Measure, RectF, controls, edit, glyph, layout};
use mochi_windows::composition::{self, Compositor, Fill, Layer, Panel};
use mochi_windows::paint::{Painter, Surface};
use mochi_windows::window::{
    self, CAPTION_BUTTON, CAPTION_HEIGHT, CaptionButton, Modifiers, MouseButton, Window, WindowEvent, WindowKind,
    WindowSpec,
};
use mochi_windows::{monitors, toplevel};

use super::{Do, LEAST, SIZE, Settings, TITLE};

/// Between the window's edge and what is in it, DIPs; at the top the window's buttons are.
pub(super) const PAD: f32 = 20.0;
const TOP: f32 = CAPTION_HEIGHT + 6.0;
const SIDEBAR: f32 = 160.0;
const APART: f32 = 36.0;
const FOOTER: f32 = 34.0;
/// How far a notch of the wheel goes.
const NOTCH: f32 = 72.0;

mod vk {
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const SPACE: u16 = 0x20;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const UP: u16 = 0x26;
    pub const DOWN: u16 = 0x28;
}

/// The page, which scrolls beside the list of pages.
#[derive(Clone, Copy, Default)]
pub(super) struct Scroll {
    /// The first of what is drawn and pressed on it.
    op: usize,
    hit: usize,
    top: f32,
    height: f32,
    room: f32,
}

impl Scroll {
    fn end(&self) -> f32 {
        (self.height - self.room).max(0.0)
    }

    /// Scrolls to `top`, or as far as there is something. False when that is where it was.
    fn to(&mut self, laid: &mut Laid, top: f32) -> bool {
        let top = top.clamp(0.0, self.end());
        let by = self.top - top;
        if by == 0.0 {
            return false;
        }
        self.top = top;
        let moved: Vec<DrawOp> = laid.ops.drain(self.op..).map(|op| op.offset(0.0, by)).collect();
        laid.ops.extend(moved);
        laid.hits[self.hit..].iter_mut().for_each(|hit| hit.rect.y += by);
        true
    }

    /// Brings the control `index` into sight.
    fn reveal(&mut self, laid: &mut Laid, index: usize) {
        if index >= self.hit
            && let Some(hit) = laid.hits.get(index)
        {
            let rect = hit.rect;
            let by = (rect.y - 12.0).min(0.0) + (rect.bottom() + 12.0 - self.room).max(0.0);
            self.to(laid, self.top + by);
        }
    }

    fn shows(&self, index: usize, rect: RectF) -> bool {
        index < self.hit || (rect.bottom() > 0.0 && rect.y < self.room)
    }
}

/// The list of pages and the page, in a window of `size` DIPs, from the upper left corner inside its edges.
pub(super) fn lay_out(settings: &Settings, size: (f32, f32), theme: &Theme, measure: &dyn Measure) -> (Laid, Scroll) {
    let mut laid = layout(&settings.sidebar(), SIDEBAR, theme, measure);
    let x = SIDEBAR + APART;
    let body = settings.body((size.0 - 2.0 * PAD - x).max(0.0), theme, measure);
    let room = (size.1 - TOP - FOOTER).max(0.0);
    let scroll = Scroll { op: laid.ops.len(), hit: laid.hits.len(), top: 0.0, height: body.height + PAD, room };
    laid.ops.extend(body.ops.into_iter().map(|op| op.offset(x, 0.0)));
    laid.hits.extend(body.hits.into_iter().map(|hit| Hit { rect: hit.rect.offset(x, 0.0), ..hit }));
    (laid, scroll)
}

/// Where the page shows, in a window of `size` DIPs. What scrolls has a surface of its own there, which cuts it off.
fn strip((width, height): (f32, f32)) -> RectF {
    let top = TOP - 6.0;
    RectF::new(0.0, top, width, (height - FOOTER - top).max(1.0))
}

/// The window but its buttons, and the page over it, which is only to be drawn in `strip`.
pub(super) struct Look {
    pub window: Vec<DrawOp>,
    pub page: Vec<DrawOp>,
}

impl Look {
    /// Both in one list, for a picture. What would have to be cut off is left out.
    pub fn flat(self, size: (f32, f32)) -> Vec<DrawOp> {
        let strip = strip(size);
        let whole = |op: &DrawOp| op.rect().y >= strip.y && op.rect().bottom() <= strip.bottom();
        self.window.into_iter().chain(self.page.into_iter().filter(whole)).collect()
    }
}

/// `marked` are the controls under the pointer and with the keyboard.
pub(super) fn draw(
    settings: &Settings,
    (laid, scroll): (&Laid, &Scroll),
    field: &controls::Field,
    size @ (width, height): (f32, f32),
    (hover, focus): (Option<usize>, Option<usize>),
    theme: &Theme,
    measure: &dyn Measure,
) -> Look {
    let p = theme.palette;
    let radius = (theme.radius * 0.6).round();
    let list = Laid { ops: laid.ops[..scroll.op].to_vec(), hits: laid.hits[..scroll.hit].to_vec(), ..Laid::default() };
    let page = Laid { ops: laid.ops[scroll.op..].to_vec(), hits: laid.hits[scroll.hit..].to_vec(), ..Laid::default() };
    let on_list = |mark: Option<usize>| mark.filter(|mark| *mark < scroll.hit);
    let on_page = |mark: Option<usize>| mark.and_then(|mark| mark.checked_sub(scroll.hit));
    let mut window = DrawOp::wash(RectF::new(0.0, 0.0, width, height), 0.0, theme);
    window.extend(controls::draw(&list, on_list(hover), on_list(focus), (PAD, TOP), radius, theme));
    let mut out = controls::draw(&page, on_page(hover), on_page(focus), (PAD, TOP), radius, theme);
    field.draw(&page, on_page(focus), &mut out, (PAD, TOP), theme, measure);

    let edge = PAD + SIDEBAR + APART / 2.0;
    let strip = strip(size);
    let line = |rect| DrawOp::Fill { rect, radius: 0.0, colour: p.border };
    window.push(line(RectF::new(edge, 0.0, 1.0, height)));
    window.push(line(RectF::new(edge, strip.bottom(), width - edge, 1.0)));
    let (words, wrong) = settings.footer();
    let font = Font { family: theme.font.clone(), size: theme.text_size(TextSize::Caption), bold: false };
    let rect = RectF::new(edge + APART / 2.0, strip.bottom() + 1.0, width - edge - APART / 2.0 - PAD, FOOTER - 1.0);
    let colour = if wrong { p.warning } else { p.text_muted };
    let text = shortened(words, rect.w, &font, measure);
    window.push(DrawOp::Text { rect, text, font, colour, centre: false });
    let font = Font::heading(theme, TextSize::Body);
    let rect = RectF::new(PAD, 0.0, SIDEBAR, CAPTION_HEIGHT);
    window.push(DrawOp::Text { rect, text: "Mochi Files".into(), font, colour: p.text_muted, centre: false });
    if scroll.end() > 0.0 {
        let room = strip.h - 8.0;
        let thumb = (room * scroll.room / scroll.height).max(24.0);
        let y = strip.y + 4.0 + (room - thumb) * scroll.top / scroll.end();
        let rect = RectF::new(width - 7.0, y, 3.0, thumb);
        window.push(DrawOp::Fill { rect, radius: 1.5, colour: p.text_muted });
    }
    Look { window, page: out }
}

/// `text` as far as there is room for it, with "…" behind it when that is not all.
fn shortened(mut text: String, room: f32, font: &Font, measure: &dyn Measure) -> String {
    if measure.text(&text, font).0 <= room {
        return text;
    }
    while text.pop().is_some() {
        let cut = format!("{}…", text.trim_end());
        if measure.text(&cut, font).0 <= room {
            return cut;
        }
    }
    text
}

fn buttons(width: f32, maximised: bool, hover: Option<CaptionButton>, theme: &Theme) -> Vec<DrawOp> {
    let left = width - CAPTION_BUTTON * CaptionButton::ALL.len() as f32;
    let mut ops = Vec::new();
    for (i, button) in CaptionButton::ALL.into_iter().enumerate() {
        let rect = RectF::new(left + i as f32 * CAPTION_BUTTON, 0.0, CAPTION_BUTTON, CAPTION_HEIGHT);
        let close = button == CaptionButton::Close;
        let mut colour = theme.palette.text;
        if hover == Some(button) {
            // Windows' own red.
            let back = if close { Rgba::rgb(196, 43, 28) } else { theme.palette.raised.with_alpha(28) };
            colour = if close { Rgba::rgb(255, 255, 255) } else { colour };
            ops.push(DrawOp::Fill { rect, radius: 0.0, colour: back });
        }
        let icon = match button {
            CaptionButton::Minimise => glyph::MINIMISE,
            CaptionButton::Maximise if maximised => glyph::RESTORE,
            CaptionButton::Maximise => glyph::MAXIMISE,
            CaptionButton::Close => glyph::CLOSE,
        };
        let font = Font { family: theme.icon_font.clone(), size: 10.0, bold: false };
        ops.push(DrawOp::Text { rect, text: icon.into(), font, colour, centre: true });
    }
    ops
}

/// The same for the same control, whatever its state is.
fn id(hit: &Hit) -> u64 {
    let mut hash = DefaultHasher::new();
    match &hit.target {
        HitTarget::Action(action) => format!("{action:?}").hash(&mut hash),
        HitTarget::Input { on_change, .. } => on_change.hash(&mut hash),
        _ => hit.label.hash(&mut hash),
    }
    // 0 and the first few are the window's own.
    hash.finish() | 1 << 63
}

/// The window in words, for a screen reader.
fn scene(settings: &Settings, laid: &Laid, scroll: &Scroll, focus: Option<usize>, scale: f32, active: bool) -> Scene {
    let window = Heading { id: 1, role: Role::Window, name: TITLE.into(), ..Heading::default() };
    let words = Heading { id: 2, role: Role::Text, name: settings.footer().0, ..Heading::default() };
    let mut nodes = vec![window, words];
    for (i, hit) in laid.hits.iter().enumerate() {
        let rect = hit.rect.offset(PAD, TOP);
        let rect = [rect.x, rect.y, rect.w, rect.h].map(|at| f64::from(at * scale));
        let chosen = if let HitTarget::Action(action) = &hit.target { settings.is_on(action) } else { None };
        let (role, name, text) = match &hit.target {
            HitTarget::Input { value, .. } => (Role::Field, "Find a setting".into(), Some(value.clone())),
            _ if chosen.is_some() => (Role::Item, hit.label.clone(), None),
            _ => (Role::Button, hit.label.clone(), None),
        };
        let help = chosen.map_or(String::new(), |on| if on { "on" } else { "off" }.into());
        let rect = scroll.shows(i, hit.rect).then_some(rect);
        let (id, acts) = (id(hit), text.is_none());
        nodes.push(Heading { id, role, name, help, rect, chosen, text, focusable: true, acts, ..Heading::default() });
    }
    let on = focus.and_then(|focus| laid.hits.get(focus)).map_or(1, id);
    Scene { nodes, focus: active.then_some(on) }
}

struct Open {
    settings: Settings,
    theme: Theme,
    laid: Laid,
    scroll: Scroll,
    field: controls::Field,
    focus: Option<usize>,
    hover: Option<usize>,
    caption: Option<CaptionButton>,
    /// Where the left button went down.
    held: Option<usize>,
    active: bool,
    said: String,
    store: Store,
    looks: LookWatch,
    heard: Receiver<Heard>,
    themes: Receiver<Theme>,
    wishes: Receiver<(u64, Act)>,
    reader: Reader,
    panel: Panel,
    surface: Surface,
    page: Surface,
    /// Where `page` is, pixels from the top.
    page_at: i32,
    layer: Layer,
    painter: Painter,
    /// Last, since the others draw through it.
    _compositor: Compositor,
    window: Window,
}

/// Text no larger than the list of pages has room for, and gaps wide enough for the ring of the keyboard.
fn fitted(mut theme: Theme) -> Theme {
    theme.font_size = theme.font_size.min(14.0);
    theme.gap = theme.gap.clamp(8.0, 10.0);
    theme
}

/// Shows the window for the file at `path` until it is closed, or brings the one to the front that there is.
pub fn run(path: PathBuf) -> Result<(), String> {
    show(path).map_err(|error| error.to_string())
}

fn show(path: PathBuf) -> mochi_windows::Result<()> {
    if let Some(open) = toplevel::find_by_title(TITLE) {
        toplevel::bring_to_front(open);
        return Ok(());
    }
    let compositor = Compositor::for_current_thread()?;
    let painter = Painter::new(&compositor)?;
    let slot: Rc<RefCell<Option<Open>>> = Rc::default();
    let handler = slot.clone();
    let screen = monitors::at_cursor();
    let scale = screen.as_ref().map_or(1.0, |screen| screen.scale());
    let work = screen.map_or(Rect::new(100, 100, 820, 640), |screen| screen.work);
    let (w, h) = (((SIZE.0 * scale) as i32).min(work.width), ((SIZE.1 * scale) as i32).min(work.height));
    let rect = Rect::new(work.x + (work.width - w) / 2, work.y + (work.height - h) / 2, w, h);
    let window = Window::create(&WindowSpec { title: TITLE, kind: WindowKind::App, rect }, move |window, event| {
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
    let page = painter.surface(1, 1)?;
    let waker = window.waker();
    let ((tell, heard), (look, themes), (wish, wishes)) = (channel(), channel(), channel());
    let store = Store::start(path, move |news| {
        if tell.send(news).is_ok() {
            waker.wake();
        }
    })?;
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
        settings: Settings::new(),
        theme,
        laid: Laid::default(),
        scroll: Scroll::default(),
        field: controls::Field::default(),
        focus: None,
        hover: None,
        caption: None,
        held: None,
        active: true,
        said: String::new(),
        store,
        looks,
        heard,
        themes,
        wishes,
        reader,
        panel,
        surface,
        page,
        page_at: -1,
        layer,
        painter,
        _compositor: compositor,
        window,
    };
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

    /// Lays everything out again, with the keyboard and what is in sight where they were.
    fn refresh(&mut self) {
        let (mut laid, mut scroll) = lay_out(&self.settings, self.size(), &self.theme, self.painter.measurer());
        let last = self.focus.and_then(|focus| self.laid.hits.get(focus)).map(|hit| &hit.target);
        // What gives an option its default back goes with that. Its control takes its place in the row.
        let reset = matches!(last, Some(HitTarget::Action(Action::Command(command))) if command.name == "reset");
        let beside = self.focus.filter(|focus| reset && *focus < laid.hits.len());
        self.focus = controls::remap_focus(&self.laid, &laid, self.focus).or(beside);
        scroll.to(&mut laid, self.scroll.top);
        (self.laid, self.scroll) = (laid, scroll);
        self.hover = None;
        self.paint();
    }

    fn paint(&mut self) {
        // A failed paint leaves the last frame; the next change tries again.
        let _ = self.draw();
        let scale = self.scale();
        let (words, _) = self.settings.footer();
        let say = (words != self.said).then(|| words.clone());
        self.said = words;
        let scene = scene(&self.settings, &self.laid, &self.scroll, self.focus, scale, self.active);
        self.reader.show(scene, say);
    }

    fn draw(&mut self) -> mochi_windows::Result<()> {
        let (size, scale) = (self.size(), self.scale());
        let (w, h) = self.window.client_size();
        let (w, h) = (w.max(1) as u32, h.max(1) as u32);
        let strip = strip(size);
        let (top, bottom) = ((strip.y * scale).round() as i32, (strip.bottom() * scale).round() as i32);
        if self.page_at != top {
            // A surface stays where it was put, so another scale takes a new one. The old one shows nothing.
            self.page.resize(1, 1)?;
            self.painter.draw(&self.page, &[], scale)?;
            self.page = self.painter.surface(1, 1)?;
            self.layer.add_surface(&self.page, 0.0, top as f32)?;
            self.page_at = top;
        }
        self.surface.resize(w, h)?;
        self.page.resize(w, (bottom - top).max(1) as u32)?;
        self.panel.set_rect(0.0, 0.0, w as f32, h as f32)?;
        let measure = self.painter.measurer();
        let (laid, marked) = ((&self.laid, &self.scroll), (self.hover, self.focus));
        let mut look = draw(&self.settings, laid, &self.field, size, marked, &self.theme, measure);
        look.window.extend(buttons(size.0, self.window.is_maximised(), self.caption, &self.theme));
        self.painter.draw(&self.surface, &look.window, scale)?;
        let up = -(top as f32) / scale;
        let page: Vec<DrawOp> = look.page.into_iter().map(|op| op.offset(0.0, up)).collect();
        self.painter.draw(&self.page, &page, scale)
    }

    /// What is at a place in the window, pixels.
    fn at(&self, x: i32, y: i32) -> Option<usize> {
        let (x, y) = (x as f32 / self.scale() - PAD, y as f32 / self.scale() - TOP);
        let (index, _) = self.laid.hit_at(x, y)?;
        // The page goes on below the strip at the bottom, and above the one at the top.
        (index < self.scroll.hit || (-6.0..self.scroll.room).contains(&y)).then_some(index)
    }

    /// Does what `Settings` says. False when the window is to close.
    fn follow(&mut self, what: Do) -> bool {
        match what {
            Do::Nothing => {}
            Do::Change(change) => self.store.change(change),
            Do::File => self.store.open(),
            Do::Instead(on) => self.store.instead(on),
            Do::Find => {
                self.scroll.to(&mut self.laid, 0.0);
                self.focus = controls::first_input(&self.laid);
            }
            Do::Close => return false,
        }
        true
    }

    fn act(&mut self, action: &Action) -> bool {
        let Action::Command(command) = action else { return true };
        if command.name == "page" || command.name == "find" {
            // Another page begins at its top.
            self.scroll.to(&mut self.laid, 0.0);
        }
        let what = self.settings.act(&command.name, command.arg.as_deref().unwrap_or_default());
        let stays = self.follow(what);
        self.refresh();
        stays
    }

    fn press(&mut self, index: usize) -> bool {
        let Some(hit) = self.laid.hits.get(index) else { return true };
        self.focus = Some(index);
        match hit.target.clone() {
            HitTarget::Action(action) => self.act(&action),
            _ => {
                self.paint();
                true
            }
        }
    }

    /// False when the window is to close.
    fn event(&mut self, event: WindowEvent) -> bool {
        let scale = self.scale();
        match event {
            WindowEvent::MouseDown { button: MouseButton::Left, x, y, press } => {
                let index = self.at(x, y);
                let along = x as f32 / scale - PAD;
                let measure = self.painter.measurer();
                if self.field.press(&self.laid, &mut self.focus, index, along, press, measure) {
                    self.held = None;
                    self.window.capture();
                    self.paint();
                } else {
                    self.held = index;
                }
            }
            WindowEvent::MouseMove { x, y } => {
                let along = x as f32 / scale - PAD;
                let measure = self.painter.measurer();
                if let Some(changed) = self.field.drag(&self.laid, self.focus, along, measure) {
                    if changed {
                        self.paint();
                    }
                    return true;
                }
                let hover = self.at(x, y);
                self.window.set_text_cursor(hover.is_some_and(|i| controls::is_input(&self.laid.hits[i])));
                if hover != self.hover {
                    self.hover = hover;
                    self.paint();
                }
            }
            WindowEvent::Click { button: MouseButton::Left, x, y } => {
                if self.field.release() {
                    self.window.release_capture();
                } else if let Some(index) = self.held.take().filter(|held| self.at(x, y) == Some(*held)) {
                    return self.press(index);
                }
            }
            WindowEvent::CaptureLost => _ = self.field.release(),
            WindowEvent::MouseLeave => {
                if self.hover.take().is_some() {
                    self.paint();
                }
            }
            WindowEvent::Wheel { delta, x, y } => {
                if self.scroll.to(&mut self.laid, self.scroll.top - delta as f32 / 120.0 * NOTCH) {
                    self.hover = self.at(x, y);
                    self.paint();
                }
            }
            WindowEvent::Key { vk, modifiers } => return self.key(vk, modifiers),
            WindowEvent::Char(ch) if self.settings.taking.is_none() => {
                // Letters go into the field wherever the keyboard is, as in the list of actions.
                let Some(index) = controls::character_target(&self.laid, self.focus, ch) else { return true };
                self.focus = Some(index);
                if let Some(action) = self.field.type_char(&mut self.laid, index, ch) {
                    return self.act(&action);
                }
            }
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
        let in_field = self.focus.and_then(|focus| self.laid.hits.get(focus)).is_some_and(controls::is_input);
        if self.settings.taking.is_none() && in_field && edit::key(key, held).is_some() {
            let done = self.field.key(&mut self.laid, &mut self.focus, key, held, &self.window);
            if let Some(actions) = done {
                if let Some(action) = actions.first() {
                    return self.act(action);
                }
                self.paint();
                return true;
            }
        }
        if let Some(what) = self.settings.key(key, held) {
            let stays = self.follow(what);
            self.refresh();
            return stays;
        }
        let step = match key {
            vk::TAB if held.shift => -1,
            vk::TAB | vk::DOWN => 1,
            vk::UP => -1,
            _ => 0,
        };
        match (key, self.focus) {
            _ if step != 0 => {
                self.focus = controls::step_focus(self.focus, step, self.laid.hits.len());
                if let Some(focus) = self.focus {
                    self.scroll.reveal(&mut self.laid, focus);
                }
                self.hover = None;
                self.paint();
            }
            (vk::PAGE_UP | vk::PAGE_DOWN, _) => {
                let page = (self.scroll.room - NOTCH).max(NOTCH);
                let by = if key == vk::PAGE_UP { -page } else { page };
                if self.scroll.to(&mut self.laid, self.scroll.top + by) {
                    // Enter must not press what is out of sight.
                    let shown = |i: &usize| self.scroll.shows(*i, self.laid.hits[*i].rect);
                    self.focus = self.focus.filter(shown);
                    self.paint();
                }
            }
            (vk::ENTER | vk::SPACE, Some(focus)) if !in_field => return self.press(focus),
            _ => {}
        }
        true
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
        let news: Vec<Heard> = self.heard.try_iter().collect();
        news.into_iter().for_each(|heard| self.settings.hear(heard));
        self.refresh();
        let wishes: Vec<(u64, Act)> = self.wishes.try_iter().collect();
        for (wanted, act) in wishes {
            let Some(index) = self.laid.hits.iter().position(|hit| id(hit) == wanted) else { continue };
            self.scroll.reveal(&mut self.laid, index);
            let stays = match act {
                Act::Do | Act::Choose | Act::Add | Act::Remove => self.press(index),
                Act::Type(text) => self.act(&Action::Command(mochi_core::command::Invocation::with_arg("find", text))),
                _ => {
                    if act == Act::Focus {
                        self.focus = Some(index);
                    }
                    self.paint();
                    true
                }
            };
            if !stays {
                return false;
            }
        }
        true
    }
}
