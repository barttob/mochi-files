//! The window that shows how much room everything in a folder takes, as a list and as a picture. What it shows and what keys and
//! clicks mean, without Windows; `map` makes the picture, `shell` holds the window. Nothing is changed from here.

mod map;
mod shell;

use std::path::PathBuf;

use files_core::sizes::words;
use files_core::weights::{Had, Tree, What};
use files_services::sizes::Heard;
use mochi_glaze::{Rgba, TextSize, Theme};
use mochi_ui::edit::Modifiers;
use mochi_ui::{DrawOp, Font, Measure, RectF, glyph};

use crate::chrome::shortened;
use map::{Block, HEAD};

pub use shell::run;

/// The window's size and the least it may have, DIPs.
pub const SIZE: (f32, f32) = (980.0, 640.0);
const LEAST: (f32, f32) = (620.0, 400.0);

const PAD: f32 = 16.0;
const CAPTION: f32 = mochi_windows::window::CAPTION_HEIGHT;
const BUTTON: f32 = 32.0;
const TOP: f32 = CAPTION + BUTTON + 12.0;
const FOOTER: f32 = 34.0;
const LIST: f32 = 290.0;
const APART: f32 = 14.0;
const ROW: f32 = 32.0;

mod vk {
    pub const BACKSPACE: u16 = 0x08;
    pub const TAB: u16 = 0x09;
    pub const ENTER: u16 = 0x0D;
    pub const ESCAPE: u16 = 0x1B;
    pub const PAGE_UP: u16 = 0x21;
    pub const PAGE_DOWN: u16 = 0x22;
    pub const END: u16 = 0x23;
    pub const HOME: u16 = 0x24;
    pub const LEFT: u16 = 0x25;
    pub const UP: u16 = 0x26;
    pub const RIGHT: u16 = 0x27;
    pub const DOWN: u16 = 0x28;
    pub const F5: u16 = 0x74;
}

/// What is to be done outside.
#[derive(Clone, Debug, PartialEq)]
enum Do {
    Nothing,
    /// Look through it all again.
    Again,
    /// Show this in the window with folders.
    Show(PathBuf),
    Close,
}

/// What can be pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Up,
    Again,
    Show,
    Row(usize),
    /// In the picture.
    Block(usize),
}

struct Sizes {
    root: PathBuf,
    tree: Tree,
    /// The folder shown.
    here: u32,
    /// What is in it, the largest first.
    rows: Vec<(What, u64)>,
    /// What is chosen in it.
    on: Option<What>,
    /// The first row in sight, and how many there is room for.
    top: usize,
    room: usize,
    done: bool,
    problem: Option<String>,
}

/// `1234567` as `1,234,567`.
fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn files(count: u64) -> String {
    if count == 1 { "1 file".into() } else { format!("{} files", grouped(count)) }
}

/// How much `part` is of `all`.
fn share(part: u64, all: u64) -> String {
    let percent = part as f64 * 100.0 / all.max(1) as f64;
    if percent < 1.0 { "less than 1%".into() } else { format!("{percent:.0}%") }
}

impl Sizes {
    fn new(root: PathBuf) -> Self {
        let (tree, rows) = (Tree::default(), Vec::new());
        Self { root, tree, here: 0, rows, on: None, top: 0, room: 1, done: false, problem: None }
    }

    fn hear(&mut self, heard: Heard) {
        match heard {
            Heard::Found(all) => {
                all.into_iter().for_each(|had: Had| self.tree.add(had));
                self.rows = self.tree.items(self.here);
            }
            Heard::Done => self.done = true,
        }
    }

    /// Begins from nothing, as another look through it does.
    fn begin_again(&mut self) {
        *self = Self { room: self.room, ..Self::new(std::mem::take(&mut self.root)) };
    }

    fn path(&self) -> PathBuf {
        if self.here == 0 { self.root.clone() } else { self.root.join(self.tree.way(self.here)) }
    }

    fn title(&self) -> String {
        let path = self.path();
        path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into()
    }

