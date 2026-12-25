//! What the window draws and where its clicks go, in DIPs from its top left. Pure, so that `mochi-files render` and
//! tests see what the window shows.

use files_core::entry::{Column, Entry};
use files_core::history::Step;
use files_core::sizes;
use files_services::Place;
use mochi_core::time::LocalTime;
use mochi_glaze::{Rgba, TextSize, Theme};
use mochi_ui::{DrawOp, Font, Mark, Measure, RectF, glyph};
use mochi_windows::window::{CAPTION_BUTTON, CAPTION_HEIGHT, CaptionButton};

use crate::logic::{Area, State, Target};

const SIDEBAR: f32 = 204.0;
/// Narrower windows leave the sidebar out.
const SIDEBAR_FROM: f32 = 560.0;
const PAD: f32 = 12.0;
/// Inside a row, before its icon and after its last word.
const INSET: f32 = 10.0;
/// The line with the steps and the path.
const BAR: f32 = 44.0;
const HEAD: f32 = 30.0;
const FOOTER: f32 = 34.0;
const PLACE: f32 = 32.0;
const STEP: f32 = 32.0;
const ICON: f32 = 18.0;
/// Each column after the name, how wide it is, and how wide the list must be to have it.
const COLUMNS: [(Column, f32, f32); 3] =
    [(Column::Modified, 136.0, 420.0), (Column::Kind, 110.0, 620.0), (Column::Size, 84.0, 320.0)];
/// Windows' own colour for a Close button under the pointer.
const CLOSE_HOVER: Rgba = Rgba::rgb(196, 43, 28);

/// The window apart from its state.
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    pub maximised: bool,
    /// Whether it is the window in front.
    pub active: bool,
    pub hover: Option<Target>,
    pub caption: Option<CaptionButton>,
    /// Now, for its offset from UTC.
    pub now: LocalTime,
}

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub ops: Vec<DrawOp>,
    pub hits: Vec<(RectF, Target)>,
}

impl Look {
    pub fn hit(&self, x: f32, y: f32) -> Option<&Target> {
        self.hits.iter().rev().find(|(rect, _)| rect.contains(x, y)).map(|(_, target)| target)
    }
}

/// Where the rows go in a window of this size.
fn list(width: f32, height: f32) -> RectF {
    let x = if width >= SIDEBAR_FROM { SIDEBAR } else { 0.0 } + PAD;
    let y = CAPTION_HEIGHT + BAR + HEAD;
    RectF::new(x, y, (width - x - PAD).max(0.0), (height - y - FOOTER).max(0.0))
}

/// How many whole rows of `row` DIPs a window `height` DIPs tall shows.
pub fn rows(height: f32, row: f32) -> usize {
    (list(0.0, height).h / row) as usize
}

pub fn look(state: &State, frame: &Frame, theme: &Theme, measure: &dyn Measure) -> Look {
    let bounds = RectF::new(0.0, 0.0, frame.width, frame.height);
    let mut draw = Draw { frame, theme, measure, look: Look { ops: DrawOp::wash(bounds, 0.0, theme), hits: vec![] } };
    if frame.width >= SIDEBAR_FROM {
        draw.sidebar(state);
    }
    let list = list(frame.width, frame.height);
    draw.bar(state, RectF::new(list.x, CAPTION_HEIGHT, list.w, BAR));
    draw.head(state, RectF::new(list.x, list.y - HEAD, list.w, HEAD));
    draw.list(state, list);
    draw.footer(state, RectF::new(list.x, frame.height - FOOTER, list.w, FOOTER));
    draw.caption();
    draw.look
}

struct Draw<'a> {
    frame: &'a Frame,
    theme: &'a Theme,
    measure: &'a dyn Measure,
    look: Look,
}

