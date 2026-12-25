# 0010: A grid is rows with several entries in each; what differs from the usual view is remembered

## Decision

- **One geometry for both views.** `State::across` says how many entries a line holds: one in rows, as many as fit in the grid. Scrolling,
  frames, keys and following changes count in lines, so nothing is written twice.
- **What is at the top stays there** when the view or the width changes, and the cursor stays in sight.
- **The grid keeps the headings of the columns**: they sort, as in rows.
- **Each folder has a view and an order of its own.** Any other folder has the usual ones, rows by name; until now an order went along to the
  next folder. Only what differs from the usual is stored, for the 500 folders changed last, in `views.txt` beside the tabs and written like
  them ([0007](0007-tabs.md)). `[view] remember = false` deletes it.
- **Rows of the folder just left stay rows** until the first of the new one are there, whatever its view, so nothing jumps.
- **Names are broken into two lines by adding up the widths of letters**, each measured once. Measuring every name for every frame took 17 ms
  in a large window.
- **Icons in the grid are 48 DIPs**, from the same helper ([0005](0005-icons.md)). What is kept of them is limited in bytes, not in number.

## Also put right

With two folders side by side, the icons still looked for in one were given up as soon as the other asked for its own. The helper's thread
now knows which pane asks.

## Limits

- No pictures of what is in a file yet: thumbnails are ROADMAP, phase 5.
- One size of tiles.
- The same folder in both panes can look different in each until one of them is opened anew.
- Only the first window stores views; others use them ([0008](0008-one-window.md)).

## Checked

On the PC and in the way of [0003](0003-following.md): `C:\Windows` and 300 programs in the grid, alone and side by side, a restart, forgetting.
From a key to the next frame, half of the times and at worst, on a PC that was busy with other things:

| | Rows | Grid |
| --- | --- | --- |
| 100,000 files, a window of the first size | 2.1 and 5.5 ms | 2.3 and 4.4 ms |
| The same on a whole screen of 1440 × 2560 | 4.8 and 9.2 ms | 7.4 and 12.2 ms |

The grid on a whole screen is at the edge of the 8 ms in the budget, and at times beyond it. What is left is Windows drawing some 600 texts.

Not tried: other scales, a real pointer and keyboard, a screen reader.
