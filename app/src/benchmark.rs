//! `mochi-files benchmark`: measures what README.md and AGENTS.md say about speed and memory, with the program's own code, so that
//! anybody can check it. docs/benchmarks.md says what each line means.

use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use files_core::changes::Change;
use files_core::entry::Entry;
use files_services::benchmark::{self, Files};
use files_window::logic::State;
use files_window::view::{self, Frame, Letters};
use files_windows::memory;
use mochi_glaze::Scheme;
use mochi_ui::edit::Modifiers;
use mochi_ui::{DrawOp, RectF};
use mochi_windows::composition::Compositor;
use mochi_windows::paint::{Painter, Surface};

use crate::args::Benchmark;

/// The budgets of AGENTS.md: for a folder of so many files, for one event, for the start, and for memory.
const MANY: usize = 100_000;
const READ: Duration = Duration::from_millis(250);
const EVENT: Duration = Duration::from_millis(8);
const START: Duration = Duration::from_millis(200);
const MEMORY: f64 = 40.0;
const MEMORY_FOR_MANY: f64 = 30.0;

/// A window of the size that a new one has, and pictures of it at 100%.
const SIZE: (f32, f32) = (1080.0, 700.0);
const ROUNDS: usize = 5;
const STARTS: usize = 10;
/// Frames that are drawn before the first one that counts.
const WARM: usize = 10;
/// How long a window is left alone before its memory is measured.
const SETTLES: Duration = Duration::from_secs(4);

const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
const PAGE_DOWN: u16 = 0x22;
const A: u16 = 0x41;

/// What was measured several times.
struct Times(Vec<Duration>);

impl Times {
    fn of(count: usize, mut one: impl FnMut(usize) -> Result<Duration, String>) -> Result<Self, String> {
        let mut times = (0..count).map(&mut one).collect::<Result<Vec<_>, _>>()?;
        times.sort();
        Ok(Self(times))
    }

    /// So many of 100 took this long or less.
    fn at(&self, percent: usize) -> Duration {
        self.0[(self.0.len() * percent).div_ceil(100).max(1) - 1]
    }
}

fn ms(time: Duration) -> String {
    let ms = time.as_secs_f64() * 1000.0;
    if ms < 10.0 { format!("{ms:.2} ms") } else { format!("{ms:.0} ms") }
}

/// The table, as it is printed.
#[derive(Default)]
struct Table {
    over: usize,
}

impl Table {
    fn line(&mut self, what: &str, [middle, high, worst]: [String; 3], budget: Option<(String, bool)>) {
        let (budget, kept) = match budget {
            Some((budget, true)) => (budget, "yes"),
            Some((budget, false)) => {
                self.over += 1;
                (budget, "NO")
            }
            None => (String::new(), ""),
        };
        println!("| {what} | {middle} | {high} | {worst} | {budget} | {kept} |");
    }

    /// The budget holds for the middle one of them, or, when `nearly_all`, for 95 of 100.
    fn times(&mut self, what: &str, times: &Times, budget: Option<Duration>, nearly_all: bool) {
        let held = times.at(if nearly_all { 95 } else { 50 });
        let budget = budget.map(|budget| (ms(budget), held <= budget));
        self.line(what, [times.at(50), times.at(95), times.at(100)].map(ms), budget);
    }

    fn memory(&mut self, what: &str, bytes: usize, budget: f64) {
        let mb = bytes as f64 / f64::from(1 << 20);
        self.line(
            what,
            [format!("{mb:.1} MB"), String::new(), String::new()],
            Some((format!("{budget:.0} MB"), mb <= budget)),
        );
    }
}

