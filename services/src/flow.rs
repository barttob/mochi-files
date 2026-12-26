//! Pausing and stopping a job, from the window's thread.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

#[derive(Default)]
struct Now {
    paused: bool,
    stopped: bool,
    /// The window closes: this job stops, and so do all after it.
    ended: bool,
    /// Nobody needs to hear of it any more.
    closed: bool,
}

#[derive(Default)]
pub(crate) struct Flow {
    now: Mutex<Now>,
    changed: Condvar,
}

impl Flow {
    fn now(&self) -> MutexGuard<'_, Now> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Now)) {
        change(&mut self.now());
        self.changed.notify_all();
    }

    pub(crate) fn pause(&self, paused: bool) {
        self.change(|now| now.paused = paused);
    }

    pub(crate) fn stop(&self) {
        self.change(|now| now.stopped = true);
    }

    pub(crate) fn end(&self) {
        self.change(|now| now.ended = true);
    }

    pub(crate) fn is_paused(&self) -> bool {
        self.now().paused
    }

    /// Whether the user has stopped it; not when the window only closes.
    pub(crate) fn is_stopped(&self) -> bool {
        self.now().stopped
    }

    pub(crate) fn is_over(&self) -> bool {
        let now = self.now();
        now.stopped || now.ended
    }

    /// The job is over.
    pub(crate) fn close(&self) {
        self.change(|now| now.closed = true);
    }

    /// Waits until whether it is paused, and whether it is to stop, are not `last` any more. None once it is closed.
    pub(crate) fn next(&self, last: (bool, bool)) -> Option<(bool, bool)> {
        let state = |now: &Now| (now.paused, now.stopped || now.ended);
        let same = |now: &mut Now| !now.closed && state(now) == last;
        let now = self.changed.wait_while(self.now(), same).unwrap_or_else(PoisonError::into_inner);
        (!now.closed).then(|| state(&now))
    }

    /// Whether the job is to stop. Waits for as long as it is paused.
    pub(crate) fn stopped(&self) -> bool {
        let waits = |now: &mut Now| now.paused && !now.stopped && !now.ended;
        let now = self.changed.wait_while(self.now(), waits).unwrap_or_else(PoisonError::into_inner);
        now.stopped || now.ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn a_paused_job_waits_until_it_goes_on_or_stops() {
        let (tx, heard) = channel();
        let ask = |flow: &Arc<Flow>| {
            let (flow, tx) = (flow.clone(), tx.clone());
            std::thread::spawn(move || tx.send(flow.stopped()));
        };
        type Change = fn(&Flow);
        let ends: [(Change, bool); 3] = [(|flow| flow.pause(false), false), (Flow::stop, true), (Flow::end, true)];
        for (end, stopped) in ends {
            let flow = Arc::new(Flow::default());
            flow.pause(true);
            ask(&flow);
            assert!(heard.recv_timeout(Duration::from_millis(50)).is_err(), "it waits");
            end(&flow);
            assert_eq!(heard.recv_timeout(Duration::from_secs(5)), Ok(stopped));
        }
    }
}
