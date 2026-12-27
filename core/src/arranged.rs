//! What the user keeps in the sidebar and on the bar and in what order, and how wide the preview is, and that as text for the file that keeps it.

use std::path::{Path, PathBuf};

use crate::favourites::Favourites;
use crate::keys::COMMANDS;

/// The button that shows the folder in the next way. The others are called like what they do.
pub const VIEW: &str = "view";
/// What is on the bar at first, from left to right.
pub const BAR: [&str; 3] = ["find", VIEW, "split"];

/// A folder or drive that is in the sidebar by itself, and whether it is shown there.
pub type Kept = (PathBuf, bool);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Arranged {
    pub favourites: Favourites,
    /// The user's folders and the drives in their order, those that are not there now too. Empty as long as all is as at first.
    pub places: Vec<Kept>,
    /// By the names in files.toml; None as at first.
    pub bar: Option<Vec<String>>,
    /// How wide the preview beside the list is, DIPs; None as at first.
    pub preview: Option<u16>,
}

/// What the lines start with that are no favourites, whose names are never empty.
const PLACE: &str = "\tplace\t";
const TOOLS: &str = "\tbar\t";
const PREVIEW: &str = "\tpreview\t";

impl Arranged {
    /// Whether everything is as at first, and nothing has to be kept.
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    /// The favourites as `Favourites::write` has them, then a line for each place, one for the bar and one for the preview. Paths that are not
    /// valid Unicode are left out.
    pub fn write(&self) -> String {
        let mut out = self.favourites.write();
        for (path, shown) in &self.places {
            let Some(path) = path.to_str() else { continue };
            out.push_str(&format!("{PLACE}{}\t{path}\n", if *shown { "shown" } else { "away" }));
        }
        if let Some(bar) = &self.bar {
            out.push_str(&format!("{TOOLS}{}\n", bar.join(" ")));
        }
        if let Some(wide) = self.preview {
            out.push_str(&format!("{PREVIEW}{wide}\n"));
        }
        out
    }

    /// What `write` wrote; None when it is something else.
    pub fn read(text: &str) -> Option<Self> {
        let (own, favourites): (Vec<&str>, Vec<&str>) = text.lines().partition(|line| line.starts_with('\t'));
        let mut out = Self { favourites: Favourites::read(&favourites.join("\n"))?, ..Self::default() };
        for line in own {
            if let Some(tools) = line.strip_prefix(TOOLS) {
                // Those of a newer version are left out.
                let known = |name: &&str| *name == VIEW || COMMANDS.iter().any(|(command, _)| command == name);
                out.bar = Some(tools.split_whitespace().filter(known).map(String::from).collect());
                continue;
            }
            if let Some(wide) = line.strip_prefix(PREVIEW) {
                out.preview = Some(wide.parse().ok()?);
                continue;
            }
            let (shown, path) = line.strip_prefix(PLACE)?.split_once('\t').filter(|(_, path)| !path.is_empty())?;
            let shown = match shown {
                "shown" => true,
                "away" => false,
                _ => return None,
            };
            if !out.places.iter().any(|(known, _)| known == Path::new(path)) {
                out.places.push((path.into(), shown));
            }
        }
        Some(out)
    }
}

/// The places `kept` with those of `found` that are not among them: each after the one that it usually follows.
pub fn with_new(kept: &[Kept], found: &[PathBuf]) -> Vec<Kept> {
    let mut out = kept.to_vec();
    let place = |out: &[Kept], path: &Path| out.iter().position(|(known, _)| known == path);
    for (i, path) in found.iter().enumerate() {
        if place(&out, path).is_none() {
            let before = i.checked_sub(1).and_then(|before| place(&out, &found[before]));
            out.insert(before.map_or(0, |before| before + 1), (path.clone(), true));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::favourites::Favourite;

    #[test]
    fn it_comes_back_as_it_was() {
        let all = Arranged {
            favourites: Favourites(vec![Favourite::new(r"D:\work".into())]),
            places: vec![(r"C:\me\zażółć 🍡".into(), true), (r"C:\me".into(), false), (r"E:\".into(), true)],
            bar: Some(vec!["terminal".into(), VIEW.into()]),
            preview: Some(320),
        };
        assert_eq!(Arranged::read(&all.write()), Some(all.clone()));
        let empty = Arranged { bar: Some(Vec::new()), ..Arranged::default() };
        assert_eq!(Arranged::read(&empty.write()), Some(empty), "nobody's bar is filled again");
        for wrong in [
            "",
            "hello",
            &all.write().replace("away", "gone"),
            &all.write().replace("place", "plaice"),
            &all.write().replace("320", "wide"),
        ] {
            assert_eq!(Arranged::read(wrong), None, "{wrong}");
        }
        let newer = all.write().replace("terminal", "teleport");
        assert_eq!(Arranged::read(&newer).unwrap().bar.unwrap(), [VIEW]);
    }

    #[test]
    fn the_favourites_of_before_are_still_read() {
        let old = Favourites(vec![Favourite::new(r"D:\work".into())]);
        let read = Arranged::read(&old.write()).unwrap();
        assert!(read.favourites == old && read.places.is_empty() && read.bar.is_none());
        assert_eq!(read.write(), old.write());
    }

    #[test]
    fn what_is_new_goes_where_it_usually_is() {
        let found: Vec<PathBuf> = ["home", "desktop", "music", "c", "e"].map(Into::into).into();
        let names = |kept: &[Kept]| {
            let name = |(path, shown): &Kept| format!("{}{}", if *shown { "" } else { "-" }, path.display());
            kept.iter().map(name).collect::<Vec<_>>().join(" ")
        };
        assert_eq!(names(&with_new(&[], &found)), "home desktop music c e");
        let kept =
            [("music", true), ("home", false), ("c", true), ("d", true)].map(|(path, shown)| (path.into(), shown));
        // The drive D is not there just now, and keeps its place.
        assert_eq!(names(&with_new(&kept, &found)), "music -home desktop c e d");
    }
}