    /// Shows what is in `folder`, with `on` chosen.
    fn go(&mut self, folder: u32, on: Option<What>) {
        (self.here, self.top, self.problem) = (folder, 0, None);
        self.rows = self.tree.items(folder);
        self.on = on.or(self.rows.first().map(|(what, _)| *what));
        self.reveal();
    }

    fn up(&mut self) {
        if let Some(up) = self.tree.up(self.here) {
            self.go(up, Some(What::Folder(self.here)));
        }
    }

    fn row(&self) -> Option<usize> {
        self.rows.iter().position(|(what, _)| Some(*what) == self.on)
    }

    fn reveal(&mut self) {
        if let Some(row) = self.row() {
            self.top = self.top.clamp((row + 1).saturating_sub(self.room), row);
        }
    }

    fn scroll(&mut self, by: isize) {
        self.top = self.top.saturating_add_signed(by).min(self.rows.len().saturating_sub(self.room));
    }

    /// There is room for so many rows.
    fn fit(&mut self, room: usize) {
        self.room = room.max(1);
        self.scroll(0);
    }

    fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1);
        let to = self.row().map_or(0, |row| row.saturating_add_signed(by).min(last));
        self.on = self.rows.get(to).map(|(what, _)| *what);
        self.reveal();
    }

    /// What is chosen, or else the folder, in the window with folders.
    fn show(&self) -> Do {
        let on = self.on.and_then(|on| self.tree.way_to(self.here, on));
        Do::Show(on.map_or_else(|| self.path(), |way| self.root.join(way)))
    }

    fn open(&mut self) -> Do {
        match self.on {
            Some(What::Folder(folder)) => self.go(folder, None),
            Some(What::File(_)) => return self.show(),
            Some(What::Others) | None => {}
        }
        Do::Nothing
    }

    fn key(&mut self, key: u16, held: Modifiers) -> Do {
        self.problem = None;
        let page = self.room.saturating_sub(1).max(1) as isize;
        match key {
            vk::ENTER if held.ctrl => return self.show(),
            vk::UP if held.alt => self.up(),
            _ if held.ctrl || held.alt => {}
            vk::ESCAPE => return Do::Close,
            vk::F5 => return Do::Again,
            vk::ENTER => return self.open(),
            vk::RIGHT if matches!(self.on, Some(What::Folder(_))) => return self.open(),
            vk::BACKSPACE | vk::LEFT => self.up(),
            vk::TAB => self.step(if held.shift { -1 } else { 1 }),
            vk::DOWN => self.step(1),
            vk::UP => self.step(-1),
            vk::PAGE_DOWN => self.step(page),
            vk::PAGE_UP => self.step(-page),
            vk::HOME => self.step(-(self.rows.len() as isize)),
            vk::END => self.step(self.rows.len() as isize),
            _ => {}
        }
        Do::Nothing
    }

    /// The part of the folder shown that `block` is, or is in.
    fn part(&self, block: &Block) -> What {
        let (mut folder, mut what) = (block.folder, block.what);
        while folder != self.here {
            what = What::Folder(folder);
            let Some(up) = self.tree.up(folder) else { break };
            folder = up;
        }
        what
    }

    fn press(&mut self, target: Target, blocks: &[Block], clicks: u8) -> Do {
        self.problem = None;
        match target {
            Target::Up => self.up(),
            Target::Again => return Do::Again,
            Target::Show => return self.show(),
            Target::Row(row) => {
                self.on = self.rows.get(row).map(|(what, _)| *what);
                if clicks == 2 {
                    return self.open();
                }
            }
            Target::Block(block) => {
                let Some(block) = blocks.get(block) else { return Do::Nothing };
                match block.what {
                    What::Folder(folder) if clicks == 2 => self.go(folder, None),
                    // Into the folder that it is in.
                    what if clicks == 2 && block.folder != self.here => self.go(block.folder, Some(what)),
                    _ => {
                        self.on = Some(self.part(block));
                        self.reveal();
                        if clicks == 2 {
                            return self.open();
                        }
                    }
                }
            }
        }
        Do::Nothing
    }

    /// About something in `folder`: its way from the folder shown, its size, and how much that is of what is shown.
    fn about(&self, folder: u32, what: What) -> String {
        let (bytes, count) = self.tree.size(folder, what);
        let way =
            self.tree.way_to(folder, what).unwrap_or_else(|| self.tree.way(folder).join(self.tree.name(folder, what)));
        let way = way.strip_prefix(self.tree.way(self.here)).unwrap_or(&way).display().to_string();
        let mut words =
            vec![way, words(bytes), format!("{} of {}", share(bytes, self.tree.bytes(self.here)), self.title())];
        if !matches!(what, What::File(_)) {
            words.push(files(count));
        }
        if let What::Folder(below) = what
            && self.tree.is_missed(below)
        {
            words.push("could not look into all of it".into());
        }
        words.join(" · ")
    }

    /// How far it is, or what could not be counted.
    fn state(&self) -> String {
        let (bytes, count) = self.tree.size(0, What::Folder(0));
        if !self.done {
            return format!("Counting… {} so far", files(count));
        }
        let mut words = vec![format!("{} in {}", words(bytes), files(count))];
        if self.tree.online > 0 {
            words.push(format!("{} only online", self::words(self.tree.online)));
        }
        match self.tree.missed {
            0 => {}
            1 => words.push("1 folder not looked into".into()),
            missed => words.push(format!("{} folders not looked into", grouped(missed as u64))),
        }
        words.join(" · ")
    }

    /// What there is to say instead of the picture.
    fn empty(&self) -> Option<&'static str> {
        if !self.rows.is_empty() {
            None
        } else if self.tree.is_missed(self.here) {
            Some("Windows does not let Mochi Files look into it")
        } else if self.done {
            Some("Nothing in here takes any room")
        } else {
            Some("Counting…")
        }
    }
}

