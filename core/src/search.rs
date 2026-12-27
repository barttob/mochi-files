//! What a search looks for: parts of names, and what `type:`, `size:` and `date:` say. Dates stay as they are written until
//! `Query::by` gives them the clock.

use crate::entry::{Entry, extension};

/// Kinds of files by the words people have for them.
const GROUPS: [(&[&str], &[&str]); 7] = [
    (
        &["picture", "pictures", "photo", "photos", "image", "images"],
        &[
            "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif", "jxl",
            "svg", "ico", "psd", "dng", "cr2", "cr3", "nef", "arw", "raf", "orf", "rw2",
        ],
    ),
    (
        &["video", "videos", "film", "films", "movie", "movies"],
        &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "mts", "m2ts", "3gp", "flv"],
    ),
    (
        &["music", "audio", "sound", "song", "songs"],
        &["mp3", "m4a", "flac", "wav", "ogg", "opus", "aac", "wma", "aiff", "mid"],
    ),
    (
        &["document", "documents", "doc", "docs"],
        &[
            "pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "epub",
            "pages", "numbers", "key",
        ],
    ),
    (&["archive", "archives"], &["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "zst", "cab", "iso"]),
    (&["program", "programs", "app", "apps"], &["exe", "msi", "msix", "appx", "bat", "cmd", "ps1", "lnk"]),
    (
        &["code"],
        &[
            "rs", "c", "h", "cpp", "hpp", "cs", "java", "kt", "py", "js", "ts", "jsx", "tsx", "go", "rb", "php",
            "swift", "html", "css", "json", "toml", "yaml", "yml", "xml", "sql", "sh", "ps1", "lua",
        ],
    ),
];

/// Whether files with this extension are what people call `name`.
pub(crate) fn is_a(name: &str, extension: &str) -> bool {
    GROUPS.iter().any(|(names, extensions)| names.contains(&name) && extensions.contains(&extension))
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Word {
    /// It is somewhere in the name.
    Part(String),
    /// It is the whole name, with `*` for anything and `?` for one character.
    Whole(Vec<char>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Type {
    Folder,
    File,
    Group(&'static [&'static str]),
    Extension(String),
}

/// A day: so many since 1970-01-01, or so many ago.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    On(i64),
    Ago(i64),
}

/// What is looked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    words: Vec<Word>,
    /// One of these is enough.
    types: Vec<Type>,
    /// From so many bytes to so many.
    size: Option<(u64, u64)>,
    /// From the first of these days to the last, as far as there are any.
    days: Option<(Option<Day>, Option<Day>)>,
    /// All of these are in the file, in small letters.
    texts: Vec<String>,
    /// Another file has the same contents.
    same: bool,
}

/// The same with moments for the days, so that every file can be held against it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filter {
    query: Query,
    /// Seconds since 1970-01-01 UTC: from the first, before the second.
    changed: Option<(i64, i64)>,
}

/// What a search looks at of a file or folder.
#[derive(Clone, Copy, Debug)]
pub struct Known<'a> {
    /// Its name in lower case.
    pub key: &'a str,
    pub folder: bool,
    pub size: u64,
    pub modified: i64,
}

impl<'a> From<&'a Entry> for Known<'a> {
    fn from(entry: &'a Entry) -> Self {
        Self { key: entry.key(), folder: entry.folder, size: entry.size, modified: entry.modified }
    }
}

/// `text` in small letters, one by one: in a file it may be cut off anywhere.
pub fn small(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

/// Where in `text`, from the byte `from` on, `word` is, which is in small letters as `small` makes them.
pub fn find_small(text: &str, word: &str, from: usize) -> Option<std::ops::Range<usize>> {
    let first = word.chars().next()?;
    text[from..].char_indices().find_map(|(at, letter)| {
        if letter.to_lowercase().next() != Some(first) {
            return None;
        }
        let at = from + at;
        let mut wanted = word.chars().peekable();
        for (i, letter) in text[at..].char_indices() {
            // One letter can be several small ones.
            for small in letter.to_lowercase() {
                wanted.next_if_eq(&small)?;
            }
            if wanted.peek().is_none() {
                return Some(at..at + i + letter.len_utf8());
            }
        }
        None
    })
}

/// The clock where the user is.
pub struct Clock<'a> {
    /// Days since 1970-01-01.
    pub today: i64,
    /// When a day begins, in seconds since 1970-01-01 UTC.
    pub begins: &'a dyn Fn(i64) -> i64,
}

