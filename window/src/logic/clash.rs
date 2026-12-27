//! The question what to do where a name is taken.
//!
//! The job waits for the answer, so the question stays until it has one, whichever tab is shown. Questions of other jobs
//! come after it.

use files_services::{Answer, Clash, Replace, Reply};

use super::{Ask, State, vk};

/// What to do with a file whose name is taken.
#[derive(Clone, Debug)]
pub struct Taken {
    /// The number of the job that asks.
    job: u64,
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
        if self.clash.merge {
            out.push((Answer::Merge, "Merge"));
        }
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
            // Files are asked about for themselves.
            (_, 1) if self.clash.merge => Some("The same for the other folder".into()),
            (_, others) if self.clash.merge => Some(format!("The same for the {others} other folders")),
            (_, 1) => Some("The same for the other one".into()),
            (_, others) => Some(format!("The same for the {others} others")),
        }
    }

    /// What the name is, and in which folder below the one that everything goes to.
    pub fn name(&self) -> String {
        let here = &self.clash.here;
        here.folder_below()
            .map_or_else(|| here.name.clone(), |folder| format!("{}, in {}", here.name, folder.display()))
    }

    /// What merging means, where that can be done, and what replacing means here.
    pub fn more(&self) -> Vec<&'static str> {
        let merging =
            self.clash.merge.then_some("Merge adds to the folder that is here, and asks about files that both have");
        let replacing = match self.clash.replace {
            Replace::ToBin if self.clash.here.folder => {
                "Replace puts the whole folder that is here into the Recycle Bin"
            }
            Replace::ToBin => "Replace puts the one that is here into the Recycle Bin",
            Replace::ForGood => "Windows has no Recycle Bin for the one that is here",
            Replace::Never => "The one that is here cannot be replaced",
        };
        merging.into_iter().chain([replacing]).collect()
    }

    fn lines(&self) -> usize {
        self.answers().len() + usize::from(self.others().is_some())
    }
}

impl State {
    /// This job wants to know what to do where a name is taken.
    pub fn clash(&mut self, job: u64, clash: Clash) {
        self.end_naming();
        self.let_go();
        (self.typing, self.picking, self.menu, self.tabs.looking) = (None, None, None, None);
        self.tabs.clashes.push((job, clash));
        self.next_question();
    }

    fn next_question(&mut self) {
        if self.tabs.taken.is_none() && !self.tabs.clashes.is_empty() {
            let (job, clash) = self.tabs.clashes.remove(0);
            self.tabs.taken = Some(Taken { job, clash, all: false, line: 0 });
        }
    }

    /// This job is over, and asks nothing any more.
    pub(super) fn no_more_questions(&mut self, job: u64) {
        self.tabs.clashes.retain(|(of, _)| *of != job);
        self.tabs.taken.take_if(|taken| taken.job == job);
        self.next_question();
    }

    /// Answers the question shown, after which the next one is.
    fn reply(&mut self, reply: Option<Reply>) -> Option<Ask> {
        let job = self.tabs.taken.take()?.job;
        self.next_question();
        Some(Ask::Reply(job, reply))
    }

    /// The line `line` of the question was pressed.
    pub(super) fn choose_answer(&mut self, line: usize) -> Option<Ask> {
        let taken = self.tabs.taken.as_mut()?;
        match taken.answers().get(line) {
            Some(&(answer, _)) => {
                let all = taken.all;
                self.reply(Some(Reply { answer, all }))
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
                return Some(self.reply(None));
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::Target;
    use files_core::entry::Entry;
    use mochi_ui::edit::Modifiers;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };

    fn clash(others: usize, replace: Replace) -> Clash {
        let entry = |size| Entry::new("a.txt".into(), false, size, 0, false);
        Clash { here: entry(1), comes: entry(2), moves: false, others, replace, merge: false }
    }

    fn state() -> State {
        let mut state = State::new(r"C:\work".into());
        state.fit(320.0);
        state.listed(Ok(vec![Entry::new("a.txt".into(), false, 0, 0, false)]));
        state
    }

    fn reply(answer: Answer, all: bool) -> Option<Ask> {
        Some(Ask::Reply(1, Some(Reply { answer, all })))
    }

    #[test]
    fn questions_of_several_jobs_come_one_after_another() {
        let mut s = state();
        s.clash(1, clash(0, Replace::ToBin));
        s.clash(2, clash(4, Replace::ToBin));
        s.clash(3, clash(0, Replace::Never));
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::KeepBoth, false));
        assert_eq!(s.tabs.taken.as_ref().unwrap().clash.others, 4);
        s.over(3);
        assert_eq!(s.key(vk::ESCAPE, NONE), Some(Ask::Reply(2, None)));
        assert!(s.tabs.taken.is_none(), "the third is over");
    }