pub fn run(options: &Benchmark) -> Result<(), String> {
    let said = |error: std::io::Error| error.to_string();
    let count = options.files;
    let cores = std::thread::available_parallelism().map_or(0, usize::from);
    println!("Mochi Files {} on {cores} logical processors, {count} files", env!("CARGO_PKG_VERSION"));
    println!("Makes a folder of its own in {} and deletes it at the end.", std::env::temp_dir().display());
    if options.windows {
        println!("Opens windows by itself and closes them again. Leave the PC alone meanwhile: about half a minute.");
    }
    if cfg!(debug_assertions) {
        println!("This is not a release build: every time below is several times too long.");
    }
    let start = Instant::now();
    let files = Files::make(count).map_err(said)?;
    println!("\n{count} empty files made in {:.1} s\n", start.elapsed().as_secs_f64());
    println!("| What | Middle | 95 of 100 | Worst | Budget | Kept |\n| --- | --- | --- | --- | --- | --- |");
    let mut table = Table::default();

    let budget = (count == MANY).then_some(READ);
    let mut first = Vec::new();
    let mut entries = Vec::new();
    let all = Times::of(ROUNDS, |_| {
        let read = benchmark::read(&files.folder)?;
        first.push(read.first);
        entries = read.entries;
        Ok(read.all)
    })?;
    first.sort();
    table.times("Read a folder: something to show", &Times(first), None, false);
    table.times("Read a folder: everything, in order", &all, budget, false);
    let bare = Times::of(ROUNDS, |_| benchmark::list(&files.folder).map_err(said))?;
    table.times("The same by Windows alone, in no order", &bare, None, false);
    let found = Times::of(ROUNDS, |_| Ok(benchmark::find(&files.folder, "kyoto 12")?.0))?;
    table.times("Find names in it, without an index", &found, None, false);

    events(&mut table, &files.folder, entries)?;
    if options.windows {
        windows(&mut table, &files, count)?;
    }
    drop(files);
    match table.over {
        0 => Ok(()),
        over => Err(format!("{over} over budget")),
    }
}

/// The window without a window: its state, what draws that, and the painter, on surfaces that nobody sees.
struct Stage {
    state: State,
    theme: mochi_glaze::Theme,
    letters: Rc<Letters>,
    whole: Surface,
    rows: Surface,
    painter: Painter,
    _compositor: Compositor,
}

impl Stage {
    fn new(folder: &Path) -> mochi_windows::Result<Self> {
        let compositor = Compositor::for_current_thread()?;
        let painter = Painter::new(&compositor)?;
        let strip = view::strip(SIZE.0, SIZE.1);
        let whole = painter.surface(SIZE.0 as u32, SIZE.1 as u32)?;
        let rows = painter.surface(SIZE.0 as u32, strip.h as u32)?;
        let mut state = State::new(folder.into());
        state.fit(strip.h);
        state.widen(view::list_width(&state, SIZE));
        let theme = mochi_look::sample(Scheme::Dark);
        Ok(Self { state, theme, letters: Rc::default(), whole, rows, painter, _compositor: compositor })
    }

    /// Draws all of it, even what the window would leave as it is.
    fn draw(&self) -> mochi_windows::Result<()> {
        let (width, height) = SIZE;
        let frame = Frame {
            width,
            height,
            scale: 1.0,
            maximised: false,
            active: true,
            hover: None,
            caption: None,
            date: files_windows::dates::words,
            letters: self.letters.clone(),
        };
        let look = view::look(&self.state, &frame, &self.theme, self.painter.measurer());
        let RectF { y, .. } = view::strip(width, height);
        let whole: Vec<DrawOp> = look.ops.into_iter().chain(look.over).collect();
        self.painter.draw(&self.whole, &whole, 1.0)?;
        let rows: Vec<DrawOp> = look.rows.into_iter().map(|op| op.offset(0.0, -y)).collect();
        self.painter.draw(&self.rows, &rows, 1.0)
    }

    /// How long the interface thread is busy with one event and the frame after it.
    fn event(&mut self, event: impl FnOnce(&mut State)) -> Result<Duration, String> {
        let start = Instant::now();
        event(&mut self.state);
        self.draw().map_err(|error| error.to_string())?;
        Ok(start.elapsed())
    }
}

