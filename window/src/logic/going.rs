//! The jobs that are going on: what the footer says of them, and the list in which each can be paused and stopped.

use std::path::{Path, PathBuf};

use files_core::sizes;
use files_services::{Job, Step, Told};
use mochi_ui::edit::Modifiers;

use super::{Ask, State, question, vk};

/// What is said of `Job::Finish`.
const FINISHING: &str = "Finishing";

/// A job that is not over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Going {
    /// None until it is asked for.
    pub number: Option<u64>,
    /// "Copying".
    pub words: &'static str,
    /// What it is about, and where to.
    pub what: String,
    /// How far it is, when it copies something.
    pub step: Option<Step>,
    /// It waits for others.
    waits: bool,
    pub paused: bool,
    /// It takes long enough to be told.
    late: bool,
}

impl Going {
    fn new(job: &Job) -> Self {
        let name = |path: &Path| path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned();
        let to = |paths: &[PathBuf], into: &Path| format!("{} to {}", question::what(paths), name(into));
        let (words, what) = match job.inner() {
            Job::Unpack(paths) => ("Unpacking", question::what(paths)),
            Job::Pack { paths, .. } => ("Packing", question::what(paths)),
            Job::NewFolder(folder) | Job::NewFile(folder) => ("Making something new", format!("in {}", name(folder))),
            Job::Rename { from, .. } => ("Renaming", name(from)),
            Job::RenameAll(pairs) => ("Renaming", format!("{} items", pairs.len())),
            Job::Delete { paths, .. } | Job::DeleteCopies { paths, .. } => ("Deleting", question::what(paths)),
            Job::PutBack(paths) => ("Putting back", question::what(paths)),
            Job::Copy { paths, into } => ("Copying", to(paths, into)),
            Job::Move { paths, into, .. } => ("Moving", to(paths, into)),
            // One in another makes no sense.
            Job::Undo | Job::AsAdmin(_) => ("Undoing", String::new()),
            Job::Redo => ("Doing again", String::new()),
            Job::Finish => (FINISHING, "what was cut off".into()),
        };
        Self { number: None, words, what, step: None, waits: false, paused: false, late: false }
    }

    /// What can be paused: all else is over before anybody could.
    pub fn may_pause(&self) -> bool {
        self.step.is_some()
    }

    pub fn may_stop(&self) -> bool {
        self.step.is_some() || self.waits
    }

    /// How far it is, for people.
    pub fn state(&self) -> String {
        match self.step {
            Some(step) if self.paused => format!("Paused at {}%", step.hundredths),
            Some(step) if step.speed > 0 => format!("{}%, {}/s", step.hundredths, sizes::words(step.speed)),
            Some(step) => format!("{}%", step.hundredths),
            None if self.waits => "Waits for its turn".into(),
            None => "Going on".into(),
        }
    }

    /// What it has done, once it is over.
    fn past(&self) -> String {
        let past = match self.words {
            "Copying" => "Copied",
            "Moving" => "Moved",
            "Packing" => "Packed",
            "Deleting" => "Deleted",
            "Putting back" => "Put back",
            "Renaming" => "Renamed",
            "Undoing" => "Undone",
            "Doing again" => "Done again",
            FINISHING => "Finished",
            _ => "Done",
        };
        if self.what.is_empty() { past.into() } else { format!("{past} {}", self.what) }
    }

    /// The same with what it does, for the footer.
    fn line(&self) -> String {
        match self.step {
            Some(_) if self.paused => self.state(),
            Some(_) => format!("{}… {}", self.words, self.state()),
            None if self.waits => format!("{}… waits for its turn", self.words),
            None => format!("{}…", self.words),
        }
    }
}

impl State {
    pub(super) fn ask_for(&mut self, job: Job) {
        let mut going = Going::new(&job);
        if let Job::Delete { paths, .. } | Job::PutBack(paths) = job.inner() {
            going.what = self.called(paths);
        }
        if job == Job::Finish {
            self.tabs.unfinished = 0;
        }
        self.tabs.going.push(going);
        self.tabs.jobs.push(job);
    }

    /// The first job that had none has this number.
    pub fn numbered(&mut self, number: u64) {
        if let Some(going) = self.tabs.going.iter_mut().find(|going| going.number.is_none()) {
            going.number = Some(number);
        }
    }

    fn job(&mut self, number: u64) -> Option<&mut Going> {
        self.tabs.going.iter_mut().find(|going| going.number == Some(number))
    }

