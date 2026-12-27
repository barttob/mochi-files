# 0009: Of two folders side by side, the one in use is the state itself

## Decision

- **As with tabs ([0007](0007-tabs.md))**: the folder in use is the `State`, and the other one, whole, is in it (`window/src/logic/panes.rs`). Going
  to the other swaps the two. Keys, typing and choosing know of one folder, as before.
- **The pair belongs to its tab**, comes along when the tab is turned to, and comes back after a restart. In the file of tabs the second
  folder is a line of its own after the tab's, beginning with `left` or `right`; files without such lines are read as before.
- **What is in the other folder is a `Target::There`** around the target it would be. A press goes there first and then does what it always
  does, so one click is enough. The wheel scrolls what is under the pointer and leaves the other in use.
- **Both are followed.** `Desk` has two panes, each with its own reads, so that a server which hangs on one side holds up that side only.
- **Folders are counted in one of them at a time**, as there is one counter.
- **The one in use is clear by colour**: the line under its columns and what is chosen have the accent; the path of the other is muted.
- **Ctrl+Shift+S** or the button at the end of the path opens and closes the second. It begins with the same folder. F6 goes to the other,
  and Tab goes round: left, right, places.
- **Shift+F5 copies what is chosen to the other folder, Shift+F6 moves it,** as F5 and F6 do elsewhere, which have had other meanings here. It is the job that
  pasting asks for, so it asks and is undone in the same way. Not while the other is hidden in a narrow window: nobody would see where files went.
- **For screen readers** each folder is a group, named by its side; what is in it stays the same whichever is in use.

## Limits

- Each has half of the width. Windows narrower than about 770 DIPs show only the one in use; F6 still changes it.
- Closing one forgets where it had been.
- A folder open in both is read and kept twice.

## Checked

On the PC and in the way of [0003](0003-following.md): opened with the button, a folder opened on the right, both followed while files were
made in them, the wheel over the one not in use, F6, a restart, closing the left one. With 100,000 files on each side: 48 MB in all (31 MB with one),
at most 2.1 ms for a key, and 4,200 files renamed in 4 s without a longer wait.

Not tried: Ctrl+Shift+S on a real keyboard, a screen reader, other scales.

## Turned down

- **Two states side by side in the window, and which one is in use as a number.** Every key and every caller would have to say which.
- **More than two.** Tabs are for that.
