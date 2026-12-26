# 0024: Files are dragged with OLE, and what letting go does is always said

Follows [0012](0012-favourites.md) for what begins a drag and [0017](0017-copying.md) for what copies and moves.

## Decision

- **By its icon or name a file or folder is dragged, beside it a frame begins.** All that is chosen goes along, from the folder not in use
  too. Pressing on one of several that are chosen leaves them so; a click means that one only once the button is up.
- **Every drag of files is one of Windows'** (`files_windows::drag`), also within the window. So one drag can go to another folder here, to a tab,
  or to another program, and there is one set of rules.
- **Copy or move:** within a drive they move, elsewhere they are copied, as in Explorer. Ctrl copies and Shift moves. Whether it is the same drive is
  told by the names alone, since asking takes time; a move that turns out to cross drives copies first in any case.
- **It is said beside the pointer, by word:** "Move 2 items to Photos". What they would go into has a ring. Nothing is offered where it would change
  nothing, or put a folder into itself.
- **What is dropped is a job like any other:** taken names are asked about, and it can be undone, also when the files came from Explorer.
- **A folder, a tab, a part of the path or a place opens under files that rest on it** for 0.8 s. Near the top and bottom of a list it scrolls.
- **A folder is kept in the sidebar when it is let go of between two favourites or below all places.** On a place it goes into that.

## Never losing a file

- **The other program never hears "moved" from here.** It would delete its files, while ours are still being copied. Whoever moves them itself says
  "nothing": that is how Windows has it.
- **When another program says "moved" to us, nothing is deleted here** either. Nobody knows here whether it has them whole. Explorer moves them itself.
- **Files whose names Windows would tidy** ("a.txt.") can be dragged within the window only. Others would get another file.

## How

- `mochi_windows::dragdrop` does not say where the pointer is, always copies, and takes paths as text. It is shared, so this is beside it.
- A drag lasts as long as the button is held, in a loop of Windows' own on the window's thread. Mochi's windows hear nothing while they are busy, so
  the drag begins in a small window without a picture (`Source`). The window goes on painting, reading and copying meanwhile.
- The files are looked at on a thread of their own before that. A server that hangs then only means that nothing is dragged.
- The window takes files after its first frame, so that starting does not wait for it.

## Tried

With a real pointer, moved by a script: into a folder, onto a tab, two files from the folder not in use, Ctrl, Escape, resting on a folder, a place in the
sidebar, scrolling, to Explorer and from it, undoing each; "odd.txt." beside "odd.txt".

Not tried: a hand, a touchpad, a pen, other programs than Explorer, two screens, a window that runs as administrator (Windows lets nothing be dropped there).

## Known

- Only files are taken. Text, pictures and what mail programs and some browsers have only as data are refused.
- Programs that unpack files just for the drag and delete them right after may do so before they are copied. Then it says which are gone.
- What is over the window when another program is the source has our words but not its picture.

## Instead of

- **Our own dragging within the window and Windows' beyond its edge.** Two sets of rules, and a jump in the middle of one drag.
- **Always asking whether to copy or move**, as with the right button in Explorer. It may come for that button.