impl Draw<'_> {
    fn font(&self, size: TextSize) -> Font {
        Font { family: self.theme.font.clone(), size: self.theme.text_size(size), bold: false }
    }

    fn fill(&mut self, rect: RectF, radius: f32, colour: Rgba) {
        self.look.ops.push(DrawOp::Fill { rect, radius, colour });
    }

    fn text(&mut self, rect: RectF, text: impl Into<String>, size: TextSize, colour: Rgba) {
        let font = self.font(size);
        self.look.ops.push(DrawOp::Text { rect, text: text.into(), font, colour, centre: false });
    }

    fn icon(&mut self, rect: RectF, glyph: char, size: f32, colour: Rgba) {
        let font = Font { family: self.theme.icon_font.clone(), size, bold: false };
        self.look.ops.push(DrawOp::Text { rect, text: glyph.into(), font, colour, centre: true });
    }

    fn hovers(&self, target: &Target) -> bool {
        self.frame.hover.as_ref() == Some(target)
    }

    /// The background of a row, as in Pop and Flip: tinted with a mark at its left when chosen, ringed when the
    /// keyboard is on it.
    fn back(&mut self, rect: RectF, chosen: bool, keyboard: bool, pointed: bool) {
        let p = &self.theme.palette;
        let radius = (self.theme.radius * 0.6).round().min(rect.h / 2.0);
        let rect = rect.inset(1.0);
        if chosen {
            self.fill(rect, radius, p.accent.with_alpha(34));
            self.fill(RectF::new(rect.x, rect.y + rect.h / 4.0, 3.0, rect.h / 2.0), 1.5, p.accent);
        } else if pointed {
            self.fill(rect, radius, p.raised.with_alpha(16));
        }
        if keyboard && self.frame.active {
            let ring = rect.inset(1.0);
            self.look.ops.push(DrawOp::Stroke { rect: ring, radius, colour: p.focus, width: 2.0 });
        }
    }

    fn sidebar(&mut self, state: &State) {
        let p = self.theme.palette;
        self.fill(RectF::new(0.0, 0.0, SIDEBAR, self.frame.height), 0.0, p.raised.with_alpha(10));
        self.fill(RectF::new(SIDEBAR, 0.0, 1.0, self.frame.height), 0.0, p.border);
        let side = 20.0;
        for (mark, colour) in [(Mark::MochiGlow, p.accent), (Mark::Mochi, p.text)] {
            let rect = RectF::new(PAD + INSET, (CAPTION_HEIGHT - side) / 2.0 + 4.0, side, side);
            self.look.ops.push(DrawOp::Mark { rect, mark, colour });
        }
        let title = RectF::new(PAD + INSET + side + 8.0, 4.0, SIDEBAR - 70.0, CAPTION_HEIGHT);
        let font = Font::heading(self.theme, TextSize::Subtitle);
        self.look.ops.push(DrawOp::Text { rect: title, text: "Files".into(), font, colour: p.text, centre: false });

        let mut y = CAPTION_HEIGHT + 14.0;
        let here = state.at_place();
        for (i, place) in state.places.iter().enumerate() {
            if place.drive && i > 0 && !state.places[i - 1].drive {
                y += 12.0;
            }
            let rect = RectF::new(PAD, y, SIDEBAR - 2.0 * PAD, PLACE);
            if rect.bottom() > self.frame.height {
                break;
            }
            let target = Target::Place(i);
            let (chosen, pointed) = (here == Some(i), self.hovers(&target));
            self.back(rect, chosen, state.area == Area::Places && state.place == i, pointed);
            let colour = if chosen { p.accent } else { p.text_muted };
            self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), place_glyph(place), 15.0, colour);
            let x = rect.x + INSET + ICON + 10.0;
            let room = RectF::new(x, rect.y, rect.right() - INSET - x, rect.h);
            self.text(room, place.name.clone(), TextSize::Body, p.text);
            self.look.hits.push((rect, target));
            y += PLACE;
        }
    }

    /// Back, forward and up, then the path. When it is too long its first folders go, never the one shown.
    fn bar(&mut self, state: &State, rect: RectF) {
        let p = self.theme.palette;
        let mut x = rect.x;
        let steps =
            [(Step::Back, glyph::CHEVRON_LEFT), (Step::Forward, glyph::CHEVRON_RIGHT), (Step::Up, glyph::ARROW_UP)];
        for (step, icon) in steps {
            let button = RectF::new(x, rect.y + (rect.h - STEP) / 2.0, STEP, STEP);
            let (can, target) = (state.can_go(step), Target::Step(step));
            if can {
                let pointed = self.hovers(&target);
                self.back(button, false, false, pointed);
                self.look.hits.push((button, target));
            }
            let colour = if can { p.text } else { p.text_muted.with_alpha(90) };
            self.icon(button, icon, 13.0, colour);
            x += STEP;
        }
        x += 8.0;
        const ARROW: f32 = 16.0;
        let font = self.font(TextSize::Body);
        let crumbs = state.crumbs();
        let wide: Vec<f32> = crumbs.iter().map(|(name, _)| self.measure.text(name, &font).0 + 12.0).collect();
        let mut first = 0;
        while first + 1 < wide.len() && wide[first..].iter().map(|w| w + ARROW).sum::<f32>() > rect.right() - x {
            first += 1;
        }
        let last = crumbs.len() - 1;
        for (i, (name, path)) in crumbs.into_iter().enumerate().skip(first) {
            let button = RectF::new(x, rect.y + 8.0, wide[i].min(rect.right() - x), rect.h - 16.0);
            let target = Target::Crumb(path);
            if i < last {
                let pointed = self.hovers(&target);
                self.back(button, false, false, pointed);
                self.look.hits.push((button, target));
            }
            let colour = if i == last { p.text } else { p.text_muted };
            self.text(RectF::new(x + 6.0, button.y, button.w - 6.0, button.h), name, TextSize::Body, colour);
            x += button.w;
            if i < last {
                self.icon(RectF::new(x, rect.y, ARROW, rect.h), glyph::CHEVRON_RIGHT, 8.0, p.text_muted);
                x += ARROW;
            }
        }
    }

    /// The columns there is room for and where each goes in a line that starts at `list.x`, the name's first.
    fn columns(list: RectF) -> Vec<(Column, f32, f32)> {
        let shown = COLUMNS.into_iter().filter(|(_, _, from)| list.w >= *from);
        let mut right = list.right() - INSET;
        let mut out: Vec<_> = Vec::with_capacity(4);
        for (column, width, _) in shown.rev() {
            right -= width;
            out.push((column, right, width));
        }
        let x = list.x + INSET + ICON + 10.0;
        out.push((Column::Name, x, (right - 12.0 - x).max(0.0)));
        out.reverse();
        out
    }

    fn head(&mut self, state: &State, rect: RectF) {
        let p = self.theme.palette;
        for (column, x, width) in Self::columns(rect) {
            let target = Target::Column(column);
            let used = state.order.column == column;
            let colour = if used || self.hovers(&target) { p.text } else { p.text_muted };
            self.text(RectF::new(x, rect.y, width, rect.h), column.title(), TextSize::Caption, colour);
            if used {
                let after = self.measure.text(column.title(), &self.font(TextSize::Caption)).0 + 4.0;
                let arrow = if state.order.descending { glyph::ARROW_DOWN } else { glyph::ARROW_UP };
                self.icon(RectF::new(x + after, rect.y, 12.0, rect.h), arrow, 9.0, p.accent);
            }
            self.look.hits.push((RectF::new(x, rect.y, width, rect.h), target));
        }
        self.fill(RectF::new(rect.x, rect.bottom() - 1.0, rect.w, 1.0), 0.0, p.border);
    }

    fn list(&mut self, state: &State, list: RectF) {
        let p = self.theme.palette;
        if let Some(words) = empty(state) {
            let middle = RectF::new(list.x, list.y + list.h * 0.36, list.w, 40.0);
            let glyph = if state.problem.is_some() { glyph::WARNING } else { glyph::FOLDER };
            self.icon(middle, glyph, 30.0, p.text_muted);
            let line = RectF::new(list.x, middle.bottom() + 6.0, list.w, 24.0);
            let font = self.font(TextSize::Body);
            self.look.ops.push(DrawOp::Text {
                rect: line,
                text: words.into(),
                font,
                colour: p.text_muted,
                centre: true,
            });
            return;
        }
        let height = *state.config.view.row_height.get_ref();
        let columns = Self::columns(list);
        // Only what is in sight is ever drawn, however many entries there are.
        for (i, entry) in state.entries.iter().enumerate().skip(state.top).take(state.visible) {
            let rect = RectF::new(list.x, list.y + (i - state.top) as f32 * height, list.w, height);
            let target = Target::Row(i);
            let chosen = state.cursor == Some(i);
            let pointed = self.hovers(&target);
            // No ring, as in Pop: the tint says where the keyboard is unless a place has the ring.
            self.back(rect, chosen, false, pointed);
            let (icon, mut tint) = glyph_of(entry, self.theme);
            if entry.hidden {
                tint = tint.with_alpha(120);
            }
            self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), icon, 16.0, tint);
            for &(column, x, width) in &columns {
                let text = match column {
                    Column::Name => entry.name.clone(),
                    Column::Modified => self.frame.now.local_of_utc(entry.modified).to_iso().replace('T', " "),
                    Column::Kind => entry.kind(),
                    Column::Size if entry.folder => continue,
                    Column::Size => sizes::words(entry.size),
                };
                let name = column == Column::Name && !entry.hidden;
                let (size, colour) =
                    if column == Column::Name { (TextSize::Body, p.text) } else { (TextSize::Caption, p.text_muted) };
                let colour = if name || column != Column::Name { colour } else { p.text_muted };
                self.text(RectF::new(x, rect.y, width - 6.0, rect.h), text, size, colour);
            }
            self.look.hits.push((rect, target));
        }
        if state.entries.len() > state.visible {
            let share = state.visible as f32 / state.entries.len() as f32;
            let thumb = (list.h * share).max(24.0);
            let left = (state.entries.len() - state.visible) as f32;
            let y = list.y + (list.h - thumb) * state.top as f32 / left;
            self.fill(RectF::new(self.frame.width - 7.0, y, 3.0, thumb), 1.5, p.text_muted.with_alpha(140));
        }
    }

    fn footer(&mut self, state: &State, rect: RectF) {
        let p = self.theme.palette;
        let (text, colour) = match &state.notice {
            Some(notice) => (notice.clone(), p.warning),
            None => (summary(state), p.text_muted),
        };
        self.text(RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, rect.h), text, TextSize::Caption, colour);
    }

    /// The window's own buttons, as Mochi Tune draws them (reference/tools/tune/kit.rs).
    fn caption(&mut self) {
        let p = self.theme.palette;
        let left = self.frame.width - CAPTION_BUTTON * CaptionButton::ALL.len() as f32;
        for (i, button) in CaptionButton::ALL.into_iter().enumerate() {
            let rect = RectF::new(left + i as f32 * CAPTION_BUTTON, 0.0, CAPTION_BUTTON, CAPTION_HEIGHT);
            let mut colour = p.text;
            if self.frame.caption == Some(button) {
                let close = button == CaptionButton::Close;
                if close {
                    colour = Rgba::rgb(255, 255, 255);
                }
                self.fill(rect, 0.0, if close { CLOSE_HOVER } else { p.raised.with_alpha(28) });
            }
            let glyph = match button {
                CaptionButton::Minimise => glyph::MINIMISE,
                CaptionButton::Maximise if self.frame.maximised => glyph::RESTORE,
                CaptionButton::Maximise => glyph::MAXIMISE,
                CaptionButton::Close => glyph::CLOSE,
            };
            self.icon(rect, glyph, 10.0, colour);
        }
    }
}

