//! `[rules]`: how folders are shown that the user has not shown in another way, by what is in them or where they are.

use std::collections::BTreeMap;
use std::path::Path;

use serde::Deserialize;
use toml::Spanned;

use crate::entry::{Column, Entry, Order};
use crate::search;
use crate::views::{Kind, View};

/// What most of a folder is, as in files.toml. The words are those that `type:` knows when files are looked for.
pub const CONTENTS: [&str; 4] = ["pictures", "films", "music", "documents"];
/// Fewer files say nothing about a folder.
const LEAST: usize = 3;

/// How a folder is shown; what a rule does not say is as usual.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    pub kind: Option<Kind>,
    pub order: Option<Order>,
    /// The columns shown beside the name.
    pub columns: Option<Vec<Column>>,
}

impl Rule {
    /// `grid`, `rows by modified down` or `by size down with size kind`: how, in which order and with which columns.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut out = Self::default();
        let mut words = text.split([' ', ',']).filter(|word| !word.is_empty()).peekable();
        let column = |word: &str| Column::ALL.into_iter().find(|column| column.title().eq_ignore_ascii_case(word));
        while let Some(word) = words.next() {
            match word.to_ascii_lowercase().as_str() {
                "rows" => out.kind = Some(Kind::Details),
                "grid" => out.kind = Some(Kind::Grid),
                "by" => {
                    let by = words.next().and_then(column).ok_or("after \"by\" comes name, modified, kind or size")?;
                    let descending = words.next_if(|word| word.eq_ignore_ascii_case("down")).is_some();
                    out.order = Some(Order { column: by, descending });
                }
                "with" => {
                    let mut with = Vec::new();
                    while let Some(shown) = words.peek().and_then(|word| column(word)) {
                        with.push(shown);
                        words.next();
                    }
                    if with.is_empty() {
                        return Err("after \"with\" come columns: modified, kind, size, or only name".into());
                    }
                    out.columns = Some(with);
                }
                other => {
                    return Err(format!(
                        "\"{other}\" says nothing about a folder; for one, \"grid by modified down\" or \"rows with size\" do"
                    ));
                }
            }
        }
        Ok(out)
    }

    /// The view of a folder that has none of its own.
    pub fn view(&self) -> View {
        View { kind: self.kind.unwrap_or_default(), order: self.order.unwrap_or_default() }
    }
}

/// By what they are about: a word of `CONTENTS`, or a folder with all its path, which holds for those in it too.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(transparent)]
pub struct Rules(BTreeMap<String, Spanned<String>>);