    /// Jobs have been going on for a while: `doing` says so until they are done.
    pub fn say_doing(&mut self) {
        self.tabs.going.iter_mut().for_each(|going| going.late = true);
    }

    /// This job waits for others.
    pub fn waits(&mut self, number: u64) {
        if let Some(going) = self.job(number) {
            going.waits = true;
        }
    }

    /// So much of this job is done.
    pub fn gone_on(&mut self, number: u64, step: Step) {
        if let Some(going) = self.job(number) {
            (going.step, going.waits) = (Some(step), false);
        }
    }

    /// What to say elsewhere of this job, which has come to this and is not `over` yet. Nothing when the user ended it.
    pub fn done_words(&self, number: u64, told: &Told) -> Option<String> {
        let going = self.tabs.going.iter().find(|going| going.number == Some(number))?;
        let problem = match told {
            Told::Stopped => return None,
            Told::Deleted { no_bin, .. } if !no_bin.is_empty() => {
                return Some("Mochi Files asks whether to delete for good".into());
            }
            Told::Brought { problem, .. } | Told::Deleted { problem, .. } | Told::Restored { problem, .. } => {
                problem.clone()
            }
            Told::Refused { problem, .. } => Some(problem.clone()),
            Told::Made { .. } | Told::Removed(_) | Told::Renamed { .. } => None,
        };
        Some(problem.unwrap_or_else(|| going.past()))
    }

    /// What is going on, in a line for other programs that changes no more often than each hundredth. Empty when nothing
    /// is.
    pub fn status(&self) -> String {
        let Some((first, others)) = self.in_front() else { return String::new() };
        let mut out = format!("{} {}", first.words, first.what).trim_end().to_string();
        match first.step {
            Some(step) if first.paused => out += &format!(", paused at {}%", step.hundredths),
            Some(step) => out += &format!(", {}%", step.hundredths),
            None if first.waits => out += ", waits for its turn",
            None => {}
        }
        if others > 0 {
            out += &format!(", and {others} more");
        }
        out
    }

    /// This job is over. `told` says what came of it.
    pub fn over(&mut self, number: u64) {
        self.tabs.finished = self.job(number).is_some_and(|going| going.words == FINISHING);
        self.tabs.going.retain(|going| going.number != Some(number));
        self.no_more_questions(number);
        let left = self.going().count();
        self.tabs.leaving &= left > 0;
        // The list stays, and the keyboard goes to no other job: a key pressed just now was meant for this one.
        self.tabs.looking = self.tabs.looking.map(|on| on.filter(|on| *on != number));
    }

    /// The jobs that take long enough to be told, in their order.
    pub fn going(&self) -> impl Iterator<Item = &Going> {
        self.tabs.going.iter().filter(|going| going.late)
    }

    /// The one that the footer tells of, and how many others there are.
    pub fn in_front(&self) -> Option<(&Going, usize)> {
        let first = self.going().find(|going| going.step.is_some() && !going.paused);
        let first = first.or(self.going().find(|going| going.step.is_some())).or(self.going().next())?;
        Some((first, self.going().count() - 1))
    }

    /// What is going on, when that takes long enough to be said.
    pub fn doing(&self) -> Option<String> {
        let (first, others) = self.in_front()?;
        Some(if others == 0 { first.line() } else { format!("{}, and {others} more", first.line()) })
    }

    /// Whether the window can close now. While something is going on that takes long it says so, and closes when asked again.
    pub fn may_close(&mut self) -> bool {
        if self.going().next().is_none() || self.tabs.leaving {
            return true;
        }
        self.tabs.leaving = true;
        self.notice = Some("Files are still being changed. Close again to stop that".into());
        false
    }

    /// While the list of jobs is shown, the line with the keyboard on it, if any.
    pub fn looking(&self) -> Option<Option<usize>> {
        let on = self.tabs.looking?;
        Some(on.and_then(|on| self.going().position(|going| going.number == Some(on))))
    }

    /// Shows the list, with the keyboard on `line` or the last before it.
    pub fn look_at(&mut self, line: usize) {
        let on = self.going().take(line.saturating_add(1)).last().and_then(|going| going.number);
        self.tabs.looking = Some(on);
    }