/// What stands in place of the rows, when there are none.
fn empty(state: &State) -> Option<&str> {
    match &state.problem {
        Some(problem) => Some(problem),
        None if state.entries.is_empty() && !state.reading => Some("Nothing in here"),
        None => None,
    }
}

fn summary(state: &State) -> String {
    if state.reading && state.entries.is_empty() {
        return "Reading…".into();
    }
    let count = match state.entries.len() {
        1 => "1 item".to_string(),
        count => format!("{count} items"),
    };
    match state.cursor.and_then(|i| state.entries.get(i)) {
        Some(entry) if !entry.folder => format!("{count}   ·   {}, {}", entry.name, sizes::words(entry.size)),
        Some(entry) => format!("{count}   ·   {}", entry.name),
        None => count,
    }
}

fn place_glyph(place: &Place) -> char {
    match place.name.as_str() {
        _ if place.drive => glyph::DRIVE,
        "Home" => glyph::HOME,
        "Desktop" => glyph::SCREEN,
        "Downloads" => glyph::DOWNLOAD,
        "Pictures" => glyph::PICTURE,
        "Music" => glyph::MUSIC,
        "Videos" => glyph::VIDEO,
        _ => glyph::FOLDER,
    }
}

fn glyph_of(entry: &Entry, theme: &Theme) -> (char, Rgba) {
    if entry.folder {
        return (glyph::FOLDER, theme.palette.accent);
    }
    let glyph = match entry.extension() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "ico" | "heic" | "avif" => glyph::PICTURE,
        "mp3" | "flac" | "wav" | "ogg" | "m4a" | "opus" => glyph::MUSIC,
        "mp4" | "mkv" | "webm" | "mov" | "avi" => glyph::VIDEO,
        "exe" | "msi" => glyph::APP,
        "ps1" | "cmd" | "bat" | "sh" => glyph::TERMINAL,
        "lnk" | "url" => glyph::LINK,
        _ => glyph::FILE,
    };
    (glyph, theme.palette.text_muted)
}