/// The number of a day since 1970-01-01, if there is such a day. After Howard Hinnant's `days_from_civil`.
pub fn day(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1601..=9999).contains(&year) || !(1..=12).contains(&month) || !(1..=length(year, month)).contains(&day) {
        return None;
    }
    let year = if month <= 2 { year - 1 } else { year };
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    Some(year.div_euclid(400) * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
}

/// The year, month and day of that number.
pub fn date(day: i64) -> (i64, i64, i64) {
    let day = day + 719_468;
    let (era, of_era) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let (day, month) = (of_year - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    (year + era * 400 + i64::from(month <= 2), month, day)
}

fn length(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The parts of `text` between spaces; those in quotes stay together, with whether there were any.
fn parts(text: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let (mut part, mut within, mut quoted) = (String::new(), false, false);
    for ch in text.chars() {
        match ch {
            '"' => (within, quoted) = (!within, true),
            ch if ch.is_whitespace() && !within => {
                if !part.is_empty() {
                    out.push((std::mem::take(&mut part), quoted));
                }
                quoted = false;
            }
            ch => part.push(ch),
        }
    }
    if !part.is_empty() {
        out.push((part, quoted));
    }
    out
}

/// A range as it is written: `a..b`, `>a`, `>=a`, `<b`, `<=b`, or one alone. `one` gives the first and last of what one
/// stands for, `next` and `before` what comes after and before.
fn range<T>(
    text: &str,
    one: impl Fn(&str) -> Option<(T, T)>,
    next: impl Fn(T) -> Option<T>,
    before: impl Fn(T) -> Option<T>,
) -> Option<(Option<T>, Option<T>)> {
    if let Some((from, to)) = text.split_once("..") {
        let from = if from.is_empty() { None } else { Some(one(from)?.0) };
        let to = if to.is_empty() { None } else { Some(one(to)?.1) };
        return Some((from, to));
    }
    Some(if let Some(rest) = text.strip_prefix(">=") {
        (Some(one(rest)?.0), None)
    } else if let Some(rest) = text.strip_prefix("<=") {
        (None, Some(one(rest)?.1))
    } else if let Some(rest) = text.strip_prefix('>') {
        (Some(next(one(rest)?.1)?), None)
    } else if let Some(rest) = text.strip_prefix('<') {
        (None, Some(before(one(rest)?.0)?))
    } else {
        let (from, to) = one(text)?;
        (Some(from), Some(to))
    })
}

fn bytes(text: &str) -> Option<u64> {
    let end = text.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(text.len());
    let number: f64 = text[..end].replace(',', ".").parse().ok()?;
    let power = match text[end..].trim() {
        "" | "b" => 0,
        "k" | "kb" => 1,
        "m" | "mb" => 2,
        "g" | "gb" => 3,
        "t" | "tb" => 4,
        _ => return None,
    };
    Some((number * 1024f64.powi(power)) as u64)
}

fn size(text: &str) -> Option<(u64, u64)> {
    let one = |text: &str| bytes(text).map(|bytes| (bytes, bytes));
    // Nobody looks for a file of 10 MB to the byte.
    let bare = !text.contains("..") && !text.starts_with(['<', '>']);
    if bare && let Some(least) = bytes(text).filter(|&least| least > 0) {
        return Some((least, u64::MAX));
    }
    let (from, to) = range(text, one, |bytes| bytes.checked_add(1), |bytes| bytes.checked_sub(1))?;
    Some((from.unwrap_or(0), to.unwrap_or(u64::MAX)))
}

/// The first and last day of what is written: a day, a month or a year, or `today` and the like.
fn days(text: &str) -> Option<(Day, Day)> {
    let ago = |from| Some((Day::Ago(from), Day::Ago(0)));
    match text {
        "today" => return ago(0),
        "yesterday" => return Some((Day::Ago(1), Day::Ago(1))),
        "week" => return ago(6),
        "month" => return ago(29),
        "year" => return ago(364),
        _ => {}
    }
    let numbers: Vec<i64> = text.split('-').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let (from, to) = match numbers[..] {
        [year] => (day(year, 1, 1)?, day(year, 12, 31)?),
        [year, month] if (1..=12).contains(&month) => (day(year, month, 1)?, day(year, month, length(year, month))?),
        [year, month, of_month] => (day(year, month, of_month)?, day(year, month, of_month)?),
        _ => return None,
    };
    Some((Day::On(from), Day::On(to)))
}

impl Query {
    /// What `text` asks for, or what is wrong with it. What is begun but not said yet, as in `type:`, asks for nothing.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut query = Self::default();
        for (part, quoted) in parts(text) {
            // In quotes too: a text may have spaces in it, and no name has a colon.
            if let Some((what, inside)) = part.split_once(':')
                && what.eq_ignore_ascii_case("text")
            {
                query.texts.extend(Some(small(inside)).filter(|inside| !inside.is_empty()));
                continue;
            }
            let part = part.to_lowercase();
            // No name has a colon in it, so nothing is lost by this; in quotes it was still meant as it is.
            let told = if quoted && part.contains(' ') { None } else { part.split_once(':') };
            match told {
                Some(("type" | "kind", what)) => {
                    query.types.extend(what.split(',').filter(|what| !what.is_empty()).map(Type::named));
                }
                Some(("size", "")) | Some(("date" | "changed", "")) => {}
                Some(("size", what)) => {
                    let wrong = || format!("A size is like 10MB, >1.5GB or 100KB..2MB, not {what}");
                    query.size = Some(size(what).ok_or_else(wrong)?);
                }
                Some(("date" | "changed", what)) => {
                    let wrong =
                        || format!("A date is like today, week, 2026-05, >2026-05-17 or 2024..2025, not {what}");
                    let step = |by: i64| {
                        move |day| match day {
                            Day::On(day) => Some(Day::On(day + by)),
                            Day::Ago(ago) => Some(Day::Ago(ago - by)),
                        }
                    };
                    query.days = Some(range(what, days, step(1), step(-1)).ok_or_else(wrong)?);
                }
                // As far as it is typed.
                Some(("is", what)) if "duplicates".starts_with(what) => query.same |= what.starts_with("duplicate"),
                Some(("is", what)) => return Err(format!("There is is:duplicate, but no is:{what}")),
                Some((what, _)) => return Err(format!("There is text:, type:, size:, date: and is:, but no {what}:")),
                None if part.contains(['*', '?']) => query.words.push(Word::Whole(part.chars().collect())),
                None => query.words.push(Word::Part(part)),
            }
        }
        Ok(query)
    }

    /// Whether it asks for what is in files, which have to be read for that. `Filter::has` knows nothing of it.
    pub fn looks_inside(&self) -> bool {
        self.same || !self.texts.is_empty()
    }

    /// The words that are to be in files, in small letters.
    pub fn texts(&self) -> &[String] {
        &self.texts
    }

    /// Whether it asks for files that are there more than once.
    pub fn finds_same(&self) -> bool {
        self.same
    }

    /// Whether it asks for nothing, which everything is.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn by(self, clock: &Clock) -> Filter {
        let number = |day| match day {
            Day::On(day) => day,
            Day::Ago(ago) => clock.today - ago,
        };
        let changed = self.days.map(|(from, to)| {
            let from = from.map_or(i64::MIN, |day| (clock.begins)(number(day)));
            (from, to.map_or(i64::MAX, |day| (clock.begins)(number(day) + 1)))
        });
        Filter { query: self, changed }
    }
}

