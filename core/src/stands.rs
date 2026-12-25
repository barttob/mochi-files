//! Where the window stands on each set of screens, and that as text for the file that remembers it.

use mochi_core::geometry::Rect;

/// Sets of screens remembered. The one used longest ago is forgotten first.
const MOST: usize = 20;
/// How much of the window's title strip can always be reached, pixels.
const REACH: i32 = 100;

/// A screen, pixels: all of it, and without taskbars.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub rect: Rect,
    pub work: Rect,
    pub dpi: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand {
    /// Pixels; when the window is maximised, where it goes once it no longer is.
    pub rect: Rect,
    pub maximised: bool,
}

/// What tells one set of screens from another: their places, sizes and scales. Their names change from day to day.
pub fn name(screens: &[Screen]) -> String {
    let one = |Screen { rect: r, dpi, .. }: &Screen| format!("{},{},{},{}@{dpi}", r.x, r.y, r.width, r.height);
    let mut names: Vec<String> = screens.iter().map(one).collect();
    names.sort_unstable();
    names.join(" ")
}

/// `rect`, moved no further than it takes to reach its title strip on the screen that has most of it. Taskbars may have
/// come since it was there.
pub fn within_reach(rect: Rect, screens: &[Screen]) -> Rect {
    let shared = |work: &Rect| {
        let wide = rect.right().min(work.right()) - rect.x.max(work.x);
        let high = rect.bottom().min(work.bottom()) - rect.y.max(work.y);
        i64::from(wide.max(0)) * i64::from(high.max(0))
    };
    let Some(work) = screens.iter().map(|screen| screen.work).rev().max_by_key(shared) else { return rect };
    let near = |at: i32, least: i32, most: i32| at.min(most).max(least);
    Rect {
        x: near(rect.x, work.x + REACH - rect.width, work.right() - REACH),
        y: near(rect.y, work.y, work.bottom() - REACH),
        ..rect
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stands {
    /// By the `name` of the screens; the last is the one used last.
    list: Vec<(String, Stand)>,
}

const FIRST: &str = "mochi-files window 1";

impl Stands {
    pub fn on(&self, screens: &str) -> Option<Stand> {
        self.list.iter().find(|(known, _)| known == screens).map(|(_, stand)| *stand)
    }

    pub fn set(&mut self, screens: &str, stand: Stand) {
        self.list.retain(|(known, _)| known != screens);
        if self.list.len() == MOST {
            self.list.remove(0);
        }
        self.list.push((screens.into(), stand));
    }

    /// A line for each set of screens: where the window is, whether it is maximised and the screens, with tab
    /// characters between.
    pub fn write(&self) -> String {
        let mut out = format!("{FIRST}\n");
        for (screens, Stand { rect: r, maximised }) in &self.list {
            let how = if *maximised { "maximised" } else { "normal" };
            out.push_str(&format!("{} {} {} {}\t{how}\t{screens}\n", r.x, r.y, r.width, r.height));
        }
        out
    }

    /// What `write` wrote; None when it is something else.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(FIRST) {
            return None;
        }
        let mut out = Self::default();
        for line in lines.filter(|line| !line.is_empty()) {
            let [place, how, screens] = line.split('\t').collect::<Vec<_>>().try_into().ok()?;
            let numbers = place.split(' ').map(|n| n.parse::<i16>().ok().map(i32::from)).collect::<Option<Vec<_>>>()?;
            let [x, y, width, height] = numbers.try_into().ok()?;
            if width <= 0 || height <= 0 || !matches!(how, "maximised" | "normal") {
                return None;
            }
            out.set(screens, Stand { rect: Rect::new(x, y, width, height), maximised: how == "maximised" });
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Screen = Screen { rect: Rect::new(0, 0, 3440, 1440), work: Rect::new(0, 36, 3440, 1404), dpi: 96 };
    const LEFT: Screen =
        Screen { rect: Rect::new(-1440, -634, 1440, 2560), work: Rect::new(-1440, -634, 1440, 2560), dpi: 144 };

    #[test]
    fn each_set_of_screens_has_a_place_of_its_own() {
        assert_eq!(name(&[MAIN, LEFT]), name(&[LEFT, MAIN]), "whichever is told first");
        let (both, one) = (name(&[MAIN, LEFT]), name(&[MAIN]));
        assert_ne!(one, name(&[Screen { dpi: 120, ..MAIN }]));
        let mut stands = Stands::default();
        let far = Stand { rect: Rect::new(-1300, -500, 900, 600), maximised: true };
        let near = Stand { rect: Rect::new(10, 40, 1000, 700), maximised: false };
        stands.set(&both, near);
        stands.set(&one, near);
        stands.set(&both, far);
        assert_eq!(Stands::read(&stands.write()), Some(stands.clone()));
        assert_eq!((stands.on(&both), stands.on(&one), stands.on("")), (Some(far), Some(near), None));
        for i in 0..MOST - 1 {
            stands.set(&i.to_string(), near);
        }
        assert_eq!((stands.on(&one), stands.on(&both)), (None, Some(far)), "the one used longest ago went");
    }

    #[test]
    fn other_texts_are_no_places() {
        let text = |line: &str| Stands::read(&format!("{FIRST}\n{line}"));
        assert!(text("1 2 3 4\tnormal\tx").is_some());
        for wrong in ["1 2 3\tnormal\tx", "1 2 0 4\tnormal\tx", "1 2 3 99999\tnormal\tx", "1 2 3 4\tbig\tx", "1 2 3 4"]
        {
            assert!(text(wrong).is_none(), "{wrong}");
        }
        assert!(Stands::read("hello").is_none());
    }

    #[test]
    fn the_title_strip_can_be_reached_wherever_the_window_was() {
        let screens = [MAIN, LEFT];
        let same = |rect| assert_eq!(within_reach(rect, &screens), rect);
        same(Rect::new(150, 166, 900, 600));
        same(Rect::new(-1290, -504, 900, 600));
        same(Rect::new(3000, 900, 900, 600));
        same(Rect::new(-8, 36, 1736, 1412));
        for (rect, x, y) in [
            (Rect::new(150, 0, 900, 600), 150, 36),
            (Rect::new(150, 1439, 900, 600), 150, 1340),
            (Rect::new(3439, 500, 900, 600), 3340, 500),
            (Rect::new(9000, 9000, 900, 600), 3340, 1340),
            (Rect::new(-2330, 0, 900, 600), -2240, 0),
        ] {
            assert_eq!(within_reach(rect, &screens), Rect { x, y, ..rect }, "{rect:?}");
        }
        assert_eq!(within_reach(LEFT.rect, &[]), LEFT.rect);
    }
}
