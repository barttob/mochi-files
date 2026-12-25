//! Puts the window where it stood last on the screens there are, and remembers where it stands.

use files_core::stands::{self, Screen, Stand, Stands};
use files_services::keep::Keep;
use files_windows::place;
use mochi_core::geometry::Rect;
use mochi_core::snap::Shown;
use mochi_windows::window::Window;
use mochi_windows::{monitors, placement};

/// The window's size on its first start, DIPs.
const SIZE: (f32, f32) = (1080.0, 700.0);
/// How far a window opened beside another is from where that one was, DIPs, so that both can be seen.
const BESIDE: f32 = 32.0;

pub struct Standing {
    stands: Stands,
    keep: Option<Keep<Stands>>,
    /// The screens there are.
    screens: Vec<Screen>,
    /// The screens are changing, and Windows moves windows about.
    settling: bool,
}

fn screens() -> Vec<Screen> {
    monitors::all().into_iter().map(|m| Screen { rect: m.rect, work: m.work, dpi: m.dpi }).collect()
}

impl Standing {
    pub fn new(stands: Stands, keep: Option<Keep<Stands>>) -> Self {
        Self { stands, keep, screens: screens(), settling: false }
    }

    /// Where a new window goes: where the last one was, or in the middle of the screen under the pointer. One `beside`
    /// another is a little off that and never maximised.
    pub fn first(&self, beside: bool) -> Stand {
        let pointed = monitors::at_cursor();
        let Some(mut stand) = self.stands.on(&stands::name(&self.screens)) else {
            let rect = match pointed {
                Some(screen) => centred(screen.work, screen.scale(), beside),
                None => Rect::new(100, 100, SIZE.0 as i32, SIZE.1 as i32),
            };
            return Stand { rect, maximised: false };
        };
        if beside {
            let off = (BESIDE * pointed.map_or(1.0, |screen| screen.scale())).round() as i32;
            stand.maximised = false;
            (stand.rect.x, stand.rect.y) = (stand.rect.x + off, stand.rect.y + off);
        }
        Stand { rect: stands::within_reach(stand.rect, &self.screens), ..stand }
    }

    /// Remembers where the window is now, unless it is minimised.
    pub fn note(&mut self, window: &Window) {
        if self.settling {
            return;
        }
        let Some(stand) = now(window) else { return };
        let name = stands::name(&self.screens);
        if self.stands.on(&name) != Some(stand) {
            self.stands.set(&name, stand);
        }
        if let Some(keep) = &mut self.keep {
            keep.set(Some(&self.stands));
        }
    }

    /// The screens are changing: where the window is until they have settled is not where the user put it.
    pub fn unsettle(&mut self) {
        self.settling = true;
    }

    /// They have settled. On another set of screens than before the window goes where it was on those, if it ever was.
    /// Whether it was moved.
    pub fn settle(&mut self, window: &Window) -> bool {
        self.settling = false;
        let screens = screens();
        // Scales and places, not taskbars: those come and go all the time.
        let other = stands::name(&screens) != stands::name(&self.screens);
        self.screens = screens;
        let stand = self.stands.on(&stands::name(&self.screens)).filter(|_| other);
        let (Some(stand), Some(now)) = (stand, now(window)) else { return false };
        let stand = Stand { rect: stands::within_reach(stand.rect, &self.screens), ..stand };
        if stand == now {
            return false;
        }
        let raw = window.id().raw();
        if now.maximised || stand.maximised {
            // This brings it to the front, where nobody wants a window that was behind another.
            if !window.is_active() {
                return false;
            }
            place::restore(raw);
        }
        let _ = window.set_rect(stand.rect);
        if stand.maximised {
            place::maximise(raw);
        }
        true
    }
}

/// Where the window is; None while it is minimised.
fn now(window: &Window) -> Option<Stand> {
    let (shown, normal) = placement::placement(window.id())?;
    match shown {
        Shown::Minimised => None,
        Shown::Normal => Some(Stand { rect: window.rect(), maximised: false }),
        Shown::Maximised => {
            // Windows counts from the corner of the work area of the screen it is on; `placement` takes that for the
            // main one's.
            let corner = |m: monitors::Monitor| (m.work.x - m.rect.x, m.work.y - m.rect.y);
            let main = monitors::all().into_iter().next().map_or((0, 0), corner);
            let own = monitors::of_window(window.id()).map_or(main, corner);
            let rect = Rect { x: normal.x - main.0 + own.0, y: normal.y - main.1 + own.1, ..normal };
            Some(Stand { rect, maximised: true })
        }
    }
}

/// In the middle of the work area, or a little off it. No larger than that.
fn centred(work: Rect, scale: f32, beside: bool) -> Rect {
    let w = ((SIZE.0 * scale).round() as i32).min(work.width);
    let h = ((SIZE.1 * scale).round() as i32).min(work.height);
    let off = if beside { (BESIDE * scale).round() as i32 } else { 0 };
    let middle = |room: i32, size: i32| ((room - size) / 2 + off).min(room - size);
    Rect::new(work.x + middle(work.width, w), work.y + middle(work.height, h), w, h)
}
