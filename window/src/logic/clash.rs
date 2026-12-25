//! The question what to do where a name is taken, and pausing and stopping a job.
//!
//! The job waits for the answer, so the question stays until it has one, whichever tab is shown.

use files_services::{Answer, Clash, Replace, Reply, Step};

use super::{Ask, State, vk};

/// What to do with a file whose name is taken.
#[derive(Clone, Debug)]
pub struct Taken {
    pub clash: Clash,
    /// The same for the others.
    pub all: bool,
    /// The line with the keyboard on it: an answer, or after them the choice about the others.
    pub line: usize,
}

impl Taken {
    pub const TITLE: &str = "This name is taken";

    /// The first loses nothing, and is where the keyboard is at first.
    pub fn answers(&self) -> Vec<(Answer, &'static str)> {
        let mut out = vec![(Answer::KeepBoth, "Keep both")];
        match self.clash.replace {
            Replace::ToBin => out.push((Answer::Replace, "Replace")),
            Replace::ForGood => out.push((Answer::Replace, "Replace for good")),
            Replace::Never => {}
        }
        out.push((Answer::Skip, "Skip"));
        out
    }

    /// The words of the choice about the others, when there are any.
    pub fn others(&self) -> Option<String> {
        match (self.clash.replace, self.clash.others) {
            // How many more have no bin is only known once they are tried.
            (Replace::ForGood, _) => Some("The same for all others without a bin".into()),
            (_, 0) => None,
            (_, 1) => Some("The same for the other one".into()),
            (_, others) => Some(format!("The same for the {others} others")),
        }
    }

    /// What replacing means here.
    pub fn more(&self) -> &'static str {
        match self.clash.replace {
            Replace::ToBin if self.clash.here.folder => {
                "Replace puts the whole folder that is here into the Recycle Bin"
            }
            Replace::ToBin => "Replace puts the one that is here into the Recycle Bin",
            Replace::ForGood => "Windows has no Recycle Bin for the one that is here",
            Replace::Never => "The one that is here cannot be replaced",
        }
    }

    fn lines(&self) -> usize {
        self.answers().len() + usize::from(self.others().is_some())
    }
}

impl State {
    /// A job wants to know what to do where a name is taken.
    pub fn clash(&mut self, clash: Clash) {
        self.end_naming();
        self.let_go();
        (self.typing, self.picking, self.menu) = (None, None, None);
        self.tabs.taken = Some(Taken { clash, all: false, line: 0 });
    }

    /// The line `line` of the question was pressed.
    pub(super) fn choose_answer(&mut self, line: usize) -> Option<Ask> {
        let taken = self.tabs.taken.as_mut()?;
        match taken.answers().get(line) {
            Some(&(answer, _)) => {
                let all = taken.all;
                self.tabs.taken = None;
                Some(Ask::Reply(Some(Reply { answer, all })))
            }
            None => {
                taken.all = !taken.all;
                taken.line = line;
                None
            }
        }
    }

    /// A key while there is a question. None when there is none, and the key is for something else.
    pub(super) fn taken_key(&mut self, key: u16) -> Option<Option<Ask>> {
        let taken = self.tabs.taken.as_mut()?;
        let count = taken.lines();
        match key {
            vk::ESCAPE => {
                self.tabs.taken = None;
                return Some(Some(Ask::Reply(None)));
            }
            vk::ENTER => {
                let line = taken.line;
                return Some(self.choose_answer(line));
            }
            vk::TAB | vk::RIGHT | vk::DOWN => taken.line = (taken.line + 1) % count,
            vk::LEFT | vk::UP => taken.line = (taken.line + count - 1) % count,
            _ => {}
        }
        Some(None)
    }

    /// So much of the copy going on is done.
    pub fn gone_on(&mut self, step: Step) {
        self.tabs.step = Some(step);
    }

    /// How many hundredths of a copy are done, once it takes long enough to be said. Only then it can be paused and
    /// stopped: all else is over before anybody could.
    pub fn going_on(&self) -> Option<u32> {
        self.tabs.step.filter(|_| self.tabs.late).map(|step| step.hundredths)
    }

    pub fn is_paused(&self) -> bool {
        self.tabs.paused
    }