    /// Shows the list of jobs, or no longer.
    pub(super) fn list_jobs(&mut self) {
        if self.tabs.looking.take().is_none() {
            self.end_naming();
            (self.typing, self.picking, self.menu, self.question) = (None, None, None, None);
            self.look_at(0);
        }
    }

    pub(super) fn pause(&mut self, number: u64) -> Option<Ask> {
        let going = self.job(number).filter(|going| going.may_pause())?;
        going.paused = !going.paused;
        Some(Ask::Pause(number, going.paused))
    }

    pub(super) fn stop(&mut self, number: u64) -> Option<Ask> {
        self.job(number).filter(|going| going.may_stop()).map(|_| Ask::Stop(number))
    }

    /// Pauses or stops the only job by a key. When there are several, the list asks which.
    pub(super) fn with_only(&mut self, act: fn(&mut Self, u64) -> Option<Ask>) -> Option<Ask> {
        let (first, others) = self.in_front()?;
        if others == 0 {
            let number = first.number?;
            return act(self, number);
        }
        self.look_at(0);
        None
    }

    /// A key while the list of jobs is shown. None when it means what it always does.
    pub(super) fn looking_key(&mut self, key: u16, held: Modifiers) -> Option<Option<Ask>> {
        let number = self.tabs.looking.filter(|_| !held.alt)?;
        let line = self.looking()?;
        match key {
            vk::UP => self.look_at(line.map_or(usize::MAX, |line| line.saturating_sub(1))),
            vk::DOWN => self.look_at(line.map_or(0, |line| line + 1)),
            vk::HOME => self.look_at(0),
            vk::END => self.look_at(usize::MAX),
            vk::ESCAPE | vk::TAB => self.tabs.looking = None,
            vk::J if held.ctrl => self.tabs.looking = None,
            vk::ENTER => return Some(number.and_then(|number| self.pause(number))),
            vk::P if held.ctrl => return Some(number.and_then(|number| self.pause(number))),
            vk::DELETE => return Some(number.and_then(|number| self.stop(number))),
            vk::PERIOD if held.ctrl => return Some(number.and_then(|number| self.stop(number))),
            _ if held.ctrl => {
                self.tabs.looking = None;
                return None;
            }
            _ => {}
        }
        Some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::Target;
    use files_core::entry::Entry;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn copy(name: &str) -> Job {
        Job::Copy { paths: vec![Path::new(r"C:\from").join(name)], into: r"D:\Photos".into() }
    }

    /// With these jobs, numbered from 1.
    fn state(jobs: &[Job]) -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.listed(Ok(vec![Entry::new("a.txt".into(), false, 0, 0, false)]));
        for (i, job) in jobs.iter().enumerate() {
            state.ask_for(job.clone());
            state.numbered(i as u64 + 1);
        }
        state
    }

    fn step(hundredths: u32) -> Step {
        Step { hundredths, speed: 5 << 20 }
    }

    #[test]
    fn elsewhere_it_is_said_how_far_a_job_is_and_what_came_of_it() {
        let mut s = state(&[copy("x"), copy("y")]);
        assert_eq!(s.status(), "");
        s.say_doing();
        s.waits(2);
        s.gone_on(1, step(40));
        assert_eq!(s.status(), "Copying x to Photos, 40%, and 1 more");
        s.pause(1);
        let done = |problem: Option<&str>| Told::Brought { files: vec![], problem: problem.map(Into::into) };
        assert_eq!(s.done_words(1, &done(None)).as_deref(), Some("Copied x to Photos"));
        assert_eq!(s.done_words(1, &done(Some("x is open"))).as_deref(), Some("x is open"));
        assert_eq!(s.done_words(1, &Told::Stopped), None, "whoever stopped it knows");
        s.stop(2);
        s.over(2);
        assert_eq!(s.status(), "Copying x to Photos, paused at 40%");
        s.over(1);
        assert_eq!(s.status(), "");
    }

