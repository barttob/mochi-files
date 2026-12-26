//! Sizes as areas: rectangles as near to squares as they get, and folders with what is in them inside.

use files_core::weights::{Tree, What};
use mochi_ui::RectF;

/// Smaller ones, in DIPs squared, are left out.
const LEAST: f32 = 16.0;
/// A folder from this size on shows what is in it, below a line of this height with its name.
const OPEN: (f32, f32) = (56.0, 44.0);
pub(super) const HEAD: f32 = 18.0;
const EDGE: f32 = 3.0;
const DEEPEST: u8 = 8;

/// A rectangle for each of `sizes`, the largest first, that together fill `rect` as far as they make up `all`. Ends at the
/// first that would be too small to see.
pub(super) fn squares(sizes: impl Iterator<Item = u64>, all: u64, rect: RectF) -> Vec<RectF> {
    let scale = f64::from(rect.w) * f64::from(rect.h) / all.max(1) as f64;
    let areas: Vec<f32> = sizes.map(|size| (size as f64 * scale) as f32).take_while(|area| *area >= LEAST).collect();
    let (mut out, mut free, mut from) = (Vec::with_capacity(areas.len()), rect, 0);
    while from < areas.len() {
        let side = free.w.min(free.h);
        if side <= 0.0 {
            break;
        }
        // As many in one row as make its first and last nearer to squares.
        let worst = |sum: f32, last: f32| {
            let deep = sum / side;
            let ratio = |area: f32| (deep * deep / area).max(area / (deep * deep));
            ratio(areas[from]).max(ratio(last))
        };
        let (mut to, mut sum) = (from + 1, areas[from]);
        while to < areas.len() && worst(sum + areas[to], areas[to]) <= worst(sum, areas[to - 1]) {
            sum += areas[to];
            to += 1;
        }
        let deep = sum / side;
        let mut along = 0.0;
        for area in &areas[from..to] {
            let long = area / deep;
            out.push(if free.w >= free.h {
                RectF::new(free.x, free.y + along, deep, long)
            } else {
                RectF::new(free.x + along, free.y, long, deep)
            });
            along += long;
        }
        free = if free.w >= free.h {
            RectF::new(free.x + deep, free.y, (free.w - deep).max(0.0), free.h)
        } else {
            RectF::new(free.x, free.y + deep, free.w, (free.h - deep).max(0.0))
        };
        from = to;
    }
    out
}

/// Something in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Block {
    /// The folder it is in.
    pub folder: u32,
    pub what: What,
    pub rect: RectF,
    /// What is in it is shown inside, below its name, and comes after it.
    pub open: bool,
}

/// The picture of what is in `folder`.
pub(super) fn blocks(tree: &Tree, folder: u32, rect: RectF) -> Vec<Block> {
    let mut out = Vec::new();
    fill(tree, folder, rect, 0, &mut out);
    out
}

fn fill(tree: &Tree, folder: u32, rect: RectF, deep: u8, out: &mut Vec<Block>) {
    let items = tree.items(folder);
    let rects = squares(items.iter().map(|(_, bytes)| *bytes), tree.bytes(folder), rect);
    for ((what, _), rect) in items.into_iter().zip(rects) {
        let rect = rect.inset(1.0);
        if rect.w < 2.0 || rect.h < 2.0 {
            continue;
        }
        let below = if let What::Folder(below) = what { Some(below) } else { None };
        let below = below.filter(|_| deep < DEEPEST && rect.w >= OPEN.0 && rect.h >= OPEN.1);
        out.push(Block { folder, what, rect, open: below.is_some() });
        if let Some(below) = below {
            let inner = rect.inset(EDGE);
            let inner = RectF::new(inner.x, rect.y + HEAD, inner.w, rect.bottom() - EDGE - rect.y - HEAD);
            fill(tree, below, inner, deep + 1, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_are_as_large_as_what_they_stand_for_and_do_not_overlap() {
        let rect = RectF::new(10.0, 20.0, 600.0, 400.0);
        let sizes = [6_000u64, 6_000, 4_000, 3_000, 2_000, 2_000, 1_000];
        let squares = squares(sizes.into_iter(), 24_000, rect);
        assert_eq!(squares.len(), sizes.len());
        for (i, (size, at)) in sizes.iter().zip(&squares).enumerate() {
            assert!((at.w * at.h - *size as f32 * 10.0).abs() < 5.0, "{at:?}");
            assert!(at.w / at.h < 3.0 && at.h / at.w < 3.0, "{at:?}");
            assert!(at.x >= 9.9 && at.y >= 19.9 && at.right() <= 610.1 && at.bottom() <= 420.1);
            for other in &squares[i + 1..] {
                let over = (at.right().min(other.right()) - at.x.max(other.x))
                    .min(at.bottom().min(other.bottom()) - at.y.max(other.y));
                assert!(over < 0.1, "{at:?} {other:?}");
            }
        }
    }

    #[test]
    fn what_cannot_be_seen_is_left_out_and_nothing_goes_wrong_without_room() {
        let rect = RectF::new(0.0, 0.0, 100.0, 100.0);
        assert_eq!(squares([1 << 50, 1, 1].into_iter(), (1 << 50) + 2, rect).len(), 1);
        assert!(squares([5, 5].into_iter(), 10, RectF::new(0.0, 0.0, 0.0, 50.0)).is_empty());
        assert!(squares([].into_iter(), 0, rect).is_empty());
    }
}
