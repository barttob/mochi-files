//! A page of the settings window: options on panels, each with its name and what it does at the left and its control at the
//! right. Made after Mochi Tune's (reference/tools/tune/settings/page.rs).

use mochi_core::command::Action;
use mochi_glaze::{TextSize, Theme};
use mochi_ui::{DrawOp, Font, Laid, Measure, Node, RectF, Tone, glyph, layout};

/// Between a panel's edge and what is in it, DIPs.
const INSET: f32 = 16.0;
/// Above and below each option.
const PAD: f32 = 10.0;
/// Between what it does and its control.
const APART: f32 = 16.0;

pub(super) struct Row {
    pub title: String,
    pub help: String,
    /// What it is found by besides those, in lower case.
    pub words: String,
    /// Gives it its default back; None when it has that.
    pub reset: Option<Action>,
    pub control: Option<Node>,
}

impl Row {
    pub fn has(&self, word: &str) -> bool {
        [&self.words, &self.title.to_lowercase(), &self.help.to_lowercase()].iter().any(|text| text.contains(word))
    }
}

pub(super) struct Page<'a> {
    out: Laid,
    theme: &'a Theme,
    measure: &'a dyn Measure,
}

impl<'a> Page<'a> {
    pub fn new(width: f32, theme: &'a Theme, measure: &'a dyn Measure) -> Self {
        Self { out: Laid { width, ..Laid::default() }, theme, measure }
    }

    pub fn finish(self) -> Laid {
        self.out
    }

    fn lay(&self, node: &Node, width: f32) -> Laid {
        layout(node, width, self.theme, self.measure)
    }

    /// The page's name with a line about it, and something at the right.
    pub fn header(&mut self, title: &str, about: &str, beside: Node) {
        let width = self.out.width;
        let beside = self.lay(&beside, width);
        let title = Node::text(title).size(TextSize::Title).heading().into();
        let title = self.lay(&title, width - beside.width - APART);
        let y = ((title.height - beside.height) / 2.0).max(0.0);
        self.out.height = title.height.max(beside.height);
        place(&mut self.out, title, 0.0, 0.0);
        let x = width - beside.width;
        place(&mut self.out, beside, x, y);
        self.small(about, 0.0, width);
    }

    /// Small text over as many lines as it takes, below what is there.
    fn small(&mut self, text: &str, x: f32, width: f32) {
        let font = Font { family: self.theme.font.clone(), size: self.theme.text_size(TextSize::Caption), bold: false };
        for line in wrap(text, width, &font, self.measure) {
            let laid = self.lay(&Node::text(line).size(TextSize::Caption).tone(Tone::Muted).into(), width);
            let (y, height) = (self.out.height + 1.0, laid.height);
            place(&mut self.out, laid, x, y);
            self.out.height = y + height;
        }
    }

    pub fn line(&mut self, node: &Node) {
        let laid = self.lay(node, self.out.width);
        let y = self.out.height + 18.0;
        self.out.height = y + laid.height;
        place(&mut self.out, laid, 0.0, y);
    }

    pub fn group(&mut self, title: &str, rows: &[Row]) {
        let width = self.out.width;
        self.out.height += 16.0;
        if !title.is_empty() {
            let laid = self.lay(&Node::text(title).heading().into(), width);
            let (y, height) = (self.out.height, laid.height);
            place(&mut self.out, laid, 2.0, y);
            self.out.height = y + height + 7.0;
        }
        let p = self.theme.palette;
        let mut panel = Page::new(width, self.theme, self.measure);
        for (i, row) in rows.iter().enumerate() {
            if i > 0 {
                let rect = RectF::new(INSET, panel.out.height, width - 2.0 * INSET, 1.0);
                panel.out.ops.push(DrawOp::Fill { rect, radius: 0.0, colour: p.text_muted.with_alpha(28) });
            }
            panel.row(row);
        }
        let rect = RectF::new(0.0, self.out.height, width, panel.out.height);
        self.out.ops.push(DrawOp::Fill { rect, radius: 10.0, colour: p.raised.with_alpha(14) });
        self.out.height = rect.bottom();
        place(&mut self.out, panel.out, 0.0, rect.y);
    }

    fn row(&mut self, row: &Row) {
        let room = self.out.width - 2.0 * INSET;
        let from = self.out.height;
        let control = row.control.as_ref().map(|node| self.lay(node, room));
        let wide = control.as_ref().map_or(0.0, |control| control.width + APART);
        let reset = row.reset.as_ref().map(|reset| {
            let icon = Node::icon_sized(glyph::UNDO, TextSize::Caption, Tone::Accent);
            self.lay(&Node::button(icon, format!("{}: back to usual", row.title), reset.clone()), room)
        });
        let taken = reset.as_ref().map_or(0.0, |reset| reset.width + 6.0);
        let mut words = Page::new(room - wide, self.theme, self.measure);
        let title = words.lay(&Node::text(&row.title).into(), room - wide - taken);
        // It comes with the first change, and moves nothing.
        if let Some(reset) = reset {
            let y = (title.height - reset.height) / 2.0;
            place(&mut words.out, reset, title.width + 6.0, y);
        }
        words.out.height = title.height;
        place(&mut words.out, title, 0.0, 0.0);
        words.small(&row.help, 0.0, room - wide);
        let tall = words.out.height.max(control.as_ref().map_or(0.0, |control| control.height));
        let y = from + PAD + (tall - words.out.height) / 2.0;
        place(&mut self.out, words.out, INSET, y);
        if let Some(control) = control {
            let y = from + PAD + (tall - control.height) / 2.0;
            place(&mut self.out, control, INSET + room + APART - wide, y);
        }
        self.out.height = from + tall + 2.0 * PAD;
    }
}

fn place(out: &mut Laid, child: Laid, x: f32, y: f32) {
    out.ops.extend(child.ops.into_iter().map(|op| op.offset(x, y)));
    out.hits.extend(child.hits.into_iter().map(|mut hit| {
        hit.rect = hit.rect.offset(x, y);
        hit
    }));
}

/// `text` in lines that fit `width`, cut at spaces.
fn wrap(text: &str, width: f32, font: &Font, measure: &dyn Measure) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        if let Some(line) = lines.last_mut() {
            let longer = format!("{line} {word}");
            if measure.text(&longer, font).0 <= width {
                *line = longer;
                continue;
            }
        }
        lines.push(word.into());
    }
    lines
}
