//! What the window draws and where its clicks go, in DIPs from its top left. Pure, so that `mochi-files render` and
//! tests see what the window shows. Rows are apart from the rest, since they are cut off at the edges of the list.

pub mod preview;
pub mod setup;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use files_core::arranged::Arranged;
use files_core::columns::Columns;
use files_core::entry::{Column, Counted, Entry};
use files_core::favourites::{Favourite, Favourites};
use files_core::history::Step;
use files_core::sizes;
use files_core::views::Kind;
use files_services::{Answer, Clash, Count, Files, Group, Place, Replace, Searched, Seen};
use mochi_core::events::Picture;
use mochi_core::time::LocalTime;
use mochi_glaze::{Rgba, TextSize, Theme};
use mochi_ui::edit::{Editor, Modifiers};
use mochi_ui::{DrawOp, Font, Mark, Measure, RectF, glyph};
use mochi_windows::window::{CAPTION_BUTTON, CAPTION_HEIGHT, CaptionButton};

use crate::logic::{
    Action, Area, Ask, At, Choosing, Part, Programs, Search, Shown, Spot, State, Taken, Target, Tool, Wants,
};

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
/// The path has a button beside it to find files from this width on.
const FINDS: f32 = 320.0;
/// How wide each of two folders side by side is at least, and what is between them: the scroll bar of the left one, a
/// line and as much again.
const PANE_LEAST: f32 = 260.0;
const PANE_GAP: f32 = 2.0 * PAD + 1.0;
const TWO: f32 = 2.0 * PANE_LEAST + PANE_GAP;
/// In the view in columns: how wide each is at least, and what is between them: a scroll bar, a line and a little room.
const COLUMN_LEAST: f32 = 220.0;
const COLUMN_GAP: f32 = PAD + 5.0;
const PLACE: f32 = 32.0;
/// Where the places begin.
const PLACES_FROM: f32 = CAPTION_HEIGHT + 14.0;
/// How high a tab is, how wide at most (pinned and not) and at least, and the gap to the next.
const TAB: f32 = 28.0;
const TAB_WIDE: [f32; 2] = [120.0, 200.0];
const TAB_LEAST: f32 = 64.0;
const TAB_GAP: f32 = 2.0;
/// Tabs at least this wide have room for a button that closes them.
const TAB_CLOSES: f32 = 96.0;
/// Tabs in the sidebar that have room before the last places do.
const TABS_ASIDE: usize = 3;
/// Between the groups in the sidebar.
const GROUP_GAP: f32 = 12.0;
/// Left free beside the tabs to drag the window by.
const DRAG_ROOM: f32 = 48.0;
const OFFER: f32 = 32.0;
/// Between the edge of a panel over the list and its lines.
const PANEL_EDGE: f32 = 4.0;
/// How wide the folders offered for a typed path are at most.
const OFFERS_WIDE: f32 = 520.0;
const STEP: f32 = 32.0;
/// How wide and high icons are, in rows and in tiles.
const ICON: f32 = 18.0;
const TILE_ICON: f32 = 56.0;
/// The same for a picture of what is in a file.
pub const THUMBNAIL: f32 = 96.0;
/// Where names begin in a row, and what is between them and the first column.
const NAME_FROM: f32 = INSET + ICON + 10.0;
const NAME_GAP: f32 = 12.0;
/// How wide the panel is in which columns are chosen, and how high its last line, which says what keys do.
const PICKER: f32 = 270.0;
const PICKER_HINT: f32 = 26.0;
/// The list of jobs, one in it, and a button of that.
const JOBS: f32 = 420.0;
const JOB: f32 = 52.0;
const JOB_BUTTON: f32 = 30.0;
/// How wide the menu of a favourite is, and at most what follows the pointer when it carries a folder.
const MENU: f32 = 240.0;
const CARRIED: f32 = 220.0;
/// The same for files, with what will be done with them; and how near to the line between two favourites a folder is kept there.
const DRAGGED: f32 = 360.0;
const KEEP: f32 = 7.0;
/// How near to the top and bottom of a list files scroll it that are dragged there.
const EDGE_SCROLLS: f32 = 28.0;
/// The list of actions: how wide it is, whole and short, how many are in sight at most, and what is above them: what
/// they are about, and the field to find one in.
const ACTIONS: (f32, f32) = (440.0, 280.0);
const ACTIONS_SEEN: usize = 10;
const ACTIONS_ABOUT: f32 = 26.0;
const ACTIONS_FIELD: f32 = 34.0;
/// How wide and high a question is, and what is around the words and answers in it.
const QUESTION: (f32, f32) = (340.0, 148.0);
const QUESTION_EDGE: f32 = 16.0;
/// The same with two files side by side: how wide, how far down the files are and how high, and the lines after them.
const TAKEN: (f32, f32, f32) = (420.0, 66.0, 62.0);
const MORE_LINE: f32 = 22.0;
const OTHERS: f32 = 28.0;
/// The panel for renaming many: how wide, where its fields are, how high they are and each line below, and how many files
/// there are at most in sight.
const MANY: f32 = 620.0;
const MANY_FROM: f32 = 42.0;
const MANY_FIELD: f32 = 34.0;
const MANY_LINE: f32 = 30.0;
const MANY_NEW: f32 = 24.0;
const MANY_SEEN: usize = 14;
/// Below the files, down to the edge.
const MANY_FOOT: f32 = PLACE + 20.0;
/// How much of the footer stays for its words, at least, beside what can be pressed there.
const FOOT: f32 = 96.0;
/// Windows' own colour for a Close button under the pointer.
const CLOSE_HOVER: Rgba = Rgba::rgb(196, 43, 28);

/// How wide the letters of one font are. Measuring takes some 20 µs, and a large grid has names by the hundred.
#[derive(Debug, Default)]
pub struct Letters(RefCell<(Option<Font>, HashMap<char, f32>)>);

impl Letters {
    fn width(&self, letter: char, font: &Font, measure: &dyn Measure) -> f32 {
        let (known, widths) = &mut *self.0.borrow_mut();
        if known.as_ref() != Some(font) {
            *known = Some(font.clone());
            widths.clear();
        }
        // Ten of them, since what is measured is rounded up.
        let wide = || measure.text(&letter.to_string().repeat(10), font).0 / 10.0;
        *widths.entry(letter).or_insert_with(wide)
    }
}

/// The window apart from its state.
#[derive(Clone, Debug)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    /// Pixels for each DIP: rows end on whole ones, or their text would tremble while they scroll.
    pub scale: f32,
    pub maximised: bool,
    /// Whether it is the window in front.
    pub active: bool,
    pub hover: Option<Target>,
    pub caption: Option<CaptionButton>,
    /// A time in seconds since 1970-01-01 UTC, in words.
    pub date: fn(i64) -> String,
    /// The same for every frame of a window.
    pub letters: Rc<Letters>,
}

/// Where the parts of the window are that hold others.
#[derive(Clone, Copy, Debug, Default)]
pub struct Parts {
    pub places: RectF,
    /// The folder in use, and the one beside it.
    pub pane: Pane,
    pub other: Option<Pane>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Pane {
    pub path: RectF,
    pub columns: RectF,
    pub list: RectF,
    pub footer: RectF,
}

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub parts: Parts,
    /// Everything but the rows.
    pub ops: Vec<DrawOp>,
    /// What scrolls, to be drawn over that and only inside `strip`.
    pub rows: Vec<DrawOp>,
    /// What lies over both.
    pub over: Vec<DrawOp>,
    /// The picture of a film that is played, when nothing lies over it: over all of that, on a surface of its own, since it is
    /// another one many times a second.
    pub film: Option<DrawOp>,
    pub hits: Vec<(RectF, Target)>,
}

impl Look {
    /// All of it in one list, for a picture. Rows that would have to be cut off are left out.
    pub fn flat(&self, strip: RectF) -> Vec<DrawOp> {
        let whole = |op: &&DrawOp| op.rect().y >= strip.y && op.rect().bottom() <= strip.bottom();
        let rows = self.rows.iter().filter(whole);
        self.ops.iter().chain(rows).chain(&self.over).chain(&self.film).cloned().collect()
    }

    pub fn hit(&self, x: f32, y: f32) -> Option<&Target> {
        self.hits.iter().rev().find(|(rect, _)| rect.contains(x, y)).map(|(_, target)| target)
    }
}

/// Where the rows go in a window of this size, of one folder or of two.
fn lists(width: f32, height: f32) -> RectF {
    let x = if width >= SIDEBAR_FROM { SIDEBAR } else { 0.0 } + PAD;
    let y = CAPTION_HEIGHT + BAR + HEAD;
    RectF::new(x, y, (width - x - PAD).max(0.0), (height - y - FOOTER).max(0.0))
}

/// The same without what the preview takes beside them.
fn lists_left(state: &State, width: f32, height: f32) -> RectF {
    let all = lists(width, height);
    RectF { w: (all.w - preview::beside(state, width)).max(0.0), ..all }
}

/// Whether two folders have room side by side.
pub fn room_for_two(state: &State, width: f32) -> bool {
    // The preview gives them room as far as it can.
    let all = lists(width, 0.0).w - preview::beside_of(state, width, true);
    all >= TWO
}

/// How many columns have room in a list this wide, and how wide each is.
pub fn columns_in(width: f32) -> (usize, f32) {
    let count = (((width + COLUMN_GAP) / (COLUMN_LEAST + COLUMN_GAP)) as usize).max(1);
    (count, ((width + COLUMN_GAP) / count as f32 - COLUMN_GAP).floor())
}

/// Where the column `slot` is of a list that has all of `list`; all of it in the other views.
fn column(state: &State, list: RectF, slot: usize) -> RectF {
    if state.kind() != Kind::Columns {
        return list;
    }
    let (_, wide) = columns_in(list.w);
    RectF::new(list.x + slot as f32 * (wide + COLUMN_GAP), list.y, wide, list.h)
}

/// The column at `x` other than that of the folder in use, of this one or of the `other` of two.
pub fn near_at(state: &State, size: (f32, f32), x: f32, other: bool) -> Option<usize> {
    let (list, there) = lists_of(state, size);
    let (state, list) = if other { (state.other()?, there?) } else { (state, list) };
    let over = |slot| {
        (0.0..COLUMN_GAP).contains(&(x - column(state, list, slot).right())) || {
            let rect = column(state, list, slot);
            (rect.x..rect.right()).contains(&x)
        }
    };
    state.neighbours().map(|(slot, _)| slot).find(|slot| over(*slot))
}

/// Where the rows go of the folder in use, in its own column if it has one, and of the other when both have room.
fn panes(state: &State, size: (f32, f32)) -> (RectF, Option<RectF>) {
    let (list, other) = lists_of(state, size);
    let other = other.zip(state.other()).map(|(list, other)| column(other, list, other.slot()));
    (column(state, list, state.slot()), other)
}

/// The same with the other columns.
fn lists_of(state: &State, (width, height): (f32, f32)) -> (RectF, Option<RectF>) {
    let all = lists_left(state, width, height);
    if state.other().is_none() || !room_for_two(state, width) {
        return (all, None);
    }
    let wide = ((all.w - PANE_GAP) / 2.0).floor();
    let left = RectF::new(all.x, all.y, wide, all.h);
    let right = RectF::new(all.right() - wide, all.y, wide, all.h);
    if state.is_right() { (right, Some(left)) } else { (left, Some(right)) }
}

/// How wide and high the icons of a folder shown as `kind` are.
pub fn icon(kind: Kind) -> f32 {
    if kind == Kind::Grid { TILE_ICON } else { ICON }
}

/// How wide the list is with all its columns, of one folder or of each of two.
pub fn list_width(state: &State, size: (f32, f32)) -> f32 {
    lists_of(state, size).0.w
}

/// How much of a list this wide the name and the columns share.
pub fn column_room(width: f32) -> f32 {
    width - NAME_FROM - NAME_GAP - INSET
}

/// The columns there is room for and where each goes in a line as wide as `list`, the name's first: its left edge and
/// its width.
fn columns(columns: &Columns, list: RectF) -> Vec<(Column, f32, f32)> {
    let shown = columns.fitting(column_room(list.w));
    let mut right = list.right() - INSET;
    let mut out: Vec<_> = Vec::with_capacity(4);
    for shape in shown.iter().rev() {
        let width = f32::from(shape.width);
        right -= width;
        out.push((shape.column, right, width));
    }
    let x = list.x + NAME_FROM;
    out.push((Column::Name, x, (right - NAME_GAP - x).max(0.0)));
    out.reverse();
    out
}

/// The same for the folder in use in a window of this size.
pub fn column_places(state: &State, size: (f32, f32)) -> Vec<(Column, f32, f32)> {
    columns(&state.columns(), lists_of(state, size).0)
}

/// Whether the wheel at `x`, `y` is for the folder that is not in use.
pub fn over_other(state: &State, size: (f32, f32), x: f32, y: f32) -> bool {
    let over = |list: RectF| (list.x - PAD..list.right() + PAD).contains(&x) && y >= CAPTION_HEIGHT;
    lists_of(state, size).1.is_some_and(over)
}

/// The part of the window with the rows and the scroll bar, across all of it.
pub fn strip(width: f32, height: f32) -> RectF {
    let list = lists(width, height);
    RectF::new(0.0, list.y, width, list.h)
}

/// Where the scroll bar beside `list` is, and its thumb; None when everything is in sight.
fn bar(state: &State, list: RectF) -> Option<(RectF, RectF)> {
    let end = state.end();
    if end <= 0.0 || list.h <= 0.0 {
        return None;
    }
    let track = RectF::new(list.right(), list.y, PAD, list.h);
    let share = f64::from(list.h) / (end + f64::from(list.h));
    let thumb = (list.h * share as f32).max(24.0).min(list.h);
    let y = list.y + (list.h - thumb) * (state.scroll / end) as f32;
    Some((track, RectF::new(track.x, y, track.w, thumb)))
}

/// How far below the top of the thumb `y` is, when it is on it; otherwise whether it is below.
pub fn grip(state: &State, size: (f32, f32), y: f32) -> Option<Result<f32, bool>> {
    let (_, thumb) = bar(state, panes(state, size).0)?;
    Some(if (thumb.y..thumb.bottom()).contains(&y) { Ok(y - thumb.y) } else { Err(y > thumb.y) })
}

/// How far the list is scrolled when the thumb, held `grip` below its top, is dragged to `y`.
pub fn pulled(state: &State, size: (f32, f32), grip: f32, y: f32) -> Option<f64> {
    let (track, thumb) = bar(state, panes(state, size).0)?;
    let way = track.h - thumb.h;
    (way > 0.0).then(|| f64::from((y - grip - track.y) / way) * state.end())
}

/// How far the list in use is to be scrolled by files dragged to `x`, `y`: above 0 down, the more the nearer to its edge.
pub fn edge(list: RectF, x: f32, y: f32) -> f32 {
    if !list.contains(x, y) || list.h < 4.0 * EDGE_SCROLLS {
        return 0.0;
    }
    let (up, down) = (list.y + EDGE_SCROLLS - y, y - (list.bottom() - EDGE_SCROLLS));
    if up > 0.0 { -up } else { down.max(0.0) }
}

/// Which spot of the list in use is at `x`, `y` in a window of this size, and how far above (below 0) or below the
/// rows in sight that is. The spot itself never leaves them, so a frame grows only as far as one can see.
pub fn spot(state: &State, size: (f32, f32), x: f32, y: f32) -> (Spot, f32) {
    let (list, _) = panes(state, size);
    let inside = y.clamp(list.y, list.bottom());
    (((x - list.x).clamp(0.0, list.w), (state.scroll + f64::from(inside - list.y)) / state.row()), y - inside)
}

/// Whether the tabs are in the sidebar. A window too narrow for one has them in the title strip in any case.
fn tabs_aside(state: &State, width: f32) -> bool {
    state.config.tabs.sidebar && width >= SIDEBAR_FROM
}

/// Where all the places would go in the sidebar if none were scrolled out of sight, and where their room ends.
fn place_rects(state: &State, (width, height): (f32, f32)) -> (Vec<RectF>, f32) {
    let end = if tabs_aside(state, width) {
        height - PAD - GROUP_GAP - (state.tabs.count().min(TABS_ASIDE) + 1) as f32 * (TAB + TAB_GAP)
    } else {
        height
    };
    let mut y = PLACES_FROM;
    let rects = state.places.iter().enumerate().map(|(i, place)| {
        if i > 0 && place.group != state.places[i - 1].group {
            y += GROUP_GAP;
        }
        let rect = RectF::new(PAD, y, SIDEBAR - 2.0 * PAD, PLACE);
        y += PLACE;
        rect
    });
    (rects.collect(), end)
}

/// Where those in sight go, with their indices.
fn places_seen(state: &State, size: (f32, f32)) -> Vec<(usize, RectF)> {
    let (rects, end) = place_rects(state, size);
    let first = state.above.round() as usize;
    let up = rects.get(first).map_or(0.0, |rect| rect.y - PLACES_FROM);
    let moved = rects.into_iter().enumerate().skip(first).map(|(i, rect)| (i, rect.offset(0.0, -up)));
    moved.take_while(|(_, rect)| rect.bottom() <= end).collect()
}