impl Type {
    fn named(name: &str) -> Self {
        let name = name.trim_start_matches("*.").trim_start_matches('.');
        match name {
            "folder" | "folders" => return Self::Folder,
            "file" | "files" => return Self::File,
            _ => {}
        }
        // `doc` is a kind of file too, and one of the documents.
        match GROUPS.iter().find(|(names, _)| names.contains(&name)) {
            Some((_, group)) => Self::Group(group),
            None => Self::Extension(name.into()),
        }
    }

    fn has(&self, entry: &Known) -> bool {
        let extension = || extension(entry.key, entry.folder);
        match self {
            Self::Folder => entry.folder,
            Self::File => !entry.folder,
            Self::Group(group) => {
                let wanted = extension();
                let first = wanted.bytes().next();
                first.is_some() && group.iter().any(|known| known.bytes().next() == first && *known == wanted)
            }
            Self::Extension(wanted) => !entry.folder && extension() == wanted,
        }
    }
}

/// Whether `pattern` is all of `name`. Goes back to the last `*` only, so it never takes long.
fn whole(mut pattern: &[char], mut name: &str) -> bool {
    // What is behind the last `*` has only one place to be. Most names end here.
    while let Some((&last, before)) = pattern.split_last().filter(|(last, _)| **last != '*') {
        let mut chars = name.chars();
        match chars.next_back() {
            Some(ch) if last == '?' || last == ch => (pattern, name) = (before, chars.as_str()),
            _ => return false,
        }
    }
    if pattern.len() < 2 {
        return pattern.len() == 1 || name.is_empty();
    }
    let (mut p, mut rest) = (0, name);
    let mut star: Option<(usize, &str)> = None;
    while let Some(next) = rest.chars().next() {
        match pattern.get(p) {
            Some('*') => {
                star = Some((p, rest));
                p += 1;
            }
            Some(&ch) if ch == '?' || ch == next => (p, rest) = (p + 1, &rest[next.len_utf8()..]),
            _ => {
                let Some((at, from)) = &mut star else { return false };
                *from = &from[from.chars().next().map_or(0, char::len_utf8)..];
                (p, rest) = (*at + 1, from);
            }
        }
    }
    pattern[p..].iter().all(|&ch| ch == '*')
}