/// Where the parts of the window are, DIPs.
struct Places {
    up: RectF,
    again: RectF,
    show: RectF,
    title: RectF,
    list: RectF,
    map: RectF,
    footer: RectF,
}

const SHOW: &str = "Show in Mochi Files";

impl Places {
    fn of((width, height): (f32, f32), theme: &Theme, measure: &dyn Measure) -> Self {
        let font = body(theme);
        let show = measure.text(SHOW, &font).0 + 24.0;
        let (y, right) = (CAPTION + 2.0, width - PAD);
        let show = RectF::new(right - show, y, show, BUTTON);
        let again = RectF::new(show.x - BUTTON - 6.0, y, BUTTON, BUTTON);
        let high = (height - TOP - FOOTER).max(0.0);
        let map = PAD + LIST + APART;
        let title = PAD + BUTTON + 8.0;
        Self {
            up: RectF::new(PAD, y, BUTTON, BUTTON),
            again,
            show,
            title: RectF::new(title, y, (again.x - 8.0 - title).max(0.0), BUTTON),
            list: RectF::new(PAD, TOP, LIST, high),
            map: RectF::new(map, TOP, (right - map).max(0.0), high),
            footer: RectF::new(PAD, height - FOOTER, (width - 2.0 * PAD).max(0.0), FOOTER),
        }
    }

    fn rows(&self) -> usize {
        (self.list.h / ROW) as usize
    }

    fn row(&self, line: usize) -> RectF {
        RectF::new(self.list.x, self.list.y + line as f32 * ROW, self.list.w, ROW)
    }
}

fn body(theme: &Theme) -> Font {
    Font { family: theme.font.clone(), size: theme.text_size(TextSize::Body), bold: false }
}

fn caption(theme: &Theme) -> Font {
    Font { size: theme.text_size(TextSize::Caption), ..body(theme) }
}

fn find(sizes: &Sizes, places: &Places, blocks: &[Block], (x, y): (f32, f32)) -> Option<Target> {
    for (rect, target) in [(places.up, Target::Up), (places.again, Target::Again), (places.show, Target::Show)] {
        if rect.contains(x, y) {
            return Some(target);
        }
    }
    if places.list.contains(x, y) {
        let row = sizes.top + ((y - places.list.y) / ROW) as usize;
        return (row < sizes.rows.len().min(sizes.top + sizes.room)).then_some(Target::Row(row));
    }
    // What is inside comes after what it is in.
    blocks.iter().rposition(|block| block.rect.contains(x, y)).map(Target::Block)
}

