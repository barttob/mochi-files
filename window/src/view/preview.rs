//! What is in a file, over the lists or beside them: its name and what is known of it, then the picture or the text.

use files_core::sizes;
use files_services::Seen;
use mochi_glaze::TextSize;
use mochi_ui::{DrawOp, Font, RectF, glyph};
use mochi_windows::window::CAPTION_HEIGHT;

use super::{Draw, FOOTER, INSET, PAD, PLACE, TWO, glyph_of, lists};
use crate::logic::{ASIDE_LEAST, Action, State, Target};

/// The line with the name.
const HEAD: f32 = 46.0;
const EDGE: f32 = 14.0;
/// Every Windows has it, and its letters are all as wide.
const MONO: &str = "Consolas";
/// A line of text, as a share of the letters' size.
const LINE: f32 = 1.45;
const SIGN: f32 = 56.0;

/// Beside the lists: how much of the window it takes, and from how much to how much; and how much has to be left for them.
const SHARE: f32 = 0.26;
const WIDE: (f32, f32) = (ASIDE_LEAST, 480.0);
const LEFT: f32 = 260.0;
/// The name and the lines about it when it is beside them.
const HEAD_ASIDE: f32 = 66.0;

/// How wide it can be there. It leaves room for two folders where that can be.
fn most_beside(width: f32, two: bool) -> f32 {
    let all = lists(width, 0.0).w - PAD;
    if two && all - TWO >= WIDE.0 { all - TWO } else { all - LEFT }
}

fn width_beside(state: &State, width: f32, two: bool) -> f32 {
    let usual = (width * SHARE).clamp(WIDE.0, WIDE.1);
    state.aside().map_or(usual, f32::from).min(most_beside(width, two)).max(WIDE.0).round()
}

/// Whether a window so wide has room for it beside the lists.
pub fn fits_beside(width: f32) -> bool {
    most_beside(width, false) >= WIDE.0
}

/// How wide it is beside the lists, and how wide it can be.
pub fn widths(state: &State, width: f32) -> (f32, f32) {
    let two = state.other().is_some();
    (width_beside(state, width, two), most_beside(width, two).max(WIDE.0).floor())
}

/// Where its edges are beside the lists.
pub fn edges(state: &State, size: (f32, f32)) -> (f32, f32) {
    let panel = panel(state, size);
    (panel.x, panel.right())
}

/// What it takes from the lists when it is beside them.
pub(super) fn beside(state: &State, width: f32) -> f32 {
    beside_of(state, width, state.other().is_some())
}

/// The same with two folders or with one.
pub(super) fn beside_of(state: &State, width: f32, two: bool) -> f32 {
    if state.looks_beside() && fits_beside(width) { width_beside(state, width, two) + PAD } else { 0.0 }
}

fn panel(state: &State, (width, height): (f32, f32)) -> RectF {
    let y = CAPTION_HEIGHT + 4.0;
    if state.looks_over() {
        let list = lists(width, height);
        return RectF::new(list.x, y, list.w, (height - FOOTER - y).max(0.0));
    }
    let wide = width_beside(state, width, state.other().is_some());
    RectF::new(width - PAD - wide, y, wide, (height - PAD - y).max(0.0))
}

fn head(state: &State) -> f32 {
    if state.looks_over() { HEAD } else { HEAD_ASIDE }
}

/// Where the picture or the text goes in a window of this size.
pub fn body(state: &State, size: (f32, f32)) -> RectF {
    let (panel, head) = (panel(state, size), head(state));
    let (w, h) = ((panel.w - 2.0 * EDGE).max(1.0), (panel.h - head - EDGE).max(1.0));
    RectF::new(panel.x + EDGE, panel.y + head, w, h)
}

/// How many lines of a text there is room for, when letters are so large.
pub fn lines(state: &State, size: (f32, f32), letters: f32) -> usize {
    ((body(state, size).h / (letters * LINE)) as usize).max(1)
}

