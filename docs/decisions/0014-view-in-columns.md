# 0014: In columns, the folder in use is the state itself, and its neighbours hand their rows over

## Decision

- **The column with the keyboard is the `State`**, as with tabs ([0007](0007-tabs.md)) and two folders ([0009](0009-two-folders.md)). At its left
  are the folders that hold it, each with the way to it chosen; at its right the folder under the cursor. They are kept in it as states of
  their own (`near`, `next`), so reading, scrolling, following and drawing them needed nothing new.
- **Going to a neighbour takes its rows over**, and the folder left becomes a neighbour with its own. What was read is there at once; it is
  read again behind that, since it is followed as another folder from then on.
- **A folder that is not known yet begins empty**, unlike in the other views: rows of the last one would be in the wrong column.
- **Columns move only when they must**: when there would be none for the next folder, or going out would leave none for what holds this one. A
  click on another column therefore does not move what is under the pointer, except on a folder in the last one.
- **The folder under the cursor is read once the cursor has rested for 60 ms.** Holding an arrow key down reads none of those it passes.
- **Every column has a thread and a watch of its own** while it is in sight, so a server that hangs holds up its own column only.
- **This view belongs to the tab, not to the folder.** Views by folder ([0010](0010-views.md)) would end it at the first step. It stays until
  another is chosen, goes along to new tabs, and is kept with the tab. A second folder side by side begins as that folder is usually shown.
- **As many columns as fit, each at least 220 DIPs**: three in a window of the first size. The last is kept free for the next folder.

## Limits

- Programs have their own icons only in the column in use.
- The headings are those of the whole list: they sort the column in use, and a date or a size is not shown.
- Another column scrolls with the wheel; its bar can be dragged once the column is in use.
- A narrow window, or half of one of the first size, has room for one column, which then has names only.
- No preview of a file at the right yet (ROADMAP, phase 5).

## Checked

On the PC, with posted messages as in [0003](0003-following.md): going in and out by keys, a click in another column, files made in two columns
at once, a restart, a whole screen with seven columns, beside a second folder.

| From a key to the next frame, half of the times and at worst | |
| --- | --- |
| Moving in a folder with 100,000 files | 1.6 and 2.2 ms, by pages 1.6 and 3.6 ms |
| The same on a whole screen of 3440 × 1440 | 3.8 and 7.0 ms, by pages 3.8 and 8.2 ms |
| Into and out of it | 2.0 ms at worst |

With it as one of three columns 45 MB; no threads are left behind.

Not tried: a server that hangs, a real mouse, other scales, a screen reader.
