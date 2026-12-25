# 0002: One state, drawn whole, and a thread for each read

## Decision

- **`State` is all the window shows; `view::look` draws all of it after every change** onto one composition surface. Only rows
  in sight are drawn, so the cost does not grow with the folder. A test holds it to that with 100,000 entries.
- **Its own drawing instead of `mochi_ui::Node`** for the list: a tree of nodes would lay out every row, and Mochi Tune's window
  kit scrolls by moving everything. Pop, Flip and Spread draw for themselves in the same way. Settings and dialogs, which are
  short, should use nodes and Tune's kit.
- **Each read has a thread of its own and a number.** One worker would be simpler, but a server that is gone holds a call for up to
  a minute, and Windows offers no safe way to call it off. An overtaken read stops at its next look, every 512 entries.
- **The rows of the last folder stay until the next one is read**, and cannot be opened meanwhile. Clearing them first made the window flash
  on every step.
- **A solid panel, not glass.** Text over a screen of bright windows is hard to read; the shell found the same for Spread
  (0025). The wallpaper's light is drawn on it.

## Limits

- Scrolling goes by whole rows.
- Changes are seen when the window comes to the front, on F5, and when something here is done. Why the shell's folder watch does
  not fit is in `docs/files.md`.
- Files show icons by kind from the icon font, not their programs' own.
- Dates use today's offset from UTC, so those from the other half of the year are an hour off where there is daylight saving.

## Checked

On Windows build 26300, a 3440×1440 screen at 100%, release build, with messages posted to the window: finding by typing, Enter
into a folder, Backspace landing on the folder just left, Tab to the places, `files.toml` changed while running (hidden files,
row height), a mistake in it shown with its line. The colours were those the wallpaper gave the shell. First frame after 188 ms.

Not tried: other scales and mixed screens, real input devices, light mode on a real screen, folders on servers.