/// The window but its buttons.
fn draw(
    sizes: &Sizes,
    places: &Places,
    blocks: &[Block],
    hover: Option<Target>,
    (width, height): (f32, f32),
    theme: &Theme,
    measure: &dyn Measure,
) -> Vec<DrawOp> {
    let p = theme.palette;
    let (body, small) = (body(theme), caption(theme));
    let mut ops = DrawOp::wash(RectF::new(0.0, 0.0, width, height), 0.0, theme);
    let text = |rect, text: String, font: &Font, colour, centre| DrawOp::Text {
        rect,
        text,
        font: font.clone(),
        colour,
        centre,
    };
    let icon = |rect, sign: char, size, colour| {
        let font = Font { family: theme.icon_font.clone(), size, bold: false };
        DrawOp::Text { rect, text: sign.into(), font, colour, centre: true }
    };
    let radius = (theme.radius * 0.5).round().min(8.0);

    let rect = RectF::new(PAD, 0.0, (width - 200.0).max(0.0), CAPTION);
    ops.push(text(rect, sizes.path().display().to_string(), &small, p.text_muted, false));
    let may_go_up = sizes.here != 0;
    for (rect, target, sign) in
        [(places.up, Target::Up, glyph::ARROW_UP), (places.again, Target::Again, glyph::REFRESH)]
    {
        let may = target != Target::Up || may_go_up;
        if hover == Some(target) && may {
            ops.push(DrawOp::Fill { rect, radius, colour: p.raised.with_alpha(28) });
        }
        ops.push(icon(rect, sign, 14.0, if may { p.text } else { p.text_muted.with_alpha(90) }));
    }
    let alpha = if hover == Some(Target::Show) { 48 } else { 26 };
    ops.push(DrawOp::Fill { rect: places.show, radius, colour: p.raised.with_alpha(alpha) });
    ops.push(text(places.show, SHOW.into(), &body, p.text, true));
    let heading = Font::heading(theme, TextSize::Title);
    let total = words(sizes.tree.bytes(sizes.here));
    let wide = measure.text(&total, &body).0;
    let title = shortened(sizes.title(), (places.title.w - wide - 14.0).max(0.0), &heading, measure);
    let after = places.title.x + measure.text(&title, &heading).0 + 12.0;
    ops.push(text(places.title, title, &heading, p.text, false));
    ops.push(text(RectF::new(after, places.title.y + 2.0, wide + 2.0, BUTTON), total, &body, p.text_muted, false));

    let largest = sizes.rows.first().map_or(1, |(_, bytes)| (*bytes).max(1));
    for (line, (what, bytes)) in sizes.rows.iter().skip(sizes.top).take(sizes.room).enumerate() {
        let rect = places.row(line).inset(1.0);
        let on = sizes.on == Some(*what);
        if on || hover == Some(Target::Row(sizes.top + line)) {
            ops.push(DrawOp::Fill { rect, radius, colour: p.raised.with_alpha(if on { 30 } else { 16 }) });
        }
        let bar = (rect.w * (*bytes as f64 / largest as f64) as f32).max(3.0);
        let colour = p.accent.with_alpha(if on { 90 } else { 48 });
        ops.push(DrawOp::Fill { rect: RectF { w: bar, ..rect }, radius: radius.min(bar / 2.0), colour });
        let sign = match what {
            What::Folder(_) => glyph::FOLDER,
            What::File(_) => glyph::FILE,
            What::Others => glyph::MORE,
        };
        ops.push(icon(RectF::new(rect.x + 6.0, rect.y, 20.0, rect.h), sign, 14.0, p.text_muted));
        let size = words(*bytes);
        let wide = measure.text(&size, &small).0 + 2.0;
        let x = rect.right() - 10.0 - wide;
        ops.push(text(RectF::new(x, rect.y, wide, rect.h), size, &small, p.text_muted, false));
        let name = rect.x + 32.0;
        let rect = RectF::new(name, rect.y, (x - 8.0 - name).max(0.0), rect.h);
        ops.push(text(rect, sizes.tree.name(sizes.here, *what), &body, p.text, false));
        if on {
            let rect = RectF::new(places.list.x - 6.0, rect.y + 7.0, 3.0, rect.h - 14.0);
            ops.push(DrawOp::Fill { rect, radius: 1.5, colour: p.accent });
        }
    }
    if sizes.rows.len() > sizes.room {
        let high = places.list.h * sizes.room as f32 / sizes.rows.len() as f32;
        let end = (sizes.rows.len() - sizes.room) as f32;
        let y = places.list.y + (places.list.h - high.max(24.0)) * sizes.top as f32 / end;
        let rect = RectF::new(places.list.right() + 4.0, y, 3.0, high.max(24.0));
        ops.push(DrawOp::Fill { rect, radius: 1.5, colour: p.text_muted });
    }

    picture(sizes, blocks, hover, theme, &small, &mut ops);
    if let Some(words) = sizes.empty() {
        ops.push(text(places.map, words.into(), &body, p.text_muted, true));
    }

    let line = RectF::new(0.0, places.footer.y, width, 1.0);
    ops.push(DrawOp::Fill { rect: line, radius: 0.0, colour: p.border });
    let state = sizes.state();
    let wide = measure.text(&state, &small).0.min(places.footer.w * 0.5) + 2.0;
    let rect = RectF { x: places.footer.right() - wide, w: wide, ..places.footer };
    ops.push(text(rect, state, &small, p.text_muted, false));
    let rect = RectF { w: (places.footer.w - wide - 16.0).max(0.0), ..places.footer };
    let (words, colour) = said(sizes, blocks, hover).map_or_else(
        || (sizes.on.map(|on| sizes.about(sizes.here, on)).unwrap_or_default(), p.text),
        |(words, wrong)| (words, if wrong { p.warning } else { p.text }),
    );
    ops.push(text(rect, words, &small, colour, false));
    ops
}

