//! The tabs of a window as text, for the file that brings them back after a restart.

use std::path::PathBuf;

use crate::entry::{Column, Order};

/// A tab without what is in its folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tab {
    pub folder: PathBuf,
    /// The name the user gave it.
    pub name: Option<String>,
    pub pinned: bool,
    pub order: Order,
    /// A second folder, side by side with this one, which is the one in use.
    pub beside: Option<Beside>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Beside {
    pub folder: PathBuf,
    pub order: Order,
    /// It is on the left of the one in use.
    pub left: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Session {
    pub tabs: Vec<Tab>,
    /// Which of them is shown.
    pub at: usize,
}

const FIRST: &str = "mochi-files tabs 1";

impl Session {
    /// A line for each tab: whether it is shown and pinned, its order, folder and name, with tab characters between.
    /// A second folder has a line of its own after it. Folders whose names are not valid Unicode are left out.
    pub fn write(&self) -> String {
        let mut out = format!("{FIRST}\n");
        for (i, tab) in self.tabs.iter().enumerate() {
            let Some(folder) = tab.folder.to_str() else { continue };
            let shown = if i == self.at { "shown" } else { "-" };
            let pinned = if tab.pinned { "pinned" } else { "-" };
            let way = if tab.order.descending { "down" } else { "up" };
            let name = tab.name.as_deref().unwrap_or_default().replace(char::is_control, " ");
            out.push_str(&format!("{shown}\t{pinned}\t{}\t{way}\t{folder}\t{name}\n", tab.order.column.title()));
            if let Some(beside) = &tab.beside
                && let Some(folder) = beside.folder.to_str()
            {
                let side = if beside.left { "left" } else { "right" };
                let way = if beside.order.descending { "down" } else { "up" };
                out.push_str(&format!("{side}\t-\t{}\t{way}\t{folder}\t\n", beside.order.column.title()));
            }
        }
        out
    }

    /// What `write` wrote; None when it is something else.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(FIRST) {
            return None;
        }
        let mut session = Self::default();
        for line in lines.filter(|line| !line.is_empty()) {
            let [shown, pinned, column, way, folder, name] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let order = Order {
                column: Column::ALL.into_iter().find(|known| known.title() == column)?,
                descending: way == "down",
            };
            if let "left" | "right" = shown {
                let beside = Beside { folder: folder.into(), order, left: shown == "left" };
                session.tabs.last_mut()?.beside = Some(beside);
                continue;
            }
            if shown == "shown" {
                session.at = session.tabs.len();
            }
            session.tabs.push(Tab {
                folder: PathBuf::from(folder),
                name: (!name.is_empty()).then(|| name.to_string()),
                pinned: pinned == "pinned",
                order,
                beside: None,
            });
        }
        Some(session)
    }

    /// Shows `folder`: in the tab that has it, or in a new one at the end.
    pub fn show(&mut self, folder: PathBuf) {
        self.at = self.tabs.iter().position(|tab| tab.folder == folder).unwrap_or_else(|| {
            self.tabs.push(Tab { folder, name: None, pinned: false, order: Order::default(), beside: None });
            self.tabs.len() - 1
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let order = Order { column: Column::Size, descending: true };
        let tab = |folder: &str, name: Option<&str>, pinned, order| Tab {
            folder: folder.into(),
            name: name.map(Into::into),
            pinned,
            order,
            beside: pinned.then(|| Beside { folder: r"E:\beside".into(), order, left: true }),
        };
        let tabs = vec![
            tab(r"C:\", None, true, Order::default()),
            tab(r"D:\zażółć 🍡", Some("Two\twords"), false, order),
            tab(r"\\nas\films", None, false, Order::default()),
        ];
        Session { tabs, at: 1 }
    }

    #[test]
    fn tabs_come_back_as_they_were() {
        let mut expected = session();
        expected.tabs[1].name = Some("Two words".into());
        assert_eq!(Session::read(&session().write()), Some(expected));
        assert_eq!(Session::read(&Session::default().write()), Some(Session::default()));
    }

    #[test]
    fn anything_else_is_not_taken_for_tabs() {
        let text = session().write();
        for wrong in ["", "hello", &text[5..], &text.replace("Size", "Colour"), &text.replace("shown\t", "")] {
            assert_eq!(Session::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_folder_that_is_open_gets_no_second_tab() {
        let mut session = session();
        session.show(r"C:\".into());
        assert_eq!((session.at, session.tabs.len()), (0, 3));
        session.show(r"C:\new".into());
        assert_eq!((session.at, session.tabs.len()), (3, 4));
    }
}
