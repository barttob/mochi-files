# 0011: The columns are the same in every folder, and the name has what they leave

## Decision

- **One set of columns for all folders**, unlike the view and the order ([0010](0010-views.md)). Whoever makes a column wider wants it so
  everywhere. Columns by what is in a folder are ROADMAP, phase 7.
- **The name is always there, is first and has the room that is left.** The others are kept at the right, so an edge that is dragged stays
  under the pointer and nothing to its right moves.
- **A column grows only into the name**, which keeps 160 DIPs. What there is no room for in a narrow window or beside another folder is
  left out, Kind first and Size last, and is back once there is room. The panel says so.
- **A heading sorts when the button is let go**, since pressing it may be the start of a drag.
- **Where a dragged heading goes is worked out from where all were at first**, not from where they are by now. Otherwise two columns of
  different widths would change places back and forth, and going back to where the drag began would not undo it.
- **A panel under the headings says which are shown**, and is where the keyboard does all that the mouse does: Space, arrows for the width,
  Ctrl with arrows for the order. It is this program's first menu; a real context menu is phase 4.
- **They are kept as a line in `views.txt`**, only when they are not the usual ones, so `[view] remember = false` covers them too.

## Limits

- Three columns to choose from: Modified, Kind and Size. More need more to be read of each file.
- A double click on an edge gives the first width, not that of the longest text, which would mean measuring the whole folder.
- A version from before this one takes a `views.txt` with that line for unreadable and puts it aside.

## Checked

On the PC, with posted messages as in [0003](0003-following.md): both kinds of drag, the panel, sorting, a restart, forgetting, an edge in the
folder not in use. From a move of the pointer to the next frame while dragging: 4.7 ms at worst, 4.2 ms on a whole screen of 1440 × 2560.

Not tried: a real mouse, and so the shape of the pointer over an edge; other scales; a screen reader.