    pub(super) fn pause(&mut self) -> Option<Ask> {
        self.going_on()?;
        self.tabs.paused = !self.tabs.paused;
        Some(Ask::Pause(self.tabs.paused))
    }

    pub(super) fn stop(&mut self) -> Option<Ask> {
        self.going_on().map(|_| Ask::Stop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::Target;
    use files_core::entry::Entry;
    use files_services::{Files, Told};
    use mochi_ui::edit::Modifiers;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn clash(others: usize, replace: Replace) -> Clash {
        let entry = |size| Entry::new("a.txt".into(), false, size, 0, false);
        Clash { here: entry(1), comes: entry(2), moves: false, others, replace }
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.listed(Ok(vec![Entry::new("a.txt".into(), false, 0, 0, false)]));
        state
    }

    fn reply(answer: Answer, all: bool) -> Option<Ask> {
        Some(Ask::Reply(Some(Reply { answer, all })))
    }

    #[test]
    fn enter_alone_keeps_both_and_escape_calls_it_off() {
        let mut s = state();
        s.clash(clash(0, Replace::ToBin));
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::KeepBoth, false));
        assert!(s.tabs.taken.is_none());
        s.clash(clash(0, Replace::ToBin));
        assert_eq!(s.key(vk::ESCAPE, NONE), Some(Ask::Reply(None)));
        s.clash(clash(0, Replace::ToBin));
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.type_char(' ', Instant::now()), reply(Answer::Replace, false));
        s.clash(clash(0, Replace::Never));
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::Skip, false), "there is no replacing");
    }

    #[test]
    fn one_answer_can_be_for_all_others() {
        let mut s = state();
        s.clash(clash(4, Replace::ToBin));
        assert_eq!(s.tabs.taken.as_ref().unwrap().others().unwrap(), "The same for the 4 others");
        s.key(vk::LEFT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), None, "that only marks it");
        s.key(vk::TAB, NONE);
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::Replace, true));
        s.clash(clash(4, Replace::ToBin));
        s.press(&Target::Settle(3), 1, NONE);
        assert_eq!(s.press(&Target::Settle(2), 1, NONE), reply(Answer::Skip, true));
    }

    #[test]
    fn nothing_else_happens_until_there_is_an_answer() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::F2, NONE);
        s.clash(clash(0, Replace::ToBin));
        assert!(s.field().is_none());
        for key in [vk::DELETE, vk::T, vk::V, vk::W] {
            assert_eq!(s.key(key, CTRL), None);
        }
        assert_eq!(s.type_char('x', Instant::now()), None);
        for target in [Target::Taken, Target::Row(0), Target::Path] {
            assert_eq!(s.press(&target, 1, NONE), None);
        }
        assert!(s.tabs.taken.is_some() && s.jobs().is_empty() && s.tabs.count() == 1);
        s.told(Told::Brought { files: vec![], problem: None });
        assert!(s.tabs.taken.is_none(), "the job is over");
    }

    #[test]
    fn a_long_copy_can_be_paused_and_stopped() {
        let mut s = state();
        let files = Files { paths: vec![r"C:\x".into()], cut: false, sequence: 1 };
        s.pasted(r"C:\work".into(), Some(files.clone()));
        s.pasted(r"C:\work".into(), Some(files));
        s.say_doing();
        assert_eq!((s.key(vk::P, CTRL), s.key(vk::PERIOD, CTRL)), (None, None), "nothing is being copied yet");
        s.gone_on(Step { hundredths: 40, speed: 5 << 20 });
        assert_eq!(s.doing().as_deref(), Some("Copying… 40%, 5.0 MB/s, then 1 more"));
        assert_eq!(s.key(vk::P, CTRL), Some(Ask::Pause(true)));
        assert_eq!(s.doing().as_deref(), Some("Paused at 40%, then 1 more"));
        assert_eq!(s.press(&Target::Pause, 1, NONE), Some(Ask::Pause(false)));
        assert_eq!(s.press(&Target::Stop, 1, NONE), Some(Ask::Stop));
        s.key(vk::P, CTRL);
        s.told(Told::Brought { files: vec![], problem: None });
        assert_eq!((s.is_paused(), s.doing().as_deref()), (false, Some("Copying…")), "the next one goes on");
    }
}
