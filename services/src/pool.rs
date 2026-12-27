//! Folders still to be looked through, shared by the threads that do it. Most of that is waiting for the disk or a server, so
//! several at once are quicker.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

/// Threads that look through folders at the same time.
pub(crate) const THREADS: usize = 8;

struct Waiting<T> {
    folders: VecDeque<T>,
    /// How many are being looked through.
    busy: usize,
}

pub(crate) struct Pool<T> {
    waiting: Mutex<Waiting<T>>,
    /// Something is in there, or nothing will ever be.
    news: Condvar,
    ended: AtomicBool,
}

impl<T> Pool<T> {
    pub fn new(first: T) -> Self {
        let waiting = Mutex::new(Waiting { folders: [first].into(), busy: 0 });
        Self { waiting, news: Condvar::new(), ended: AtomicBool::new(false) }
    }

    fn lock(&self) -> MutexGuard<'_, Waiting<T>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn end(&self) {
        // Under the lock, or a thread about to wait would not hear of it.
        let _waiting = self.lock();
        self.ended.store(true, Ordering::Relaxed);
        self.news.notify_all();
    }

    pub fn is_ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// The next folder, those near the first before those further down; None once there is none and will be none.
    /// `done` has to follow.
    pub fn next(&self) -> Option<T> {
        let mut waiting = self.lock();
        loop {
            if self.is_ended() || (waiting.folders.is_empty() && waiting.busy == 0) {
                return None;
            }
            if let Some(folder) = waiting.folders.pop_front() {
                waiting.busy += 1;
                return Some(folder);
            }
            waiting = self.news.wait(waiting).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// These come before all others.
    pub fn first(&self, these: impl IntoIterator<Item = T>) {
        let mut waiting = self.lock();
        these.into_iter().for_each(|one| waiting.folders.push_front(one));
        self.news.notify_all();
    }

    /// One was looked through, and had these in it.
    pub fn done(&self, below: Vec<T>) {
        let mut waiting = self.lock();
        waiting.busy -= 1;
        waiting.folders.extend(below);
        self.news.notify_all();
    }
}
