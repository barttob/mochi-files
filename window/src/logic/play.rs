//! Playing the film or song that the preview shows. Nothing plays before the user has asked for that, and nothing goes on once
//! another file is shown.

use std::path::PathBuf;

use files_services::Seen;
use files_services::play::{Film, Stage, Wish, is_played};

use super::{State, Target};

/// So far a key goes, seconds.
const STEP: f64 = 5.0;
/// Shorter ones move so fast that they are drawn more often than each second.
const SHORT: f64 = 60.0;

/// What is played in the preview, or waits.
#[derive(Clone, Debug)]
pub struct Play {
    of: (PathBuf, i64),
    /// It is to go on, rather than wait.
    plays: bool,
    /// Where it was last sent to, and how often that was.
    to: (u32, f64),
    /// What came of that so far.
    film: Option<Film>,
    /// The time bar is held, so many seconds from the start.
    held: Option<f64>,
}

impl Play {
    /// Whether it goes on.
    pub fn plays(&self) -> bool {
        self.plays
    }

    /// The picture to be seen, once there is one.
    pub fn film(&self) -> Option<&Film> {
        self.film.as_ref()
    }

    /// How long it is, seconds; 0 while nobody knows.
    pub fn length(&self) -> f64 {
        self.film.as_ref().map_or(0.0, |film| film.length)
    }

    /// Where it is, seconds.
    pub fn at(&self) -> f64 {
        self.held.or(self.film.as_ref().map(|film| film.at)).unwrap_or(0.0)
    }

    /// What of the time can be seen on the window.
    fn shown(&self) -> i64 {
        let parts = if self.length() < SHORT { 10.0 } else { 1.0 };
        (self.at() * parts) as i64
    }

    fn go_to(&mut self, to: f64) {
        let to = to.clamp(0.0, self.length());
        self.to = (self.to.0 + 1, to);
        if let Some(film) = &mut self.film {
            film.at = to;
            if film.stage == Stage::Ended {
                film.stage = Stage::Ready;
            }
        }
    }
}

