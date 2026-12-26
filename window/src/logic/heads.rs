//! The headings of the list: dragging them for the order of the columns and their edges for the width, and the panel
//! that says which are shown, where the keyboard does all of that.

use files_core::columns::Columns;
use files_core::entry::Column;
use mochi_ui::edit::Modifiers;

use super::{DRAG, Menu, Of, State, Target, Tool, vk};
use crate::view;

/// How much wider or narrower one press of a key makes a column, DIPs.
const NUDGE: f32 = 8.0;

/// Columns in sight with their left edges and widths, DIPs, the name's first.
type Places = Vec<(Column, f32, f32)>;

/// The heading of a column, or its left edge, held by the pointer.
#[derive(Clone, Debug)]
pub(super) struct Head {
    column: Column,
    /// Where it was taken hold of, DIPs.
    from: f32,
    /// How wide the column was then, when it is the edge that is held.
    width: Option<f32>,
    /// The columns and where they were when it began to be dragged; None while it may still be a click.
    before: Option<(Columns, Places)>,
}

impl State {
    /// The left button came down on `target` at `x`. False when that is not a heading or an edge.
    pub fn hold_head(&mut self, target: &Target, x: f32, clicks: u8) -> bool {
        let (column, edge) = match target.inner() {
            Target::Column(column) => (*column, false),
            Target::Edge(column) => (*column, true),
            _ => return false,
        };
        self.notice = None;
        self.end_naming();
        self.typing = None;
        self.picking = None;
        self.menu = None;
        self.question = None;
        if matches!(target, Target::There(_)) && !self.switch() {
            return true;
        }
        if edge && clicks == 2 {
            self.let_go();
            self.views.columns.unwiden(column);
            return true;
        }
        let shape = self.views.columns.all().iter().find(|shape| shape.column == column);
        let width = shape.filter(|_| edge).map(|shape| f32::from(shape.width));
        self.head = Some(Head { column, from: x, width, before: None });
        true
    }

    pub fn holds_head(&self) -> bool {
        self.head.is_some()
    }

    /// The column whose edge is being dragged.
    pub fn widening(&self) -> Option<Column> {
        self.head.as_ref().filter(|head| head.width.is_some()).map(|head| head.column)
    }

    /// The column that is being moved.
    pub fn moving(&self) -> Option<Column> {
        self.head.as_ref().filter(|head| head.before.is_some()).map(|head| head.column)
    }

    /// The column whose heading is held and was not dragged.
    pub fn clicked_head(&self) -> Option<Column> {
        self.head.as_ref().filter(|head| head.width.is_none() && head.before.is_none()).map(|head| head.column)
    }

    /// The pointer moved to `x` while it holds a heading or an edge. `places` are the columns in sight with their left
    /// edges and widths, the name's first. Whether that changed something.
    pub fn drag_head(&mut self, x: f32, places: &[(Column, f32, f32)]) -> bool {
        let Some(head) = &mut self.head else { return false };
        let (column, last) = (head.column, self.views.columns);
        if let Some(width) = head.width {
            let to = width + head.from - x;
            self.widen_column(column, to);
            return self.views.columns != last;
        }
        let begins = head.before.is_none();
        if begins && (column == Column::Name || (x - head.from).abs() < DRAG) {
            return false;
        }
        let (before, places) = head.before.get_or_insert_with(|| (last, places.to_vec()));
        self.views.columns = *before;
        let Some(at) = places.iter().position(|place| place.0 == column) else { return false };
        // Past the middle of another it takes its place. Where the others were at first decides, so that the same place
        // of the pointer always means the same order, whatever their widths are.
        let middle = |place: &&(Column, f32, f32)| place.1 + place.2 / 2.0;
        let right = places[at + 1..].iter().rfind(|place| x > middle(place));
        let left = places[1..at].iter().find(|place| x < middle(place));
        if let Some((other, ..)) = right.or(left) {
            self.views.columns.put(column, *other);
        }
        begins || self.views.columns != last
    }

    fn widen_column(&mut self, column: Column, to: f32) {
        self.views.columns.widen(column, to, view::column_room(self.width));
    }

    /// The right button came down on `target` beside the entries: on a heading it shows which columns there are, on a
    /// place or a button what can be done with it.
    pub fn press_right(&mut self, target: Option<&Target>) {
        self.notice = None;
        self.question = None;
        let Some(target) = target else { return };
        self.end_naming();
        match target.inner() {
            Target::Pick(_) | Target::Picker | Target::Line(_) | Target::Menu => {}
            Target::Jobs | Target::Job(_) => {}
            Target::Place(index) => {
                (self.typing, self.picking, self.menu) = (None, None, None);
                self.open_menu(*index);
            }
            inner if Tool::of_target(inner).is_some() && self.search.is_none() => {
                (self.typing, self.picking) = (None, None);
                self.menu = Tool::of_target(inner).map(|tool| Menu::Lines { of: Of::Tool(tool), line: 0 });
            }
            Target::Column(column) | Target::Edge(column) => {
                if !matches!(target, Target::There(_)) || self.switch() {
                    self.pick_columns(Some(*column));
                }
            }
            _ => (self.picking, self.menu, self.tabs.looking) = (None, None, None),
        }
    }

    /// Opens the panel in which columns are chosen, with the keyboard on `column`.
    pub fn pick_columns(&mut self, column: Option<Column>) {
        self.end_naming();
        self.typing = None;
        self.menu = None;
        self.let_go();
        let line = self.views.columns.all().iter().position(|shape| Some(shape.column) == column);
        self.picking = Some(line.unwrap_or(0));
    }

