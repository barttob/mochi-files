//! How folders are shown, each in its own way, with the columns of all, and that as text for the file that remembers it.

use std::path::{Path, PathBuf};

use crate::columns::Columns;
use crate::entry::{Column, Order};

/// Folders remembered. The one changed longest ago is forgotten first.
const MOST: usize = 500;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// A row for each entry, with columns.
    #[default]
    Details,
    /// Large icons with names under them.
    Grid,
    /// Names only, with the folders that hold this one beside it. It belongs to a tab and is never kept for a folder.
    Columns,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub kind: Kind,
    pub order: Order,
}

/// The folders that are shown in another way than the usual one.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Views {
    /// The last is the one changed last.
    list: Vec<(PathBuf, View)>,
    /// The same in all folders.
    pub columns: Columns,
}

const FIRST: &str = "mochi-files views 1";
/// What the line with the columns starts with.
const COLUMNS: &str = "columns\t";

impl Views {
    /// How `folder` is shown when it is shown in a way of its own.
    pub fn of(&self, folder: &Path) -> Option<View> {
        self.list.iter().find(|(known, _)| known == folder).map(|(_, view)| *view)
    }

    /// Whether everything is as usual.
    pub fn is_empty(&self) -> bool {
        self.list.is_empty() && self.columns == Columns::default()
    }

    /// `folder` is shown as `view` from now on. Nothing is kept when that is the `usual` way for it.
    pub fn set(&mut self, folder: &Path, view: View, usual: View) {
        self.list.retain(|(known, _)| known != folder);
        if view != usual {
            self.add(folder, view);
        }
    }

    fn add(&mut self, folder: &Path, view: View) {
        if self.list.len() == MOST {
            self.list.remove(0);
        }
        self.list.push((folder.to_path_buf(), view));
    }

    /// Folders have other names now, as `now` says; None for those that have not.
    pub fn rebase(&mut self, now: &dyn Fn(&Path) -> Option<PathBuf>) {
        for (folder, _) in &mut self.list {
            if let Some(now) = now(folder) {
                *folder = now;
            }
        }
    }

    /// A line for the columns, unless they are the usual ones, and one for each folder: its kind, its order and its
    /// path, with tab characters between. Folders whose names are not valid Unicode are left out.
    pub fn write(&self) -> String {
        let mut out = format!("{FIRST}\n");
        if self.columns != Columns::default() {
            out.push_str(&format!("{COLUMNS}{}\n", self.columns.write()));
        }
        for (folder, view) in &self.list {
            let Some(folder) = folder.to_str() else { continue };
            let kind = if view.kind == Kind::Grid { "grid" } else { "details" };
            let way = if view.order.descending { "down" } else { "up" };
            out.push_str(&format!("{kind}\t{}\t{way}\t{folder}\n", view.order.column.title()));
        }
        out
    }

    /// What `write` wrote; None when it is something else.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(FIRST) {
            return None;
        }
        let mut views = Self::default();
        for line in lines.filter(|line| !line.is_empty()) {
            if let Some(columns) = line.strip_prefix(COLUMNS) {
                views.columns = Columns::read(columns)?;
                continue;
            }
            let [kind, column, way, folder] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let kind = match kind {
                "grid" => Kind::Grid,
                "details" => Kind::Details,
                _ => return None,
            };
            let column = Column::ALL.into_iter().find(|known| known.title() == column)?;
            let folder = Path::new(folder);
            views.list.retain(|(known, _)| known != folder);
            views.add(folder, View { kind, order: Order { column, descending: way == "down" } });
        }
        Some(views)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: View = View { kind: Kind::Grid, order: Order { column: Column::Modified, descending: true } };

    const USUAL: View = View { kind: Kind::Details, order: Order { column: Column::Name, descending: false } };

    #[test]
    fn folders_come_back_as_they_were_shown() {
        let mut views = Views::default();
        views.set(Path::new(r"D:\zażółć 🍡"), GRID, USUAL);
        views.set(Path::new(r"C:\"), View { kind: Kind::Details, ..GRID }, USUAL);
        // A rule would have it otherwise.
        views.set(Path::new(r"C:\photos"), USUAL, GRID);
        let back = Views::read(&views.write()).unwrap();
        assert_eq!((&back, back.of(Path::new(r"D:\zażółć 🍡"))), (&views, Some(GRID)));
        assert_eq!((back.of(Path::new(r"D:\")), back.of(Path::new(r"C:\photos"))), (None, Some(USUAL)));
        for wrong in ["", "hello", &views.write().replace("grid", "pile"), &views.write().replace("Modified", "Age")] {
            assert_eq!(Views::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn the_columns_come_back_and_nothing_else_is_taken_for_them() {
        let mut views = Views::default();
        assert!(views.is_empty() && !views.write().contains("columns"));
        views.columns.put(Column::Size, Column::Modified);
        views.columns.toggle(Column::Kind);
        views.columns.widen(Column::Modified, 201.0, 9999.0);
        let text = views.write();
        assert_eq!(Views::read(&text), Some(views.clone()));
        assert!(!views.is_empty(), "worth keeping without any folder");
        for (from, to) in [("Kind", "Size"), ("201", "20"), ("201", "x"), ("\tKind 110 off", ""), ("Kind", "Name")] {
            let wrong = text.replace(from, to);
            assert!(wrong != text && Views::read(&wrong).is_none(), "{wrong}");
        }
    }

    #[test]
    fn only_what_differs_is_kept_and_not_without_end() {
        let mut views = Views::default();
        let folder = |i: usize| PathBuf::from(format!(r"C:\{i}"));
        for i in 0..=MOST {
            views.set(&folder(i), GRID, USUAL);
        }
        assert!(views.of(&folder(0)).is_none() && views.of(&folder(1)).is_some() && views.of(&folder(MOST)).is_some());
        views.set(&folder(1), USUAL, USUAL);
        assert!(views.of(&folder(1)).is_none() && views.list.len() == MOST - 1);
    }
}
