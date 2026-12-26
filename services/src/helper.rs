//! A helper as the window sees it: this program again in a role of its own, asked one question at a time over its standard
//! input and output. Other programs' code runs in there, so it may hang or end, and is ended with the window at the latest.

use std::io::{self, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::Duration;

use files_windows::job::Job;

/// Dropping it ends the helper.
pub(crate) struct Helper<T> {
    child: Child,
    questions: ChildStdin,
    answers: Receiver<io::Result<T>>,
    /// Ends the helper when this process ends in a way that runs no `drop`.
    _job: Option<Job>,
}

impl<T: Send + 'static> Helper<T> {
    /// `hear` reads one answer.
    pub fn start(mut command: Command, hear: fn(&mut ChildStdout) -> io::Result<T>) -> io::Result<Self> {
        let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        let job = Job::new().ok();
        if let Some(job) = &job {
            let _ = job.add(&child);
        }
        let (Some(questions), Some(mut from)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(io::ErrorKind::BrokenPipe.into());
        };
        let (tx, answers) = channel();
        let hear = move || {
            loop {
                let answer = hear(&mut from);
                let ended = answer.is_err();
                if tx.send(answer).is_err() || ended {
                    return;
                }
            }
        };
        let helper = Self { child, questions, answers, _job: job };
        std::thread::Builder::new().name("files-helper-hear".into()).spawn(hear)?;
        Ok(helper)
    }

    /// This program in the role `name`.
    pub fn of_role(name: &str, hear: fn(&mut ChildStdout) -> io::Result<T>) -> io::Result<Self> {
        let mut command = Command::new(std::env::current_exe()?);
        command.arg(name);
        Self::start(command, hear)
    }

    pub fn ask(&mut self, question: &[u8]) -> io::Result<()> {
        self.questions.write_all(question)?;
        self.questions.flush()
    }

    /// The answer, or None when it is not there yet. After an error the helper is of no more use.
    pub fn wait(&self, patience: Duration) -> io::Result<Option<T>> {
        match self.answers.recv_timeout(patience) {
            Ok(answer) => answer.map(Some),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }
}

impl<T> Drop for Helper<T> {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
