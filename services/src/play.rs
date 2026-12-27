//! Playing a film or a song from the preview. A helper plays it, since codecs are other programs' code, and sends each picture as
//! it is to be seen. The window takes only the newest: when it has no time, it misses some, and nothing piles up.

use std::io::{self, Read, Write};
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use files_windows::change::exact;
use files_windows::play::{Heard, Player};
use files_windows::preview::Image;
use mochi_core::events::Picture;

use crate::archive;
use crate::helper::Helper;
use crate::pipe::{read, read_path, read_upto, write, write_path};
use crate::preview::{ARCHIVED, squared};
use crate::read::ONLINE_ONLY;

/// The first argument that makes this program the helper.
pub const ROLE: &str = "play-helper";
/// With this set nobody hears what is played: for tests.
const SILENT: &str = "MOCHI_FILES_SILENT";
/// How long it may take until something can be played, the start of the helper included.
const PATIENCE: Duration = Duration::from_secs(10);
/// The largest picture, pixels each way. More would take the window longer to paint than there is time for.
pub const LARGEST: u32 = 1280;
/// How often it is looked whether there is something new, while it plays and while it does not.
const OFTEN: Duration = Duration::from_millis(4);
const SELDOM: Duration = Duration::from_millis(40);
/// So often it is said how far it is.
const TELL: Duration = Duration::from_millis(100);

const PLAYED: [&str; 24] = [
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "mpg", "mpeg", "3gp", "3g2", "ts", "m2ts", "mts", "mp3", "m4a",
    "aac", "flac", "wav", "wma", "ogg", "oga", "opus", "amr",
];

/// Whether files with this extension, in lower case, are films or songs.
pub fn is_played(extension: &str) -> bool {
    PLAYED.contains(&extension)
}

/// What is to be played, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Wish {
    pub path: PathBuf,
    pub modified: i64,
    /// Rather than wait where it is.
    pub plays: bool,
    /// The how manyth place to go to that was asked for, and where that is, seconds.
    pub to: (u32, f64),
    /// No larger than so many pixels.
    pub most: (u32, u32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Opening,
    Ready,
    Ended,
    /// Windows cannot play it.
    Failed,
}

/// What came of that so far.
#[derive(Clone, Debug, PartialEq)]
pub struct Film {
    pub path: PathBuf,
    pub modified: i64,
    pub stage: Stage,
    /// In the middle of a square, and what it takes of that.
    pub picture: Option<(Picture, (u32, u32))>,
    /// Seconds.
    pub at: f64,
    /// 0 when nobody knows.
    pub length: f64,
}

/// Where the newest waits for the window.
pub(crate) type Newest = Arc<Mutex<Option<Film>>>;

/// What the helper is told.
#[derive(Clone, Debug, PartialEq)]
enum Order {
    Open(PathBuf),
    Play,
    Pause,
    To(f64),
    Most(u32, u32),
}

/// What it says.
#[derive(Clone, Debug, PartialEq)]
enum Told {
    /// It is so many seconds long.
    Ready(f64),
    Ended,
    Failed,
    At(f64),
    Picture(Image),
}

fn thousandths(seconds: f64) -> u32 {
    (seconds * 1000.0).clamp(0.0, f64::from(u32::MAX)) as u32
}

fn seconds(from: &mut impl Read) -> io::Result<f64> {
    Ok(f64::from(read(from)?) / 1000.0)
}

fn order(out: &mut impl Write, order: &Order) -> io::Result<()> {
    match order {
        Order::Open(path) => write(out, 0).and_then(|()| write_path(out, path)),
        Order::Play => write(out, 1),
        Order::Pause => write(out, 2),
        Order::To(to) => write(out, 3).and_then(|()| write(out, thousandths(*to))),
        Order::Most(w, h) => write(out, 4).and_then(|()| write(out, *w)).and_then(|()| write(out, *h)),
    }
}

fn ordered(from: &mut impl Read) -> io::Result<Order> {
    Ok(match read_upto(from, 4)? {
        0 => Order::Open(read_path(from)?),
        1 => Order::Play,
        2 => Order::Pause,
        3 => Order::To(seconds(from)?),
        _ => Order::Most(read_upto(from, LARGEST)?.max(1), read_upto(from, LARGEST)?.max(1)),
    })
}

fn say(out: &mut impl Write, told: &Told) -> io::Result<()> {
    match told {
        Told::Ready(length) => write(out, 0).and_then(|()| write(out, thousandths(*length)))?,
        Told::Ended => write(out, 1)?,
        Told::Failed => write(out, 2)?,
        Told::At(at) => write(out, 3).and_then(|()| write(out, thousandths(*at)))?,
        Told::Picture(image) => {
            [4, image.width, image.height].into_iter().try_for_each(|number| write(out, number))?;
            out.write_all(&image.pixels)?;
        }
    }
    out.flush()
}

