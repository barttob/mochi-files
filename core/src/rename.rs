//! Other names for many files at once: what they are to be called by one rule, and which of those names cannot be.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;

use crate::entry::Entry;
use crate::names;

/// What becomes of the letters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Letters {
    #[default]
    Kept,
    Small,
    Large,
    /// The first one large, all others small.
    First,
}

impl Letters {
    pub fn next(self) -> Self {
        match self {
            Self::Kept => Self::Small,
            Self::Small => Self::Large,
            Self::Large => Self::First,
            Self::First => Self::Kept,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Self::Kept => "as they are",
            Self::Small => "small",
            Self::Large => "LARGE",
            Self::First => "First large",
        }
    }

    fn of(self, text: &str) -> String {
        match self {
            Self::Kept => text.into(),
            Self::Small => text.to_lowercase(),
            Self::Large => text.to_uppercase(),
            Self::First => {
                let mut letters = text.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                first.chain(letters.as_str().to_lowercase().chars()).collect()
            }
        }
    }
}

/// How files get their names.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rule {
    /// What is looked for, in letters of either size; empty for the whole name.
    pub find: String,
    /// What comes in its place. `{name}` stands for the old name, `{date}` for the day the file was changed last, and a
    /// number such as `{01}` counts on from there, with as many digits.
    pub with: String,
    pub letters: Letters,
    /// The extension is searched too, and its letters changed.
    pub extension: bool,
}

/// A file and what it is to be called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct New {
    /// What it is called now, for Windows and for people. The first may be a way, as `Entry::file_name`.
    pub file: OsString,
    pub old: String,
    pub name: String,
    /// Why it cannot be called that.
    pub problem: Option<String>,
}

impl New {
    pub fn changes(&self) -> bool {
        self.old != self.name
    }

    /// The folder it is in, when that is below the one shown.
    pub fn folder(&self) -> Option<&Path> {
        Path::new(&self.file).parent().filter(|folder| !folder.as_os_str().is_empty())
    }
}

/// Puts `name` into `out` as it is told apart from others: the size of letters is nothing to Windows.
/// It may be in another `folder` than they are.
fn lower(folder: Option<&Path>, name: &str, out: &mut String) {
    out.clear();
    let folder = folder.map(Path::to_string_lossy);
    for part in folder.as_deref().into_iter().chain(folder.is_some().then_some("\\")).chain([name]) {
        let from = out.len();
        if part.is_ascii() {
            out.push_str(part);
            out[from..].make_ascii_lowercase();
        } else {
            out.extend(part.chars().flat_map(char::to_lowercase));
        }
    }
}

/// Where `find` is in `text` from the byte `from` on, whatever the size of its letters.
fn position(text: &str, find: &[char], from: usize) -> Option<(usize, usize)> {
    let small = |letter: char| letter.to_lowercase();
    text[from..].char_indices().find_map(|(at, _)| {
        let start = from + at;
        let mut end = start;
        let mut letters = text[start..].chars();
        for wanted in find {
            let letter = letters.next()?;
            if !small(letter).eq(small(*wanted)) {
                return None;
            }
            end += letter.len_utf8();
        }
        Some((start, end))
    })
}

