//! The folders the user keeps in the sidebar, and those as text for the file that keeps them.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Favourite {
    pub name: String,
    pub path: PathBuf,
}

impl Favourite {
    pub fn new(path: PathBuf) -> Self {
        Self { name: usual_name(&path), path }
    }
}

/// What a folder is called without a name of the user's: as it is itself, or all of its path for a drive or a server.
pub fn usual_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// In their order, each folder once.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Favourites(pub Vec<Favourite>);

const FIRST: &str = "mochi-files favourites 1";

impl Favourites {
    /// Moves the one at `from` to before the one at `to`, or to the end.
    pub fn put(&mut self, from: usize, to: usize) {
        if from < self.0.len() {
            let moved = self.0.remove(from);
            self.0.insert((to - usize::from(from < to)).min(self.0.len()), moved);
        }
    }

    /// A line for each: its name and its path, with a tab character between. Folders whose names are not valid Unicode
    /// are left out.
    pub fn write(&self) -> String {
        let mut out = format!("{FIRST}\n");
        for Favourite { name, path } in &self.0 {
            let Some(path) = path.to_str() else { continue };
            out.push_str(&format!("{}\t{path}\n", name.replace(char::is_control, " ")));
        }
        out
    }

    /// What `write` wrote; None when it is something else.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(FIRST) {
            return None;
        }
        let mut out = Self::default();
        for line in lines.filter(|line| !line.is_empty()) {
            let (name, path) = line.split_once('\t').filter(|(_, path)| !path.is_empty())?;
            if !out.0.iter().any(|known| known.path == Path::new(path)) {
                out.0.push(Favourite { name: name.into(), path: path.into() });
            }
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(favourites: &Favourites) -> String {
        favourites.0.iter().map(|favourite| favourite.name.as_str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn favourites_come_back_with_their_names_and_order() {
        let named = |name: &str, path: &str| Favourite { name: name.into(), path: path.into() };
        let all = Favourites(vec![named("Pracà 🍡", r"D:\work"), Favourite::new(r"\\nas\films".into())]);
        assert_eq!(all.0[1].name, r"\\nas\films");
        assert_eq!(Favourites::read(&all.write()), Some(all));
        let odd = Favourites(vec![named("a\tb\nc", r"C:\")]);
        assert_eq!(names(&Favourites::read(&odd.write()).unwrap()), "a b c");
        for wrong in ["", "hello", "mochi-files favourites 1\nno path", "mochi-files favourites 1\nname\t"] {
            assert_eq!(Favourites::read(wrong), None, "{wrong}");
        }
        assert_eq!(names(&Favourites::read("mochi-files favourites 1\na\tC:\\\nb\tC:\\\n").unwrap()), "a");
    }

    #[test]
    fn one_goes_before_the_one_it_is_put_on() {
        let start = Favourites(["a", "b", "c"].map(|name| Favourite::new(name.into())).into());
        for (from, to, expected) in
            [(0, 0, "a b c"), (0, 1, "a b c"), (0, 2, "b a c"), (0, 3, "b c a"), (2, 0, "c a b"), (2, 3, "a b c")]
        {
            let mut all = start.clone();
            all.put(from, to);
            assert_eq!(names(&all), expected, "{from} to {to}");
        }
    }
}