/// How many places are above those in sight in a window of this size: as far as they were scrolled, but no further than
/// it takes to see the last, and so that the one with the keyboard is in sight when it is to be.
pub fn places_above(state: &State, size: (f32, f32)) -> f64 {
    let (rects, end) = place_rects(state, size);
    let room = end - PLACES_FROM;
    // The first one that may be at the top for the one at `last` to be in sight.
    let least = |last: usize| rects.iter().take(last).take_while(|rect| rects[last].bottom() - rect.y > room).count();
    let Some(last) = rects.len().checked_sub(1) else { return 0.0 };
    let above = state.above.clamp(0.0, least(last) as f64);
    if state.bring_place && state.place <= last {
        return above.clamp(least(state.place) as f64, state.place as f64);
    }
    above
}

/// Whether the wheel at `x`, `y` is for the places, because not all are in sight.
pub fn over_places(state: &State, size: (f32, f32), x: f32, y: f32) -> bool {
    let (rects, end) = place_rects(state, size);
    let over = size.0 >= SIDEBAR_FROM && x < SIDEBAR && (CAPTION_HEIGHT..end).contains(&y);
    over && rects.last().is_some_and(|last| last.bottom() > end)
}

/// Where the places of `group` begin among all, and how many there are.
fn group(state: &State, group: Group) -> (usize, usize) {
    let rank = |group: Group| [Group::Own, Group::Favourite, Group::Drive].iter().position(|known| *known == group);
    let first = state.places.iter().take_while(|place| rank(place.group) < rank(group)).count();
    (first, state.places[first..].iter().take_while(|place| place.group == group).count())
}

/// Before which place of `among` one let go of at `x`, `y` would go; None when that is not among the places.
pub fn place_slot(state: &State, size: (f32, f32), among: Group, x: f32, y: f32) -> Option<usize> {
    let (_, end) = place_rects(state, size);
    if size.0 < SIDEBAR_FROM || !(0.0..SIDEBAR).contains(&x) || !(CAPTION_HEIGHT..end).contains(&y) {
        return None;
    }
    let (first, count) = group(state, among);
    let seen = places_seen(state, size);
    let below = seen.iter().find(|(_, rect)| y < rect.y + rect.h / 2.0).map_or(usize::MAX, |(i, _)| *i);
    Some(below.clamp(first, first + count) - first)
}

/// The same for a folder that could also go into the places: only between two favourites, or below all of them.
pub fn keep_slot(state: &State, size: (f32, f32), x: f32, y: f32) -> Option<usize> {
    let slot = place_slot(state, size, Group::Favourite, x, y)?;
    let seen = places_seen(state, size);
    let below = seen.last().is_none_or(|(_, last)| y > last.bottom());
    (below || (y - slot_line(state, &seen, Group::Favourite, slot)).abs() <= KEEP).then_some(slot)
}

/// Where the line is that shows that one would go before that at `slot` of `among`, with these places in sight.
fn slot_line(state: &State, seen: &[(usize, RectF)], among: Group, slot: usize) -> f32 {
    let place = slot + group(state, among).0;
    let (at, above) = (seen.iter().find(|(i, _)| *i == place), seen.iter().rfind(|(i, _)| *i < place));
    match (at, above) {
        // Over the first drive rather than under what is above the gap.
        (Some((_, below)), Some(_)) if slot == 0 && among != Group::Favourite => below.y,
        // Under the last one of its group rather than in the gap to the next.
        (_, Some((_, above))) => above.bottom(),
        (Some((_, below)), None) => below.y,
        (None, None) => PLACES_FROM,
    }
}

/// Before which button of the bar in use one let go of at `x`, `y` would go, or None for the last; nothing when that is not
/// on the bar.
pub fn tool_slot(look: &Look, x: f32, y: f32) -> Option<Option<Tool>> {
    let list = look.parts.pane.columns;
    let on = (CAPTION_HEIGHT..CAPTION_HEIGHT + BAR).contains(&y) && (list.x..list.right()).contains(&x);
    let next =
        |(rect, target): &(RectF, Target)| (x < rect.x + STEP / 2.0).then_some((rect.x, Tool::of_target(target)?));
    let near = look.hits.iter().filter(|(rect, _)| rect.w == STEP).filter_map(next);
    on.then(|| near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, tool)| tool))
}

/// Whether `x`, `y` is on the icon or the name of `entry`, in whose row or tile it is.
pub fn on_name(look: &Look, entry: &Entry, kind: Kind, theme: &Theme, measure: &dyn Measure, x: f32, y: f32) -> bool {
    let Some((rect, _)) = look.hits.iter().rev().find(|(rect, _)| rect.contains(x, y)) else { return false };
    match kind {
        // Between tiles there is room left for a frame to begin.
        Kind::Grid => (rect.x + 16.0..rect.right() - 16.0).contains(&x),
        Kind::Details | Kind::Columns => {
            let font = Font { family: theme.font.clone(), size: theme.text_size(TextSize::Body), bold: false };
            let end = (rect.x + NAME_FROM + measure.text(&entry.name, &font).0).min(rect.right());
            // A long name ends with its column.
            let column = look.hits.iter().find(|(head, target)| {
                *target.inner() == Target::Column(Column::Name) && (rect.x..rect.right()).contains(&head.x)
            });
            (rect.x + INSET..column.map_or(end, |(head, _)| end.min(head.right()))).contains(&x)
        }
    }
}

/// Where the tabs begin in the sidebar and how many there is room for; None when they are in the title strip.
fn tabs_beside(state: &State, (width, height): (f32, f32)) -> Option<(f32, usize)> {
    if !tabs_aside(state, width) {
        return None;
    }
    let (places, end) = place_rects(state, (width, height));
    let y = places.last().map_or(CAPTION_HEIGHT, RectF::bottom).min(end) + GROUP_GAP;
    // One row less, for the button after them.
    let rows = ((height - PAD - y) / (TAB + TAB_GAP)).floor() as usize;
    Some((y, rows.saturating_sub(1).max(1)))
}

/// How many tabs the sidebar has room for, when they are there.
pub fn tab_room(state: &State, size: (f32, f32)) -> Option<usize> {
    tabs_beside(state, size).map(|(_, room)| room)
}

/// Whether the wheel at `x`, `y` is for the tabs in the sidebar.
pub fn over_tabs(state: &State, size: (f32, f32), x: f32, y: f32) -> bool {
    x < SIDEBAR && tabs_beside(state, size).is_some_and(|(top, _)| y >= top)
}

/// Where the tabs go, by their index, and the button for a new one. In the title strip, when there are too many, those
/// around the one shown.
fn tab_places(state: &State, size: (f32, f32)) -> (Vec<(usize, RectF)>, RectF) {
    let (tabs, at, width) = (&state.shown_tabs(), state.tabs.at(), size.0);
    if let Some((top, room)) = tabs_beside(state, size) {
        let row = |i: usize| RectF::new(PAD, top + i as f32 * (TAB + TAB_GAP), SIDEBAR - 2.0 * PAD, TAB);
        let places: Vec<_> = (state.tabs.first()..tabs.len()).take(room).zip(0..).map(|(i, n)| (i, row(n))).collect();
        let plus = row(places.len());
        return (places, plus);
    }
    let left = lists(width, 0.0).x;
    let room = (width - CAPTION_BUTTON * CaptionButton::ALL.len() as f32 - DRAG_ROOM - TAB - left).max(TAB_LEAST);
    let most = ((room / TAB_LEAST) as usize).clamp(1, tabs.len().max(1));
    let first = (at + 1).saturating_sub(most);
    let tabs = tabs.iter().enumerate().skip(first).take(most);
    let wide = |tab: &Shown| TAB_WIDE[usize::from(!tab.pinned)];
    let share = (room / tabs.clone().map(|(_, tab)| wide(tab)).sum::<f32>()).min(1.0);
    let mut x = left;
    let places = tabs.map(|(i, tab)| {
        // All give up the same share of their width when there is no room for it.
        let rect = RectF::new(x, CAPTION_HEIGHT - TAB, wide(tab) * share - TAB_GAP, TAB);
        x += rect.w + TAB_GAP;
        (i, rect)
    });
    let places = places.collect();
    (places, RectF::new(x, CAPTION_HEIGHT - TAB, TAB, TAB))
}

/// The index of the tab at `x`, `y`, or of the nearest. Beyond the ends of those in the sidebar it is the next one out
/// of sight.
pub fn tab_at(state: &State, size: (f32, f32), x: f32, y: f32) -> usize {
    let (places, _) = tab_places(state, size);
    let (Some((first, top)), Some((last, _))) = (places.first(), places.last()) else { return 0 };
    if !tabs_aside(state, size.0) {
        return places.iter().find(|(_, rect)| x < rect.right()).map_or(*last, |(i, _)| *i);
    }
    if y < top.y {
        return first.saturating_sub(1);
    }
    places.iter().find(|(_, rect)| y < rect.bottom()).map_or((last + 1).min(state.tabs.count() - 1), |(i, _)| *i)
}

/// Below the row with the cursor, where its name begins; or at the top of `list` when that is out of sight, or when what is
/// asked for is not about it since nothing is chosen.
pub fn beside_cursor(hits: &[(RectF, Target)], state: &State, list: RectF) -> (f32, f32) {
    let row = state.cursor.filter(|_| state.chosen.count > 0).map(Target::Row);
    let hit = hits.iter().find(|(_, target)| Some(target) == row.as_ref()).map(|(rect, _)| *rect);
    let hit = hit.filter(|rect| rect.y >= list.y && rect.bottom() <= list.bottom());
    hit.map_or((list.x, list.y), |rect| (rect.x + NAME_FROM, rect.bottom()))
}

/// How many files the panel for renaming many shows, and whether there is room for the signs too.
fn many_room(state: &State, height: f32) -> (usize, bool) {
    let count = state.many.as_ref().map_or(0, |many| many.all.len());
    let room = height - CAPTION_HEIGHT - PANEL_EDGE - MANY_FROM - MANY_FIELD - 4.0 - MANY_LINE - MANY_FOOT;
    let fits = |room: f32| ((room / MANY_NEW).max(0.0) as usize).clamp(1, MANY_SEEN).min(count.max(1));
    let signs = fits(room - MANY_LINE);
    if room - MANY_LINE >= signs.min(3) as f32 * MANY_NEW { (signs, true) } else { (fits(room), false) }
}

/// How many files the panel for renaming many has room for.
pub fn many_fits(state: &State, (_, height): (f32, f32)) -> usize {
    many_room(state, height).0
}

pub fn look(state: &State, frame: &Frame, theme: &Theme, measure: &dyn Measure) -> Look {
    let bounds = RectF::new(0.0, 0.0, frame.width, frame.height);
    let look = Look { ops: DrawOp::wash(bounds, 0.0, theme), ..Look::default() };
    let (list, other) = lists_of(state, (frame.width, frame.height));
    let columns = state.views().columns;
    let tools = state.tools();
    let mut draw = Draw { frame, theme, measure, look, columns, tools, two: other.is_some(), there: false, near: None };
    if frame.width >= SIDEBAR_FROM {
        draw.sidebar(state);
    }
    draw.tabs(state);
    let other = other.zip(state.other()).map(|(list, other)| {
        let line = if state.is_right() { list.right() } else { list.x - 2.0 * PAD - 1.0 } + PAD;
        draw.fill(RectF::new(line, CAPTION_HEIGHT, 1.0, frame.height - CAPTION_HEIGHT), 0.0, theme.palette.border);
        draw.there = true;
        let before = draw.look.hits.len();
        let pane = draw.pane(other, list);
        for (_, target) in &mut draw.look.hits[before..] {
            *target = Target::There(Box::new(target.clone()));
        }
        draw.there = false;
        pane
    });
    let pane = draw.pane(state, list);
    if !state.looks_over() {
        draw.preview(state);
    }
    draw.look.over = draw.apart(|draw| {
        if state.looks_over() {
            draw.preview(state);
        }
        let under = draw.look.ops.len();
        draw.offers(state, pane.path);
        draw.jobs(state, pane.footer);
        draw.picker(state, pane.columns);
        draw.menu(state);
        draw.actions(state, pane.list);
        draw.programs(state, pane.list);
        draw.carried(state);
        draw.dragged(state);
        draw.in_hand(state, pane.columns);
        draw.many(state);
        draw.question(state);
        draw.taken(state);
        if draw.look.ops.len() > under
            && let Some(film) = draw.look.film.take()
        {
            // Something lies over it, so it goes below that with everything else.
            draw.look.ops.insert(under, film);
        }
    });
    draw.caption();
    let wide = if frame.width >= SIDEBAR_FROM { SIDEBAR } else { 0.0 };
    let places = RectF::new(0.0, CAPTION_HEIGHT, wide, frame.height - CAPTION_HEIGHT);
    draw.look.parts = Parts { places, pane, other };
    draw.look
}

struct Draw<'a> {
    frame: &'a Frame,
    theme: &'a Theme,
    measure: &'a dyn Measure,
    look: Look,
    columns: Columns,
    /// The buttons on the bar.
    tools: Vec<Tool>,
    /// Two folders are drawn.
    two: bool,
    /// What is being drawn belongs to the one not in use.
    there: bool,
    /// It is in this column, which is not the one in use.
    near: Option<usize>,
}