fn is_path(text: &str) -> bool {
    text.starts_with(r"\\") || text.get(1..3) == Some(r":\")
}

impl Rules {
    pub fn is_empty(&self) -> bool {
        self.0.values().all(|rule| rule.get_ref().trim().is_empty())
    }

    fn get(&self, name: &str) -> Option<Rule> {
        let written = self.0.get(name)?.get_ref();
        Rule::parse(written).ok().filter(|_| !written.trim().is_empty())
    }

    /// What is written for one of `CONTENTS`.
    pub fn written(&self, content: &str) -> &str {
        self.0.get(content).map_or("", |rule| rule.get_ref())
    }

    /// Whether what is in a folder says how to show it.
    pub fn look_inside(&self) -> bool {
        CONTENTS.iter().any(|content| self.get(content).is_some())
    }

    /// The rule for `folder` or for the nearest folder that holds it.
    pub fn of_path(&self, folder: &Path) -> Option<Rule> {
        let paths: Vec<&String> = self.0.keys().filter(|key| is_path(key)).collect();
        if paths.is_empty() {
            return None;
        }
        let same = |path: &Path, key: &str| {
            let lower = |text: &str| text.trim_end_matches('\\').to_lowercase();
            path.to_str().is_some_and(|path| lower(path) == lower(key))
        };
        folder.ancestors().find_map(|path| self.get(paths.iter().find(|key| same(path, key))?))
    }

    /// The rule for a folder with `entries` in it: for what two of three of its files are, unless it has more folders.
    pub fn of_entries(&self, entries: &[Entry]) -> Option<Rule> {
        if !self.look_inside() {
            return None;
        }
        let mut counts = [0; CONTENTS.len()];
        let (mut files, mut folders) = (0, 0);
        for entry in entries.iter().filter(|entry| !entry.hidden) {
            if entry.folder {
                folders += 1;
                continue;
            }
            files += 1;
            if let Some(content) = CONTENTS.iter().position(|content| search::is_a(content, entry.extension())) {
                counts[content] += 1;
            }
        }
        if files < LEAST || folders > files {
            return None;
        }
        // A camera makes both.
        let [pictures, films, ..] = &mut counts;
        if pictures >= films {
            *pictures += *films
        } else {
            *films += *pictures
        }
        let most = (0..counts.len()).rev().max_by_key(|content| counts[*content])?;
        if counts[most] * 3 >= files * 2 { self.get(CONTENTS[most]) } else { None }
    }

    /// The first mistake, with its place in the file.
    pub fn check(&self) -> Result<(), (usize, String)> {
        for (name, rule) in &self.0 {
            let at = |problem: String| (rule.span().start, problem);
            if !CONTENTS.contains(&name.as_str()) && !is_path(name) {
                let known = CONTENTS.join(", ");
                return Err(at(format!("a rule is for {known}, or for a folder with all its path, not for {name}")));
            }
            Rule::parse(rule.get_ref()).map_err(at)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn rules(text: &str) -> Rules {
        Config::parse(&format!("[rules]\n{text}")).unwrap().rules
    }

    fn entries(names: &[&str]) -> Vec<Entry> {
        names.iter().map(|name| Entry::new(name.into(), !name.contains('.'), 1, 0, false)).collect()
    }

    #[test]
    fn a_rule_says_how_in_which_order_and_with_what() {
        let rule = Rule::parse("Grid by Modified down, with size kind").unwrap();
        let order = Order { column: Column::Modified, descending: true };
        assert_eq!(rule.view(), View { kind: Kind::Grid, order });
        assert_eq!(rule.columns, Some(vec![Column::Size, Column::Kind]));
        assert_eq!(Rule::parse("by size").unwrap().view().order, Order { column: Column::Size, descending: false });
        assert_eq!(Rule::parse("").unwrap(), Rule::default());
        for (wrong, words) in [("pile", "says nothing"), ("by", "after"), ("by down", "after"), ("with", "after")] {
            assert!(Rule::parse(wrong).unwrap_err().contains(words), "{wrong}");
        }
    }

    #[test]
    fn mistakes_name_their_line() {
        for (text, line) in [("[rules]\nmusic = 'pile'", 2), ("[rules]\nmusic = ''\nphotos = 'grid'", 3)] {
            assert_eq!(Config::parse(text).unwrap_err().line, line);
        }
    }

    #[test]
    fn what_most_files_are_decides() {
        let rules = rules("pictures = 'grid'\nmusic = 'by name'\nfilms = ''");
        let kind = |names: &[&str]| rules.of_entries(&entries(names)).map(|rule| (rule.kind, rule.order.is_some()));
        let (grid, name) = (Some((Some(Kind::Grid), false)), Some((None, true)));
        assert_eq!(kind(&["a.jpg", "b.HEIC", "c.mp4", "Thumbs"]), grid);
        assert_eq!(kind(&["a.jpg", "b.png", "notes.txt"]), grid, "two of three");
        assert_eq!(kind(&["a.jpg", "b.txt", "c.txt"]), None);
        assert_eq!(kind(&["a.jpg", "b.jpg"]), None, "too few");
        assert_eq!(kind(&["a.jpg", "b.jpg", "c.jpg", "1", "2", "3", "4"]), None, "more folders");
        assert_eq!(kind(&["a.flac", "b.flac", "c.flac", "cover.jpg"]), name);
        assert_eq!(kind(&["a.mp4", "b.mp4", "c.jpg"]), None, "films have no rule, and are no pictures");
        assert_eq!(kind(&[]), None);
    }

    #[test]
    fn the_nearest_folder_decides() {
        let rules = rules(
            r"'D:\Photos' = 'grid'
'd:\photos\raw\' = 'rows'
'\\nas\films' = 'by size'
'E:\' = 'grid'",
        );
        let kind = |path: &str| rules.of_path(Path::new(path)).map(|rule| rule.kind);
        assert_eq!(kind(r"d:\photos\2026\may"), Some(Some(Kind::Grid)));
        assert_eq!(kind(r"D:\Photos\raw\x"), Some(Some(Kind::Details)));
        assert_eq!((kind(r"D:\Photos 2"), kind(r"D:\")), (None, None));
        assert_eq!((kind(r"\\nas\films\new"), kind(r"E:\")), (Some(None), Some(Some(Kind::Grid))));
        assert!(!rules.look_inside() && !rules.is_empty());
    }
}