impl Draw<'_> {
    pub(super) fn preview(&mut self, state: &State) {
        let Some(preview) = &state.preview else { return };
        let size = (self.frame.width, self.frame.height);
        let over = state.looks_over();
        if over && preview.front().is_none() || !over && beside(state, size.0) == 0.0 {
            return;
        }
        let p = self.theme.palette;
        let (panel, body) = (panel(state, size), body(state, size));
        self.panel(panel);
        self.look.hits.push((panel, Target::Preview));
        if !over {
            let edge = RectF::new(panel.x - PAD, panel.y, PAD + 3.0, panel.h);
            // Seen only by who is about to use it, as the edges of columns.
            if state.holds_aside() || self.hovers(&Target::PreviewEdge) {
                self.fill(RectF::new(panel.x - PAD / 2.0 - 1.0, panel.y, 2.0, panel.h), 1.0, p.accent);
            }
            self.look.hits.push((edge, Target::PreviewEdge));
        }

        let close = RectF::new(panel.right() - 7.0 - PLACE, panel.y + 7.0, PLACE, PLACE);
        let pointed = self.hovers(&Target::PreviewClose);
        self.back(close, false, false, pointed);
        self.icon(close, glyph::CLOSE, 12.0, if pointed { p.text } else { p.text_muted });
        self.look.hits.push((close, Target::PreviewClose));
        let mut head = RectF::new(panel.x + EDGE, panel.y, close.x - panel.x - EDGE - INSET, HEAD);
        let Some(front) = preview.front() else {
            let rect = RectF::new(body.x, panel.y, body.w, panel.h);
            let (text, font) = ("Nothing under the cursor".into(), self.font(TextSize::Body));
            self.look.ops.push(DrawOp::Text { rect, text, font, colour: p.text_muted, centre: true });
            return;
        };
        // Beside the lists they are under the button that closes it, in the line with the date.
        let mut turns = if over { close } else { RectF { x: panel.right() - 7.0, y: panel.y + 35.0, ..close } };
        if preview.pages() > 1 {
            for next in [true, false] {
                turns.x -= PLACE + 2.0;
                let button = turns;
                let (target, may) = (Target::PreviewPage(next), state.may_turn(next));
                let pointed = may && self.hovers(&target);
                self.back(button, false, false, pointed);
                let sign = if next { glyph::CHEVRON_RIGHT } else { glyph::CHEVRON_LEFT };
                let colour = if pointed { p.text } else { p.text_muted };
                self.icon(button, sign, 12.0, if may { colour } else { colour.with_alpha(90) });
                self.look.hits.push((button, target));
                if over {
                    head.w -= PLACE + 2.0;
                }
            }
        }
        if over {
            self.link(&mut head, "Open", &state.key_words(Action::Open), Target::PreviewOpen, 160.0);
        }
        let entry = &front.entry;
        let mut about = vec![entry.kind()];
        if !entry.folder {
            about.push(sizes::words(entry.size));
        }
        about.extend(state.preview_words());
        about.push((self.frame.date)(entry.modified));
        about.retain(|words| !words.is_empty());
        // The date has a line of its own where there is less room.
        let last = if over { None } else { about.pop() };
        let half = |y: f32, h: f32| RectF::new(head.x, panel.y + y, head.w, h);
        self.text(half(6.0, 19.0), entry.name.clone(), TextSize::Body, p.text);
        let wide = |y: f32| if over { half(y, 16.0) } else { RectF::new(body.x, panel.y + y, body.w, 16.0) };
        self.text(wide(24.0), about.join("   ·   "), TextSize::Caption, p.text_muted);
        if let Some(date) = last {
            let room = RectF { w: turns.x.min(body.right()) - body.x, ..wide(40.0) };
            self.text(room, date, TextSize::Caption, p.text_muted);
        }

        match &front.seen {
            Some(Seen::Picture { picture, size: (w, h), .. }) => {
                // One pixel of it on one of the screen, unless the window has become smaller since.
                let (w, h) = (*w as f32 / self.frame.scale, *h as f32 / self.frame.scale);
                let less = (body.w / w).min(body.h / h).min(1.0);
                let side = w.max(h) * less;
                // On whole pixels, or it would be blurred.
                let whole = |at: f32| (at * self.frame.scale).round() / self.frame.scale;
                let x = body.x + (body.w - side) / 2.0;
                // Beside the lists it is under its name: the panel is much higher than most pictures.
                let y = if over { (body.h - side) / 2.0 } else { 6.0 - (side - h * less) / 2.0 } + body.y;
                let rect = RectF::new(whole(x), whole(y), side, side);
                self.look.ops.push(DrawOp::Picture { rect, radius: 0.0, picture: picture.clone() });
            }
            Some(Seen::Text { lines, .. }) => {
                let size = self.theme.text_size(TextSize::Body) * 0.93;
                let font = Font { family: MONO.into(), size, bold: false };
                let line = size * LINE;
                let fits = self::lines(state, (self.frame.width, self.frame.height), size);
                let from = preview.first().min(lines.len().saturating_sub(fits));
                for (i, text) in lines.iter().skip(from).take(fits).enumerate() {
                    let rect = RectF::new(body.x, body.y + i as f32 * line, body.w, line);
                    let (text, font, colour) = (text.clone(), font.clone(), p.text);
                    self.look.ops.push(DrawOp::Text { rect, text, font, colour, centre: false });
                }
                if lines.len() > fits {
                    let thumb = (body.h * fits as f32 / lines.len() as f32).max(24.0);
                    let down = (body.h - thumb) * from as f32 / (lines.len() - fits) as f32;
                    let rect = RectF::new(panel.right() - 6.0, body.y + down, 3.0, thumb);
                    self.fill(rect, 1.5, p.text_muted.with_alpha(140));
                }
            }
            None => {}
            Some(Seen::Online | Seen::Nothing) => {
                let (glyph, colour) = glyph_of(entry, self.theme);
                let rect = RectF::new(body.x, body.y + (body.h - SIGN) / 2.0, body.w, SIGN);
                self.icon(rect, glyph, SIGN, colour);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{lists_of, samples};
    use files_core::arranged::Arranged;

    #[test]
    fn there_is_room_in_the_smallest_window_and_below_it() {
        let mut state = State::new("C:".into());
        state.preview = samples().into_iter().find(|(name, _)| *name == "photo").unwrap().1.preview;
        let (small, less) = (body(&state, (360.0, 240.0)), body(&state, (100.0, 60.0)));
        assert!(small.w > 200.0 && small.h > 80.0 && small.right() < 360.0 && small.bottom() < 240.0, "{small:?}");
        assert!(less.w >= 1.0 && less.h >= 1.0);
        assert!(lines(&state, (360.0, 240.0), 13.0) >= 4 && lines(&state, (100.0, 60.0), 13.0) == 1);
    }

    #[test]
    fn beside_the_lists_it_leaves_them_room_and_covers_nothing() {
        let (_, state) = samples().into_iter().find(|(name, _)| *name == "beside").unwrap();
        for width in [360.0, 559.0, 560.0, 700.0, 900.0, 1064.0, 3000.0] {
            let (size, list) = ((width, 600.0), lists_of(&state, (width, 600.0)).0);
            if fits_beside(width) {
                for wanted in [Some(10), Some(5000), None] {
                    let mut state = state.clone();
                    state.set_arranged(Arranged { preview: wanted, ..Arranged::default() });
                    let list = lists_of(&state, size).0;
                    assert!(list.w >= LEFT && panel(&state, size).w >= WIDE.0, "{width} {wanted:?}");
                }
                assert!(list.w >= LEFT && list.right() + PAD <= panel(&state, size).x, "{width}");
            } else {
                assert_eq!(list, lists(width, 600.0));
            }
        }
        assert!(!fits_beside(500.0) && !fits_beside(700.0) && fits_beside(800.0));
    }
}
