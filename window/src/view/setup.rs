//! What the window that installs and removes Mochi Files draws, and where its clicks go.

use std::rc::Rc;

use mochi_glaze::{Rgba, TextSize, Theme};
use mochi_ui::{DrawOp, Font, Mark, Measure, RectF, glyph};
use mochi_windows::window::{CAPTION_HEIGHT, CaptionButton};

use super::{Columns, Draw, Frame, INSET, Look, PLACE, sample_date, two_lines};
use crate::setup::{Kind, Part, Setup, Step};

/// The window's size, which is its least too, DIPs.
pub const SIZE: (f32, f32) = (480.0, 290.0);
const EDGE: f32 = 28.0;
const LINE: f32 = 22.0;
/// The most lines there is room for.
const LINES: usize = 4;

/// `size` in DIPs. Gives what is drawn and what can be pressed where.
#[allow(clippy::too_many_arguments)]
pub(crate) fn look(
    setup: &Setup,
    (width, height): (f32, f32),
    scale: f32,
    hover: Option<Part>,
    caption: Option<CaptionButton>,
    active: bool,
    theme: &Theme,
    measure: &dyn Measure,
) -> (Vec<DrawOp>, Vec<(RectF, Part)>) {
    let letters = Rc::default();
    let frame =
        Frame { width, height, scale, maximised: false, active, hover: None, caption, date: sample_date, letters };
    let ops = DrawOp::wash(RectF::new(0.0, 0.0, width, height), 0.0, theme);
    let look = Look { ops, ..Look::default() };
    let columns = Columns::default();
    let mut draw =
        Draw { frame: &frame, theme, measure, look, columns, tools: Vec::new(), two: false, there: false, near: None };
    let p = theme.palette;
    let mut hits = Vec::new();

    let side = 26.0;
    let mut y = CAPTION_HEIGHT + 14.0;
    for (mark, colour) in [(Mark::MochiGlow, p.accent), (Mark::Mochi, p.text)] {
        let rect = RectF::new(EDGE, y + 1.0, side, side);
        draw.look.ops.push(DrawOp::Mark { rect, mark, colour });
    }
    let title = RectF::new(EDGE + side + 10.0, y, width - 2.0 * EDGE - side - 10.0, 28.0);
    let font = Font::heading(theme, TextSize::Title);
    draw.look.ops.push(DrawOp::Text { rect: title, text: setup.title().into(), font, colour: p.text, centre: false });
    y += 28.0 + 14.0;

    let room = width - 2.0 * EDGE;
    let font = draw.font(TextSize::Body);
    let failed = matches!(setup.step, Step::Failed(_));
    let wide = |letter: char| frame.letters.width(letter, &font, measure);
    let mut lines: Vec<String> = Vec::new();
    for line in setup.lines() {
        let mut rest = line.as_str();
        while !rest.is_empty() {
            // The last one there is room for has all that is left, and ends in "…".
            let (first, more) = if lines.len() + 1 >= LINES { (rest, "") } else { two_lines(rest, room, wide) };
            lines.push(first.into());
            rest = more;
        }
    }
    for line in lines.into_iter().take(LINES) {
        draw.text(RectF::new(EDGE, y, room, LINE), line, TextSize::Body, if failed { p.warning } else { p.text_muted });
        y += LINE;
    }

    let mut button = |draw: &mut Draw, rect: RectF, part: Part, mark: Option<(char, Rgba)>, colour: Rgba| {
        draw.back(rect, false, setup.on == part, hover == Some(part));
        let sign = if mark.is_some() { 26.0 } else { 0.0 };
        if let Some((glyph, colour)) = mark {
            draw.icon(RectF::new(rect.x + INSET, rect.y, 18.0, rect.h), glyph, 14.0, colour);
        }
        let text = RectF::new(rect.x + INSET + sign, rect.y, rect.w - 2.0 * INSET - sign, rect.h);
        draw.text(text, setup.words(part), TextSize::Body, colour);
        hits.push((rect, part));
    };
    if setup.parts().contains(&Part::Keep) {
        let mark = if setup.keep { (glyph::CHECKED, p.accent) } else { (glyph::UNCHECKED, p.text_muted) };
        button(&mut draw, RectF::new(EDGE - INSET, y + 8.0, room + 2.0 * INSET, PLACE), Part::Keep, Some(mark), p.text);
    }
    // At the lower right, as in every question; the first of them at the left.
    let mut right = width - EDGE + INSET;
    for part in setup.parts().iter().rev().filter(|part| **part != Part::Keep) {
        let wide = measure.text(setup.words(*part), &font).0 + 2.0 + 2.0 * INSET;
        let colour = match part {
            Part::Go if setup.kind == Kind::Uninstall => p.warning,
            Part::Go | Part::Open => p.accent,
            _ => p.text,
        };
        button(&mut draw, RectF::new(right - wide, height - 20.0 - PLACE, wide, PLACE), *part, None, colour);
        right -= wide + 4.0;
    }
    draw.caption();
    (draw.look.ops, hits)
}

/// Named looks for `mochi-files render` and tests, each drawn in this theme.
pub fn samples(theme: &Theme, measure: &dyn Measure) -> Vec<(&'static str, Vec<DrawOp>)> {
    let folder = r"C:\Users\mochi\AppData\Local\Programs\MochiFiles";
    let problem = "Mochi Files is open. Close all its windows, and Windows' properties opened from it, then try again";
    let sample = |kind, step| {
        let mut setup = Setup::new(kind, folder.into());
        setup.step = step;
        setup.on =
            if setup.parts().contains(&setup.on) { setup.on } else { *setup.parts().first().unwrap_or(&setup.on) };
        look(&setup, SIZE, 1.0, None, None, true, theme, measure).0
    };
    vec![
        ("setup", sample(Kind::Install, Step::Ask)),
        ("setup-done", sample(Kind::Install, Step::Done)),
        ("setup-failed", sample(Kind::Update, Step::Failed(problem.into()))),
        ("remove", sample(Kind::Uninstall, Step::Ask)),
    ]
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

    #[test]
    fn everything_has_a_place_of_its_own() {
        let long = "x".repeat(60) + " " + &"cannot be written: access is denied ".repeat(9);
        for kind in [Kind::Install, Kind::Update, Kind::Uninstall] {
            for step in [Step::Ask, Step::Working, Step::Done, Step::Failed(long.clone())] {
                let mut setup =
                    Setup::new(kind, r"C:\Users\someone-with-a-long-name\AppData\Local\Programs\MochiFiles".into());
                setup.step = step;
                let (ops, hits) = look(&setup, SIZE, 1.0, None, None, true, &Theme::default(), &Fixed);
                assert_eq!(hits.len(), setup.parts().len());
                let texts: Vec<RectF> =
                    ops.iter().filter(|op| matches!(op, DrawOp::Text { .. })).map(DrawOp::rect).collect();
                for (i, (rect, part)) in hits.iter().enumerate() {
                    assert!(rect.x >= 0.0 && rect.right() <= SIZE.0 && rect.bottom() <= SIZE.1, "{part:?} {rect:?}");
                    let apart = |other: &RectF| {
                        rect.right() <= other.x
                            || other.right() <= rect.x
                            || rect.bottom() <= other.y
                            || other.bottom() <= rect.y
                    };
                    assert!(hits.iter().skip(i + 1).all(|(other, _)| apart(other)), "{part:?} {setup:?}");
                    let within = |text: &RectF| text.x >= rect.x && text.right() <= rect.right() && text.y == rect.y;
                    assert!(texts.iter().all(|text| within(text) || apart(text)), "{part:?} {setup:?}");
                }
            }
        }
    }
}