fn events(table: &mut Table, folder: &Path, entries: Vec<Entry>) -> Result<(), String> {
    let mut stage = Stage::new(folder).map_err(|error| error.to_string())?;
    let mut old = Vec::new();
    let mut show = |stage: &mut Stage| {
        let entries = entries.clone();
        // The window frees the one before on another thread, so that does not count.
        drop(std::mem::take(&mut old));
        stage.event(|state| old = state.listed(Ok(entries)))
    };
    // Fonts are looked for and the graphics card gets ready only once, which is a part of the start.
    for _ in 0..WARM {
        show(&mut stage)?;
    }
    let shown = Times::of(60, |_| show(&mut stage))?;
    drop(old);
    table.times("An event: show the list that was read", &shown, Some(EVENT), true);
    let paged = Times::of(200, |_| stage.event(|state| drop(state.key(PAGE_DOWN, NONE))))?;
    table.times("An event: a page further", &paged, Some(EVENT), true);
    let scrolled = Times::of(200, |_| stage.event(|state| state.scroll_by(96.0, false)))?;
    table.times("An event: scroll", &scrolled, Some(EVENT), true);
    let start = Instant::now();
    let typed = Times::of(100, |i| {
        // Later than the letter before, so that each begins a new name.
        let now = start + Duration::from_secs(10 * i as u64);
        let letter = ['i', 'h', 'r', 'z', 'n'][i % 5];
        stage.event(|state| drop(state.type_char(letter, now)))
    })?;
    table.times("An event: find a name by its first letter", &typed, Some(EVENT), true);
    let chosen = Times::of(60, |i| {
        stage.event(|state| if i % 2 == 0 { drop(state.key(A, CTRL)) } else { drop(state.key(PAGE_DOWN, NONE)) })
    })?;
    table.times("An event: choose everything, or one again", &chosen, Some(EVENT), true);
    let changed = Times::of(60, |i| {
        let change = |n: usize| Change::Is(Entry::new(format!("new {i} {n}.txt").into(), false, 1, 0, false));
        let changes = (0..100).map(change).collect();
        stage.event(|state| state.changed(changes))
    })?;
    table.times("An event: 100 new files in it", &changed, Some(EVENT), true);
    Ok(())
}

/// A window of this program, which ends with this.
struct Window(Child);

impl Drop for Window {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Window {
    /// Opens one, and gives how long it took from the process being made to its first frame.
    fn open(folder: &Path, config: &Path) -> Result<(Self, Duration), String> {
        let said = |error: std::io::Error| error.to_string();
        let mut command = Command::new(std::env::current_exe().map_err(said)?);
        // Without anybody's tabs and settings, and gone by itself if this program is.
        command.arg(folder).arg("--config").arg(config).args(["--alone", "--exit-after-ms", "60000"]);
        let mut window = Self(command.stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(said)?);
        let mut line = String::new();
        let out = window.0.stdout.take().ok_or("a window says nothing")?;
        BufReader::new(out).read_line(&mut line).map_err(said)?;
        let ms = line.trim().rsplit('=').next().and_then(|ms| ms.parse().ok());
        Ok((window, Duration::from_millis(ms.ok_or("a window did not start")?)))
    }
}

fn windows(table: &mut Table, files: &Files, count: usize) -> Result<(), String> {
    let ordinary = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    let ordinary = Path::new(&ordinary);
    let starts = Times::of(STARTS, |_| Window::open(ordinary, &files.config).map(|(_, took)| took))?;
    table.times("Start, to the first frame", &starts, Some(START), false);
    let memory = |folder: &Path| -> Result<usize, String> {
        let (window, _) = Window::open(folder, &files.config)?;
        std::thread::sleep(SETTLES);
        memory::private_working_set(window.0.id()).map_err(|error| error.message())
    };
    table.memory("Memory, an ordinary folder", memory(ordinary)?, MEMORY);
    let budget = MEMORY + MEMORY_FOR_MANY * count as f64 / MANY as f64;
    table.memory(&format!("Memory, {count} files"), memory(&files.folder)?, budget);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_middle_and_the_worst_are_what_they_say() {
        let times = Times::of(20, |i| Ok(Duration::from_millis(20 - i as u64))).unwrap();
        assert_eq!([50, 95, 100].map(|percent| times.at(percent).as_millis()), [10, 19, 20]);
        assert_eq!(Times(vec![Duration::ZERO]).at(100), Duration::ZERO);
        let mut table = Table::default();
        table.times("x", &times, Some(Duration::from_millis(12)), false);
        assert_eq!(table.over, 0);
        table.times("x", &times, Some(Duration::from_millis(12)), true);
        assert_eq!(table.over, 1);
    }
}