impl Draw<'_> {
    /// A folder with everything of its own, its rows in `list`.
    fn pane(&mut self, state: &State, list: RectF) -> Pane {
        let all = self.columns;
        self.columns = state.dressed(all);
        let path = self.bar(state, RectF::new(list.x, CAPTION_HEIGHT, list.w, BAR));
        let columns = RectF::new(list.x, list.y - HEAD, list.w, HEAD);
        self.head(state, columns);
        let mut rows = self.apart(|draw| {
            for (slot, near) in state.neighbours() {
                draw.neighbour(near, slot, column(state, list, slot));
            }
            draw.list(state, column(state, list, state.slot()));
            // A line before each but the first.
            for slot in 1..=state.neighbours().map(|(slot, _)| slot).max().unwrap_or(0).max(state.slot()) {
                let x = column(state, list, slot).x - 4.0;
                draw.fill(RectF::new(x, list.y, 1.0, list.h), 0.0, draw.theme.palette.border);
            }
        });
        self.look.rows.append(&mut rows);
        let footer = RectF::new(list.x, self.frame.height - FOOTER, list.w, FOOTER);
        self.footer(state, footer);
        self.columns = all;
        Pane { path, columns, list: column(state, list, state.slot()), footer }
    }

    /// Another column than the one in use.
    fn neighbour(&mut self, near: &State, slot: usize, list: RectF) {
        self.near = Some(slot);
        let before = self.look.hits.len();
        self.list(near, list);
        self.near = None;
        let mut hits = self.look.hits.split_off(before);
        // Its bar only shows where one is; the wheel moves it.
        hits.retain(|(_, target)| *target != Target::Bar);
        self.look.hits.extend(hits.into_iter().map(|(rect, target)| (rect, Target::Near(slot, Box::new(target)))));
    }

    /// Whether what is being drawn is not in use, and looks quieter for it.
    fn quiet(&self) -> bool {
        self.there || self.near.is_some()
    }

    /// What `draw` draws, instead of among the rest.
    fn apart(&mut self, draw: impl FnOnce(&mut Self)) -> Vec<DrawOp> {
        let before = self.look.ops.len();
        draw(self);
        self.look.ops.split_off(before)
    }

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
        let hover = match &self.frame.hover {
            Some(Target::There(hover)) if self.there => &**hover,
            Some(Target::There(_)) | None => return false,
            Some(_) if self.there => return false,
            Some(hover) => hover,
        };
        match (hover, self.near) {
            (Target::Near(slot, hover), Some(near)) => *slot == near && **hover == *target,
            (hover, None) => hover == target,
            _ => false,
        }
    }

    /// The background of a row, as in Pop and Flip: tinted with a mark at its left when chosen, ringed when the
    /// keyboard is on it.
    fn back(&mut self, rect: RectF, chosen: bool, keyboard: bool, pointed: bool) {
        let p = &self.theme.palette;
        let radius = (self.theme.radius * 0.6).round().min(rect.h / 2.0);
        let rect = rect.inset(1.0);
        if chosen {
            // Without the accent where the keyboard is not.
            let (tint, mark) = if self.quiet() {
                (p.raised.with_alpha(20), p.text_muted)
            } else {
                (p.accent.with_alpha(34), p.accent)
            };
            self.fill(rect, radius, tint);
            self.fill(RectF::new(rect.x, rect.y + rect.h / 4.0, 3.0, rect.h / 2.0), 1.5, mark);
        } else if pointed {
            self.fill(rect, radius, p.raised.with_alpha(16));
        }
        if keyboard && self.frame.active && !self.quiet() {
            let ring = rect.inset(1.0);
            self.look.ops.push(DrawOp::Stroke { rect: ring, radius, colour: p.focus, width: 2.0 });
        }
    }

    fn tabs(&mut self, state: &State) {
        let p = self.theme.palette;
        let tabs = state.shown_tabs();
        let size = (self.frame.width, self.frame.height);
        let (places, plus) = tab_places(state, size);
        let beside = tabs_beside(state, size);
        if let Some((top, _)) = beside.filter(|_| places.len() < tabs.len()) {
            // Where in all of them those in sight are.
            let (high, all) = (plus.y - TAB_GAP - top, tabs.len() as f32);
            let y = top + high * state.tabs.first() as f32 / all;
            let thumb = RectF::new(SIDEBAR - 7.0, y, 3.0, high * places.len() as f32 / all);
            self.fill(thumb, 1.5, p.text_muted.with_alpha(110));
        }
        const EDGE: f32 = 8.0;
        const MARK: f32 = 16.0;
        for (i, rect) in places {
            let (tab, shown) = (&tabs[i], i == state.tabs.at());
            let pointed = [Target::Tab(i), Target::CloseTab(i)].iter().any(|target| self.hovers(target));
            if shown {
                self.fill(rect, 8.0, p.raised.with_alpha(28));
            } else if pointed {
                self.fill(rect, 8.0, p.raised.with_alpha(16));
            }
            self.look.hits.push((rect, Target::Tab(i)));
            let mark = RectF::new(rect.x + EDGE, rect.y, MARK, rect.h);
            let pins = shown && self.hovers(&Target::Pin);
            let icon = match (tab.pinned, pins) {
                (true, true) => glyph::UNPIN,
                (true, false) | (false, true) => glyph::PIN,
                (false, false) => glyph::FOLDER,
            };
            self.icon(mark, icon, 12.0, if shown { p.accent } else { p.text_muted });
            if shown {
                self.look.hits.push((RectF::new(rect.x + EDGE - 4.0, rect.y, MARK + 8.0, rect.h), Target::Pin));
            }
            let mut right = rect.right() - EDGE;
            if !tab.pinned && rect.w >= TAB_CLOSES && (shown || pointed) {
                let close = RectF::new(rect.right() - 24.0, rect.y + 4.0, 20.0, 20.0);
                if self.hovers(&Target::CloseTab(i)) {
                    self.fill(close, 6.0, p.raised.with_alpha(28));
                }
                self.icon(close, glyph::CLOSE, 8.0, p.text_muted);
                self.look.hits.push((close, Target::CloseTab(i)));
                right = close.x - 2.0;
            }
            let x = mark.right() + 6.0;
            let room = RectF::new(x, rect.y, (right - x).max(0.0), rect.h);
            match state.tabs.naming.as_ref().filter(|_| shown) {
                Some(name) => {
                    let font = self.font(TextSize::Caption);
                    let caret = font.size * 1.4;
                    self.look.ops.extend(name.draw(room, caret, &font, p.accent, self.theme, self.measure));
                }
                None => {
                    let colour = if shown { p.text } else { p.text_muted };
                    self.text(room, tab.title.clone(), TextSize::Caption, colour);
                }
            }
        }
        let pointed = self.hovers(&Target::NewTab);
        self.back(plus, false, false, pointed);
        if beside.is_some() {
            self.icon(RectF::new(plus.x + EDGE, plus.y, MARK, plus.h), glyph::ADD, 11.0, p.text_muted);
            let x = plus.x + EDGE + MARK + 6.0;
            let room = RectF::new(x, plus.y, plus.right() - EDGE - x, plus.h);
            self.text(room, "New tab", TextSize::Caption, p.text_muted);
        } else {
            self.icon(plus, glyph::ADD, 11.0, p.text_muted);
        }
        self.look.hits.push((plus, Target::NewTab));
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

        let here = state.at_place();
        let size = (self.frame.width, self.frame.height);
        let seen = places_seen(state, size);
        if over_places(state, size, 0.0, CAPTION_HEIGHT) {
            let (high, all) = (place_rects(state, size).1 - PLACES_FROM, state.places.len() as f32);
            let y = PLACES_FROM + high * state.above.round() as f32 / all;
            let thumb = RectF::new(SIDEBAR - 7.0, y, 3.0, high * seen.len() as f32 / all);
            self.fill(thumb, 1.5, p.text_muted.with_alpha(110));
        }
        self.slot(state, &seen);
        for (i, rect) in seen {
            let place = &state.places[i];
            let target = Target::Place(i);
            let (chosen, pointed) = (here == Some(i), self.hovers(&target));
            self.back(rect, chosen, state.area == Area::Places && state.place == i, pointed);
            let colour = if chosen { p.accent } else { p.text_muted };
            self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), place_glyph(place), 15.0, colour);
            let x = rect.x + INSET + ICON + 10.0;
            let room = RectF::new(x, rect.y, rect.right() - INSET - x, rect.h);
            if let Some(name) = state.naming_at(i) {
                let font = self.font(TextSize::Body);
                let caret = font.size * 1.4;
                self.look.ops.extend(name.draw(room, caret, &font, p.accent, self.theme, self.measure));
            } else {
                self.text(room, place.name.clone(), TextSize::Body, p.text);
            }
            self.look.hits.push((rect, target));
        }
    }

    /// The line where a folder that is carried would go among the places in sight.
    fn slot(&mut self, state: &State, seen: &[(usize, RectF)]) {
        let carried = state.carry.as_ref().filter(|carry| carry.moved);
        let carried = carried.and_then(|carry| Some((carry.group, carry.slot?)));
        let kept = || Some((Group::Favourite, state.keeps_at()?));
        let Some((group, slot)) = carried.or_else(kept) else { return };
        let y = slot_line(state, seen, group, slot);
        self.fill(RectF::new(PAD, y - 1.0, SIDEBAR - 2.0 * PAD, 2.0), 1.0, self.theme.palette.accent);
    }

    /// What can be done with a place or a button, under it.
    fn menu(&mut self, state: &State) {
        let Some((_, target, on)) = state.menu_at() else { return };
        let of = self.look.hits.iter().find(|(_, known)| *known == target).map(|(rect, _)| *rect);
        let (x, under) = of.map_or((PAD, CAPTION_HEIGHT), |rect| (rect.x, rect.bottom()));
        let lines = state.menu_lines();
        let height = lines.len() as f32 * OFFER + 2.0 * PANEL_EDGE;
        let x = x.min(self.frame.width - MENU - PANEL_EDGE);
        let y = (under + 2.0).min(self.frame.height - height - PANEL_EDGE);
        let panel = RectF::new(x, y, MENU, height);
        self.panel(panel);
        self.look.hits.push((panel, Target::Menu));
        let mut rect = RectF::new(panel.x + PANEL_EDGE, panel.y + PANEL_EDGE, panel.w - 2.0 * PANEL_EDGE, OFFER);
        for (i, (_, words, key)) in lines.into_iter().enumerate() {
            self.line(rect, rect.x + INSET, words, key, on == i, Target::Line(i));
            rect.y += OFFER;
        }
    }

    /// A line of a menu, its words from `x` on, with the key that does the same.
    fn line(&mut self, rect: RectF, x: f32, words: &str, key: &str, keyboard: bool, target: Target) {
        let p = self.theme.palette;
        let pointed = self.hovers(&target);
        self.back(rect, false, keyboard, pointed);
        let wide = self.measure.text(key, &self.font(TextSize::Caption)).0 + 2.0;
        let after = RectF::new(rect.right() - INSET - wide, rect.y, wide, rect.h);
        self.text(after, key, TextSize::Caption, p.text_muted);
        self.text(RectF::new(x, rect.y, after.x - x - INSET, rect.h), words, TextSize::Body, p.text);
        self.look.hits.push((rect, target));
    }

    /// The list of actions: whole in the middle of the window with a field to find one in, or short beside the pointer or
    /// the row with the cursor in `list`.
    fn actions(&mut self, state: &State, list: RectF) {
        let Some(actions) = state.actions() else { return };
        let p = self.theme.palette;
        let all = state.listed_actions();
        let (width, height) = (self.frame.width, self.frame.height);
        let whole = actions.at == At::Middle;
        let head = if whole { ACTIONS_ABOUT + ACTIONS_FIELD + 4.0 } else { 0.0 };
        // Where it begins, or in a window too low for that as far up as it has to.
        let top = if whole { CAPTION_HEIGHT + (height * 0.08).round() } else { CAPTION_HEIGHT };
        let room = height - top - PAD - 2.0 * PANEL_EDGE - head;
        let fits = ((room / OFFER) as usize).max(1);
        let fits = if whole { fits.min(ACTIONS_SEEN) } else { fits }.min(all.len());
        let high = head + fits.max(usize::from(whole)) as f32 * OFFER + 2.0 * PANEL_EDGE;
        let wide = if whole { ACTIONS.0 } else { ACTIONS.1 }.min(width - 2.0 * PAD);
        let panel = self.menu_panel(state, actions.at, list, (wide, high), Target::Actions);
        let mut rect = RectF::new(panel.x + PANEL_EDGE, panel.y + PANEL_EDGE, panel.w - 2.0 * PANEL_EDGE, OFFER);
        if whole {
            let about = RectF { x: rect.x + INSET, w: rect.w - 2.0 * INSET, h: ACTIONS_ABOUT, ..rect };
            let hint = "Ctrl+B: on the bar";
            let wide = self.measure.text(hint, &self.font(TextSize::Caption)).0 + 2.0;
            let left = RectF { w: about.w - wide - INSET, ..about };
            self.text(left, state.subject(), TextSize::Caption, p.text_muted);
            let right = RectF { x: about.right() - wide, w: wide, ..about };
            self.text(right, hint, TextSize::Caption, p.text_muted);
            let field = RectF { y: rect.y + ACTIONS_ABOUT, h: ACTIONS_FIELD, ..rect };
            // Without a ring: the line below has that, and shows what Enter does.
            self.fill(field, (self.theme.radius * 0.6).round(), p.raised.with_alpha(16));
            self.icon(RectF { x: field.x + INSET, w: ICON, ..field }, glyph::SEARCH, 14.0, p.text_muted);
            let inside = RectF::new(field.x + NAME_FROM, field.y, field.w - NAME_FROM - INSET, field.h);
            if actions.text.is_empty() {
                // Clear of the caret.
                let hint = RectF::new(inside.x + 5.0, inside.y, inside.w - 5.0, inside.h);
                self.text(hint, "What to do", TextSize::Body, p.text_muted);
            }
            let font = self.font(TextSize::Body);
            let caret = font.size * 1.4;
            self.look.ops.extend(actions.text.draw(inside, caret, &font, p.accent, self.theme, self.measure));
            rect.y += head;
            if all.is_empty() {
                let none = RectF { x: about.x, w: about.w, ..rect };
                self.text(none, "Nothing is called that", TextSize::Body, p.text_muted);
            }
        }
        let on = state.action_on().and_then(|on| all.iter().position(|action| *action == on));
        let from = self.first_seen(panel, rect.y, on.unwrap_or(0), fits, all.len());
        for (i, action) in all.into_iter().enumerate().skip(from).take(fits) {
            let sign = RectF::new(rect.x + INSET, rect.y, ICON, rect.h);
            let words = state.action_words(action);
            self.line(rect, rect.x + NAME_FROM, &words, &state.key_words(action), on == Some(i), Target::Act(action));
            self.icon(sign, action_glyph(action), 14.0, p.text_muted);
            rect.y += OFFER;
        }
    }

    /// The panel of a menu as large as `size`, where it was asked for, as far as the window has room there.
    fn menu_panel(&mut self, state: &State, at: At, list: RectF, (wide, high): (f32, f32), target: Target) -> RectF {
        let (width, height) = (self.frame.width, self.frame.height);
        let (x, y) = match at {
            At::Middle => ((width - wide) / 2.0, CAPTION_HEIGHT + (height * 0.08).round()),
            At::Pointer(x, y) => (x, y),
            At::Cursor => beside_cursor(&self.look.hits, state, list),
        };
        let x = x.min(width - wide - PANEL_EDGE).max(PANEL_EDGE);
        let y = y.min(height - high - PANEL_EDGE).max(CAPTION_HEIGHT);
        let panel = RectF::new(x.round(), y.round(), wide, high);
        self.panel(panel);
        self.look.hits.push((panel, target));
        panel
    }

    /// Of `count` lines in `panel` from `y` on, of which so many fit, the first to be in sight for the one at `on` to be so
    /// too: in the middle, as long as there are more on both sides. Shows how far down that is.
    fn first_seen(&mut self, panel: RectF, y: f32, on: usize, fits: usize, count: usize) -> usize {
        let from = on.saturating_sub(fits / 2).min(count - fits);
        if fits < count {
            let high = fits as f32 * OFFER;
            let thumb = (high * fits as f32 / count as f32).max(24.0);
            let down = (high - thumb) * from as f32 / (count - fits) as f32;
            let colour = self.theme.palette.raised.with_alpha(60);
            self.fill(RectF::new(panel.right() - 4.0, y + down, 2.0, thumb), 1.0, colour);
        }
        from
    }

    /// The programs to open a file with, where that was asked for.
    fn programs(&mut self, state: &State, list: RectF) {
        let Some(programs) = state.programs() else { return };
        let p = self.theme.palette;
        let lines = programs.lines();
        let room = self.frame.height - CAPTION_HEIGHT - PAD - 2.0 * PANEL_EDGE - ACTIONS_ABOUT;
        let fits = ((room / OFFER) as usize).max(1).min(lines.len());
        let high = ACTIONS_ABOUT + fits.max(1) as f32 * OFFER + 2.0 * PANEL_EDGE;
        let wide = ACTIONS.1.min(self.frame.width - 2.0 * PAD);
        let panel = self.menu_panel(state, programs.at, list, (wide, high), Target::Programs);
        let mut rect = RectF::new(panel.x + PANEL_EDGE, panel.y + PANEL_EDGE, panel.w - 2.0 * PANEL_EDGE, OFFER);
        let about = RectF { x: rect.x + INSET, w: rect.w - 2.0 * INSET, h: ACTIONS_ABOUT, ..rect };
        // The name last, since it may be cut off.
        self.text(about, format!("Open with   ·   {}", programs.name()), TextSize::Caption, p.text_muted);
        rect.y += ACTIONS_ABOUT;
        if lines.is_empty() {
            let words = RectF { x: about.x, w: about.w, ..rect };
            self.text(words, "Looking for programs…", TextSize::Body, p.text_muted);
            return;
        }
        let from = self.first_seen(panel, rect.y, programs.line, fits, lines.len());
        for (i, words) in lines.iter().enumerate().skip(from).take(fits) {
            let sign = RectF::new(rect.x + INSET, rect.y, ICON, rect.h);
            self.line(rect, rect.x + NAME_FROM, words, "", programs.line == i, Target::Program(i));
            let glyph = if *words == Programs::OTHER { glyph::MORE } else { glyph::APP };
            self.icon(sign, glyph, 14.0, p.text_muted);
            rect.y += OFFER;
        }
    }

    /// A panel for a question in the middle of the window, with `title` and what it is about.
    fn asked(&mut self, (wide, high): (f32, f32), title: &str, what: &str) -> RectF {
        let p = self.theme.palette;
        let w = wide.min(self.frame.width - 2.0 * PAD);
        let (x, y) = ((self.frame.width - w) / 2.0, ((self.frame.height - high) * 0.4).max(CAPTION_HEIGHT));
        let panel = RectF::new(x.round(), y.round(), w, high);
        self.panel(panel);
        let line = |y: f32, h: f32| RectF::new(panel.x + QUESTION_EDGE, panel.y + y, w - 2.0 * QUESTION_EDGE, h);
        let font = Font::heading(self.theme, TextSize::Subtitle);
        let text = title.into();
        self.look.ops.push(DrawOp::Text { rect: line(12.0, 24.0), text, font, colour: p.text, centre: false });
        if !what.is_empty() {
            self.text(line(40.0, 22.0), what, TextSize::Body, p.text);
        }
        panel
    }

    /// Takes the clicks on all of the window but its own buttons.
    fn cover(&mut self, target: &Target) {
        let (w, h) = (self.frame.width, self.frame.height);
        let free = w - CAPTION_BUTTON * CaptionButton::ALL.len() as f32;
        self.look.hits.push((RectF::new(0.0, 0.0, free, CAPTION_HEIGHT), target.clone()));
        self.look.hits.push((RectF::new(0.0, CAPTION_HEIGHT, w, h - CAPTION_HEIGHT), target.clone()));
    }

    /// Other names for many files: the rule, and below it what each would be called.
    fn many(&mut self, state: &State) {
        let Some(many) = &state.many else { return };
        let p = self.theme.palette;
        self.cover(&Target::Many(Part::Panel));
        let (fits, signs) = many_room(state, self.frame.height);
        let lines = if signs { 2.0 } else { 1.0 } * MANY_LINE;
        let high = MANY_FROM + MANY_FIELD + 4.0 + lines + fits as f32 * MANY_NEW + MANY_FOOT;
        let panel = self.asked((MANY, high), &many.title(), "");
        let (x, w) = (panel.x + QUESTION_EDGE, panel.w - 2.0 * QUESTION_EDGE);
        let half = (w - 8.0) / 2.0;
        let mut y = panel.y + MANY_FROM;
        let whole = many.find.is_empty();
        let with = if whole { "New name" } else { "In its place" };
        for (i, (part, editor, hint)) in
            [(Part::Find, &many.find, "Find in the names"), (Part::With, &many.with, with)].into_iter().enumerate()
        {
            let rect = RectF::new(x + i as f32 * (half + 8.0), y, half, MANY_FIELD);
            self.fill(rect, 6.0, p.raised.with_alpha(16));
            let inside = RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, rect.h);
            if editor.is_empty() {
                // Clear of the caret.
                let hint_at = RectF::new(inside.x + 5.0, inside.y, inside.w - 5.0, inside.h);
                self.text(hint_at, hint, TextSize::Body, p.text_muted);
            }
            if many.on == part {
                if self.frame.active {
                    let ring = rect.inset(1.0);
                    self.look.ops.push(DrawOp::Stroke { rect: ring, radius: 6.0, colour: p.focus, width: 2.0 });
                }
                let font = self.font(TextSize::Body);
                let caret = font.size * 1.4;
                self.look.ops.extend(editor.draw(inside, caret, &font, p.accent, self.theme, self.measure));
            } else if !editor.is_empty() {
                self.text(inside, editor.to_string(), TextSize::Body, p.text);
            }
            self.look.hits.push((rect, Target::Many(part)));
        }
        y += MANY_FIELD + 4.0;

        // What can be pressed ends where the panel does.
        let mut line = RectF::new(x - INSET, y, w + 2.0 * INSET, MANY_LINE);
        let letters = format!("Letters: {}", many.letters.words());
        self.word(&mut line, &letters, None, p.text, many.on == Part::Letters, Part::Letters);
        let mark = if many.extension { (glyph::CHECKED, p.accent) } else { (glyph::UNCHECKED, p.text_muted) };
        self.word(&mut line, "Extensions too", Some(mark), p.text, many.on == Part::Extension, Part::Extension);
        y += MANY_LINE;
        if signs {
            let mut line = RectF::new(x - INSET, y, w + 2.0 * INSET, MANY_LINE);
            for (words, part) in
                [("Number {01}", Part::Number), ("Date {date}", Part::Date), ("Old name {name}", Part::Name)]
            {
                self.word(&mut line, words, None, p.text_muted, false, part);
            }
            y += MANY_LINE;
        }

        let from = many.first().min(many.all.len().saturating_sub(fits));
        for (i, new) in many.all.iter().skip(from).take(fits).enumerate() {
            let at = |x: f32, w: f32| RectF::new(x, y + i as f32 * MANY_NEW, w, MANY_NEW);
            let old = match new.folder() {
                Some(folder) => format!("{}   ·   {}", new.old, folder.display()),
                None => new.old.clone(),
            };
            self.text(at(x, half - 4.0), old, TextSize::Body, p.text_muted);
            let (words, colour) = match &new.problem {
                // The reason first, since a long name is cut off.
                Some(problem) => (format!("{problem}   ·   {}", new.name), p.warning),
                None => (new.name.clone(), if new.changes() { p.text } else { p.text_muted }),
            };
            self.text(at(x + half + 8.0, half), words, TextSize::Body, colour);
        }
        if many.all.len() > fits {
            let high = fits as f32 * MANY_NEW;
            let thumb = (high * fits as f32 / many.all.len() as f32).max(MANY_NEW.min(high));
            let down = (high - thumb) * from as f32 / (many.all.len() - fits) as f32;
            self.fill(RectF::new(panel.right() - 5.0, y + down, 2.0, thumb), 1.0, p.raised.with_alpha(60));
        }

        let go = if many.changes > 0 { format!("Rename {}", many.changes) } else { "Rename".into() };
        let mut right = panel.right() - QUESTION_EDGE + INSET;
        let foot = panel.bottom() - 10.0 - PLACE;
        for (words, part, colour) in
            [("Cancel", Part::Cancel, p.text), (&go, Part::Go, if many.may_go() { p.accent } else { p.text_muted })]
        {
            let wide = self.measure.text(words, &self.font(TextSize::Body)).0 + 2.0 + 2.0 * INSET;
            right -= wide;
            let mut rect = RectF::new(right, foot, wide, PLACE);
            self.word(&mut rect, words, None, colour, many.on == part, part);
            right -= 4.0;
        }
        let state = RectF::new(x, foot, (right - x).max(0.0), PLACE);
        let colour = if many.wrong > 0 { p.warning } else { p.text_muted };
        self.text(state, many.state(), TextSize::Caption, colour);
    }

    /// Words of the panel for renaming many that can be pressed, at the left of `room`, which is less by them then.
    fn word(
        &mut self,
        room: &mut RectF,
        words: &str,
        mark: Option<(char, Rgba)>,
        colour: Rgba,
        keyboard: bool,
        part: Part,
    ) {
        let sign = if mark.is_some() { ICON + 6.0 } else { 0.0 };
        let wide = self.measure.text(words, &self.font(TextSize::Body)).0 + 2.0 + 2.0 * INSET + sign;
        let rect = RectF::new(room.x, room.y, wide.min(room.w), room.h);
        if rect.w <= 2.0 * INSET {
            return;
        }
        let target = Target::Many(part);
        let pointed = self.hovers(&target);
        self.back(rect, false, keyboard, pointed);
        if let Some((glyph, colour)) = mark {
            self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), glyph, 14.0, colour);
        }
        let text = RectF::new(rect.x + INSET + sign, rect.y, (rect.w - 2.0 * INSET - sign).max(0.0), rect.h);
        self.text(text, words, TextSize::Body, colour);
        self.look.hits.push((rect, target));
        (room.x, room.w) = (rect.right(), room.w - rect.w);
    }

    /// The answers at the lower right of `panel`, each with whether it cannot be undone; `line` has the keyboard.
    fn answers(&mut self, panel: RectF, answers: &[(&str, bool)], line: usize, target: fn(usize) -> Target) {
        let p = self.theme.palette;
        let mut right = panel.right() - QUESTION_EDGE + INSET;
        for (i, &(answer, for_good)) in answers.iter().enumerate().rev() {
            let wide = self.measure.text(answer, &self.font(TextSize::Body)).0 + 2.0 + 2.0 * INSET;
            let rect = RectF::new(right - wide, panel.bottom() - 12.0 - PLACE, wide, PLACE);
            let target = target(i);
            let pointed = self.hovers(&target);
            self.back(rect, false, line == i, pointed);
            let room = RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, rect.h);
            self.text(room, answer, TextSize::Body, if for_good { p.warning } else { p.text });
            self.look.hits.push((rect, target));
            right = rect.x - 4.0;
        }
    }

    /// The question whether to delete for good, or every copy.
    fn question(&mut self, state: &State) {
        let Some(question) = &state.question else { return };
        let panel = self.asked(QUESTION, question.title(), &question.what);
        self.look.hits.push((panel, Target::Question));
        let rect = RectF::new(panel.x + QUESTION_EDGE, panel.y + 62.0, panel.w - 2.0 * QUESTION_EDGE, 20.0);
        self.text(rect, question.more, TextSize::Caption, self.theme.palette.text_muted);
        let [keep, delete] = question.answers();
        self.answers(panel, &[(keep, false), (delete, true)], question.line, Target::Answer);
    }

    /// The question what to do where a name is taken, with both files side by side. Nothing else can be pressed meanwhile.
    fn taken(&mut self, state: &State) {
        let Some(taken) = &state.tabs.taken else { return };
        let p = self.theme.palette;
        let clash = &taken.clash;
        self.cover(&Target::Taken);
        let h = self.frame.height;
        let others = taken.others();
        let least = TAKEN.1 + TAKEN.2 + 4.0 + if others.is_some() { OTHERS } else { 0.0 } + 4.0 + PLACE + 12.0;
        let more = taken.more();
        let lines = more.len() as f32 * MORE_LINE;
        // In the lowest windows only what can be pressed.
        let explains = least + lines <= h - CAPTION_HEIGHT;
        let high = if explains { least + lines } else { least };
        let panel = self.asked((TAKEN.0, high), Taken::TITLE, &taken.name());
        let (x, w) = (panel.x + QUESTION_EDGE, panel.w - 2.0 * QUESTION_EDGE);
        let half = (w - 12.0) / 2.0;
        let coming = if clash.moves { "To be moved" } else { "To be copied" };
        for (i, (title, entry, other)) in
            [("Here now", &clash.here, &clash.comes), (coming, &clash.comes, &clash.here)].into_iter().enumerate()
        {
            let box_ = RectF::new(x + i as f32 * (half + 12.0), panel.y + TAKEN.1, half, TAKEN.2);
            self.fill(box_, 8.0, p.raised.with_alpha(14));
            let line = |i: f32| RectF::new(box_.x + INSET, box_.y + 4.0 + i * 18.0, box_.w - 2.0 * INSET, 18.0);
            self.text(line(0.0), title, TextSize::Caption, p.text_muted);
            let [date, size] = sides(entry, other, self.frame.date);
            self.text(line(1.0), date, TextSize::Caption, p.text);
            self.text(line(2.0), size, TextSize::Caption, p.text);
        }
        let mut y = panel.y + TAKEN.1 + TAKEN.2 + 4.0;
        let answers = taken.answers();
        let for_good = clash.replace == Replace::ForGood;
        if explains {
            let colour = if for_good { p.warning } else { p.text_muted };
            for words in more {
                self.text(RectF::new(x, y, w, MORE_LINE), words, TextSize::Caption, colour);
                y += MORE_LINE;
            }
        }
        if let Some(words) = others {
            let target = Target::Settle(answers.len());
            let rect = RectF::new(x - INSET, y, w + 2.0 * INSET, OTHERS - 2.0);
            let pointed = self.hovers(&target);
            self.back(rect, false, taken.line == answers.len(), pointed);
            let (mark, colour) = if taken.all { (glyph::CHECKED, p.accent) } else { (glyph::UNCHECKED, p.text_muted) };
            self.icon(RectF::new(x, rect.y, ICON, rect.h), mark, 14.0, colour);
            let room = RectF::new(x + ICON + 8.0, rect.y, w - ICON - 8.0, rect.h);
            self.text(room, words, TextSize::Body, p.text);
            self.look.hits.push((rect, target));
        }
        let words: Vec<_> =
            answers.iter().map(|(answer, words)| (*words, for_good && *answer == Answer::Replace)).collect();
        self.answers(panel, &words, taken.line, Target::Settle);
    }

    /// The folder that is carried, beside the pointer.
    fn carried(&mut self, state: &State) {
        let Some(carry) = state.carry.as_ref().filter(|carry| carry.moved) else { return };
        let p = self.theme.palette;
        let wide = NAME_FROM + self.measure.text(&carry.name, &self.font(TextSize::Body)).0 + 2.0 + INSET;
        let rect = RectF::new(carry.at.0 + 12.0, carry.at.1 + 8.0, wide.min(CARRIED), PLACE);
        self.panel(rect);
        let sign = if carry.group == Group::Drive { glyph::DRIVE } else { glyph::FOLDER };
        self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), sign, 15.0, p.accent);
        let room = RectF::new(rect.x + NAME_FROM, rect.y, rect.w - NAME_FROM - INSET, rect.h);
        self.text(room, carry.name.clone(), TextSize::Body, p.text);
    }

    /// A button that is dragged, beside the pointer with what letting go does, and where on the bar it would go.
    fn in_hand(&mut self, state: &State, heads: RectF) {
        let Some(hand) = state.hand.as_ref().filter(|hand| hand.moved) else { return };
        let p = self.theme.palette;
        if let Some(slot) = hand.slot {
            let tools =
                self.look.hits.iter().filter(|(rect, target)| rect.w == STEP && Tool::of_target(target).is_some());
            let at = slot.and_then(|slot| tools.clone().find(|(_, target)| *target == slot.target()));
            let end = || {
                tools.map(|(rect, _)| rect.right()).fold(None, |most: Option<f32>, x| Some(most.unwrap_or(x).max(x)))
            };
            let x = at.map(|(rect, _)| rect.x).or_else(end).unwrap_or(heads.right());
            self.fill(RectF::new(x - 1.0, CAPTION_HEIGHT + 8.0, 2.0, BAR - 16.0), 1.0, p.accent);
        }
        let words = match (hand.slot.is_some(), hand.listed) {
            (true, _) => state.tool_words(hand.tool),
            (false, true) => "Drag it onto the bar above the list".into(),
            (false, false) => "Take it off the bar".into(),
        };
        let wide = NAME_FROM + self.measure.text(&words, &self.font(TextSize::Body)).0 + 2.0 + INSET;
        let x = (hand.at.0 + 12.0).min(self.frame.width - wide - PANEL_EDGE).max(PANEL_EDGE);
        let rect = RectF::new(x, (hand.at.1 + 16.0).min(self.frame.height - PLACE), wide, PLACE);
        self.panel(rect);
        self.sign(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), hand.tool, state, p.accent);
        let room = RectF::new(rect.x + NAME_FROM, rect.y, rect.w - NAME_FROM - INSET, rect.h);
        self.text(room, words, TextSize::Body, p.text);
    }

    /// The sign of a button in the middle of `rect`.
    fn sign(&mut self, rect: RectF, tool: Tool, state: &State, colour: Rgba) {
        match tool {
            Tool::View => self.kinds(rect, state.next_kind(), colour),
            Tool::Does(Action::Rows) => self.kinds(rect, Kind::Details, colour),
            Tool::Does(Action::Grid) => self.kinds(rect, Kind::Grid, colour),
            Tool::Does(Action::InColumns) => self.kinds(rect, Kind::Columns, colour),
            Tool::Does(Action::Split) => {
                // Two folders side by side; the icon font has nothing like it.
                let (w, h) = (15.0, 12.0);
                let sheet = RectF::new(rect.x + (rect.w - w) / 2.0, rect.y + (rect.h - h) / 2.0, w, h);
                self.look.ops.push(DrawOp::Stroke { rect: sheet, radius: 2.0, colour, width: 1.0 });
                self.fill(RectF::new(sheet.x + 7.0, sheet.y, 1.0, h), 0.0, colour);
            }
            Tool::Does(action) => self.icon(rect, action_glyph(action), 13.0, colour),
        }
    }

    /// Files that are dragged over the window: what they would go into, and what letting go does, beside the pointer.
    fn dragged(&mut self, state: &State) {
        let Some((drag, (words, does))) = state.dragged().zip(state.drag_words()) else { return };
        let p = self.theme.palette;
        let on = drag.on.as_ref();
        let into = self.look.hits.iter().rev().find(|(_, target)| Some(target) == on).map(|(rect, _)| *rect);
        if let Some(rect) = into {
            let mut inner = on.map(Target::inner);
            if let Some(Target::Near(_, near)) = inner {
                inner = Some(near);
            }
            let whole = inner == Some(&Target::Space);
            let (rect, radius) = if whole { (rect, 6.0) } else { (rect.inset(1.0), (rect.h / 2.0).min(10.0)) };
            if !whole {
                self.fill(rect, radius, p.accent.with_alpha(40));
            }
            let ring = rect.inset(1.0);
            self.look.ops.push(DrawOp::Stroke { rect: ring, radius, colour: p.focus, width: 2.0 });
        }
        let wide = self.measure.text(&words, &self.font(TextSize::Body)).0 + 2.0 + 2.0 * INSET;
        let wide = wide.min(DRAGGED).min(self.frame.width - 2.0 * PANEL_EDGE);
        // On the other side of the pointer where there is no room left.
        let x = if drag.at.0 + 12.0 + wide > self.frame.width { drag.at.0 - 12.0 - wide } else { drag.at.0 + 12.0 };
        let rect = RectF::new(x.max(PANEL_EDGE), (drag.at.1 + 16.0).min(self.frame.height - PLACE), wide, PLACE);
        self.panel(rect);
        let room = RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, rect.h);
        self.text(room, words, TextSize::Body, if does { p.text } else { p.text_muted });
    }

    /// Back, forward and up, then the path, or the field it is typed in, whose place this gives. When the path is too
    /// long its first folders go, never the one shown.
    fn bar(&mut self, state: &State, mut rect: RectF) -> RectF {
        let p = self.theme.palette;
        let mut x = rect.x;
        let place = |rect: RectF| RectF::new(rect.right(), rect.y + (rect.h - STEP) / 2.0, STEP, STEP);
        let mut shown = 0;
        if self.two {
            rect.w -= STEP;
            shown = 1;
            let button = place(rect);
            let pointed = self.hovers(&Target::ClosePane);
            self.back(button, false, false, pointed);
            self.icon(button, glyph::CLOSE, 9.0, p.text_muted);
            self.look.hits.push((button, Target::ClosePane));
        }
        let tools = std::mem::take(&mut self.tools);
        for &tool in tools.iter().rev() {
            match tool {
                Tool::Does(Action::Find) if state.search.is_some() => continue,
                Tool::Does(Action::Split) if self.two || !room_for_two(state, self.frame.width) => continue,
                // The path goes before all but two.
                _ if shown >= 2 && rect.w < FINDS => break,
                _ => {}
            }
            rect.w -= STEP;
            shown += 1;
            let button = place(rect);
            let target = tool.target();
            // What the window knows is in the folder in use.
            let may = self.there || state.may(tool);
            let pointed = may && self.hovers(&target);
            self.back(button, false, false, pointed);
            self.sign(button, tool, state, if may { p.text_muted } else { p.text_muted.with_alpha(90) });
            self.look.hits.push((button, target));
        }
        self.tools = tools;
        rect.w -= 4.0;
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
        let field = RectF::new(x, rect.y + 6.0, (rect.right() - x).max(0.0), rect.h - 12.0);
        if let Some(typing) = &state.typing {
            self.fill(field, 8.0, p.raised.with_alpha(16));
            if self.frame.active {
                let ring = field.inset(1.0);
                self.look.ops.push(DrawOp::Stroke { rect: ring, radius: 8.0, colour: p.focus, width: 2.0 });
            }
            let inside = RectF::new(field.x + INSET, field.y, (field.w - 2.0 * INSET).max(0.0), field.h);
            let caret = font.size * 1.4;
            self.look.ops.extend(typing.text.draw(inside, caret, &font, p.accent, self.theme, self.measure));
            return field;
        }
        if let Some(choosing) = &state.choosing {
            self.choosing(choosing, field);
            return field;
        }
        if let Some(search) = &state.search {
            self.search(state, search, field);
            return field;
        }
        // Under the crumbs that lead elsewhere: all that is left opens the path for typing.
        if field.w > 0.0 {
            self.look.hits.push((field, Target::Path));
        }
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
            let colour = if i == last && !self.there { p.text } else { p.text_muted };
            self.text(RectF::new(x + 6.0, button.y, button.w - 6.0, button.h), name, TextSize::Body, colour);
            x += button.w;
            if i < last {
                self.icon(RectF::new(x, rect.y, ARROW, rect.h), glyph::CHEVRON_RIGHT, 8.0, p.text_muted);
                x += ARROW;
            }
        }
        field
    }

    /// The field to choose entries by, in place of the path.
    fn choosing(&mut self, choosing: &Choosing, field: RectF) {
        let p = self.theme.palette;
        self.fill(field, 8.0, p.raised.with_alpha(16));
        if self.frame.active {
            let ring = field.inset(1.0);
            self.look.ops.push(DrawOp::Stroke { rect: ring, radius: 8.0, colour: p.focus, width: 2.0 });
        }
        self.icon(RectF::new(field.x + INSET, field.y, ICON, field.h), glyph::CHECKLIST, 13.0, p.text_muted);
        let x = field.x + INSET + ICON + 6.0;
        let inside = RectF::new(x, field.y, (field.right() - INSET - x).max(0.0), field.h);
        let font = self.font(TextSize::Body);
        if choosing.text.is_empty() {
            let after = RectF { x: inside.x + 3.0, w: (inside.w - 3.0).max(0.0), ..inside };
            let words = "Choose by *.jpg  type:pdf  size:>10MB  date:week";
            self.text(after, words, TextSize::Body, p.text_muted);
        }
        let caret = font.size * 1.4;
        self.look.ops.extend(choosing.text.draw(inside, caret, &font, p.accent, self.theme, self.measure));
    }

    /// The field to find files with, in place of the path.
    fn search(&mut self, state: &State, search: &Search, field: RectF) {
        let p = self.theme.palette;
        self.fill(field, 8.0, p.raised.with_alpha(16));
        if search.typing && self.frame.active && !self.there {
            let ring = field.inset(1.0);
            self.look.ops.push(DrawOp::Stroke { rect: ring, radius: 8.0, colour: p.focus, width: 2.0 });
        }
        self.look.hits.push((field, Target::Search));
        self.icon(RectF::new(field.x + INSET, field.y, ICON, field.h), glyph::SEARCH, 13.0, p.text_muted);
        let close = RectF::new(field.right() - field.h, field.y, field.h, field.h);
        let pointed = self.hovers(&Target::SearchClose);
        self.icon(close, glyph::CLOSE, 9.0, if pointed { p.text } else { p.text_muted });
        self.look.hits.push((close, Target::SearchClose));
        let x = field.x + INSET + ICON + 6.0;
        let inside = RectF::new(x, field.y, (close.x - x).max(0.0), field.h);
        let font = self.font(TextSize::Body);
        if search.text.is_empty() {
            let words = format!("Find in {} and below, also by text:hello  type:pdf  size:>10MB", state.title());
            let after = RectF { x: inside.x + 3.0, w: (inside.w - 3.0).max(0.0), ..inside };
            self.text(after, words, TextSize::Body, p.text_muted);
        }
        if search.typing {
            let caret = font.size * 1.4;
            self.look.ops.extend(search.text.draw(inside, caret, &font, p.accent, self.theme, self.measure));
        } else if !search.text.is_empty() {
            self.text(inside, search.text.to_string(), TextSize::Body, p.text);
        }
    }

    /// The sign for a way to show folders, in the middle of `rect`: four squares, three columns or three lines.
    fn kinds(&mut self, rect: RectF, kind: Kind, colour: Rgba) {
        const SIDE: f32 = 13.0;
        let (x, y) = (rect.x + ((rect.w - SIDE) / 2.0).floor(), rect.y + ((rect.h - SIDE) / 2.0).floor());
        match kind {
            Kind::Grid => {
                for (dx, dy) in [(0.0, 0.0), (8.0, 0.0), (0.0, 8.0), (8.0, 8.0)] {
                    self.fill(RectF::new(x + dx, y + dy, 5.0, 5.0), 1.0, colour);
                }
            }
            Kind::Columns => {
                for dx in [0.0, 5.0, 10.0] {
                    self.fill(RectF::new(x + dx, y, 3.0, SIDE), 1.0, colour);
                }
            }
            Kind::Details => {
                for dy in [1.0, 6.0, 11.0] {
                    self.fill(RectF::new(x, y + dy, SIDE, 1.0), 0.0, colour);
                }
            }
        }
    }

    /// The icon of `entry` in the middle of `rect`, `side` wide and high: its own or that of its kind.
    fn entry_icon(&mut self, state: &State, entry: &Entry, rect: RectF, side: f32) {
        if let Some(picture) = state.icon(entry) {
            // On whole pixels, for which it was made.
            let whole = |at: f32| (at * self.frame.scale).round() / self.frame.scale;
            let x = whole(rect.x + (rect.w - side) / 2.0);
            let place = RectF::new(x, whole(rect.y + (rect.h - side) / 2.0), side, side);
            self.look.ops.push(DrawOp::Picture { rect: place, radius: 0.0, picture: picture.clone() });
            return;
        }
        let (icon, mut tint) = glyph_of(entry, self.theme);
        if state.is_faint(entry) {
            tint = tint.with_alpha(120);
        }
        self.icon(rect, icon, (side * 0.88).round(), tint);
    }

    /// The field in which another name is typed, over the old one.
    fn name_field(&mut self, name: &Editor, rect: RectF) {
        let p = self.theme.palette;
        self.fill(rect, 6.0, p.surface.with_alpha(255));
        self.fill(rect, 6.0, p.raised.with_alpha(16));
        if self.frame.active {
            let ring = rect.inset(1.0);
            self.look.ops.push(DrawOp::Stroke { rect: ring, radius: 6.0, colour: p.focus, width: 2.0 });
        }
        let font = self.font(TextSize::Body);
        let caret = font.size * 1.4;
        let inside = RectF::new(rect.x + 6.0, rect.y, (rect.w - 12.0).max(0.0), rect.h);
        self.look.ops.extend(name.draw(inside, caret, &font, p.accent, self.theme, self.measure));
    }

    /// An entry as a tile: a large icon and its name in at most two lines.
    fn tile(&mut self, state: &State, entry: &Entry, rect: RectF, keyboard: bool, pointed: bool) {
        let p = self.theme.palette;
        let radius = (self.theme.radius * 0.6).round();
        let tile = rect.inset(2.0);
        if entry.chosen {
            let tint = if self.there { p.raised.with_alpha(24) } else { p.accent.with_alpha(40) };
            self.fill(tile, radius, tint);
        } else if pointed {
            self.fill(tile, radius, p.raised.with_alpha(16));
        }
        if keyboard && self.frame.active && !self.there {
            self.look.ops.push(DrawOp::Stroke { rect: tile.inset(1.0), radius, colour: p.focus, width: 2.0 });
        }
        const TOP: f32 = 8.0;
        let side = if state.is_pictured(entry) && state.icon(entry).is_some() { THUMBNAIL } else { TILE_ICON };
        self.entry_icon(state, entry, RectF::new(tile.x, tile.y + TOP, tile.w, THUMBNAIL), side);
        let font = self.font(TextSize::Body);
        let colour = if state.is_faint(entry) { p.text_muted } else { p.text };
        let high = 18.0;
        let line = RectF::new(tile.x + 6.0, tile.y + TOP + THUMBNAIL + 6.0, tile.w - 12.0, high);
        if let Some((_, name)) = state.renaming().filter(|(at, _)| keyboard && *entry == state.entries[*at]) {
            self.name_field(name, RectF::new(tile.x + 2.0, line.y - 3.0, tile.w - 4.0, 24.0));
            return;
        }
        let (first, second) =
            two_lines(&entry.name, line.w, |letter| self.frame.letters.width(letter, &font, self.measure));
        for (text, y) in [(first, line.y), (second, line.y + high)] {
            if !text.is_empty() {
                let (rect, text) = (RectF { y, ..line }, text.to_string());
                self.look.ops.push(DrawOp::Text { rect, text, font: font.clone(), colour, centre: true });
            }
        }
    }

    /// The background of something that lies over the list.
    fn panel(&mut self, rect: RectF) {
        let p = self.theme.palette;
        let radius = (self.theme.radius * 0.6).round() + PANEL_EDGE;
        self.fill(rect, radius, p.surface.with_alpha(255));
        self.fill(rect, radius, p.raised.with_alpha(16));
        self.look.ops.push(DrawOp::Stroke { rect: rect.inset(0.5), radius, colour: p.border, width: 1.0 });
    }

    /// The jobs that are going on, over the right end of the footer. In a low window those around the one with the keyboard.
    fn jobs(&mut self, state: &State, footer: RectF) {
        let Some(line) = state.looking() else { return };
        let p = self.theme.palette;
        let room = footer.y - 4.0 - CAPTION_HEIGHT - PICKER_HINT - 2.0 * PANEL_EDGE;
        let fits = ((room / JOB) as usize).max(1).min(state.going().count());
        let from = line.map_or(0, |line| (line + 1).saturating_sub(fits));
        let wide = JOBS.min(footer.w - 2.0 * PANEL_EDGE);
        let height = fits as f32 * JOB + PICKER_HINT + 2.0 * PANEL_EDGE;
        let panel = RectF::new(footer.right() - PANEL_EDGE - wide, footer.y - 4.0 - height, wide, height);
        self.panel(panel);
        self.look.hits.push((panel, Target::Jobs));
        let mut rect = RectF::new(panel.x + PANEL_EDGE, panel.y + PANEL_EDGE, panel.w - 2.0 * PANEL_EDGE, JOB);
        for (i, going) in state.going().enumerate().skip(from).take(fits) {
            let target = Target::Job(i);
            let pointed = self.hovers(&target);
            self.back(rect, false, line == Some(i), pointed);
            self.look.hits.push((rect, target));
            let mut right = rect.right() - 6.0;
            let pause = if going.paused { glyph::PLAY } else { glyph::PAUSE };
            let buttons = [(going.may_stop(), glyph::CLOSE, false), (going.may_pause(), pause, true)];
            for (_, sign, pauses) in buttons.into_iter().filter(|(may, ..)| *may) {
                let Some(number) = going.number else { continue };
                right -= JOB_BUTTON;
                let button = RectF::new(right, rect.y + (rect.h - JOB_BUTTON) / 2.0, JOB_BUTTON, JOB_BUTTON);
                let target = if pauses { Target::Pause(number) } else { Target::Stop(number) };
                let pointed = self.hovers(&target);
                self.back(button, false, false, pointed);
                self.icon(button, sign, 12.0, if pointed { p.text } else { p.text_muted });
                self.look.hits.push((button, target));
            }
            let words = RectF::new(rect.x + INSET, rect.y + 5.0, right - rect.x - 2.0 * INSET, 20.0);
            self.text(words, format!("{} {}", going.words, going.what), TextSize::Body, p.text);
            let state = RectF { y: rect.y + 24.0, h: 16.0, ..words };
            self.text(state, going.state(), TextSize::Caption, p.text_muted);
            if let Some(step) = going.step {
                let line = RectF { y: rect.y + 43.0, h: 2.0, ..words };
                self.fill(line, 1.0, p.border);
                let done = RectF { w: line.w * step.hundredths as f32 / 100.0, ..line };
                self.fill(done, 1.0, if going.paused { p.text_muted } else { p.accent });
            }
            rect.y += JOB;
        }
        let hint = RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, PICKER_HINT);
        let words = if fits == 0 { "Nothing is going on" } else { "Enter: pause, go on   ·   Delete: stop" };
        self.text(hint, words, TextSize::Caption, p.text_muted);
    }

    /// The columns to choose from, at the right under the headings, or as far up as a low window needs.
    fn picker(&mut self, state: &State, heads: RectF) {
        let Some(line) = state.picking else { return };
        let p = self.theme.palette;
        let all = state.columns();
        let fitting = all.fitting(column_room(heads.w));
        let lines = all.all().iter().map(Some).chain([None]);
        let height = (all.all().len() + 1) as f32 * OFFER + PICKER_HINT + 2.0 * PANEL_EDGE;
        let wide = PICKER.min(heads.w);
        let y = (heads.bottom() + 4.0).min(self.frame.height - height - PANEL_EDGE).max(CAPTION_HEIGHT);
        let panel = RectF::new(heads.right() - wide, y, wide, height);
        self.panel(panel);
        self.look.hits.push((panel, Target::Picker));
        let mut rect = RectF::new(panel.x + PANEL_EDGE, panel.y + PANEL_EDGE, panel.w - 2.0 * PANEL_EDGE, OFFER);
        for (i, shape) in lines.enumerate() {
            let target = Target::Pick(i);
            let pointed = self.hovers(&target);
            self.back(rect, false, line == i, pointed);
            let x = rect.x + NAME_FROM;
            let room = RectF::new(x, rect.y, (rect.right() - INSET - x).max(0.0), rect.h);
            match shape {
                Some(shape) => {
                    let title = state.heading(shape.column);
                    if shape.shown {
                        self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), glyph::CHECK, 13.0, p.accent);
                    }
                    self.text(room, title, TextSize::Body, p.text);
                    if shape.shown && !fitting.iter().any(|fits| fits.column == shape.column) {
                        let after = self.measure.text(title, &self.font(TextSize::Body)).0 + 12.0;
                        let room = RectF::new(room.x + after, room.y, (room.w - after).max(0.0), room.h);
                        self.text(room, "no room here", TextSize::Caption, p.text_muted);
                    }
                }
                None => {
                    self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), glyph::UNDO, 13.0, p.text_muted);
                    self.text(room, "The usual columns", TextSize::Body, p.text);
                }
            }
            self.look.hits.push((rect, target));
            rect.y += OFFER;
        }
        let hint = RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, PICKER_HINT);
        self.text(hint, "Left, Right: width   ·   Ctrl+Up, Down: order", TextSize::Caption, p.text_muted);
    }

    /// The folders a typed path may go on with, under its field.
    fn offers(&mut self, state: &State, field: RectF) {
        let Some(typing) = state.typing.as_ref().filter(|typing| !typing.offers.is_empty()) else { return };
        let p = self.theme.palette;
        let height = typing.offers.len() as f32 * OFFER + 2.0 * PANEL_EDGE;
        let panel = RectF::new(field.x, field.bottom() + 4.0, field.w.min(OFFERS_WIDE), height);
        self.panel(panel);
        for (i, name) in typing.offers.iter().enumerate() {
            let y = panel.y + PANEL_EDGE + i as f32 * OFFER;
            let rect = RectF::new(panel.x + PANEL_EDGE, y, panel.w - 2.0 * PANEL_EDGE, OFFER);
            let target = Target::Offer(i);
            let pointed = self.hovers(&target);
            self.back(rect, typing.offer == Some(i), false, pointed);
            self.icon(RectF::new(rect.x + INSET, rect.y, ICON, rect.h), glyph::FOLDER, 15.0, p.accent);
            let x = rect.x + INSET + ICON + 10.0;
            let room = RectF::new(x, rect.y, (rect.right() - INSET - x).max(0.0), rect.h);
            self.text(room, name.clone(), TextSize::Body, p.text);
            self.look.hits.push((rect, target));
        }
    }

    fn head(&mut self, state: &State, rect: RectF) {
        let p = self.theme.palette;
        let columns = columns(&self.columns, rect);
        let pointed = columns
            .iter()
            .any(|&(column, ..)| self.hovers(&Target::Column(column)) || self.hovers(&Target::Edge(column)));
        for &(column, x, width) in &columns {
            let target = Target::Column(column);
            let used = state.order.column == column;
            let moving = state.moving() == Some(column);
            if moving {
                self.fill(RectF::new(x - 6.0, rect.y + 3.0, width, rect.h - 6.0), 6.0, p.raised.with_alpha(28));
            }
            let colour = if used || moving || self.hovers(&target) { p.text } else { p.text_muted };
            self.text(RectF::new(x, rect.y, width, rect.h), state.heading(column), TextSize::Caption, colour);
            if used {
                let after = self.measure.text(state.heading(column), &self.font(TextSize::Caption)).0 + 4.0;
                let arrow = if state.order.descending { glyph::ARROW_DOWN } else { glyph::ARROW_UP };
                self.icon(RectF::new(x + after, rect.y, 12.0, rect.h), arrow, 9.0, p.accent);
            }
            self.look.hits.push((RectF::new(x, rect.y, width, rect.h), target));
        }
        for (column, x, _) in columns.into_iter().skip(1) {
            let target = Target::Edge(column);
            // Seen only by who is about to use them.
            if state.widening() == Some(column) || self.hovers(&target) {
                self.fill(RectF::new(x - 8.0, rect.y + 6.0, 2.0, rect.h - 12.0), 1.0, p.accent);
            } else if pointed || state.widening().is_some() {
                self.fill(RectF::new(x - 7.0, rect.y + 8.0, 1.0, rect.h - 16.0), 0.0, p.border);
            }
            self.look.hits.push((RectF::new(x - 12.0, rect.y, 10.0, rect.h), target));
        }
        // Of two, the one in use has it in the accent.
        let colour = if self.two && !self.there { p.accent } else { p.border };
        self.fill(RectF::new(rect.x, rect.bottom() - 1.0, rect.w, 1.0), 0.0, colour);
    }

    fn list(&mut self, state: &State, list: RectF) {
        let p = self.theme.palette;
        if let Some(words) = empty(state) {
            if state.problem.is_none() {
                // Something can be dropped and made in there.
                self.look.hits.push((list, Target::Space));
            }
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
        self.look.hits.push((list, Target::Space));
        let height = state.row() as f32;
        // Beside other columns, folders have a sign that there is more in them.
        const MORE: f32 = 14.0;
        let beside = state.kind() == Kind::Columns;
        let columns = if beside {
            vec![(Column::Name, list.x + NAME_FROM, (list.w - NAME_FROM - INSET - MORE).max(0.0))]
        } else {
            columns(&self.columns, list)
        };
        // Where a row begins, on a whole pixel.
        let down = |row: f64| {
            let y = f64::from(list.y) + row * state.row() - state.scroll;
            (y as f32 * self.frame.scale).round() / self.frame.scale
        };
        let grid = state.kind() == Kind::Grid;
        let across = state.across();
        let wide = list.w / across as f32;
        // A cursor on the only chosen row needs no ring, as in Pop: the tint says where the keyboard is.
        let alone = |cursor: usize| !grid && state.chosen.count == 1 && state.entries[cursor].chosen;
        let ringed = state.cursor.filter(|&cursor| {
            state.area == Area::List && state.frame().is_none() && cursor < state.entries.len() && !alone(cursor)
        });
        // Only what is in sight is ever drawn, however many entries there are.
        let shown = state.in_view();
        let renaming = state.renaming();
        if let Some((_, name)) = renaming {
            // Clicks must not find it where it was while its row is out of sight.
            name.take_away();
        }
        for (i, entry) in shown.clone().zip(&state.entries[shown]) {
            let rect = RectF::new(list.x + (i % across) as f32 * wide, down((i / across) as f64), wide, height);
            let target = Target::Row(i);
            let pointed = self.hovers(&target);
            if grid {
                self.tile(state, entry, rect, ringed == Some(i), pointed);
            } else {
                self.back(rect, entry.chosen, ringed == Some(i), pointed);
                self.entry_icon(state, entry, RectF::new(rect.x + INSET, rect.y, ICON, rect.h), ICON);
            }
            if state.begins_others(i) {
                // Between files that are the same and the next ones.
                let line = if grid { RectF { w: 1.0, ..rect.inset(1.0) } } else { RectF { h: 1.0, ..rect } };
                self.fill(line, 0.0, p.text_muted.with_alpha(110));
            }
            if beside && entry.folder {
                let more = RectF::new(rect.right() - INSET - MORE + 4.0, rect.y, MORE, rect.h);
                self.icon(more, glyph::CHEVRON_RIGHT, 8.0, p.text_muted);
            }
            for &(column, x, width) in columns.iter().filter(|_| !grid) {
                let text = match column {
                    Column::Name => entry.name.clone(),
                    Column::Modified => (self.frame.date)(entry.modified),
                    Column::Kind => entry.kind(),
                    Column::Size => match entry.counted {
                        Counted::No if entry.folder => continue,
                        Counted::No | Counted::Done => sizes::words(entry.size),
                        Counted::Going => format!("{}…", sizes::words(entry.size)),
                        Counted::Partly => format!("{}+", sizes::words(entry.size)),
                    },
                };
                if let Some((_, name)) = renaming.filter(|(at, _)| *at == i && column == Column::Name) {
                    self.name_field(name, RectF::new(x - 7.0, rect.y + 3.0, width + 4.0, rect.h - 6.0));
                    continue;
                }
                let name = column == Column::Name && !state.is_faint(entry);
                let (size, colour) =
                    if column == Column::Name { (TextSize::Body, p.text) } else { (TextSize::Caption, p.text_muted) };
                let colour = if name || column != Column::Name { colour } else { p.text_muted };
                if let Some(folder) = entry.elsewhere().filter(|_| column == Column::Name) {
                    // Where it was found, as far as its name leaves room.
                    let after = self.measure.text(&text, &self.font(size)).0 + 14.0;
                    let room = RectF::new(x + after, rect.y, width - 6.0 - after, rect.h);
                    if room.w > 30.0 {
                        self.text(room, folder.to_string_lossy(), TextSize::Caption, p.text_muted);
                    }
                }
                self.text(RectF::new(x, rect.y, width - 6.0, rect.h), text, size, colour);
            }
            // Only what is in sight of it takes clicks.
            let (top, bottom) = (rect.y.max(list.y), rect.bottom().min(list.bottom()));
            if bottom > top {
                self.look.hits.push((RectF::new(rect.x, top, rect.w, bottom - top), target));
            }
        }
        if let Some(((x1, y1), (x2, y2))) = state.frame() {
            // Cut off a little outside the list, so that its line does not follow along the edge.
            let down = |row: f64| down(row).clamp(list.y - 8.0, list.bottom() + 8.0);
            let (top, bottom) = (down(y1.min(y2)), down(y1.max(y2)));
            let rect = RectF::new(list.x + x1.min(x2), top, (x1 - x2).abs(), bottom - top);
            self.fill(rect, 4.0, p.accent.with_alpha(24));
            self.look.ops.push(DrawOp::Stroke { rect, radius: 4.0, colour: p.accent, width: 1.0 });
        }
        if let Some((track, thumb)) = bar(state, list) {
            // Wider where it can be taken hold of.
            let held = state.grip.is_some();
            let (wide, alpha) = if held || self.hovers(&Target::Bar) { (6.0, 200) } else { (3.0, 140) };
            let rect = RectF::new(track.right() - 4.0 - wide, thumb.y, wide, thumb.h);
            self.fill(rect, wide / 2.0, p.text_muted.with_alpha(alpha));
            self.look.hits.push((track, Target::Bar));
        }
    }

    fn footer(&mut self, state: &State, rect: RectF) {
        let p = self.theme.palette;
        let (text, colour) = match &state.notice {
            Some(notice) => (notice.clone(), if state.is_glad() { p.text } else { p.warning }),
            None => match state.problem_typed().cloned() {
                Some(problem) => (problem, p.warning),
                None => {
                    let pointed = self.frame.hover.as_ref().and_then(Tool::of_target);
                    let tool =
                        pointed.filter(|_| !self.there && state.search.is_none()).map(|tool| tool_help(state, tool));
                    (state.doing().or(tool).unwrap_or_else(|| summary(state)), p.text_muted)
                }
            },
        };
        let mut room = RectF::new(rect.x + INSET, rect.y, rect.w - 2.0 * INSET, rect.h);
        let front = state.in_front();
        if let Some(step) = front.and_then(|(first, _)| first.step) {
            let line = RectF::new(room.x, rect.y, room.w, 2.0);
            self.fill(line, 1.0, p.border);
            self.fill(RectF { w: line.w * step.hundredths as f32 / 100.0, ..line }, 1.0, p.accent);
        }
        if let Some((first, others)) = front.filter(|(first, others)| *others > 0 || first.may_stop()) {
            match first.number.filter(|_| others == 0) {
                // The list has them all.
                _ if state.looking().is_some() => {}
                None => self.link(&mut room, "Show all", &state.key_words(Action::Jobs), Target::ShowJobs, FOOT),
                Some(number) => {
                    self.link(&mut room, "Stop", "Ctrl+.", Target::Stop(number), FOOT);
                    if first.may_pause() {
                        let words = if first.paused { "Go on" } else { "Pause" };
                        self.link(&mut room, words, "Ctrl+P", Target::Pause(number), FOOT);
                    }
                }
            }
        } else if state.may_try_again() {
            self.link(&mut room, state.again_words(), "Ctrl+R", Target::Again, FOOT);
        } else if let Some(action) = state.footer_action() {
            let need = self.measure.text(&text, &self.font(TextSize::Caption)).0 + INSET;
            let (words, key) = (state.action_words(action), state.key_words(action));
            self.link(&mut room, &words, &key, Target::Act(action), need);
        } else if state.notice.is_none() && state.chosen.uncounted > 0 {
            // Only where the words leave room for it.
            let words = if state.chosen.count == 1 { "Count its size" } else { "Count their size" };
            let need = self.measure.text(&text, &self.font(TextSize::Caption)).0 + INSET;
            self.link(&mut room, words, &state.key_words(Action::Count), Target::Count, need);
        }
        self.text(room, text, TextSize::Caption, colour);
    }

    /// Something to press at the right end of `room`, which it takes its place from, so that it stays where it is while
    /// the words beside it change. Without its key, or not at all, where that would leave less than `need`.
    fn link(&mut self, room: &mut RectF, words: &str, key: &str, target: Target, need: f32) {
        let p = self.theme.palette;
        let font = self.font(TextSize::Caption);
        let (wide, key_wide) = (self.measure.text(words, &font).0, self.measure.text(key, &font).0);
        let short = wide + 2.0 + 2.0 * INSET;
        let long = short + key_wide + 8.0;
        let Some(button) = [long, short].into_iter().find(|button| need + button <= room.w) else { return };
        let place = RectF::new(room.right() + INSET - button, room.y + 4.0, button, room.h - 8.0);
        let pointed = self.hovers(&target);
        self.back(place, false, false, pointed);
        let x = place.x + INSET;
        self.text(RectF::new(x, place.y, wide + 2.0, place.h), words, TextSize::Caption, p.accent);
        if button == long {
            let after = RectF::new(x + wide + 8.0, place.y, key_wide + 2.0, place.h);
            self.text(after, key, TextSize::Caption, p.text_muted);
        }
        self.look.hits.push((place, target));
        room.w -= button;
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

/// `name` in two lines no wider than `width`, the first ending where words do if it can. What is left may still be too
/// long for the second. `wide` says how wide a letter is.
fn two_lines(name: &str, width: f32, wide: impl Fn(char) -> f32) -> (&str, &str) {
    let mut end = 0.0;
    let past = name.char_indices().find(|&(at, letter)| {
        end += wide(letter);
        end > width && at > 0
    });
    let Some((most, _)) = past else { return (name, "") };
    // After what parts words, or before the extension.
    let words = name[..most].rfind([' ', '-', '_']).map(|at| at + 1).max(name[..most].rfind('.'));
    let words = words.filter(|at| *at > most / 3);
    let (first, second) = name.split_at(words.unwrap_or(most));
    (first.trim_end(), second.trim_start())
}

/// When `entry` was changed and how large it is, with how that is beside `other`.
pub(crate) fn sides(entry: &Entry, other: &Entry, date: fn(i64) -> String) -> [String; 2] {
    let beside = |more: bool, word: &str| if more { format!(", {word}") } else { String::new() };
    let size = if entry.folder {
        entry.kind()
    } else {
        sizes::words(entry.size) + &beside(!other.folder && entry.size > other.size, "larger")
    };
    [date(entry.modified) + &beside(entry.modified > other.modified, "newer"), size]
}

/// What a button of the bar does, with its key.
fn tool_help(state: &State, tool: Tool) -> String {
    let key = if let Tool::Does(action) = tool { state.key_words(action) } else { String::new() };
    let words = state.tool_words(tool);
    if key.is_empty() { words } else { format!("{words}   ·   {key}") }
}

/// What stands in place of the rows, when there are none.
fn empty(state: &State) -> Option<&str> {
    match &state.problem {
        Some(problem) => Some(problem),
        None if state.entries.is_empty() && !state.reading => {
            Some(if state.query().is_some() { "Nothing found" } else { "Nothing in here" })
        }
        None => None,
    }
}

/// What the footer says.
pub fn summary(state: &State) -> String {
    let found = state.found_words();
    if state.reading && state.entries.is_empty() {
        return found.unwrap_or("Reading…".into());
    }
    let count = match state.entries.len() {
        _ if found.is_some() => found.unwrap_or_default(),
        count if state.partial => format!("{count} items so far"),
        1 => "1 item".to_string(),
        count => format!("{count} items"),
    };
    let chosen = state.chosen;
    let what = match chosen.count {
        0 if state.fits_nothing() => return format!("{count}   ·   Nothing fits"),
        0 if state.archived => return format!("{count}   ·   In an archive: they can be copied out, not changed"),
        0 if state.is_bin() && !state.entries.is_empty() => {
            return format!("{count}   ·   They are deleted, and can be put back");
        }
        0 => return count,
        1 => {
            // Nearly always the one under the cursor; the whole list is long to go through for each frame.
            let cursor = state.cursor.and_then(|cursor| state.entries.get(cursor)).filter(|entry| entry.chosen);
            let only = cursor.or_else(|| state.entries.iter().find(|entry| entry.chosen));
            // One in the bin by the name it had.
            only.map_or(String::new(), |entry| match entry.home {
                Some(_) => entry.name.clone(),
                None => entry.file_name().to_string_lossy().into_owned(),
            })
        }
        chosen => format!("{chosen} chosen"),
    };
    let size = sizes::words(chosen.bytes);
    match chosen {
        // A sum without some of it would mislead.
        chosen if chosen.uncounted > 0 => format!("{count}   ·   {what}"),
        chosen if chosen.counting > 0 => format!("{count}   ·   {what}, {size} so far…"),
        chosen if chosen.partly > 0 => {
            format!("{count}   ·   {what}, at least {size}: Windows does not let you look into all of it")
        }
        _ => format!("{count}   ·   {what}, {size}"),
    }
}

fn place_glyph(place: &Place) -> char {
    match place.name.as_str() {
        _ if place.group == Group::Drive => glyph::DRIVE,
        _ if place.group == Group::Favourite => glyph::FOLDER,
        _ if files_core::bin::is(&place.path) => glyph::DELETE,
        "Home" => glyph::HOME,
        "Desktop" => glyph::SCREEN,
        "Downloads" => glyph::DOWNLOAD,
        "Pictures" => glyph::PICTURE,
        "Music" => glyph::MUSIC,
        "Videos" => glyph::VIDEO,
        _ => glyph::FOLDER,
    }
}

fn action_glyph(action: Action) -> char {
    match action {
        Action::Open | Action::NewFile => glyph::FILE,
        Action::Cut | Action::MoveOver => '\u{E8C6}',
        Action::Copy | Action::CopyOver | Action::Duplicates => glyph::COPY,
        Action::CopyPath => glyph::LINK,
        Action::Unpack | Action::Pack => ARCHIVE,
        Action::Rename | Action::NameTab => glyph::EDIT,
        Action::Delete | Action::DeleteForGood | Action::EmptyBin | Action::Bin => glyph::DELETE,
        Action::Preview | Action::PreviewBeside | Action::PreviewWider | Action::PreviewNarrower => glyph::PICTURE,
        Action::Update => glyph::DOWNLOAD,
        Action::Pocket => glyph::POCKET,
        Action::Pin => glyph::PIN,
        Action::Keep => glyph::BOOKMARK,
        Action::Sizes => glyph::ZONES,
        Action::Count | Action::Path | Action::Find => glyph::SEARCH,
        Action::OpenWith => glyph::ALL_APPS,
        Action::Properties => glyph::INFO,
        Action::More | Action::Settings => glyph::SETTINGS,
        Action::Terminal => glyph::TERMINAL,
        Action::Paste => glyph::PASTE,
        Action::NewFolder => glyph::FOLDER,
        Action::Undo | Action::Tidy | Action::PutBack => glyph::UNDO,
        Action::Redo | Action::Finish => glyph::REDO,
        Action::ChooseAll | Action::ChooseBy | Action::ChooseOthers | Action::ChooseCopies => glyph::CHECKLIST,
        Action::Hidden => glyph::HIDE,
        Action::Refresh => glyph::REFRESH,
        Action::Up => glyph::ARROW_UP,
        Action::Back => glyph::CHEVRON_LEFT,
        Action::Forward => glyph::CHEVRON_RIGHT,
        Action::Sort(_) => glyph::ARROW_DOWN,
        Action::Rows | Action::Grid | Action::InColumns | Action::Columns | Action::Split => glyph::ZONES,
        Action::OpenTab | Action::NewTab => glyph::ADD,
        Action::CloseTab => glyph::CLOSE,
        Action::ReopenTab => glyph::HISTORY,
        Action::NextPage => glyph::CHEVRON_RIGHT,
        Action::PageBefore => glyph::CHEVRON_LEFT,
        Action::Play => glyph::PLAY,
        Action::PinTab => glyph::PIN,
        Action::NewWindow | Action::Instead => glyph::APP,
        Action::Jobs => glyph::CLOCK,
        Action::All => glyph::MORE,
    }
}

/// Windows' sign for an archive.
const ARCHIVE: char = '\u{F012}';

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
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "xz" | "zst" => ARCHIVE,
        _ => glyph::FILE,
    };
    (glyph, theme.palette.text_muted)
}

