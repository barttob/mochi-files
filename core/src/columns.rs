//! The columns of the list after the name: which are shown, in what order and how wide.

use crate::entry::Column;

/// How wide a column may be, DIPs: its heading and the arrow beside it always have room.
const LEAST: f32 = 64.0;
const MOST: f32 = 600.0;
/// What is left for the name at least; columns there is no room for beside it are left out.
const NAME: f32 = 160.0;
/// Which goes first when there is no room for all.
const SPARED: [Column; 3] = [Column::Kind, Column::Modified, Column::Size];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub column: Column,
    /// DIPs.
    pub width: u16,
    pub shown: bool,
}

/// The same for every folder. The name is always there, is first and has what the others leave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Columns([Shape; 3]);

impl Default for Columns {
    fn default() -> Self {
        let shape = |(column, width)| Shape { column, width, shown: true };
        Self([(Column::Modified, 136), (Column::Kind, 110), (Column::Size, 84)].map(shape))
    }
}

impl Columns {
    /// All of them in their order, shown or not.
    pub fn all(&self) -> &[Shape] {
        &self.0
    }

    /// Those shown when they and the name have `room` DIPs together.
    pub fn fitting(&self, room: f32) -> Vec<Shape> {
        let mut out: Vec<Shape> = self.0.into_iter().filter(|shape| shape.shown).collect();
        for column in SPARED {
            if room - wide(&out) >= NAME {
                break;
            }
            out.retain(|shape| shape.column != column);
        }
        out
    }

    /// The same columns, but these shown and no others.
    pub fn only(mut self, shown: &[Column]) -> Self {
        self.0.iter_mut().for_each(|shape| shape.shown = shown.contains(&shape.column));
        self
    }

    pub fn toggle(&mut self, column: Column) {
        if let Some(shape) = self.shape(column) {
            shape.shown = !shape.shown;
        }
    }

    /// Makes it as wide as `to`, or as near to that as it can be without another losing its place in `room`.
    pub fn widen(&mut self, column: Column, to: f32, room: f32) {
        let fitting = self.fitting(room);
        let fits = fitting.iter().find(|shape| shape.column == column);
        let most = fits.map_or(MOST, |shape| f32::from(shape.width) + room - wide(&fitting) - NAME);
        if let Some(shape) = self.shape(column) {
            shape.width = to.min(most).clamp(LEAST, MOST) as u16;
        }
    }

    /// As wide as at first.
    pub fn unwiden(&mut self, column: Column) {
        let usual = Self::default().shape(column).map(|shape| shape.width);
        if let Some((shape, width)) = self.shape(column).zip(usual) {
            shape.width = width;
        }
    }

    /// Moves it to where `other` is, which makes room.
    pub fn put(&mut self, column: Column, other: Column) {
        let place = |column| self.0.iter().position(|shape| shape.column == column);
        let (Some(from), Some(to)) = (place(column), place(other)) else { return };
        if from < to {
            self.0[from..=to].rotate_left(1);
        } else {
            self.0[to..=from].rotate_right(1);
        }
    }

    fn shape(&mut self, column: Column) -> Option<&mut Shape> {
        self.0.iter_mut().find(|shape| shape.column == column)
    }

    /// Each with its width and whether it is shown, with tab characters between.
    pub(crate) fn write(&self) -> String {
        let shape = |shape: &Shape| {
            format!("{} {} {}", shape.column.title(), shape.width, if shape.shown { "on" } else { "off" })
        };
        self.0.each_ref().map(shape).join("\t")
    }

    /// What `write` wrote; None when it is something else.
    pub(crate) fn read(text: &str) -> Option<Self> {
        let mut shapes = Vec::new();
        for shape in text.split('\t') {
            let [title, width, shown] = shape.split(' ').collect::<Vec<_>>().try_into().ok()?;
            let column = SPARED.into_iter().find(|column| column.title() == title)?;
            let width = width.parse().ok().filter(|width| (LEAST..=MOST).contains(&f32::from(*width)))?;
            if shapes.iter().any(|shape: &Shape| shape.column == column) {
                return None;
            }
            shapes.push(Shape { column, width, shown: shown == "on" });
        }
        shapes.try_into().ok().map(Self)
    }
}

fn wide(shapes: &[Shape]) -> f32 {
    shapes.iter().map(|shape| f32::from(shape.width)).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use Column::{Kind, Modified, Name, Size};

    fn order(shapes: &[Shape]) -> Vec<Column> {
        shapes.iter().map(|shape| shape.column).collect()
    }

    #[test]
    fn columns_without_room_are_left_out_and_come_back() {
        let columns = Columns::default();
        assert_eq!(order(&columns.fitting(490.0)), [Modified, Kind, Size]);
        assert_eq!(order(&columns.fitting(489.0)), [Modified, Size]);
        assert_eq!(order(&columns.fitting(379.0)), [Size]);
        assert_eq!(order(&columns.fitting(100.0)), []);
    }

    #[test]
    fn a_column_grows_only_into_the_name() {
        let mut columns = Columns::default();
        columns.widen(Size, 9999.0, 590.0);
        assert_eq!(columns.all()[2].width, 184);
        assert_eq!(columns.fitting(590.0).len(), 3, "none is pushed out");
        columns.widen(Size, -5.0, 590.0);
        assert_eq!(columns.all()[2].width, 64);
        columns.widen(Size, 9999.0, 100.0);
        assert_eq!(columns.all()[2].width, 600, "one there is no room for now has it in a wider window");
        columns.unwiden(Size);
        assert_eq!(columns, Columns::default());
    }

    #[test]
    fn columns_move_past_others_shown_or_not() {
        let mut columns = Columns::default();
        columns.put(Modified, Size);
        assert_eq!(order(columns.all()), [Kind, Size, Modified]);
        columns.toggle(Size);
        columns.put(Modified, Kind);
        assert_eq!(order(&columns.fitting(999.0)), [Modified, Kind]);
        columns.put(Name, Size);
        assert_eq!(order(columns.all()), [Modified, Kind, Size], "the name stays where it is");
    }
}