fn hear(from: &mut impl Read) -> io::Result<Told> {
    Ok(match read_upto(from, 4)? {
        0 => Told::Ready(seconds(from)?),
        1 => Told::Ended,
        2 => Told::Failed,
        3 => Told::At(seconds(from)?),
        _ => {
            let (width, height) = (read_upto(from, LARGEST)?, read_upto(from, LARGEST)?);
            let mut pixels = vec![0; width as usize * height as usize * 4];
            from.read_exact(&mut pixels)?;
            Told::Picture(Image { width, height, pixels, whole: (width, height) })
        }
    })
}

fn begin(path: &Path, silent: bool) -> Option<Player> {
    // For whoever starts the helper by hand.
    Player::open(path, silent).inspect_err(|error| eprintln!("{error}")).ok()
}

/// The helper's whole life.
pub fn help() -> io::Result<()> {
    let (tx, orders) = channel();
    std::thread::Builder::new().name("files-play-hear".into()).spawn(move || {
        let mut from = io::stdin().lock();
        while let Ok(order) = ordered(&mut from) {
            if tx.send(order).is_err() {
                return;
            }
        }
    })?;
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut silent = std::env::var_os(SILENT).is_some();
    let mut player: Option<Player> = None;
    // The file, and where to begin in it, in case that it has to be opened once more.
    let (mut open, mut from) = (PathBuf::new(), 0.0);
    let (mut most, mut plays, mut last) = ((LARGEST, LARGEST), false, Instant::now());
    loop {
        match orders.recv_timeout(if plays { OFTEN } else { SELDOM }) {
            Ok(Order::Open(path)) => {
                // Opening it would download it.
                let here = std::fs::symlink_metadata(exact(&path))
                    .is_ok_and(|about| about.file_attributes() & ONLINE_ONLY == 0);
                player = here.then(|| begin(&path, silent)).flatten();
                if player.is_none() {
                    say(&mut out, &Told::Failed)?;
                }
                open = path;
            }
            Ok(Order::Most(w, h)) => most = (w, h),
            Ok(order) => {
                if let Order::To(to) = order {
                    from = to;
                }
                let Some(player) = &player else { continue };
                // What cannot be done now is said by the engine itself.
                let _ = match order {
                    Order::Play => player.play(),
                    Order::Pause => player.pause(),
                    Order::To(to) => player.go_to(to),
                    _ => Ok(()),
                };
                plays = if matches!(order, Order::To(_)) { plays } else { order == Order::Play };
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        }
        let Some(now) = &mut player else { continue };
        let mut deaf = false;
        while let Some(heard) = now.heard() {
            if heard == Heard::Failed {
                // For whoever starts it by hand.
                eprintln!("{}", now.problem());
                deaf = !silent && now.is_deaf();
                if deaf {
                    break;
                }
            }
            say(
                &mut out,
                &match heard {
                    Heard::Ready => Told::Ready(now.length().unwrap_or(0.0)),
                    Heard::Ended => Told::Ended,
                    Heard::Failed => Told::Failed,
                },
            )?;
        }
        if deaf {
            // Without speakers a film can still be seen.
            silent = true;
            player = begin(&open, silent);
            if let Some(player) = &player {
                let _ = player.go_to(from);
                let _ = if plays { player.play() } else { Ok(()) };
            }
            continue;
        }
        if let Ok(Some(image)) = now.picture(most) {
            say(&mut out, &Told::Picture(image))?;
        }
        if last.elapsed() >= TELL {
            last = Instant::now();
            say(&mut out, &Told::At(now.at()))?;
        }
    }
}

/// One file while it is played.
struct Show {
    helper: Helper<Told>,
    wish: Wish,
    film: Film,
    begun: Instant,
}

impl Show {
    fn begin(wish: Wish) -> io::Result<Self> {
        let file = if archive::has(&wish.path) { archive::take_out(&wish.path, ARCHIVED)? } else { wish.path.clone() };
        let mut helper = Helper::of_role(ROLE, hear)?;
        let mut orders = Vec::new();
        order(&mut orders, &Order::Most(wish.most.0, wish.most.1))?;
        order(&mut orders, &Order::Open(file))?;
        if wish.to.1 > 0.0 {
            order(&mut orders, &Order::To(wish.to.1))?;
        }
        if wish.plays {
            order(&mut orders, &Order::Play)?;
        }
        helper.ask(&orders)?;
        let film = opening(&wish);
        Ok(Self { helper, wish, film, begun: Instant::now() })
    }

    /// The same file in another way.
    fn follow(&mut self, wish: Wish) -> io::Result<()> {
        let mut orders = Vec::new();
        if wish.most != self.wish.most {
            order(&mut orders, &Order::Most(wish.most.0, wish.most.1))?;
        }
        if wish.to.0 != self.wish.to.0 {
            order(&mut orders, &Order::To(wish.to.1))?;
        }
        if wish.plays != self.wish.plays {
            order(&mut orders, if wish.plays { &Order::Play } else { &Order::Pause })?;
            if wish.plays && self.film.stage == Stage::Ended {
                self.film.stage = Stage::Ready;
            }
        }
        self.wish = wish;
        self.helper.ask(&orders)
    }

    /// Takes what the helper says within `patience`. Whether that is something new.
    fn hear(&mut self, patience: Duration) -> bool {
        let film = &mut self.film;
        match self.helper.wait(patience) {
            Ok(Some(Told::Ready(length))) => (film.stage, film.length) = (Stage::Ready, length),
            Ok(Some(Told::Ended)) => (film.stage, film.at) = (Stage::Ended, film.length),
            Ok(Some(Told::At(at))) if film.stage != Stage::Ended && at != film.at => film.at = at,
            Ok(Some(Told::Picture(Image { width, height, pixels, .. }))) => {
                let side = width.max(height);
                let picture = Picture::new(side, squared(pixels, width, height, side), None);
                film.picture = Some((picture, (width, height)));
            }
            Ok(None) if film.stage == Stage::Opening && self.begun.elapsed() > PATIENCE => film.stage = Stage::Failed,
            Ok(Some(Told::At(_)) | None) => return false,
            Ok(Some(Told::Failed)) | Err(_) => film.stage = Stage::Failed,
        }
        true
    }
}

fn opening(wish: &Wish) -> Film {
    let (path, modified) = (wish.path.clone(), wish.modified);
    Film { path, modified, stage: Stage::Opening, picture: None, at: wish.to.1, length: 0.0 }
}

/// Plays what is wished for until the window is gone; None for nothing any more. `tell` says that there is something at `newest`.
pub(crate) fn run(wishes: &Receiver<Option<Wish>>, newest: &Newest, tell: &dyn Fn()) {
    let mut show: Option<Show> = None;
    loop {
        let next = match &show {
            // While nothing is played, nothing is done.
            None => wishes.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(_) => wishes.try_recv().map_err(|error| match error {
                std::sync::mpsc::TryRecvError::Empty => RecvTimeoutError::Timeout,
                std::sync::mpsc::TryRecvError::Disconnected => RecvTimeoutError::Disconnected,
            }),
        };
        let put = |film: Film| {
            let waits = newest.lock().unwrap_or_else(PoisonError::into_inner).replace(film).is_some();
            if !waits {
                tell();
            }
        };
        match next {
            Ok(None) => {
                show = None;
                *newest.lock().unwrap_or_else(PoisonError::into_inner) = None;
            }
            Ok(Some(wish)) => {
                let same = |show: &&mut Show| {
                    (&show.wish.path, show.wish.modified) == (&wish.path, wish.modified)
                        && show.film.stage != Stage::Failed
                };
                let done = match show.as_mut().filter(same) {
                    Some(show) => show.follow(wish.clone()),
                    // It failed, and the user has not asked for another try.
                    None if !wish.plays => Ok(()),
                    None => {
                        // The last one is silent before the next one begins.
                        show = None;
                        Show::begin(wish.clone()).map(|new| show = Some(new))
                    }
                };
                if done.is_err() {
                    show = None;
                    put(Film { stage: Stage::Failed, ..opening(&wish) });
                }
            }
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if let Some(now) = &mut show
            && now.hear(if now.wish.plays { OFTEN } else { SELDOM })
        {
            put(now.film.clone());
            if now.film.stage == Stage::Failed {
                show = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_and_answers_arrive_as_they_were_given() {
        for wanted in
            [Order::Open(r"C:\zażółć 🍡.mp4".into()), Order::Play, Order::Pause, Order::To(61.25), Order::Most(1280, 7)]
        {
            let mut bytes = Vec::new();
            order(&mut bytes, &wanted).unwrap();
            assert_eq!(ordered(&mut &bytes[..]).unwrap(), wanted);
            assert!(ordered(&mut &bytes[..bytes.len() - 1]).is_err());
        }
        let image = Image { width: 2, height: 1, pixels: vec![5; 8], whole: (2, 1) };
        for told in [Told::Ready(20.5), Told::Ended, Told::Failed, Told::At(0.0), Told::Picture(image)] {
            let mut bytes = Vec::new();
            say(&mut bytes, &told).unwrap();
            assert_eq!(hear(&mut &bytes[..]).unwrap(), told);
            assert!(hear(&mut &bytes[..bytes.len() - 1]).is_err());
        }
        let huge = [4u32, 100_000, 100_000].map(u32::to_le_bytes).concat();
        assert!(hear(&mut &huge[..]).is_err(), "nobody makes room for that");
    }
}