    #[test]
    fn one_job_is_said_once_it_takes_long_and_can_be_paused_and_stopped() {
        let mut s = state(&[copy("x")]);
        assert!(s.doing().is_none() && s.may_close(), "it may be done at once");
        s.say_doing();
        assert_eq!(s.doing().as_deref(), Some("Copying…"));
        assert_eq!((s.key(vk::P, CTRL), s.key(vk::PERIOD, CTRL)), (None, None), "nothing is being copied yet");
        s.gone_on(1, step(40));
        assert_eq!(s.doing().as_deref(), Some("Copying… 40%, 5.0 MB/s"));
        assert_eq!(s.key(vk::P, CTRL), Some(Ask::Pause(1, true)));
        assert_eq!(s.doing().as_deref(), Some("Paused at 40%"));
        assert_eq!(s.press(&Target::Pause(1), 1, NONE), Some(Ask::Pause(1, false)));
        assert_eq!(s.press(&Target::Stop(1), 1, NONE), Some(Ask::Stop(1)));
        assert!(!s.may_close() && s.notice.is_some());
        assert!(s.may_close(), "the second time it is meant");
        s.over(1);
        s.told(Told::Brought { files: vec![], problem: None });
        assert!(s.doing().is_none() && s.may_close());
    }

    #[test]
    fn a_quick_job_beside_a_long_one_is_not_told() {
        let mut s = state(&[copy("x")]);
        s.say_doing();
        s.gone_on(1, step(40));
        s.ask_for(Job::NewFolder(r"C:\work".into()));
        s.numbered(2);
        assert_eq!(s.doing().as_deref(), Some("Copying… 40%, 5.0 MB/s"));
        s.over(2);
        assert_eq!(s.going().count(), 1);
    }

    #[test]
    fn of_several_the_list_says_which_is_meant() {
        let mut s = state(&[copy("x"), copy("y"), Job::Undo]);
        s.say_doing();
        s.waits(2);
        s.waits(3);
        s.gone_on(1, step(40));
        s.gone_on(1, step(41));
        assert_eq!(s.doing().as_deref(), Some("Copying… 41%, 5.0 MB/s, and 2 more"));
        let told: Vec<_> =
            s.going().map(|going| format!("{} {}: {}", going.words, going.what, going.state())).collect();
        assert_eq!(
            told,
            [
                "Copying x to Photos: 41%, 5.0 MB/s",
                "Copying y to Photos: Waits for its turn",
                "Undoing : Waits for its turn"
            ]
        );
        assert_eq!(s.key(vk::PERIOD, CTRL), None, "not one of them by chance");
        assert_eq!(s.looking(), Some(Some(0)));
        s.key(vk::DOWN, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), None, "it is not even copying");
        assert_eq!(s.key(vk::DELETE, NONE), Some(Ask::Stop(2)));
        s.key(vk::UP, NONE);
        assert_eq!(s.type_char(' ', Instant::now()), Some(Ask::Pause(1, true)));
        s.key(vk::END, NONE);
        s.over(2);
        assert_eq!(s.looking(), Some(Some(1)), "still on the last");
    }

    #[test]
    fn a_key_that_comes_as_a_job_ends_does_nothing_else() {
        let mut s = state(&[copy("x"), copy("y")]);
        s.press(&Target::Row(0), 1, NONE);
        s.jobs();
        s.say_doing();
        s.gone_on(1, step(99));
        s.gone_on(2, step(1));
        s.key(vk::J, CTRL);
        s.over(1);
        for key in [vk::DELETE, vk::ENTER] {
            assert_eq!(s.key(key, NONE), None, "that was meant for the first");
        }
        s.key(vk::DOWN, NONE);
        assert_eq!(s.key(vk::DELETE, NONE), Some(Ask::Stop(2)));
        s.over(2);
        for key in [vk::DELETE, vk::ENTER, vk::UP, vk::DOWN] {
            assert_eq!(s.key(key, NONE), None);
        }
        assert!(s.looking() == Some(None) && s.jobs().is_empty(), "no file is deleted or opened");
        s.key(vk::ESCAPE, NONE);
        assert_eq!(s.looking(), None);
    }

    #[test]
    fn the_list_closes_like_other_panels() {
        for end in 0..4 {
            let mut s = state(&[copy("x")]);
            s.say_doing();
            s.gone_on(1, step(1));
            s.key(vk::J, CTRL);
            s.press(&Target::Jobs, 1, NONE);
            s.press(&Target::Job(0), 1, NONE);
            s.press(&Target::Pause(1), 1, NONE);
            assert_eq!(s.looking(), Some(Some(0)));
            match end {
                0 => _ = s.key(vk::ESCAPE, NONE),
                1 => _ = s.key(vk::J, CTRL),
                2 => _ = s.press(&Target::Row(0), 1, NONE),
                _ => _ = s.key(vk::L, CTRL),
            }
            assert_eq!(s.looking(), None, "{end}");
        }
    }
}
