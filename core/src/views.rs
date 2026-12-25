//! How folders are shown, each in its own way, and that as text for the file that remembers it.

use std::path::{Path, PathBuf};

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
}

const FIRST: &str = "mochi-files views 1";

impl Views {
    pub fn of(&self, folder: &Path) -> View {
        self.list.iter().find(|(known, _)| known == folder).map_or_else(View::default, |(_, view)| *view)
    }

    /// Whether `folder` is shown in a way of its own.
    pub fn has(&self, folder: &Path) -> bool {
        self.list.iter().any(|(known, _)| known == folder)
    }

    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub fn set(&mut self, folder: &Path, view: View) {
        self.list.retain(|(known, _)| known != folder);
        if view == View::default() {
            return;
        }
        if self.list.len() == MOST {
            self.list.remove(0);
        }
        self.list.push((folder.to_path_buf(), view));
    }

    /// A line for each folder: its kind, its order and its path, with tab characters between. Folders whose names are
    /// not valid Unicode are left out.
    pub fn write(&self) -> String {
        let mut out = format!("{FIRST}\n");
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
            let [kind, column, way, folder] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let kind = match kind {
                "grid" => Kind::Grid,
                "details" => Kind::Details,
                _ => return None,
            };
            let column = Column::ALL.into_iter().find(|known| known.title() == column)?;
            views.set(Path::new(folder), View { kind, order: Order { column, descending: way == "down" } });
        }
        Some(views)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: View = View { kind: Kind::Grid, order: Order { column: Column::Modified, descending: true } };

    #[test]
    fn folders_come_back_as_they_were_shown() {
        let mut views = Views::default();
        views.set(Path::new(r"D:\zażółć 🍡"), GRID);
        views.set(Path::new(r"C:\"), View { kind: Kind::Details, ..GRID });
        let back = Views::read(&views.write()).unwrap();
        assert_eq!((&back, back.of(Path::new(r"D:\zażółć 🍡"))), (&views, GRID));
        assert_eq!(back.of(Path::new(r"D:\")), View::default());
        for wrong in ["", "hello", &views.write().replace("grid", "pile"), &views.write().replace("Modified", "Age")] {
            assert_eq!(Views::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn only_what_differs_is_kept_and_not_without_end() {
        let mut views = Views::default();
        let folder = |i: usize| PathBuf::from(format!(r"C:\{i}"));
        for i in 0..=MOST {
            views.set(&folder(i), GRID);
        }
        assert!(!views.has(&folder(0)) && views.has(&folder(1)) && views.has(&folder(MOST)));
        views.set(&folder(1), View::default());
        assert!(!views.has(&folder(1)) && views.list.len() == MOST - 1);
    }
}
