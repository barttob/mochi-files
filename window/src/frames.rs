//! The beat of motion that is painted: while on, a thread wakes the window once for each frame Windows shows. Off,
//! there is no thread.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mochi_windows::composition;
use mochi_windows::window::Waker;

/// What a frame moves by at most, so that a busy moment does not become a jump.
const LONGEST: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Beat {
    ended: AtomicBool,
    /// The window was woken for a frame it has not drawn yet.
    waiting: AtomicBool,
}

pub(crate) struct Frames {
    waker: Waker,
    beat: Option<Arc<Beat>>,
    last: Instant,
}

impl Frames {
    pub(crate) fn new(waker: Waker) -> Self {
        Self { waker, beat: None, last: Instant::now() }
    }

    /// Starts or ends the beat. False when it should be on and Windows gives no thread for it.
    pub(crate) fn run(&mut self, on: bool) -> bool {
        if !on {
            if let Some(beat) = self.beat.take() {
                beat.ended.store(true, Ordering::Relaxed);
            }
        } else if self.beat.is_none() {
            let beat = Arc::new(Beat::default());
            let (waker, going) = (self.waker, beat.clone());
            let work = move || {
                while !going.ended.load(Ordering::Relaxed) {
                    let start = Instant::now();
                    let shown = composition::wait_for_frame();
                    // Nothing to wait for, such as with every screen off.
                    if shown.is_err() || start.elapsed() < Duration::from_millis(1) {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    if !going.waiting.swap(true, Ordering::Relaxed) {
                        waker.wake();
                    }
                }
            };
            self.last = Instant::now();
            self.beat = std::thread::Builder::new().name("files-frames".into()).spawn(work).ok().map(|_| beat);
        }
        !on || self.beat.is_some()
    }

    /// The seconds since the last frame, when a new one is due.
    pub(crate) fn due(&mut self) -> Option<f64> {
        let beat = self.beat.as_ref()?;
        beat.waiting.swap(false, Ordering::Relaxed).then(|| {
            let now = Instant::now();
            let passed = now.duration_since(std::mem::replace(&mut self.last, now));
            passed.min(LONGEST).as_secs_f64()
        })
    }
}

impl Drop for Frames {
    fn drop(&mut self) {
        self.run(false);
    }
}
