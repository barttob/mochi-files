# 0004: Rows on a surface of their own, moved by a thread that is there only while they move

## Decision

- **The rows have a second surface** the size of the list, over the window's. `DrawOp` has no way to cut anything off, but a surface
  ends where it ends, so a row can be half in sight. The offers under a typed path lie over both and are drawn on both.
- **A surface is painted only when its drawing changed.** Both lists of `DrawOp`s are made each time and compared with the last ones;
  scrolling therefore paints rows and nothing else.
- **`State::scroll` is in DIPs and an `f64`**: a million rows are 32 million DIPs, more than an `f32` can tell apart. Rows are put on
  whole pixels when drawn, or their text would tremble.
- **The wheel glides, everything else is there at once.** Keys and the scroll bar would feel late, and touchpads send a glide of their
  own.
- **`frames.rs` gives the beat**: a thread that waits for each frame Windows shows and wakes the window, started when something moves and
  ended when it stands still. A window timer comes every 15.6 ms at best, which is uneven on every screen.
- **A press beside the thumb goes a page that way**, as everywhere in Windows.
- **A folder opened for the first time comes in parts**, each sorted, and each a list of its own that replaces the last. How large they
  may be is in `docs/files.md`. Lists no longer shown are freed on another thread.

## Limits

- `render` leaves out rows that would be cut off, since a picture has one surface.
- A new scale takes a new rows' surface; the old one stays in the layer, empty, until the window closes.
- Memory while a folder is read holds a part beside the list being made.

## Checked

As in [0003](0003-following.md), on the same PC, with messages posted to the window: the wheel, a touchpad's small steps, the thumb
dragged, a press below it, a frame dragged past the bottom, a path typed with `%temp%` and completed, one that leads nowhere.

| | 100,000 files | 1,000,000 files |
| --- | --- | --- |
| First part read | 57 ms | 96 to 123 ms |
| All read and sorted | 156 to 185 ms | 1.7 to 1.8 s |
| The same without parts | 131 ms | 1.6 s |
| Longest wait for the window while gliding | 5.2 ms | 3.8 ms |
| Longest wait after an arrow key | 6.7 ms | 2.4 ms |
| Memory | 30.7 MB | 170 MB |

The arrow keys were made quicker after the 100,000 files were measured, and measured again only with the million.

Not tried: a real wheel or touchpad, other scales, screens faster or slower than this one, frames counted on the screen.

## Turned down

- **Moving the surface instead of painting.** Windows could then run the glide by itself, but the surface would have to hold rows far
  beyond those in sight, and `mochi-windows` offers no way to move one.
- **A way to cut off in `DrawOp`.** Better, and a change in the shell's repository; the rest here would stay as it is.
