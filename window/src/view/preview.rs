//! What is in a file, over the lists: its name and what is known of it, then the picture or the text.

use files_core::sizes;
use files_services::Seen;
use mochi_glaze::TextSize;
use mochi_ui::{DrawOp, Font, RectF, glyph};
use mochi_windows::window::CAPTION_HEIGHT;

use super::{Draw, FOOTER, INSET, PLACE, glyph_of, lists};
use crate::logic::{Action, State, Target};

/// The line with the name.
const HEAD: f32 = 46.0;
const EDGE: f32 = 14.0;
/// Every Windows has it, and its letters are all as wide.
const MONO: &str = "Consolas";
/// A line of text, as a share of the letters' size.
const LINE: f32 = 1.45;
const SIGN: f32 = 56.0;

fn panel(width: f32, height: f32) -> RectF {
    let list = lists(width, height);
    let y = CAPTION_HEIGHT + 4.0;
    RectF::new(list.x, y, list.w, (height - FOOTER - y).max(0.0))
}

/// Where the picture or the text goes in a window of this size.
pub fn body((width, height): (f32, f32)) -> RectF {
    let panel = panel(width, height);
    let (w, h) = ((panel.w - 2.0 * EDGE).max(1.0), (panel.h - HEAD - EDGE).max(1.0));
    RectF::new(panel.x + EDGE, panel.y + HEAD, w, h)
}

/// How many lines of a text there is room for, when letters are so large.
pub fn lines(size: (f32, f32), letters: f32) -> usize {
    ((body(size).h / (letters * LINE)) as usize).max(1)
}

impl Draw<'_> {
    pub(super) fn preview(&mut self, state: &State) {
        let Some(preview) = &state.preview else { return };
        let Some(front) = preview.front() else { return };
        let p = self.theme.palette;
        let size = (self.frame.width, self.frame.height);
        let (panel, body) = (panel(size.0, size.1), body(size));
        self.panel(panel);
        self.look.hits.push((panel, Target::Preview));

        let close = RectF::new(panel.right() - 7.0 - PLACE, panel.y + 7.0, PLACE, PLACE);
        let pointed = self.hovers(&Target::PreviewClose);
        self.back(close, false, false, pointed);
        self.icon(close, glyph::CLOSE, 12.0, if pointed { p.text } else { p.text_muted });
        self.look.hits.push((close, Target::PreviewClose));
        let mut head = RectF::new(panel.x + EDGE, panel.y, close.x - panel.x - EDGE - INSET, HEAD);
        self.link(&mut head, "Open", &state.key_words(Action::Open), Target::PreviewOpen, 160.0);
        let entry = &front.entry;
        let mut about = vec![entry.kind()];
        if !entry.folder {
            about.push(sizes::words(entry.size));
        }
        about.extend(state.preview_words());
        about.push((self.frame.date)(entry.modified));
        about.retain(|words| !words.is_empty());
        let half = |y: f32, h: f32| RectF::new(head.x, panel.y + y, head.w, h);
        self.text(half(6.0, 19.0), entry.name.clone(), TextSize::Body, p.text);
        self.text(half(24.0, 16.0), about.join("   ·   "), TextSize::Caption, p.text_muted);

        match &front.seen {
            Some(Seen::Picture { picture, size: (w, h), .. }) => {
                // One pixel of it on one of the screen, unless the window has become smaller since.
                let (w, h) = (*w as f32 / self.frame.scale, *h as f32 / self.frame.scale);
                let less = (body.w / w).min(body.h / h).min(1.0);
                let side = w.max(h) * less;
                // On whole pixels, or it would be blurred.
                let whole = |at: f32| (at * self.frame.scale).round() / self.frame.scale;
                let (x, y) = (body.x + (body.w - side) / 2.0, body.y + (body.h - side) / 2.0);
                let rect = RectF::new(whole(x), whole(y), side, side);
                self.look.ops.push(DrawOp::Picture { rect, radius: 0.0, picture: picture.clone() });
            }
            Some(Seen::Text { lines, .. }) => {
                let size = self.theme.text_size(TextSize::Body) * 0.93;
                let font = Font { family: MONO.into(), size, bold: false };
                let line = size * LINE;
                let fits = self::lines((self.frame.width, self.frame.height), size);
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

    #[test]
    fn there_is_room_in_the_smallest_window_and_below_it() {
        let (small, less) = (body((360.0, 240.0)), body((100.0, 60.0)));
        assert!(small.w > 200.0 && small.h > 80.0 && small.right() < 360.0 && small.bottom() < 240.0, "{small:?}");
        assert!(less.w >= 1.0 && less.h >= 1.0);
        assert!(lines((360.0, 240.0), 13.0) >= 4 && lines((100.0, 60.0), 13.0) == 1);
    }
}
