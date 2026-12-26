//! What the smaller windows, for settings and sizes, have in common: the buttons in their upper corner and how text fits.

use mochi_glaze::{Rgba, Theme};
use mochi_ui::{DrawOp, Font, Measure, RectF, glyph};
use mochi_windows::window::{CAPTION_BUTTON, CAPTION_HEIGHT, CaptionButton};

/// `text` as far as there is room for it, with "…" behind it when that is not all.
pub(crate) fn shortened(mut text: String, room: f32, font: &Font, measure: &dyn Measure) -> String {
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

pub(crate) fn buttons(width: f32, maximised: bool, hover: Option<CaptionButton>, theme: &Theme) -> Vec<DrawOp> {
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

/// Text no larger than a list at the side has room for, and gaps wide enough for the ring of the keyboard.
pub(crate) fn fitted(mut theme: Theme) -> Theme {
    theme.font_size = theme.font_size.min(14.0);
    theme.gap = theme.gap.clamp(8.0, 10.0);
    theme
}