impl Rule {
    /// `with` for the file with this name and date, which is the one after `before` others.
    fn filled(&self, name: &str, before: usize, date: &dyn Fn() -> String) -> String {
        let (mut out, mut rest) = (String::new(), self.with.as_str());
        while let Some(at) = rest.find('{') {
            out.push_str(&rest[..at]);
            rest = &rest[at..];
            let sign = rest.find('}').map(|end| &rest[1..end]);
            let filled = match sign {
                Some("name") => Some(name.to_string()),
                Some("date") => Some(date()),
                Some(digits)
                    if !digits.is_empty() && digits.len() <= 9 && digits.bytes().all(|b| b.is_ascii_digit()) =>
                {
                    let first: usize = digits.parse().unwrap_or(1);
                    Some(format!("{:0wide$}", first + before, wide = digits.len()))
                }
                _ => None,
            };
            match filled {
                Some(filled) => {
                    out.push_str(&filled);
                    rest = &rest[sign.map_or(0, str::len) + 2..];
                }
                // Not one of ours: as it is written.
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out + rest
    }

    fn name(&self, entry: &Entry, before: usize, day: &dyn Fn(i64) -> String) -> String {
        let old = entry.name.as_str();
        let end = names::stem(old, entry.folder);
        let filled = || self.filled(&old[..end], before, &|| day(entry.modified));
        if self.find.is_empty() {
            let stem = if self.with.is_empty() { old[..end].to_string() } else { filled() };
            return if self.extension {
                self.letters.of(&(stem + &old[end..]))
            } else {
                self.letters.of(&stem) + &old[end..]
            };
        }
        let (text, kept) = if self.extension { (old, "") } else { old.split_at(end) };
        let find: Vec<char> = self.find.chars().collect();
        let (mut out, mut from) = (String::new(), 0);
        let mut with = None;
        while let Some((start, end)) = position(text, &find, from) {
            out.push_str(&text[from..start]);
            out.push_str(with.get_or_insert_with(filled));
            from = end;
        }
        out.push_str(&text[from..]);
        self.letters.of(&out) + kept
    }

    /// What `files` are to be called, counted in this order. `others` stay as they are, each with the folder it is in when that is
    /// below the one shown; `day` gives the day of a time.
    pub fn names<'a>(
        &self,
        files: &[&Entry],
        others: impl Iterator<Item = (Option<&'a Path>, &'a str)>,
        day: &dyn Fn(i64) -> String,
    ) -> Vec<New> {
        let names = files.iter().enumerate().map(|(i, entry)| {
            let (file, old) = (entry.file_name().to_os_string(), entry.name.clone());
            let name = self.name(entry, i, day);
            if name == old {
                return New { file, old, name, problem: None };
            }
            // Stand-ins for what is no text would become part of the name.
            if name.contains('\u{FFFD}') && file.to_str().is_none() {
                let problem = Some("its old name is not valid text".into());
                return New { file, old, name, problem };
            }
            match names::check(&name) {
                Ok(name) => New { file, old, name, problem: None },
                Err(problem) => New { file, old, name, problem: Some(problem) },
            }
        });
        let mut names: Vec<New> = names.collect();
        let mut small = String::new();
        // How many are to be called that, and whether somebody is who stays.
        let mut count: HashMap<String, (usize, bool)> = HashMap::with_capacity(names.len());
        for new in &names {
            lower(new.folder(), &new.name, &mut small);
            match count.get_mut(&small) {
                Some((count, _)) => *count += 1,
                None => _ = count.insert(small.clone(), (1, false)),
            }
        }
        // They may be many more, so nothing is copied for them.
        for (folder, name) in others {
            lower(folder, name, &mut small);
            if let Some((_, taken)) = count.get_mut(&small) {
                *taken = true;
            }
        }
        for new in names.iter_mut().filter(|new| new.problem.is_none() && new.changes()) {
            lower(new.folder(), &new.name, &mut small);
            match count[&small] {
                (_, true) => new.problem = Some("taken already".into()),
                (2.., _) => new.problem = Some("used twice".into()),
                _ => {}
            }
        }
        names
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> Entry {
        let (folder, name) = name.rsplit_once('/').unwrap_or(("", name));
        Entry::new(name.into(), !name.contains('.'), 0, 86_400 * i64::from(name.len() as u32), false)
            .below(Path::new(folder))
    }

    fn day(time: i64) -> String {
        format!("day {}", time / 86_400)
    }

    /// The new names of `files` beside `others`, with a ! before those that cannot be.
    fn names(rule: &Rule, files: &[&str], others: &[&str]) -> String {
        let (files, others) = (files.iter().map(|n| entry(n)), others.iter().map(|n| entry(n)));
        let (files, others): (Vec<_>, Vec<_>) = (files.collect(), others.collect());
        let all = rule.names(
            &files.iter().collect::<Vec<_>>(),
            others.iter().map(|entry| (entry.folder_below(), entry.name.as_str())),
            &day,
        );
        all.iter()
            .map(|new| format!("{}{}", if new.problem.is_some() { "!" } else { "" }, new.name))
            .collect::<Vec<_>>()
            .join(", ")
    }

    fn rule(find: &str, with: &str) -> Rule {
        Rule { find: find.into(), with: with.into(), ..Rule::default() }
    }

    #[test]
    fn whole_names_are_made_of_words_numbers_dates_and_the_old_name() {
        let files = ["IMG_7.jpg", "b.tar.gz", "folder.d"];
        assert_eq!(names(&rule("", "Kyoto {01}"), &files, &[]), "Kyoto 01.jpg, Kyoto 02.gz, Kyoto 03.d");
        assert_eq!(names(&rule("", "{9} {name}"), &files, &[]), "9 IMG_7.jpg, 10 b.tar.gz, 11 folder.d");
        assert_eq!(names(&rule("", "{date}, {name}"), &["a.b"], &[]), "day 3, a.b");
        assert_eq!(names(&rule("", "{}{x}{ {1"), &["a.b"], &[]), "{}{x}{ {1.b", "not ours: as it is written");
        assert_eq!(names(&rule("", ""), &files, &[]), files.join(", "));
        assert_eq!(names(&rule("", "v1.2"), &["folder"], &[]), "v1.2", "a folder has no extension");
    }

    #[test]
    fn what_is_found_is_replaced_wherever_it_is() {
        assert_eq!(
            names(&rule("img_", "Kyoto "), &["IMG_1.jpg", "img_img_2.jpg"], &[]),
            "Kyoto 1.jpg, Kyoto Kyoto 2.jpg"
        );
        assert_eq!(names(&rule("ŻÓŁ", "x"), &["zażółć.txt"], &[]), "zaxć.txt");
        assert_eq!(names(&rule(" copy", ""), &["a copy.txt", "b.txt"], &[]), "a.txt, b.txt");
        assert_eq!(names(&rule("jpeg", "jpg"), &["jpeg.jpeg"], &[]), "jpg.jpeg", "the extension stays");
        let whole = Rule { extension: true, ..rule(".jpeg", ".jpg") };
        assert_eq!(names(&whole, &["a.jpeg"], &[]), "a.jpg");
        assert_eq!(names(&rule("aa", "a"), &["aaaa.x"], &[]), "aa.x", "what was put in is not searched again");
    }

    #[test]
    fn letters_change_with_or_without_the_extension() {
        let letters = |letters, extension| Rule { letters, extension, ..Rule::default() };
        assert_eq!(names(&letters(Letters::Small, false), &["ŻÓŁĆ.JPG"], &[]), "żółć.JPG");
        assert_eq!(names(&letters(Letters::Large, true), &["a.jpg"], &[]), "A.JPG");
        assert_eq!(names(&letters(Letters::First, false), &["éTÉ in ROME.txt"], &[]), "Été in rome.txt");
    }

    #[test]
    fn names_that_cannot_be_are_marked() {
        assert_eq!(names(&rule("", "x"), &["a.txt", "b.txt", "c.md"], &[]), "!x.txt, !x.txt, x.md", "twice the same");
        assert_eq!(names(&rule("a", "B"), &["a.txt"], &["b.TXT"]), "!B.txt", "taken, in other letters too");
        assert_eq!(names(&rule("a", ""), &["a", "ab"], &[]), "!, b");
        assert_eq!(names(&rule("a", "x/y"), &["a.txt", "b.txt"], &[]), "!x/y.txt, b.txt");
        assert_eq!(
            names(&rule("", "{2}"), &["1.txt", "2.txt", "3.txt"], &[]),
            "2.txt, 3.txt, 4.txt",
            "one gives way to the next"
        );
        assert_eq!(names(&rule("a", "b"), &["a.txt", "b.txt"], &[]), "!b.txt, b.txt", "this one does not give way");
        assert_eq!(names(&rule("", "{name}. "), &["a"], &[]), "a", "what Windows would leave out");
    }

    #[test]
    fn in_another_folder_the_same_name_is_free() {
        let files = ["a.txt", "in/b.txt", "in/c.txt", "IN/deep/d.txt"];
        assert_eq!(names(&rule("", "x"), &files, &[]), "x.txt, !x.txt, !x.txt, x.txt");
        assert_eq!(names(&rule("", "x"), &["a.txt", "in/b.txt"], &["In/X.txt"]), "x.txt, !x.txt");
        assert_eq!(
            names(&rule("", "{1}"), &files, &["in/deep/1.txt"]),
            "1.txt, 2.txt, 3.txt, 4.txt",
            "one row of numbers"
        );
    }

    #[cfg(windows)]
    #[test]
    fn names_that_are_no_text_only_get_whole_new_ones() {
        use std::os::windows::ffi::OsStringExt;
        let half = Entry::new(OsString::from_wide(&[0xD83C, 0x61]), false, 0, 0, false);
        let new = |rule: Rule| rule.names(&[&half], std::iter::empty(), &day).remove(0);
        assert!(new(rule("a", "b")).problem.is_some());
        assert_eq!((new(rule("", "b")).problem, new(rule("", "b")).name.as_str()), (None, "b"));
    }
}