/// `seconds` as people write them.
pub fn clock(seconds: f64) -> String {
    let all = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (all / 3600, all / 60 % 60, all % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

impl State {
    /// Whether the preview shows a film or song that is on this PC.
    pub fn may_play(&self) -> bool {
        let shown = self.preview.as_ref().filter(|preview| preview.is_there()).and_then(|preview| preview.front());
        shown.is_some_and(|front| {
            let here = !matches!(front.seen, None | Some(Seen::Online));
            here && !front.entry.folder && is_played(front.entry.extension())
        })
    }

    /// What is played or waits there.
    pub fn play(&self) -> Option<&Play> {
        self.preview.as_ref()?.play.as_ref()
    }

    fn play_mut(&mut self) -> Option<&mut Play> {
        self.preview.as_mut()?.play.as_mut()
    }

    /// Plays it, or lets it wait where it is.
    pub(super) fn turn_play(&mut self) {
        if !self.may_play() {
            return;
        }
        let Some(preview) = &mut self.preview else { return };
        match &mut preview.play {
            Some(play) => play.plays = !play.plays,
            play => {
                let Some(of) = preview.of.clone() else { return };
                *play = Some(Play { of, plays: true, to: (0, 0.0), film: None, held: None });
            }
        }
    }

    /// Lets it wait where it is: something else is to be looked at or heard.
    pub fn pause_play(&mut self) {
        if let Some(play) = self.play_mut() {
            play.plays = false;
        }
    }

    /// Goes a step on, or back. False when nothing is played.
    pub(super) fn step_play(&mut self, on: bool) -> bool {
        let Some(play) = self.play_mut().filter(|play| play.length() > 0.0) else { return false };
        play.go_to(play.at() + if on { STEP } else { -STEP });
        true
    }

    /// The left button came down on the time bar, `share` of the way along it, which is held from now on.
    pub fn hold_play(&mut self, target: &Target, share: f64) -> bool {
        if *target != Target::PreviewBar {
            return false;
        }
        self.let_go();
        if let Some(play) = self.play_mut() {
            play.held = Some(share.clamp(0.0, 1.0) * play.length());
        }
        true
    }

    pub fn holds_play(&self) -> bool {
        self.play().is_some_and(|play| play.held.is_some())
    }

    /// The pointer moved along it. Whether that shows.
    pub fn drag_play(&mut self, share: f64) -> bool {
        let Some(play) = self.play_mut().filter(|play| play.held.is_some()) else { return false };
        let to = Some(share.clamp(0.0, 1.0) * play.length());
        std::mem::replace(&mut play.held, to) != to
    }

    pub(super) fn let_play_go(&mut self) {
        if let Some(play) = self.play_mut()
            && let Some(to) = play.held.take()
        {
            play.go_to(to);
        }
    }

    /// What is to be played now, with pictures of no more than `most` pixels.
    pub fn play_wish(&self, most: (u32, u32)) -> Option<Wish> {
        let play = self.play().filter(|_| self.may_play())?;
        let (path, modified) = play.of.clone();
        Some(Wish { path, modified, plays: play.plays, to: play.to, most })
    }

    /// There is something new of what is played. Whether more of the window than the picture is to be drawn for that; None when it
    /// is about another file.
    pub fn film_is(&mut self, film: Film) -> Option<bool> {
        let play = self.play_mut().filter(|play| (&play.of.0, play.of.1) == (&film.path, film.modified))?;
        let seen = |play: &Play| {
            let film = play.film.as_ref();
            let picture = film.and_then(|film| film.picture.as_ref()).map(|(_, size)| *size);
            (play.shown(), film.map(|film| (film.stage, film.length.to_bits())), picture)
        };
        let before = seen(play);
        play.plays &= !matches!(film.stage, Stage::Ended | Stage::Failed);
        play.film = Some(film);
        Some(seen(play) != before)
    }

    /// How far it is, or what is to be known of it, in words.
    pub fn play_words(&self) -> Option<String> {
        if !self.may_play() {
            return None;
        }
        Some(match self.play() {
            None if self.looks_over() => "Ctrl+Space plays it".into(),
            None => String::new(),
            Some(play) => match play.film().map_or(Stage::Opening, |film| film.stage) {
                Stage::Opening => "Opening it…".into(),
                Stage::Failed => "Windows cannot play this".into(),
                _ if play.length() > 0.0 => format!("{} / {}", clock(play.at()), clock(play.length())),
                _ => clock(play.at()),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::{Action, vk};
    use files_core::entry::Entry;
    use mochi_core::events::Picture;
    use mochi_ui::edit::Modifiers;
    use std::time::Instant;

    const NONE: Modifiers = Modifiers { shift: false, ctrl: false, alt: false };
    const CTRL: Modifiers = Modifiers { ctrl: true, ..NONE };
    const SHIFT: Modifiers = Modifiers { shift: true, ..NONE };

    /// With the file at `row` shown over the list.
    fn state(row: usize) -> State {
        let mut s = State::new(r"C:\work".into());
        s.fit(320.0);
        s.widen(850.0);
        let entry = |name: &str| Entry::new(name.into(), false, 0, 1, false);
        s.listed(Ok(["a.mp4", "b.mp3", "c.txt"].map(entry).into()));
        s.press(&Target::Row(row), 1, NONE);
        s.type_char(' ', Instant::now());
        look(&mut s);
        s
    }

    fn look(s: &mut State) {
        if let Some((path, modified)) = s.follow_preview() {
            s.previewed(path, modified, Seen::Nothing);
        }
    }

    fn film(name: &str, stage: Stage, at: f64) -> Film {
        Film { path: format!(r"C:\work\{name}").into(), modified: 1, stage, picture: None, at, length: 100.0 }
    }

    fn wish(s: &State) -> Option<(String, bool, (u32, f64))> {
        let Wish { path, plays, to, .. } = s.play_wish((9, 9))?;
        Some((path.file_name()?.to_string_lossy().into_owned(), plays, to))
    }

    #[test]
    fn nothing_plays_before_it_is_asked_for_nor_after_another_file_is_shown() {
        let mut s = state(0);
        assert_eq!((wish(&s), s.play_words().unwrap().as_str()), (None, "Ctrl+Space plays it"));
        s.key(vk::SPACE, CTRL);
        assert!(s.looks_over() && s.chosen.count == 1, "it chooses nothing meanwhile");
        assert_eq!(wish(&s), Some(("a.mp4".into(), true, (0, 0.0))));
        assert_eq!(s.film_is(film("a.mp4", Stage::Ready, 0.0)), Some(true));
        s.key(vk::SPACE, CTRL);
        assert_eq!(wish(&s), Some(("a.mp4".into(), false, (0, 0.0))));
        s.key(vk::SPACE, CTRL);
        s.key(vk::DOWN, NONE);
        assert_eq!(s.follow_preview().map(|_| wish(&s)), Some(None), "silent before the next one is there");
        s.previewed(r"C:\work\b.mp3".into(), 1, Seen::Nothing);
        assert!(s.may_play() && wish(&s).is_none());
        assert_eq!(s.film_is(film("a.mp4", Stage::Ready, 1.0)), None);
        s.act(Action::Play);
        assert!(wish(&s).unwrap().1);
        s.key(vk::ESCAPE, NONE);
        assert_eq!((wish(&s), s.can(Action::Play)), (None, false));
        let text = state(2);
        assert!(!text.may_play() && text.play_words().is_none());
    }

    #[test]
    fn keys_and_the_bar_go_back_and_forth() {
        let mut s = state(0);
        s.key(vk::SPACE, CTRL);
        s.key(vk::RIGHT, SHIFT);
        assert_eq!(wish(&s).unwrap().2.0, 0, "not before it is known how long it is");
        s.film_is(film("a.mp4", Stage::Ready, 10.0));
        s.key(vk::RIGHT, SHIFT);
        assert_eq!(wish(&s).unwrap().2, (1, 15.0));
        for _ in 0..4 {
            s.key(vk::LEFT, SHIFT);
        }
        assert_eq!(wish(&s).unwrap().2, (5, 0.0));
        assert!(!s.hold_play(&Target::Preview, 0.5) && s.hold_play(&Target::PreviewBar, 0.5) && s.is_held());
        s.film_is(film("a.mp4", Stage::Ready, 11.0));
        assert_eq!((s.play().unwrap().at(), wish(&s).unwrap().2), (50.0, (5, 0.0)), "where the pointer is");
        assert!(s.drag_play(2.0) && !s.drag_play(3.0));
        s.let_go();
        assert_eq!((wish(&s).unwrap().2, s.is_held()), ((6, 100.0), false));
    }

    #[test]
    fn at_its_end_it_stops_and_can_begin_again() {
        let mut s = state(1);
        s.key(vk::SPACE, CTRL);
        s.film_is(film("b.mp3", Stage::Ended, 100.0));
        assert_eq!((wish(&s).unwrap().1, s.play_words().unwrap().as_str()), (false, "1:40 / 1:40"));
        s.key(vk::SPACE, CTRL);
        assert!(wish(&s).unwrap().1);
        s.film_is(film("b.mp3", Stage::Failed, 0.0));
        assert_eq!((wish(&s).unwrap().1, s.play_words().unwrap().as_str()), (false, "Windows cannot play this"));
        s.key(vk::SPACE, CTRL);
        assert!(wish(&s).unwrap().1, "another try");
    }

    #[test]
    fn only_the_picture_is_drawn_when_nothing_else_changed() {
        let mut s = state(0);
        s.key(vk::SPACE, CTRL);
        let new = |at: f64, colour: u8| {
            let picture = Picture::new(1, vec![colour; 4], None);
            Film { picture: Some((picture, (1, 1))), ..film("a.mp4", Stage::Ready, at) }
        };
        assert_eq!(s.film_is(new(1.0, 1)), Some(true));
        assert_eq!(s.film_is(new(1.5, 2)), Some(false));
        assert_eq!(s.film_is(new(2.1, 3)), Some(true), "the clock goes on");
    }

    #[test]
    fn times_are_written_as_people_do() {
        assert_eq!([0.0, 59.9, 61.0, 3600.0, -1.0].map(clock), ["0:00", "0:59", "1:01", "1:00:00", "0:00"]);
    }
}