/// Dates in the samples, the same on every PC.
pub fn sample_date(utc: i64) -> String {
    LocalTime::from_epoch_seconds(utc).to_iso().replace('T', " ")
}

/// Named looks for `mochi-files render` and tests.
pub fn samples() -> Vec<(&'static str, State)> {
    let mut list = State::new(r"C:\Users\mochi\Pictures\Kyoto".into());
    let folders = [("", "Home"), (r"\Desktop", "Desktop"), (r"\Documents", "Documents"), (r"\Downloads", "Downloads")];
    let place = |path: String, name: &str, group| Place { name: name.into(), path: path.into(), group };
    let mut places = folders.map(|(path, name)| place(format!(r"C:\Users\mochi{path}"), name, Group::Own)).to_vec();
    places.push(place(r"C:\Users\mochi\Pictures\Kyoto".into(), "Pictures", Group::Own));
    places.push(place(r"C:\".into(), "Windows (C:)", Group::Drive));
    places.push(place(r"D:\".into(), "Work (D:)", Group::Drive));
    list.set_places(places);
    list.tabs.shell = true;
    let day = 86_400i64;
    let file = |name: &str, size, days| Entry::new(name.into(), false, size, 1_798_200_000 - days * day, false);
    let press = |state: &mut State, row, ctrl| {
        state.press(&Target::Row(row), 1, Modifiers { ctrl, ..Modifiers::default() });
    };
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
    let mut several = list.clone();
    press(&mut several, 3, false);
    press(&mut several, 4, true);
    press(&mut several, 6, true);
    press(&mut several, 7, true);
    press(&mut several, 7, true);
    let mut framed = list.clone();
    framed.fit(384.0);
    press(&mut framed, 2, false);
    framed.hold((330.0, 2.4), Modifiers::default());
    framed.drag((60.0, 6.7));
    press(&mut list, 2, false);
    let mut icons = list.clone();
    icons.fit(384.0);
    icons.entries[0].own_icon = true;
    icons.icons_to_find();
    let side = 36;
    let ring = |x: u32, y: u32| {
        let far = (x as f32 - 17.5).hypot(y as f32 - 17.5);
        if (8.0..17.0).contains(&far) { [90, 170, 250, 255] } else { [0; 4] }
    };
    let pixels = (0..side * side).flat_map(|i| ring(i % side, i / side)).collect();
    let (here, food) = (icons.here().to_path_buf(), icons.entries[0].clone());
    icons.icon_found(&here, food.file_name(), food.modified, Some(Picture::new(side, pixels, None)));
    press(&mut icons, 0, false);
    icons.key(0x49, Modifiers { ctrl: true, ..Modifiers::default() });
    icons.counted(&here, food.file_name(), Count { bytes: 48_211_004, missed: false }, true);
    press(&mut icons, 1, true);
    let mut tabs = list.clone();
    for folder in [r"D:\work\mochi", r"C:\Users\mochi\Downloads", r"D:\work\a project with a long name"] {
        tabs.open_tab(folder.into(), false);
    }
    tabs.turn_to(1);
    tabs.pin_tab();
    tabs.turn_to(1);
    let mut aside = tabs.clone();
    aside.config.tabs.sidebar = true;
    for i in 1..=12 {
        aside.open_tab(format!(r"D:\work\project {i}").into(), false);
    }
    let mut two = list.clone();
    two.press(&Target::Split, 1, Modifiers::default());
    two.go(r"D:\work\mochi\a folder with a long name".into());
    let names = ["docs", "core", "services", "window", "README.md", "ROADMAP.md", "rustfmt.toml"];
    let entry = |name: &str| Entry::new(name.into(), !name.contains('.'), 4_211, 1_798_000_000, false);
    two.listed(Ok(names.map(entry).into()));
    press(&mut two, 1, false);
    press(&mut two, 4, true);
    let mut grid = list.clone();
    grid.widen(852.0);
    grid.press(&Target::Kind, 1, Modifiers::default());
    press(&mut grid, 4, true);
    let mut renaming = list.clone();
    press(&mut renaming, 3, false);
    renaming.key(0x71, Modifiers::default());
    let mut question = list.clone();
    press(&mut question, 3, false);
    question.key(0x2E, Modifiers { shift: true, ..Modifiers::default() });
    let mut actions = list.clone();
    press(&mut actions, 3, false);
    actions.key(0x4B, Modifiers { ctrl: true, ..Modifiers::default() });
    let mut found = actions.clone();
    "tab".chars().for_each(|ch| _ = found.type_char(ch, std::time::Instant::now()));
    found.key(0x28, Modifiers::default());
    let mut short = list.clone();
    short.right_click(Some(&Target::Row(1)), (300.0, 130.0));
    let mut programs = list.clone();
    programs.right_click(Some(&Target::Row(3)), (300.0, 210.0));
    programs.press(&Target::Act(Action::OpenWith), 1, Modifiers::default());
    let program = |name: &str| files_services::shell::Program { name: name.into(), id: name.into() };
    let path = programs.here().join(programs.entries[3].file_name());
    programs.programs_found(&path, ["Photos", "Paint", "GIMP"].map(program).into());
    let mut around = list.clone();
    around.right_click(Some(&Target::Space), (1000.0, 640.0));
    let mut taken = list.clone();
    let photo = |size, modified| Entry::new("kyoto 1.jpg".into(), false, size, modified, false);
    let clash = Clash {
        here: photo(2_900_000, 1_797_900_000),
        comes: photo(3_400_000, 1_798_200_000),
        moves: false,
        others: 4,
        replace: Replace::ToBin,
        merge: false,
    };
    taken.clash(1, clash.clone());
    let mut both = list.clone();
    let folder = |modified| Entry::new("Kyoto".into(), true, 0, modified, false);
    both.clash(1, Clash { here: folder(1_797_900_000), comes: folder(1_798_200_000), others: 1, merge: true, ..clash });
    let mut copying = list.clone();
    copying.pasted(r"C:\".into(), Some(Files { paths: vec![r"D:\x".into()], cut: false, sequence: 0 }));
    copying.numbered(1);
    copying.say_doing();
    copying.gone_on(1, files_services::Step { hundredths: 40, speed: 320 << 20 });
    let mut rights = list.clone();
    rights.notice = Some("hosts belongs to SYSTEM, and you have no right to change it".into());
    rights.offer_again(Some(files_services::Job::AsAdmin(Box::new(files_services::Job::Undo))));
    let mut jobs = list.clone();
    for (number, path, cut) in [(1, r"D:\Kyoto", false), (2, r"D:\train.mp4", false), (3, r"E:\old invoices", true)] {
        jobs.pasted(r"C:\Photos".into(), Some(Files { paths: vec![path.into()], cut, sequence: 0 }));
        jobs.numbered(number);
    }
    jobs.say_doing();
    jobs.gone_on(1, files_services::Step { hundredths: 40, speed: 320 << 20 });
    jobs.waits(2);
    jobs.gone_on(3, files_services::Step { hundredths: 71, speed: 0 });
    jobs.key(0x4A, Modifiers { ctrl: true, ..Modifiers::default() });
    jobs.press(&Target::Pause(3), 1, Modifiers::default());
    let mut held = list.clone();
    held.notice = Some("train.mp4 is open in Films & TV".into());
    held.offer_again(Some(files_services::Job::Undo));
    let mut near = list.clone();
    near.widen(852.0);
    near.key(0x33, Modifiers { ctrl: true, shift: true, alt: false });
    let folder = |name: &str| Entry::new(name.into(), true, 0, 1_797_900_000, false);
    if let Some(above) = near.neighbour_mut(0) {
        let names = ["Family", "Hokkaido", "Kyoto", "Osaka in the rain, and what we ate there", "Screenshots"];
        above.listed(Ok(names.map(folder).into()));
    }
    press(&mut near, 0, false);
    near.follow_cursor();
    near.look_ahead();
    if let Some(next) = near.neighbour_mut(2) {
        next.listed(Ok(vec![folder("Ramen"), file("mochi.jpg", 2_000_000, 4), file("okonomiyaki.jpg", 2_000_000, 4)]));
    }
    let mut columns = list.clone();
    columns.widen(852.0);
    let keys = [(0x48, true), (0x28, false), (0x0D, false), (0x28, false), (0x27, false), (0x26, true), (0x26, true)];
    for (key, with) in keys {
        columns.key(key, Modifiers { ctrl: with, shift: key == 0x48, alt: false });
    }
    let mut menu = list.clone();
    let favourite = |name: &str, path: &str| Favourite { name: name.into(), path: path.into() };
    menu.set_favourites(Favourites(vec![
        favourite("Mochi", r"D:\work\mochi"),
        favourite("Invoices of last year and before", r"D:\work\invoices"),
        favourite("Films", r"\\nas\films"),
    ]));
    let mut carried = menu.clone();
    menu.press_right(Some(&Target::Place(5)));
    carried.hold_place(&Target::Place(5), (90.0, 210.0));
    carried.drag_carry((90.0, 262.0), Some(2));
    let mut tools = list.clone();
    let names = ["new_folder", "terminal", "windows_menu", "paste", "find", "view", "split"];
    tools.set_arranged(Arranged { bar: Some(names.map(Into::into).into()), ..Arranged::default() });
    let mut tool = tools.clone();
    tools.press_right(Some(&Target::Tool(Action::Terminal)));
    tool.hold_tool(&Target::Tool(Action::Terminal), (850.0, 60.0), 1, Modifiers::default());
    tool.drag_tool((940.0, 62.0), Some(Some(Tool::View)));
    let now = std::time::Instant::now();
    let wants = Wants { copy: true, moves: true, ..Wants::default() };
    let mut dragged = list.clone();
    press(&mut dragged, 4, false);
    press(&mut dragged, 5, true);
    dragged.lift(5, (300.0, 230.0));
    dragged.pull((320.0, 200.0));
    let mut kept = carried.clone();
    dragged.drag_enters(Vec::new());
    dragged.drag_over(Some(&Target::Row(1)), None, (420.0, 150.0), wants, now);
    kept.let_go();
    press(&mut kept, 0, false);
    kept.lift(0, (300.0, 120.0));
    kept.pull((320.0, 150.0));
    kept.drag_enters(Vec::new());
    kept.drag_over(None, Some(1), (90.0, 262.0), wants, now);
    let mut many = list.clone();
    many.press(&Target::Row(7), 1, Modifiers::default());
    many.press(&Target::Row(24), 1, Modifiers { shift: true, ..Modifiers::default() });
    many.key(0x71, Modifiers::default());
    let write = |state: &mut State, text: &str| text.chars().for_each(|ch| _ = state.type_char(ch, now));
    write(&mut many, "{date} Kyoto {01}");
    let mut wrong = list.clone();
    wrong.key(0x41, Modifiers { ctrl: true, ..Modifiers::default() });
    wrong.key(0x71, Modifiers::default());
    wrong.press(&Target::Many(Part::Find), 1, Modifiers::default());
    write(&mut wrong, "kyoto 1");
    wrong.press(&Target::Many(Part::With), 1, Modifiers::default());
    write(&mut wrong, "kyoto 2");
    wrong.press(&Target::Many(Part::Extension), 1, Modifiers::default());
    let look_at = |row: usize, seen: Seen| {
        let mut state = list.clone();
        press(&mut state, row, false);
        state.type_char(' ', now);
        if let Some((path, modified)) = state.follow_preview() {
            state.previewed(path, modified, seen);
        }
        state
    };
    // Hills under an evening sky, wider than high.
    let (wide, high) = (900usize, 600usize);
    let hills = |x: usize, y: usize| {
        let ridge = |base: f32, tall: f32, step: f32| {
            base + tall * (x as f32 / step).sin() + tall * 0.4 * (x as f32 / step * 2.7).cos()
        };
        let down = y as f32 - (high as f32 * 0.5 - 150.0);
        match down {
            down if down > ridge(420.0, 24.0, 110.0) => [46, 34, 30, 255],
            down if down > ridge(330.0, 34.0, 150.0) => [92, 66, 74, 255],
            down => {
                [(170.0 - down * 0.12) as u8, (120.0 + down * 0.1) as u8, (110.0 + down * 0.36).min(250.0) as u8, 255]
            }
        }
    };
    let pixels = (0..wide * wide).flat_map(|i| {
        let (x, y) = (i % wide, i / wide);
        if (150..750).contains(&y) { hills(x, y - 150) } else { [0; 4] }
    });
    let picture = Picture::new(wide as u32, pixels.collect(), None);
    let photo =
        Seen::Picture { picture: picture.clone(), size: (wide as u32, high as u32), whole: (6000, 4000), pages: None };
    let mut beside = grid.clone();
    beside.config.view.preview = true;
    beside.beside_fits = true;
    beside.entries.iter_mut().for_each(|entry| entry.pictured = entry.name.ends_with(".jpg"));
    beside.fit(384.0);
    press(&mut beside, 3, false);
    let here = beside.here().to_path_buf();
    for (name, modified) in beside.icons_to_find()[1].clone() {
        beside.icon_found(&here, &name, modified, Some(picture.clone()));
    }
    if let Some((path, modified)) = beside.follow_preview() {
        beside.previewed(path, modified, photo.clone());
    }
    let photo = look_at(3, photo);
    let words =
        "Packing list\n\n[ ] Passport\n[ ] Rail pass, both parts\n[x] Camera, two batteries\n[ ] A small towel\n\n";
    let lines: Vec<String> = words.repeat(9).lines().map(String::from).collect();
    let text = look_at(34, Seen::Text { lines: Arc::new(lines), above: 0, cut: false, found: Arc::default() });
    let nothing = look_at(36, Seen::Online);
    let mut search = list.clone();
    search.press(&Target::Search, 1, Modifiers::default());
    "kyoto date:year".chars().for_each(|ch| _ = search.type_char(ch, now));
    let (day, size) = (86_400, 4_400_000);
    let below = |name: &str, folder: &str, i: i64| {
        let entry =
            Entry::new(name.into(), !name.contains('.'), size + 700_000 * i as u64, 1_798_000_000 - i * day, false);
        entry.below(folder.as_ref())
    };
    search.part(vec![
        below("Kyoto on foot", r"Temples and gardens", 0),
        below("kyoto 1.jpg", "", 1),
        below("kyoto at night.jpg", r"Food\Nishiki market", 2),
        below("Kyoto, a map for the first two days.pdf", r"Temples and gardens\Maps and tickets", 3),
        below("tram to kyoto.mp4", "Food", 4),
    ]);
    search.searched(Searched { missed: 1, ..Searched::default() });
    let mut line = list.clone();
    line.press(&Target::Search, 1, Modifiers::default());
    "text:temple".chars().for_each(|ch| _ = line.type_char(ch, now));
    line.part(vec![below("diary.txt", "Kyoto", 1)]);
    line.searched(Searched::default());
    press(&mut line, 0, false);
    line.type_char(' ', now);
    if let Some((path, modified)) = line.follow_preview() {
        let days = |i: usize| match i % 7 {
            3 => "The temple on the hill. We were alone there for an hour.".to_string(),
            5 => String::new(),
            i => format!("Day {i}, on foot and by tram."),
        };
        let lines: Vec<String> = (0..300).map(days).collect();
        let found = lines.iter().enumerate().filter_map(|(i, line)| Some((i, line.find("temple")?)));
        let found = Arc::new(found.map(|(i, at)| (i, at..at + 6)).collect());
        line.previewed(path, modified, Seen::Text { lines: Arc::new(lines), above: 41_200, cut: true, found });
    }
    let mut cut_off = list.clone();
    cut_off.cut_off(26);
    let mut duplicates = list.clone();
    duplicates.press(&Target::Act(Action::Duplicates), 1, Modifiers::default());
    let same = |name: &str, folder: &str, same: u32, i: i64| {
        let mut entry = below(name, folder, i);
        entry.same = same;
        entry
    };
    duplicates.part(vec![
        same("tram to kyoto.mp4", "Food", 1, 9),
        same("tram to kyoto.mp4", r"Old phone\Camera", 1, 9),
        same("kyoto 1 (2).jpg", "", 3, 1),
        same("kyoto 1.jpg", "", 3, 1),
        same("kyoto 1.jpg", r"Old phone\Camera", 3, 1),
    ]);
    duplicates.searched(Searched::default());
    let mut copies = duplicates.clone();
    copies.press(&Target::Act(Action::ChooseCopies), 1, Modifiers::default());
    let mut choosing = list.clone();
    choosing.key(0x41, Modifiers { ctrl: true, shift: true, alt: false });
    for ch in "type:photo".chars() {
        if let Some(Ask::Choose(query)) = choosing.type_char(ch, now) {
            choosing.choose_fitting(&files_services::search::filter(query));
        }
    }
    let mut typing = list.clone();
    typing.press(&Target::Path, 1, Modifiers::default());
    r"~\Pictures\K".chars().for_each(|ch| _ = typing.type_char(ch, std::time::Instant::now()));
    typing.offered(r"~\Pictures\", ["Kyoto", "Kyoto 2024", "Kobe, two days"].map(String::from).into());
    typing.typing.as_mut().expect("just opened").offer = Some(1);
    let mut bin = State::new(files_core::bin::PLACE.into());
    bin.places.clone_from(&list.places);
    let own = bin.places.iter().take_while(|place| place.group == Group::Own).count();
    bin.places.insert(own, place(files_core::bin::PLACE.into(), files_core::bin::NAME, Group::Own));
    let binned = |was: &str, folder, size, days: i64| {
        let kept = format!(r"C:\$Recycle.Bin\S-1-5-21\$R{days}").into();
        Entry::binned(std::path::Path::new(was), kept, folder, size, 1_798_200_000 - days * day)
    };
    bin.listed(Ok(vec![
        binned(r"C:\Users\mochi\Pictures\Kyoto\blurred.jpg", false, 3_100_000, 0),
        binned(r"D:\old project", true, 48_000_000, 2),
        binned(r"C:\Users\mochi\Documents\draft 3.docx", false, 61_000, 5),
    ]));
    bin.press(&Target::Row(1), 1, Modifiers::default());
    let mut archive = State::new(r"C:\Users\mochi\Downloads\Kyoto.zip".into());
    archive.places.clone_from(&list.places);
    archive.archived = true;
    let folder = |name: &str| Entry::new(name.into(), true, 0, 1_798_200_000, false);
    let files = vec![folder("photos"), file("tickets.pdf", 184_000, 3), file("older.zip", 5_400_000, 9)];
    archive.listed(Ok(files));
    vec![
        ("list", list),
        ("several", several),
        ("framed", framed),
        ("icons", icons),
        ("tabs", tabs),
        ("tabs-aside", aside),
        ("two", two),
        ("grid", grid),
        ("renaming", renaming),
        ("question", question),
        ("photo", photo),
        ("beside", beside),
        ("text", text),
        ("online", nothing),
        ("many", many),
        ("many-wrong", wrong),
        ("actions", actions),
        ("actions-found", found),
        ("actions-short", short),
        ("actions-folder", around),
        ("programs", programs),
        ("taken", taken),
        ("taken-folder", both),
        ("copying", copying),
        ("held", held),
        ("jobs", jobs),
        ("rights", rights),
        ("in-columns", near),
        ("columns", columns),
        ("menu", menu),
        ("bar-menu", tools),
        ("bar-dragged", tool),
        ("carried", carried),
        ("dragged", dragged),
        ("kept", kept),
        ("typing", typing),
        ("search", search),
        ("line", line),
        ("cut-off", cut_off),
        ("duplicates", duplicates),
        ("duplicates-chosen", copies),
        ("choosing", choosing),
        ("archive", archive),
        ("bin", bin),
        ("empty", empty),
        ("gone", gone),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::TILE;

    struct Fixed;

    impl Measure for Fixed {
        fn text(&self, text: &str, font: &Font) -> (f32, f32) {
            (text.chars().count() as f32 * font.size * 0.5, font.size * 1.3)
        }
    }

    fn frame(width: f32, height: f32) -> Frame {
        let (date, letters) = (sample_date, Default::default());
        Frame { width, height, scale: 1.0, maximised: false, active: true, hover: None, caption: None, date, letters }
    }

    #[test]
    fn everything_that_takes_clicks_is_in_the_window_and_clear_of_its_buttons() {
        for (width, height) in [(360.0, 240.0), (560.0, 400.0), (1100.0, 700.0), (3000.0, 1600.0)] {
            for (name, mut state) in samples() {
                state.fit(strip(width, height).h);
                state.widen(list_width(&state, (width, height)));
                state.scroll_by(50.0, false);
                for (rect, target) in look(&state, &frame(width, height), &Theme::default(), &Fixed).hits {
                    let inside = rect.x >= 0.0 && rect.right() <= width && rect.bottom() <= height && rect.w > 0.0;
                    let clear = rect.y >= CAPTION_HEIGHT || rect.right() <= width - 3.0 * CAPTION_BUTTON;
                    assert!(inside && clear, "{name} at {width}: {target:?} {rect:?}");
                }
            }
        }
    }

    #[test]
    fn the_tab_shown_is_in_sight_however_many_there_are() {
        let (_, mut state) = samples().remove(0);
        for i in 0..40 {
            state.open_tab(format!(r"C:\{i}").into(), false);
        }
        for (width, at) in [(420.0, 0), (420.0, 40), (1100.0, 0), (1100.0, 17), (1100.0, 40)] {
            state.turn_to(at);
            let size = (width, 600.0);
            let (places, plus) = tab_places(&state, size);
            let (_, rect) = places.iter().find(|(i, _)| *i == at).unwrap();
            assert!(
                rect.w >= TAB_LEAST - TAB_GAP - 0.1 && plus.right() <= width - 3.0 * CAPTION_BUTTON - DRAG_ROOM + 0.1
            );
            for (i, rect) in &places {
                assert_eq!(tab_at(&state, size, rect.x + 1.0, 0.0), *i);
            }
            assert_eq!(tab_at(&state, size, 9999.0, 0.0), places.last().unwrap().0);
        }
    }

    #[test]
    fn tabs_in_the_sidebar_leave_the_title_strip_and_can_be_dragged_out_of_sight() {
        let (_, mut state) = samples().into_iter().find(|(name, _)| *name == "tabs-aside").unwrap();
        for size in [(560.0, 320.0), (1100.0, 700.0), (1100.0, 1600.0)] {
            state.turn_to(8);
            state.tabs.fit(tab_room(&state, size).unwrap());
            let look = look(&state, &frame(size.0, size.1), &Theme::default(), &Fixed);
            assert!(look.hits.iter().all(|(rect, _)| rect.y >= CAPTION_HEIGHT), "all of the strip drags the window");
            let (places, _) = tab_places(&state, size);
            assert!(places.len() >= TABS_ASIDE && places.iter().any(|(i, _)| *i == 8), "{size:?}");
            for (i, rect) in &places {
                assert_eq!(tab_at(&state, size, 0.0, rect.y + 1.0), *i);
                assert!(over_tabs(&state, size, 20.0, rect.y + 1.0));
            }
            let (first, last) = (places[0].0, places.last().unwrap().0);
            assert_eq!(tab_at(&state, size, 0.0, 0.0), first.saturating_sub(1));
            assert_eq!(tab_at(&state, size, 0.0, 9999.0), (last + 1).min(15));
        }
        assert_eq!(tab_room(&state, (420.0, 700.0)), None, "no sidebar, so in the strip");
    }

    #[test]
    fn two_folders_share_the_window_where_there_is_room() {
        let (_, mut state) = samples().into_iter().find(|(name, _)| *name == "two").unwrap();
        for width in [773.0, 1100.0, 3001.0] {
            for right in [true, false] {
                assert_eq!(state.is_right(), right);
                let size = (width, 600.0);
                state.fit(strip(size.0, size.1).h);
                let look = look(&state, &frame(size.0, size.1), &Theme::default(), &Fixed);
                let (used, other) = (look.parts.pane.list, look.parts.other.unwrap().list);
                let (left, last) = if right { (other, used) } else { (used, other) };
                assert!(left.w >= PANE_LEAST && left.w == last.w && left.right() + PAD < last.x, "{width}");
                for (rect, target) in &look.hits {
                    let there = matches!(target, Target::There(_));
                    if let Target::Row(i) = target.inner() {
                        let list = if there { other } else { used };
                        assert!((list.x, list.w) == (rect.x, rect.w) && *i < state.entries.len().max(37));
                        assert_eq!(over_other(&state, size, rect.x + 1.0, rect.y), there);
                    }
                }
                state.switch();
            }
        }
        let narrow = look(&state, &frame(700.0, 600.0), &Theme::default(), &Fixed);
        assert!(narrow.parts.other.is_none(), "only the one in use");
        assert!(narrow.hits.iter().all(|(_, target)| !matches!(target, Target::There(_) | Target::ClosePane)));
    }

    #[test]
    fn a_column_moves_once_it_passes_the_middle_of_the_next() {
        let (_, mut state) = samples().remove(0);
        let size = (1100.0, 700.0);
        state.widen(list_width(&state, size));
        let places = |state: &State| column_places(state, size);
        let order = |state: &State| places(state).iter().map(|(column, ..)| column.title()).collect::<Vec<_>>();
        let (_, x, _) = places(&state)[3];
        state.hold_head(&Target::Column(Column::Size), x, 1);
        assert!(!state.drag_head(x - 2.0, &places(&state)));
        // Slowly over a wider one and back: at each step it changes its place once at most, and never back at once.
        let mut seen = vec![order(&state)];
        let way = |i: i32| x - if i < 300 { i as f32 } else { (600 - i) as f32 };
        for i in 0..=600 {
            state.drag_head(way(i), &places(&state));
            if seen.last() != Some(&order(&state)) {
                seen.push(order(&state));
            }
        }
        assert_eq!(seen.len(), 5, "{seen:?}");
        assert_eq!(seen[2], ["Name", "Size", "Modified", "Kind"]);
        assert_eq!(seen[0], seen[4]);
        // All the way at once.
        state.drag_head(0.0, &places(&state));
        assert_eq!(order(&state), seen[2]);
        assert_eq!(state.clicked_head(), None, "so it does not sort");
    }

    #[test]
    fn columns_lie_beside_one_another_and_clicks_go_to_the_right_one() {
        let (_, mut state) = samples().into_iter().find(|(name, _)| *name == "in-columns").unwrap();
        for size in [(1080.0, 700.0), (1500.0, 700.0), (3000.0, 700.0)] {
            state.fit(strip(size.0, size.1).h);
            state.widen(list_width(&state, size));
            let look = look(&state, &frame(size.0, size.1), &Theme::default(), &Fixed);
            let whole = lists(size.0, size.1);
            let own = look.parts.pane.list;
            for (slot, near) in state.neighbours() {
                let rect = column(&state, whole, slot);
                assert!(rect.x >= whole.x && rect.right() <= whole.right() && rect.w >= COLUMN_LEAST);
                assert!(rect.right() + PAD <= own.x || own.right() + PAD <= rect.x, "{slot} at {size:?}");
                assert_eq!(near_at(&state, size, rect.x + 5.0, false), Some(slot));
                let rows = look.hits.iter().filter(|(hit, target)| {
                    matches!(target, Target::Near(at, inner) if *at == slot && matches!(**inner, Target::Row(_)))
                        && hit.x == rect.x
                });
                assert_eq!(rows.count(), near.entries.len());
            }
            assert_eq!(near_at(&state, size, own.x + 5.0, false), None);
            let ((x, row), beyond) = spot(&state, size, own.x + 7.0, own.y + 40.0);
            assert_eq!((x, row as usize, beyond), (7.0, 1, 0.0));
        }
    }

    #[test]
    fn a_folder_goes_among_the_favourites_where_the_line_is() {
        let (_, mut state) = samples().into_iter().find(|(name, _)| *name == "menu").unwrap();
        let size = (1100.0, 700.0);
        let slot = |state: &State, y: f32| place_slot(state, size, Group::Favourite, 100.0, y);
        let seen = places_seen(&state, size);
        // The favourites are at 5 to 7.
        for (i, (_, rect)) in seen.iter().enumerate() {
            let before = i.clamp(5, 8) - 5;
            assert_eq!(slot(&state, rect.y + 2.0), Some(before));
            assert_eq!(slot(&state, rect.bottom() - 2.0), Some((i + 1).clamp(5, 8) - 5));
        }
        assert_eq!(slot(&state, 690.0), Some(3));
        assert_eq!((slot(&state, 5.0), place_slot(&state, size, Group::Favourite, SIDEBAR, 200.0)), (None, None));
        assert_eq!(place_slot(&state, (500.0, 700.0), Group::Favourite, 100.0, 200.0), None, "no sidebar");
        state.set_favourites(Favourites::default());
        assert_eq!((slot(&state, 60.0), slot(&state, 690.0)), (Some(0), Some(0)));
    }

    #[test]
    fn all_places_can_be_reached_in_a_low_window() {
        let (_, mut state) = samples().into_iter().find(|(name, _)| *name == "menu").unwrap();
        for (aside, size) in [(false, (900.0, 320.0)), (true, (900.0, 400.0)), (false, (900.0, 700.0))] {
            state.config.tabs.sidebar = aside;
            let last = state.places.len() - 1;
            for place in (0..=last).chain((0..=last).rev()) {
                (state.place, state.bring_place) = (place, true);
                state.above = places_above(&state, size);
                assert!(places_seen(&state, size).iter().any(|(i, _)| *i == place), "{place} at {size:?}");
            }
            state.bring_place = false;
            state.above = 99.0;
            state.above = places_above(&state, size);
            let seen = places_seen(&state, size);
            assert_eq!(seen.last().unwrap().0, last);
            assert_eq!(over_places(&state, size, 20.0, 100.0), seen.len() <= last);
            assert_eq!(state.above == 0.0, seen.len() > last);
        }
    }

    #[test]
    fn an_edge_follows_the_pointer() {
        for (name, right, width) in [("list", false, 1100.0), ("two", true, 1300.0), ("two", false, 1300.0)] {
            let (_, mut state) = samples().into_iter().find(|(sample, _)| *sample == name).unwrap();
            let size = (width, 700.0);
            state.widen(list_width(&state, size));
            if state.is_right() != right {
                state.switch();
            }
            for column in [Column::Modified, Column::Size] {
                let at = |state: &State| *column_places(state, size).iter().find(|place| place.0 == column).unwrap();
                let (_, x, width) = at(&state);
                state.hold_head(&Target::Edge(column), x - 5.0, 1);
                assert!(state.drag_head(x - 45.0, &column_places(&state, size)));
                assert_eq!(at(&state), (column, x - 40.0, width + 40.0), "{name}");
                state.drag_head(-9999.0, &column_places(&state, size));
                let (_, _, name_wide) = column_places(&state, size)[0];
                assert_eq!(name_wide, 160.0);
                state.hold_head(&Target::Edge(column), x, 2);
                assert!(!state.is_held() && at(&state).2 == width, "a double click makes it as it was");
            }
        }
    }

    #[test]
    fn long_names_break_where_words_do() {
        for (name, first, second) in [
            ("short.txt", "short.txt", ""),
            ("a name with words.txt", "a name", "with words.txt"),
            ("Wewnątrzwspólnotowe", "Wewnątrzws", "pólnotowe"),
            ("unattend.exe", "unattend", ".exe"),
            ("a loooooooooooooong", "a looooooo", "ooooooong"),
            ("🍡🍡🍡🍡🍡🍡🍡🍡🍡🍡🍡", "🍡🍡🍡🍡🍡🍡🍡🍡🍡🍡", "🍡"),
        ] {
            assert_eq!(two_lines(name, 50.0, |_| 5.0), (first, second));
        }
        assert_eq!(two_lines("ab", 1.0, |_| 5.0), ("a", "b"));
    }

    #[test]
    fn a_spot_in_the_grid_is_the_tile_drawn_there() {
        let (_, mut state) = samples().into_iter().find(|(name, _)| *name == "grid").unwrap();
        let size = (900.0, 600.0);
        state.fit(strip(size.0, size.1).h);
        state.widen(list_width(&state, size));
        state.scroll_by(60.0, false);
        let tiles: Vec<_> = look(&state, &frame(size.0, size.1), &Theme::default(), &Fixed).hits;
        let tiles = tiles.iter().filter_map(|(rect, target)| match target {
            Target::Row(i) => Some((*rect, *i)),
            _ => None,
        });
        let mut seen = 0;
        for (rect, i) in tiles {
            assert!(rect.w >= TILE.0);
            let (at, _) = spot(&state, size, rect.x + 5.0, rect.y + 5.0);
            state.hold(at, Modifiers::default());
            state.drag((at.0 + 6.0, at.1));
            assert_eq!(state.cursor, Some(i));
            assert!(state.chosen.count == 1 && state.entries[i].chosen, "the frame is inside it");
            state.let_go();
            seen += 1;
        }
        assert!(seen > 15, "{seen}");
    }

    #[test]
    fn a_spot_is_the_row_drawn_there() {
        let (_, mut state) = samples().remove(0);
        let size = (900.0, 600.0);
        let room = strip(size.0, size.1).h;
        state.fit(room);
        state.scroll_by(5.25 * 32.0, false);
        for (rect, target) in look(&state, &frame(size.0, size.1), &Theme::default(), &Fixed).hits {
            let Target::Row(i) = target else { continue };
            let ((x, row), beyond) = spot(&state, size, rect.x + 7.0, rect.y + rect.h / 2.0);
            assert_eq!((x, row as usize, beyond), (7.0, i, 0.0));
        }
        let ((_, above), up) = spot(&state, size, 300.0, 0.0);
        let ((_, below), down) = spot(&state, size, 300.0, 600.0);
        assert_eq!((above, below), (5.25, 5.25 + f64::from(room) / 32.0));
        assert!(up < 0.0 && down > 0.0);
    }

    #[test]
    fn the_scroll_bar_follows_the_pointer_from_end_to_end() {
        let (_, mut state) = samples().remove(0);
        let size = (900.0, 600.0);
        // So many that the thumb is as short as it gets.
        state.listed(Ok((0..1_000_000).map(|i| Entry::new(format!("{i}").into(), false, 1, 0, false)).collect()));
        state.fit(strip(size.0, size.1).h);
        let top = strip(size.0, size.1).y;
        assert_eq!(grip(&state, size, top + 5.0), Some(Ok(5.0)));
        assert_eq!(grip(&state, size, top + 300.0), Some(Err(true)));
        for (y, expected) in [(top + 5.0, 0.0), (9999.0, state.end()), (-50.0, 0.0)] {
            state.scroll_to(pulled(&state, size, 5.0, y).unwrap());
            assert_eq!(state.scroll, expected);
        }
        state.scroll_to(state.end());
        assert_eq!(state.in_view().end, 1_000_000);
        let look = look(&state, &frame(size.0, size.1), &Theme::default(), &Fixed);
        let last = look.hits.iter().rfind(|(_, target)| *target == Target::Row(999_999)).unwrap().0;
        assert_eq!((last.h, last.bottom()), (32.0, strip(size.0, size.1).bottom()), "all of the last row shows");
        state.listed(Ok(Vec::new()));
        assert_eq!(grip(&state, size, top), None);
    }

    #[test]
    fn only_rows_in_sight_are_drawn() {
        let (_, mut state) = samples().remove(0);
        let many = (0..100_000).map(|i| Entry::new(format!("{i}").into(), false, 1, 0, false)).collect();
        state.listed(Ok(many));
        state.fit(strip(900.0, 600.0).h);
        state.scroll_by(50_000.5 * 32.0, false);
        let look = look(&state, &frame(900.0, 600.0), &Theme::default(), &Fixed);
        let rows = look.hits.iter().filter(|(_, target)| matches!(target, Target::Row(_)));
        assert_eq!(rows.count(), 15);
        assert!(look.ops.len() + look.rows.len() < 200);
    }

    #[test]
    fn a_long_path_keeps_its_end() {
        let state = State::new(r"C:\one folder\another folder\a third folder\and here".into());
        let look = look(&state, &frame(400.0, 400.0), &Theme::default(), &Fixed);
        let shown = |wanted: &str| look.ops.iter().any(|op| matches!(op, DrawOp::Text { text, .. } if text == wanted));
        assert!(shown("and here") && !shown("C:"));
    }
}
