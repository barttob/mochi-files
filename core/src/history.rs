//! The folders a tab has shown, for Back, Forward and Up.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct History {
    back: Vec<PathBuf>,
    here: PathBuf,
    /// The last is the next one forward.
    forward: Vec<PathBuf>,
}

impl History {
    pub fn new(here: PathBuf) -> Self {
        Self { back: Vec::new(), here, forward: Vec::new() }
    }

    pub fn here(&self) -> &Path {
        &self.here
    }

    /// The folder that holds this one. What is no path, as the Recycle Bin, is in none.
    fn above(&self) -> Option<&Path> {
        self.here.parent().filter(|above| !above.as_os_str().is_empty())
    }

    pub fn can_go(&self, step: Step) -> bool {
        match step {
            Step::Back => !self.back.is_empty(),
            Step::Forward => !self.forward.is_empty(),
            Step::Up => self.above().is_some(),
        }
    }

    /// Goes to `path`; what was ahead is forgotten. False when already there.
    pub fn go(&mut self, path: PathBuf) -> bool {
        if path == self.here {
            return false;
        }
        self.back.push(std::mem::replace(&mut self.here, path));
        self.forward.clear();
        true
    }

    /// Folders have other names now, as `now` says; None for those that have not.
    pub fn rebase(&mut self, now: &dyn Fn(&Path) -> Option<PathBuf>) {
        for path in self.back.iter_mut().chain([&mut self.here]).chain(&mut self.forward) {
            if let Some(now) = now(path) {
                *path = now;
            }
        }
    }

    /// Takes a step, or returns false when there is nothing that way.
    pub fn step(&mut self, step: Step) -> bool {
        let (from, to) = match step {
            Step::Back => (&mut self.back, &mut self.forward),
            Step::Forward => (&mut self.forward, &mut self.back),
            Step::Up => {
                let Some(parent) = self.above().map(Path::to_path_buf) else { return false };
                return self.go(parent);
            }
        };
        let Some(path) = from.pop() else { return false };
        to.push(std::mem::replace(&mut self.here, path));
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Step {
    Back,
    Forward,
    Up,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_back_forward_and_up() {
        let mut h = History::new(r"C:\a\b".into());
        assert!(!h.step(Step::Back) && !h.go(r"C:\a\b".into()));
        assert!(h.step(Step::Up) && h.here() == Path::new(r"C:\a"));
        assert!(h.step(Step::Back) && h.here() == Path::new(r"C:\a\b"));
        assert!(h.step(Step::Forward) && h.here() == Path::new(r"C:\a"));
        assert!(h.step(Step::Back) && h.go(r"D:\".into()));
        assert!(!h.can_go(Step::Forward) && !h.can_go(Step::Up) && !h.step(Step::Up), "a drive has nothing above");
    }
}