/// Named looks for `mochi-files render` and tests.
pub fn samples() -> Vec<(&'static str, State)> {
    let mut list = State::new(r"C:\Users\mochi\Pictures\Kyoto".into());
    let folders = [("", "Home"), (r"\Desktop", "Desktop"), (r"\Documents", "Documents"), (r"\Downloads", "Downloads")];
    let place = |path: String, name: &str, drive| Place { name: name.into(), path: path.into(), drive };
    list.places = folders.map(|(path, name)| place(format!(r"C:\Users\mochi{path}"), name, false)).into();
    list.places.push(place(r"C:\Users\mochi\Pictures\Kyoto".into(), "Pictures", false));
    list.places.push(place(r"C:\".into(), "Windows (C:)", true));
    list.places.push(place(r"D:\".into(), "Work (D:)", true));
    let day = 86_400i64;
    let file = |name: &str, size, days| Entry::new(name.into(), false, size, 1_798_200_000 - days * day, false);
    let mut entries = vec![
        Entry::new("Temples and gardens".into(), true, 0, 1_798_190_000, false),
        Entry::new("Food".into(), true, 0, 1_797_900_000, false),
        file("Fushimi Inari at dawn, before anyone else was there.jpg", 6_412_331, 3),
        file("train.mp4", 734_003_200, 3),
        file("tickets.pdf", 188_416, 21),
        file("packing list.txt", 912, 30),
        Entry::new(".thumbs".into(), false, 40_960, 1_797_000_000, true),
    ];
    entries.extend((1..=30).map(|i| file(&format!("kyoto {i}.jpg"), 3_000_000 + i * 91_337, 4)));
    files_core::entry::sort(&mut entries, list.order);
    let mut empty = list.clone();
    empty.listed(Ok(Vec::new()));
    let mut gone = list.clone();
    gone.listed(Err("This folder is gone".into()));
    gone.notice = Some(r"Cannot open C:\Users\mochi\old.txt: The system cannot find the file specified.".into());
    list.listed(Ok(entries));
    list.cursor = Some(2);
    vec![("list", list), ("empty", empty), ("gone", gone)]
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed;

    impl Measure for Fixed {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.5, font.size * 1.3)
        }
    }

    fn frame(width: f32, height: f32) -> Frame {
        let now = LocalTime::from_epoch_seconds(1_798_200_000);
        Frame { width, height, maximised: false, active: true, hover: None, caption: None, now }
    }

    #[test]
    fn everything_that_takes_clicks_is_in_the_window_and_clear_of_its_buttons() {
        for (width, height) in [(360.0, 240.0), (560.0, 400.0), (1100.0, 700.0), (3000.0, 1600.0)] {
            for (name, mut state) in samples() {
                state.fit(rows(height, 32.0));
                for (rect, target) in look(&state, &frame(width, height), &Theme::default(), &Fixed).hits {
                    let inside = rect.x >= 0.0 && rect.right() <= width && rect.bottom() <= height && rect.w > 0.0;
                    assert!(inside && rect.y >= CAPTION_HEIGHT, "{name} at {width}: {target:?} {rect:?}");
                }
            }
        }
    }

    #[test]
    fn only_rows_in_sight_are_drawn() {
        let (_, mut state) = samples().remove(0);
        let many = (0..100_000).map(|i| Entry::new(format!("{i}"), false, 1, 0, false)).collect();
        state.listed(Ok(many));
        state.fit(10);
        state.scroll(50_000);
        let look = look(&state, &frame(900.0, 600.0), &Theme::default(), &Fixed);
        let rows = look.hits.iter().filter(|(_, target)| matches!(target, Target::Row(_)));
        assert_eq!(rows.count(), 10);
        assert!(look.ops.len() < 200);
    }

    #[test]
    fn a_long_path_keeps_its_end() {
        let state = State::new(r"C:\one folder\another folder\a third folder\and here".into());
        let look = look(&state, &frame(400.0, 400.0), &Theme::default(), &Fixed);
        let shown = |wanted: &str| look.ops.iter().any(|op| matches!(op, DrawOp::Text { text, .. } if text == wanted));
        assert!(shown("and here") && !shown("C:"));
    }
}
