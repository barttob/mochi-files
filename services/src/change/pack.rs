//! Making a ZIP file of files and folders, beside them.

use std::path::{Path, PathBuf};

use files_windows::change::{self, Id};

use super::bring::{copy_problem, stopped};
use super::diary::Note;
use super::{Brought, Changer, Done, Job, Problem, Told, Turn, entry};
use crate::archive::pack::{self, Load};
use crate::copy::{self, Meter};

/// An archive that was made.
#[derive(Clone, Debug)]
pub(super) struct Packed {
    pub paths: Vec<PathBuf>,
    pub to: PathBuf,
    pub id: Id,
}

impl Changer<'_> {
    pub(super) fn pack_all(&mut self, paths: &[PathBuf], into: &Path) -> Result<Told, Problem> {
        let to = into.join(pack::name(paths, into));
        let packed = self.pack(paths, &to);
        if packed.as_ref().is_err_and(|problem| problem.passing && !problem.stopped) {
            self.again = Some(Job::Pack { paths: paths.into(), into: into.into() });
        }
        let (told, done) = packed?;
        self.did(Done::Packed(done));
        Ok(told)
    }

    fn pack(&mut self, paths: &[PathBuf], to: &Path) -> Result<(Told, Packed), Problem> {
        let first = paths.first().ok_or_else(|| Problem::new("There is nothing to pack", false))?;
        let problem = |trouble| match copy_problem(first, to, trouble) {
            // Of all of them, and not of the first.
            problem if problem.stopped => stopped(to),
            problem => problem,
        };
        let mut load = Load::new(paths, self.stopped).map_err(problem)?;
        let between: Vec<&Path> = [first.as_path()].into_iter().chain(to.parent()).collect();
        match (self.large)(load.cost(), &between) {
            Turn::Now => {}
            // Files may have changed meanwhile.
            Turn::Later => load = Load::new(paths, self.stopped).map_err(problem)?,
            Turn::Stopped => return Err(stopped(to)),
        }
        let mut meter = Meter::new(load.cost(), self.step, self.stopped);
        let waiting = copy::waiting(to).map_err(problem)?;
        self.diary.note(&Note::Packed { waiting: waiting.clone() });
        let (to, id) = load.run(&waiting, to, &mut meter).map_err(problem)?;
        let links = match load.links {
            0 => None,
            1 => Some("A link was left out: only files and folders are packed".into()),
            links => Some(format!("{links} links were left out: only files and folders are packed")),
        };
        let entry = entry(&to).map_err(|error| super::problem(&to, None, error.into()))?;
        let files = vec![Brought { from: None, to: to.clone(), entry }];
        Ok((Told::Brought { files, problem: links }, Packed { paths: paths.into(), to, id }))
    }

    /// Takes an archive away again: into the bin, since something may have been done with it since.
    pub(super) fn unpack_again(&mut self, done: Packed, let_go: &dyn Fn(&Path) -> bool) -> Told {
        let (told, _) = self.recycle(vec![(done.to.clone(), Some(done.id))], let_go);
        if let Told::Deleted { gone, no_bin, .. } = &told {
            if gone.contains(&done.to) {
                self.put_redo(self.at, Done::Packed(done));
            } else if !no_bin.contains(&done.to) && change::id(&done.to).ok() == Some(done.id) {
                self.put_undo(self.of, Done::Packed(done));
                self.again = Some(Job::Undo);
            }
        }
        told
    }

    pub(super) fn pack_again(&mut self, done: Packed) -> Result<Told, Problem> {
        match self.pack(&done.paths, &done.to) {
            Ok((told, new)) => {
                self.became(done.id, new.id);
                self.put_undo(self.at, Done::Packed(new));
                Ok(told)
            }
            Err(problem) => {
                if problem.passing {
                    self.put_redo(self.of, Done::Packed(done));
                    self.again = (!problem.stopped).then_some(Job::Redo);
                }
                Err(problem.after("Not done again: "))
            }
        }
    }
}