impl Filter {
    /// What has to be in the file too, in small letters.
    pub fn texts(&self) -> &[String] {
        &self.query.texts
    }

    /// Whether only files are meant that are there more than once.
    pub fn finds_same(&self) -> bool {
        self.query.same
    }

    /// Whether the name and all else but the contents are as asked for.
    pub fn has(&self, entry: &Known) -> bool {
        let query = &self.query;
        let named = |word: &Word| match word {
            Word::Part(part) => entry.key.contains(part.as_str()),
            Word::Whole(pattern) => whole(pattern, entry.key),
        };
        query.words.iter().all(named)
            && (query.types.is_empty() || query.types.iter().any(|kind| kind.has(entry)))
            // Nobody has counted what is in folders.
            && query.size.is_none_or(|(from, to)| !entry.folder && (from..=to).contains(&entry.size))
            && self.changed.is_none_or(|(from, to)| (from..to).contains(&entry.modified))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400;
    /// 2026-05-17, a Sunday.
    const TODAY: i64 = 20_590;

    /// Which of `names` are found; each may have a size and a day behind it, as in `a.txt/100/2026-05-17`.
    fn found(text: &str, names: &str) -> String {
        // Two hours before that of UTC, as in Warsaw in summer.
        let begins = |day: i64| day * DAY - 7200;
        let filter = Query::parse(text).unwrap().by(&Clock { today: TODAY, begins: &begins });
        let is = |name: &&str| {
            let mut parts = name.split('/');
            let name = parts.next().unwrap().replace('_', " ");
            let size = parts.next().map_or(0, |size| size.parse().unwrap());
            let changed = parts.next().map_or(0, |at| match days(at) {
                Some((Day::On(day), _)) => day,
                _ => panic!("{at}"),
            });
            let entry = Entry::new(name.clone().into(), !name.contains('.'), size, begins(changed), false);
            filter.has(&Known::from(&entry))
        };
        names.split(' ').filter(is).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn words_are_parts_of_names_and_all_of_them_are_there() {
        let names = "Report.pdf report_May.docx may.txt żółw.TXT Reports";
        assert_eq!(found("REPORT", names), "Report.pdf report_May.docx Reports");
        assert_eq!(found("may report", names), "report_May.docx");
        assert_eq!(found("\"report may\"", names), "report_May.docx");
        assert_eq!(found("ŻÓŁ", names), "żółw.TXT");
        assert_eq!(found("*.txt", names), "may.txt żółw.TXT");
        assert_eq!(found("r*t*.?d?", names), "Report.pdf");
        assert_eq!(found("may.*t may", names), "may.txt");
        assert_eq!(found("report?", names), "Reports");
        assert_eq!(found("", names), names);
    }

    #[test]
    fn stars_are_quick_whatever_the_name() {
        let pattern: Vec<char> = "*a*a*a*a*a*a*a*a*b".chars().collect();
        assert!(!whole(&pattern, &"a".repeat(255)));
        assert!(whole(&pattern, &("a".repeat(254) + "b")) && whole(&['*'], "") && !whole(&['?'], ""));
    }

    #[test]
    fn types_are_extensions_or_what_people_call_them() {
        let names = "a.jpg b.PNG c.pdf d.mp4 e.rs f";
        assert_eq!(found("type:photo", names), "a.jpg b.PNG");
        assert_eq!(found("type:pdf,.mp4 type:*.rs", names), "c.pdf d.mp4 e.rs");
        assert_eq!((found("type:folder", names), found("kind:file a", names)), ("f".into(), "a.jpg".into()));
        assert_eq!(found("type:", names), names, "not said yet");
    }

    #[test]
    fn sizes_are_compared_in_the_units_shown() {
        let names = "none.a/0 small.a/1023 kilo.a/1024 mega.a/1572864 folder/0";
        assert_eq!(found("size:1kb", names), "kilo.a/1024 mega.a/1572864");
        assert_eq!(found("size:<1KB", names), "none.a/0 small.a/1023");
        assert_eq!(found("size:<=1k", names), "none.a/0 small.a/1023 kilo.a/1024");
        assert_eq!(found("size:>1,4mb", names), "mega.a/1572864");
        assert_eq!(found("size:1..1kb", names), "small.a/1023 kilo.a/1024");
        assert_eq!(found("size:0", names), "none.a/0");
    }

    #[test]
    fn a_word_is_found_in_letters_of_any_size_where_it_is() {
        let find = |text: &str, word: &str, from| find_small(text, &small(word), from).map(|at| text[at].to_string());
        assert_eq!(find("Zug nach ŻÓŁW", "żółw", 0).as_deref(), Some("ŻÓŁW"));
        assert_eq!(find("aab", "AB", 0).as_deref(), Some("ab"), "begun in vain before");
        assert_eq!(find_small("ab AB", "ab", 1), Some(3..5));
        assert_eq!((find("abc", "abcd", 0), find("", "a", 0), find("a", "", 0)), (None, None, None));
        assert_eq!(find("İ!", "İ", 0).as_deref(), Some("İ"), "one that has two small ones");
    }

    #[test]
    fn duplicates_are_asked_for_once_the_word_is_whole() {
        for text in ["is:", "is:d", "is:duplicat"] {
            assert!(Query::parse(text).unwrap().is_empty(), "{text}");
        }
        for text in ["is:duplicate", "type:photo IS:Duplicates"] {
            let query = Query::parse(text).unwrap();
            assert!(query.finds_same() && query.looks_inside() && !query.is_empty(), "{text}");
        }
        assert!(Query::parse("is:big").unwrap_err().contains("is:duplicate"));
    }

    #[test]
    fn what_is_to_be_in_a_file_is_taken_as_it_is_written() {
        let texts = |text: &str| Query::parse(text).unwrap().texts;
        assert_eq!(texts("Text:Hello *.md text:\"Two WORDS\""), ["hello", "two words"]);
        assert_eq!(texts("text:http://a.b/*?"), ["http://a.b/*?"], "with all its signs");
        assert_eq!(texts("text:\"half typed"), ["half typed"]);
        let nothing = Query::parse("text:").unwrap();
        assert!(nothing.is_empty() && !nothing.looks_inside(), "not said yet");
        assert_eq!(found("text:hello *.md", "a.md b.txt"), "a.md", "the rest is for the name");
    }

    #[test]
    fn dates_go_by_the_users_own_days() {
        let names = "now.a/0/2026-05-17 y.a/0/2026-05-16 w.a/0/2026-05-11 v.a/0/2026-05-10 old.a/0/2024-02-29";
        let just = |text: &str| {
            found(text, names).split(' ').map(|n| n.split('.').next().unwrap()).collect::<Vec<_>>().join(" ")
        };
        assert_eq!((just("date:today"), just("date:yesterday")), ("now".into(), "y".into()));
        assert_eq!((just("date:week"), just("date:<week")), ("now y w".into(), "v old".into()));
        assert_eq!(
            (just("date:2024"), just("date:2024-02"), just("date:2024-02-29")),
            ("old".into(), "old".into(), "old".into())
        );
        assert_eq!((just("date:>2026-05-16"), just("date:>=2026-05-16")), ("now".into(), "now y".into()));
        assert_eq!((just("date:2024..2025"), just("date:2025..")), ("old".into(), "now y w v".into()));
        assert_eq!(just("date:<2026-05-11"), "v old");
    }

    #[test]
    fn mistakes_say_what_would_be_right() {
        for (text, words) in [
            ("size:big", "A size is like"),
            ("size:<0", "A size is like"),
            ("date:2026-13", "A date is like"),
            ("date:2026-02-29", "A date is like"),
            ("date:17.05.2026", "A date is like"),
            ("colour:red", "There is text:, type:, size:, date: and is:, but no colour:"),
        ] {
            assert!(Query::parse(text).unwrap_err().starts_with(words), "{text}");
        }
        assert!(Query::parse("size: date: \" \"").unwrap().words.len() == 1);
        assert!(Query::parse("  ").unwrap().is_empty());
    }

    #[test]
    fn days_have_numbers_both_ways() {
        assert_eq!((day(1970, 1, 1), day(2026, 5, 17), day(2023, 2, 29)), (Some(0), Some(TODAY), None));
        for number in (-134_000..200_000).step_by(97) {
            let (year, month, of_month) = date(number);
            assert_eq!(day(year, month, of_month), Some(number));
        }
    }
}
