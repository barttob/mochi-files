//! How folders are shown that the user has not shown in a way of their own: as a rule of files.toml says, by where they are
//! or by what is in them, which only the thread that reads them knows.

use std::path::Path;

use files_core::columns::Columns;
use files_core::rules::{Rule, Rules};
use files_core::views::{Kind, View};

use super::State;

impl State {
    /// The view of a folder without having looked into it.
    pub(super) fn view_of(&self, folder: &Path) -> View {
        let ruled = || self.config.rules.of_path(folder).map_or_else(View::default, |rule| rule.view());
        self.views.of(folder).unwrap_or_else(ruled)
    }

    /// The view of this folder unless the user wants another.
    pub(super) fn usual(&self) -> View {
        if self.is_bin() {
            return Self::bin_view();
        }
        self.rule.as_ref().map_or_else(View::default, Rule::view)
    }

    /// Another folder is to be shown, or by other rules.
    pub(super) fn forget_rule(&mut self) {
        (self.rule, self.unruled) = (None, true);
    }

    /// The view for this folder, for which the user has his `own` or not. What is in it may still change that.
    pub(super) fn dress(&mut self, own: Option<View>) -> View {
        self.own = own.is_some();
        if let Some(rule) = self.config.rules.of_path(self.history.here()) {
            (self.rule, self.unruled) = (Some(rule), false);
        }
        own.unwrap_or_else(|| self.usual())
    }

    /// The rules to look into this folder with, and whether its order is the user's own; None when there is nothing to find
    /// out.
    pub fn rules(&self) -> Option<(Rules, bool)> {
        let rules = &self.config.rules;
        (self.unruled && rules.look_inside()).then(|| (rules.clone(), self.own))
    }

    /// Something of the folder has been read, and this is the rule for it. The entries are in its order already.
    pub fn ruled(&mut self, rule: Option<Rule>) {
        if self.search.is_some() || !std::mem::take(&mut self.unruled) || rule.is_none() {
            return;
        }
        self.rule = rule;
        if !self.own {
            self.wear(self.usual());
        }
    }

    /// Shows the folder like this, whose entries are in that order or are to be read.
    pub(super) fn wear(&mut self, view: View) {
        self.order = view.order;
        // Columns stay until another view is chosen.
        if self.coming != Kind::Columns {
            self.show_kind(view.kind);
        }
    }

    /// The `columns` of the window as this folder shows them.
    pub fn dressed(&self, columns: Columns) -> Columns {
        match self.rule.as_ref().and_then(|rule| rule.columns.as_ref()) {
            Some(shown) => columns.only(shown),
            None => columns,
        }
    }

    pub fn columns(&self) -> Columns {
        self.dressed(self.views.columns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Ask, Target, vk};
    use files_core::config::Config;
    use files_core::entry::{Column, Entry, Order};
    use files_core::session::Session;
    use files_core::views::Views;
    use mochi_ui::edit::Modifiers;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const BOTH: Modifiers = Modifiers { shift: true, ..CTRL };
    const NEWEST: Order = Order { column: Column::Modified, descending: true };

    fn config(rules: &str) -> Config {
        Config::parse(&format!("[rules]\n{rules}")).unwrap()
    }

    /// Reads the folder shown as the desk does.
    fn read(state: &mut State, names: &[&str]) {
        let entries: Vec<Entry> =
            names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 0, 0, false)).collect();
        let rule = state.rules().and_then(|(rules, _)| rules.of_entries(&entries));
        state.ruled(rule);
        state.listed(Ok(entries));
    }

    fn state(rules: &str) -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.widen(850.0);
        assert_eq!(state.set_config(config(rules)), Some(Ask::Read), "by other rules from now on");
        read(&mut state, &["notes.txt", "photos"]);
        state
    }

    const PHOTOS: [&str; 3] = ["a.jpg", "b.jpg", "c.jpg"];

    #[test]
    fn what_is_in_a_folder_says_how_it_is_shown_until_the_user_does() {
        let mut s = state("pictures = 'grid by modified down with size'");
        assert_eq!((s.kind(), s.order), (Kind::Details, Order::default()));
        s.go(r"C:\work\photos".into());
        read(&mut s, &PHOTOS);
        assert_eq!((s.kind(), s.order, s.views().is_empty()), (Kind::Grid, NEWEST, true));
        assert_eq!(s.columns().all().iter().filter(|shape| shape.shown).count(), 1);
        assert!(s.rules().is_none(), "once is enough");
        // Rows by name are usual elsewhere, and here the user's own.
        s.key(vk::SIX, BOTH);
        s.press(&Target::Column(Column::Name), 1, NONE);
        s.go(r"C:\work".into());
        read(&mut s, &["notes.txt"]);
        assert_eq!((s.kind(), s.order), (Kind::Details, Order::default()));
        assert!(s.columns().all().iter().all(|shape| shape.shown));
        s.go(r"C:\work\photos".into());
        read(&mut s, &PHOTOS);
        assert_eq!((s.kind(), s.order), (Kind::Details, Order::default()));
        // As the rule has it is nobody's own.
        s.key(vk::TWO, BOTH);
        s.press(&Target::Column(Column::Modified), 1, NONE);
        s.press(&Target::Column(Column::Modified), 1, NONE);
        assert!(s.views().is_empty());
    }

    #[test]
    fn where_a_folder_is_says_so_before_it_is_read() {
        let mut s = state(r"'C:\work\photos' = 'grid by modified down'");
        s.go(r"C:\work\photos\2026".into());
        assert_eq!((s.order, s.rules()), (NEWEST, None));
        read(&mut s, &["a.txt"]);
        assert_eq!(s.kind(), Kind::Grid);
        s.set_config(config(""));
        assert_eq!((s.kind(), s.order), (Kind::Details, Order::default()), "the rule is gone");
    }

    #[test]
    fn tabs_and_two_folders_keep_what_the_rules_say() {
        let mut s = state("pictures = 'grid by modified down'");
        s.go(r"C:\work\photos".into());
        read(&mut s, &PHOTOS);
        s.key(vk::T, CTRL);
        read(&mut s, &["notes.txt"]);
        assert_eq!(s.kind(), Kind::Details);
        s.turn_to(0);
        assert_eq!((s.kind(), s.order), (Kind::Grid, NEWEST), "before it is read again");
        read(&mut s, &PHOTOS);
        assert_eq!((s.kind(), s.order), (Kind::Grid, NEWEST));
        let session = Session::read(&s.session().write()).unwrap();
        let mut back = State::of_session(session, Views::default(), s.config.clone()).unwrap();
        read(&mut back, &PHOTOS);
        assert_eq!((back.kind(), back.order, back.views().is_empty()), (Kind::Grid, NEWEST, true), "after a restart");
    }

    #[test]
    fn a_column_shown_beside_the_rule_is_so_until_the_folder_is_left() {
        let mut s = state(r"'C:\work\photos' = 'rows with size'");
        s.go(r"C:\work\photos".into());
        let shown = |s: &State| {
            let shown = s.columns().all().iter().filter(|shape| shape.shown).map(|s| s.column).collect::<Vec<_>>();
            (shown.len(), s.views().is_empty())
        };
        s.pick(0);
        assert_eq!(shown(&s), (2, true));
        s.pick(3);
        assert_eq!(shown(&s), (3, true), "the usual ones");
        s.go(r"C:\work".into());
        s.go(r"C:\work\photos".into());
        assert_eq!(shown(&s), (1, true));
    }
}