    /// Shows the column on this line of the panel, or no longer; the last line brings the usual ones back.
    pub fn pick(&mut self, line: usize) {
        self.picking = Some(line);
        let columns = &mut self.views.columns;
        let ruled = self.rule.as_mut().map(|rule| &mut rule.columns);
        match (columns.all().get(line).map(|shape| shape.column), ruled) {
            // Of a folder whose rule says which there are, until it is left.
            (Some(column), Some(Some(shown))) => match shown.iter().position(|known| *known == column) {
                Some(at) => drop(shown.remove(at)),
                None => shown.push(column),
            },
            (Some(column), _) => columns.toggle(column),
            (None, ruled) => {
                *columns = Columns::default();
                if let Some(ruled) = ruled {
                    *ruled = None;
                }
            }
        }
    }

    /// A key while columns are chosen. False when it means what it always does.
    pub(super) fn picking_key(&mut self, key: u16, held: Modifiers) -> bool {
        let Some(line) = self.picking.filter(|_| !held.alt) else { return false };
        let shapes = *self.views.columns.all().first_chunk::<3>().expect("always three");
        let last = shapes.len();
        let to = match key {
            vk::UP => line.saturating_sub(1),
            vk::DOWN => (line + 1).min(last),
            vk::HOME => 0,
            vk::END => last,
            _ => line,
        };
        match key {
            vk::ESCAPE | vk::TAB => self.picking = None,
            vk::H if held.ctrl && held.shift => self.picking = None,
            vk::ENTER => self.pick(line),
            vk::UP | vk::DOWN if held.ctrl => {
                if let (Some(shape), Some(other)) = (shapes.get(line), shapes.get(to)) {
                    self.views.columns.put(shape.column, other.column);
                    self.picking = Some(to);
                }
            }
            vk::UP | vk::DOWN | vk::HOME | vk::END => self.picking = Some(to),
            vk::LEFT | vk::RIGHT => {
                if let Some(shape) = shapes.get(line) {
                    let by = if key == vk::RIGHT { NUDGE } else { -NUDGE };
                    self.widen_column(shape.column, f32::from(shape.width) + by);
                }
            }
            _ if held.ctrl => {
                self.picking = None;
                return false;
            }
            vk::F5 | vk::F6 | vk::BACKSPACE => return false,
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::logic::Ask;
    use files_core::entry::Entry;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.widen(850.0);
        state.listed(Ok(["a", "b"].map(|name| Entry::new(name.into(), true, 0, 0, false)).into()));
        state
    }

    fn shown(state: &State) -> String {
        let of = |shape: &files_core::columns::Shape| {
            format!("{}{} {}", if shape.shown { "" } else { "no " }, shape.column.title(), shape.width)
        };
        state.views().columns.all().iter().map(of).collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn the_keyboard_does_all_that_the_mouse_does() {
        let mut s = state();
        s.key(vk::H, BOTH);
        s.key(vk::DOWN, NONE);
        s.type_char(' ', Instant::now());
        s.key(vk::RIGHT, NONE);
        s.key(vk::UP, CTRL);
        s.key(vk::UP, CTRL);
        assert_eq!((shown(&s).as_str(), s.picking), ("no Kind 118, Modified 136, Size 84", Some(0)));
        assert_eq!((s.cursor, s.chosen.count), (None, 0), "the list hears none of it");
        s.key(vk::ENTER, NONE);
        s.key(vk::END, NONE);
        s.key(vk::LEFT, NONE);
        s.key(vk::UP, CTRL);
        assert_eq!(shown(&s), "Kind 118, Modified 136, Size 84", "the last line is no column");
        s.key(vk::ENTER, NONE);
        assert!(s.views().is_empty());
        s.key(vk::ESCAPE, NONE);
        s.key(vk::DOWN, NONE);
        assert_eq!((s.picking, s.cursor), (None, Some(0)));
    }

    #[test]
    fn whatever_else_is_done_closes_the_panel() {
        let mut s = state();
        let open = |s: &mut State| s.press_right(Some(&Target::Edge(Column::Size)));
        open(&mut s);
        assert_eq!(s.picking, Some(2));
        s.press(&Target::Picker, 1, NONE);
        s.press(&Target::Pick(2), 1, NONE);
        s.press(&Target::Pick(2), 2, NONE);
        assert_eq!((s.picking, s.views().is_empty()), (Some(2), true), "twice is as before");
        s.press(&Target::Row(1), 1, NONE);
        assert_eq!((s.picking, s.cursor), (None, Some(1)));
        open(&mut s);
        s.press_right(Some(&Target::Row(0)));
        assert_eq!(s.picking, None);
        open(&mut s);
        assert_eq!(s.key(vk::T, CTRL), Some(Ask::Turn));
        s.turn_to(0);
        assert_eq!(s.picking, None);
        open(&mut s);
        s.key(vk::A, CTRL);
        assert_eq!((s.picking, s.chosen.count), (None, 2));
    }

    #[test]
    fn columns_are_the_same_in_every_folder() {
        let mut s = state();
        s.press_right(Some(&Target::Column(Column::Kind)));
        s.key(vk::ENTER, NONE);
        let kept = shown(&s);
        s.open_tab(r"D:\".into(), true);
        assert_eq!(shown(&s), kept);
        s.press(&Target::Split, 1, NONE);
        assert_eq!(shown(&s), kept);
        let there = |target| Target::There(Box::new(target));
        assert!(s.hold_head(&there(Target::Column(Column::Size)), 500.0, 1) && !s.is_right());
        assert_eq!((s.clicked_head(), shown(&s)), (Some(Column::Size), kept));
        s.let_go();
        assert!(!s.hold_head(&Target::Row(0), 0.0, 1) && !s.is_held());
    }
}