    #[test]
    fn enter_alone_keeps_both_and_escape_calls_it_off() {
        let mut s = state();
        s.clash(1, clash(0, Replace::ToBin));
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::KeepBoth, false));
        assert!(s.tabs.taken.is_none());
        s.clash(1, clash(0, Replace::ToBin));
        assert_eq!(s.key(vk::ESCAPE, NONE), Some(Ask::Reply(1, None)));
        s.clash(1, clash(0, Replace::ToBin));
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.type_char(' ', Instant::now()), reply(Answer::Replace, false));
        s.clash(1, clash(0, Replace::Never));
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::Skip, false), "there is no replacing");
    }

    #[test]
    fn one_answer_can_be_for_all_others() {
        let mut s = state();
        s.clash(1, clash(4, Replace::ToBin));
        assert_eq!(s.tabs.taken.as_ref().unwrap().others().unwrap(), "The same for the 4 others");
        s.key(vk::LEFT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), None, "that only marks it");
        s.key(vk::TAB, NONE);
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::Replace, true));
        s.clash(1, clash(4, Replace::ToBin));
        s.press(&Target::Settle(3), 1, NONE);
        assert_eq!(s.press(&Target::Settle(2), 1, NONE), reply(Answer::Skip, true));
    }

    #[test]
    fn folders_can_be_merged_and_a_file_in_them_says_where_it_is() {
        let mut s = state();
        let folder = || Entry::new("x".into(), true, 0, 0, false);
        s.clash(1, Clash { here: folder(), comes: folder(), merge: true, ..clash(2, Replace::ToBin) });
        let taken = s.tabs.taken.as_ref().unwrap();
        assert_eq!((taken.name().as_str(), taken.more().len()), ("x", 2));
        assert_eq!(taken.others().unwrap(), "The same for the 2 other folders");
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::Merge, false), "not where the keyboard is at first");
        let file = clash(0, Replace::ToBin);
        s.clash(1, Clash { here: file.here.clone().below(r"x\sub".as_ref()), ..file });
        assert_eq!(s.tabs.taken.as_ref().unwrap().name(), r"a.txt, in x\sub");
        s.key(vk::RIGHT, NONE);
        assert_eq!(s.key(vk::ENTER, NONE), reply(Answer::Replace, false));
    }

    #[test]
    fn nothing_else_happens_until_there_is_an_answer() {
        let mut s = state();
        s.press(&Target::Row(0), 1, NONE);
        s.key(vk::F2, NONE);
        s.clash(1, clash(0, Replace::ToBin));
        assert!(s.field().is_none());
        for key in [vk::DELETE, vk::T, vk::V, vk::W] {
            assert_eq!(s.key(key, CTRL), None);
        }
        assert_eq!(s.type_char('x', Instant::now()), None);
        for target in [Target::Taken, Target::Row(0), Target::Path] {
            assert_eq!(s.press(&target, 1, NONE), None);
        }
        assert!(s.tabs.taken.is_some() && s.jobs().is_empty() && s.tabs.count() == 1);
        s.over(1);
        assert!(s.tabs.taken.is_none(), "the job is over");
    }
}