/// What goes before what is chosen in the footer: what went wrong, or what the pointer is on.
fn said(sizes: &Sizes, blocks: &[Block], hover: Option<Target>) -> Option<(String, bool)> {
    if let Some(problem) = &sizes.problem {
        return Some((problem.clone(), true));
    }
    let words = match hover? {
        Target::Up if sizes.here != 0 => "The folder above (Backspace)".into(),
        Target::Up => "This is the folder that was counted".into(),
        Target::Again => "Count again (F5)".into(),
        Target::Show => "Shows what is chosen in its folder (Ctrl+Enter)".into(),
        Target::Row(row) => sizes.about(sizes.here, sizes.rows.get(row)?.0),
        Target::Block(block) => {
            let block = blocks.get(block)?;
            sizes.about(block.folder, block.what)
        }
    };
    Some((words, false))
}

fn picture(sizes: &Sizes, blocks: &[Block], hover: Option<Target>, theme: &Theme, small: &Font, ops: &mut Vec<DrawOp>) {
    let p = theme.palette;
    let mut marked: Vec<(RectF, Rgba, f32)> = Vec::new();
    for (i, block) in blocks.iter().enumerate() {
        let rect = block.rect;
        let folder = matches!(block.what, What::Folder(_));
        let colour =
            if block.open { p.raised.with_alpha(16) } else { p.accent.with_alpha(if folder { 96 } else { 60 }) };
        let radius = 4.0f32.min(rect.w.min(rect.h) / 3.0);
        ops.push(DrawOp::Fill { rect, radius, colour });
        if rect.w >= 40.0 && rect.h >= HEAD {
            let rect = RectF::new(rect.x + 5.0, rect.y, rect.w - 8.0, HEAD);
            let colour = if block.open { p.text_muted } else { p.text };
            let text = sizes.tree.name(block.folder, block.what);
            ops.push(DrawOp::Text { rect, text, font: small.clone(), colour, centre: false });
        }
        if block.folder == sizes.here && Some(block.what) == sizes.on {
            marked.push((rect, p.focus, 2.0));
        } else if hover == Some(Target::Block(i)) {
            marked.push((rect, p.text, 1.0));
        }
    }
    // Over everything that is in them.
    for (rect, colour, width) in marked {
        ops.push(DrawOp::Stroke { rect, radius: 4.0, colour, width });
    }
}

/// Named looks for `mochi-files render` and tests, each drawn in this theme.
pub fn samples(theme: &Theme, measure: &dyn Measure) -> Vec<(&'static str, Vec<DrawOp>)> {
    let mut sizes = sample();
    let places = Places::of(SIZE, theme, measure);
    sizes.fit(places.rows());
    let look = |sizes: &Sizes, hover: Option<usize>| {
        let blocks = map::blocks(&sizes.tree, sizes.here, places.map);
        draw(sizes, &places, &blocks, hover.map(Target::Block), SIZE, theme, measure)
    };
    let counting = look(&sizes, None);
    sizes.hear(Heard::Done);
    sizes.step(0);
    vec![("sizes-counting", counting), ("sizes", look(&sizes, Some(9)))]
}

fn sample() -> Sizes {
    let mut sizes = Sizes::new(r"C:\Users\mochi".into());
    let mut next = 1;
    let mut had = |folder: u32, folders: &[&str], files: &[(&str, u64)]| {
        let mut had = Had::new(folder);
        had.first = next;
        had.folders = folders.iter().map(|name| std::ffi::OsStr::new(name).into()).collect();
        next += folders.len() as u32;
        had.take(files.iter().map(|(name, mb)| (std::ffi::OsStr::new(name).into(), mb << 20)).collect(), false);
        had
    };
    let all = vec![
        had(0, &["Videos", "Pictures", "Projects", "Downloads", "Music", "Documents"], &[("notes.txt", 1)]),
        had(1, &["Kyoto", "Birthdays"], &[("screen recording.mp4", 5_200), ("wedding.mov", 9_800)]),
        had(2, &["2024", "2025", "2026"], &[("panorama.tif", 900)]),
        had(3, &["mochi-files", "website"], &[("old.zip", 1_400)]),
        had(4, &[], &[("windows.iso", 6_100), ("driver.exe", 780), ("fonts.zip", 340), ("invoice.pdf", 2)]),
        had(5, &["Live", "Studio"], &[]),
        had(6, &[], &[("thesis.docx", 48), ("scans.pdf", 610), ("budget.xlsx", 4)]),
        had(7, &[], &[("day 1.mp4", 7_400), ("day 2.mp4", 6_300), ("day 3.mp4", 4_100), ("temple.mp4", 2_600)]),
        had(8, &[], &[("mum.mp4", 3_300), ("me.mp4", 1_900)]),
        had(9, &[], &[("raw.dng", 2_100), ("best.jpg", 700), ("snow.jpg", 300)]),
        had(10, &[], &[("spring.dng", 3_600), ("summer.dng", 2_800), ("autumn.dng", 1_200)]),
        had(11, &[], &[("album.psd", 4_900), ("wall.png", 260)]),
        had(12, &["target"], &[("samples.bin", 420)]),
        had(13, &["node_modules"], &[("hero.mp4", 350)]),
        had(14, &[], &[("concert.flac", 1_700), ("encore.flac", 640)]),
        had(15, &[], &[("one.wav", 900), ("two.wav", 750), ("three.wav", 330)]),
        had(16, &[], &[("mochi-files.pdb", 5_600), ("libfiles.rlib", 1_100), ("deps.rlib", 860)]),
        had(17, &[], &[("bundle.js", 280), ("esbuild.exe", 190)]),
    ];
    sizes.hear(Heard::Found(all));
    sizes
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    struct Fixed;

    impl Measure for Fixed {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.55, font.size * 1.3)
        }
    }

    fn name(sizes: &Sizes) -> String {
        sizes.on.map_or(String::new(), |on| sizes.tree.name(sizes.here, on))
    }

    #[test]
    fn keys_go_into_folders_and_out_again() {
        let mut s = sample();
        s.fit(3);
        assert_eq!((s.on, s.title().as_str()), (None, "mochi"));
        assert_eq!(s.show(), Do::Show(r"C:\Users\mochi".into()), "nothing is chosen");
        s.key(vk::DOWN, NONE);
        assert_eq!(name(&s), "Videos");
        s.key(vk::END, NONE);
        assert_eq!((name(&s).as_str(), s.top), ("notes.txt", 4));
        assert_eq!(s.key(vk::ENTER, NONE), Do::Show(r"C:\Users\mochi\notes.txt".into()));
        s.key(vk::HOME, NONE);
        s.key(vk::ENTER, NONE);
        assert_eq!((s.title().as_str(), name(&s).as_str()), ("Videos", "Kyoto"));
        assert_eq!(s.key(vk::ENTER, CTRL), Do::Show(r"C:\Users\mochi\Videos\Kyoto".into()));
        s.key(vk::BACKSPACE, NONE);
        assert_eq!((s.here, name(&s).as_str()), (0, "Videos"), "on where it came from");
        s.key(vk::BACKSPACE, NONE);
        assert_eq!((s.here, s.key(vk::ESCAPE, NONE)), (0, Do::Close));
    }

    #[test]
    fn what_is_chosen_stays_so_while_the_sizes_change() {
        let mut s = sample();
        s.fit(10);
        s.key(vk::DOWN, NONE);
        let mut had = Had::new(6);
        had.first = 100;
        had.take(vec![(std::ffi::OsStr::new("huge").into(), 1 << 45)], false);
        s.hear(Heard::Found(vec![had]));
        assert_eq!((name(&s).as_str(), s.row()), ("Videos", Some(1)));
        s.begin_again();
        assert!(s.rows.is_empty() && s.on.is_none() && s.title() == "mochi" && s.empty() == Some("Counting…"));
        s.key(vk::DOWN, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), Do::Nothing);
    }

    #[test]
    fn a_click_in_the_picture_chooses_and_a_double_one_goes_there() {
        let mut s = sample();
        let places = Places::of(SIZE, &Theme::default(), &Fixed);
        s.fit(places.rows());
        let blocks = map::blocks(&s.tree, 0, places.map);
        let at = |s: &Sizes, name: &str| blocks.iter().position(|b| s.tree.name(b.folder, b.what) == name).unwrap();
        let inside = at(&s, "day 2.mp4");
        let RectF { x, y, .. } = blocks[inside].rect;
        let target = find(&s, &places, &blocks, (x + 2.0, y + 2.0)).unwrap();
        assert_eq!(target, Target::Block(inside));
        s.press(target, &blocks, 1);
        assert_eq!((s.here, name(&s).as_str()), (0, "Videos"), "the part of what is shown");
        s.press(target, &blocks, 2);
        assert_eq!((s.title().as_str(), name(&s).as_str()), ("Kyoto", "day 2.mp4"));
        assert!(
            s.about(s.here, s.on.unwrap()).starts_with("day 2.mp4 · 6.2 GB · 31% of Kyoto"),
            "{}",
            s.about(s.here, s.on.unwrap())
        );
    }

    #[test]
    fn it_says_what_was_not_counted() {
        let mut s = Sizes::new(r"D:\".into());
        assert_eq!((s.title().as_str(), s.state().as_str()), (r"D:\", "Counting… 0 files so far"));
        let mut had = Had::new(0);
        (had.missed, had.online) = (true, 3 << 30);
        s.hear(Heard::Found(vec![had]));
        s.hear(Heard::Done);
        assert_eq!(s.state(), "0 B in 0 files · 3.0 GB only online · 1 folder not looked into");
        assert!(s.empty().unwrap().contains("does not let"));
        assert_eq!((grouped(999), grouped(1_234_567)), ("999".into(), "1,234,567".into()));
    }

    #[test]
    fn nothing_overlaps_in_the_smallest_window() {
        let p = Places::of(LEAST, &Theme::default(), &Fixed);
        assert!(p.up.right() < p.title.x && p.title.w > 80.0 && p.again.right() < p.show.x);
        assert!(p.map.w > 200.0 && p.map.bottom() <= p.footer.y && p.rows() > 5);
    }
}
