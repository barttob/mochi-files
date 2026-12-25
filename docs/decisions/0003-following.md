# 0003: The thread that read a folder follows it, and changes go into the list in place

## Decision

- **One thread for each folder shown**: it starts the watch, reads, then waits for changes until the next read is asked for. The watch
  comes first, so nothing between the two is missed. Its answers carry the number of the read, so those of a folder left behind
  are dropped like late reads. Ending it is a signal that nobody waits for: a server may be holding the thread up.
- **Changes carry the new sizes and dates** (`ReadDirectoryChangesExW`), so no file is asked about again. Where the file system or
  server cannot do that, or too much changed at once, the folder is read again.
- **The interface thread puts them in.** `changes::apply` first works out what a batch comes to for each name, then goes through the list
  once, however many changes there are. A second list on the other thread would have doubled the memory.
- **What is chosen is kept on the entries** (`Entry::chosen`) and not as a set of names beside them: it goes where the entry goes, and
  choosing 100,000 copies no names. When the whole folder is read again it is carried over by name.
- **Nothing is chosen in place of a file that is gone.** The cursor goes to what took its place, with a ring and no tint. Otherwise a
  program deleting a file at the wrong moment would change what the user's next key applies to. For the same reason the second
  click of two opens a file only if the first was on it.
- **A frame can begin anywhere in the list**, and takes in rows by height alone, since they are as wide as the list. When files can be
  dragged (phase 4), beginning on a name will have to drag the file instead.

## Limits

- The folders above the one shown cannot be renamed by other programs while it is shown. That is how Windows treats an open
  folder; only a watch further up would avoid it, and that one would hear of everything below.
- When another program renames the folder shown itself, the window learns of it when it next comes to the front.
- When sorted by date or size, a file that keeps growing moves through the list.
- A frame dragged past the rows in sight scrolls by whole rows (ROADMAP, phase 1, number 6).

## Checked

On Windows build 26300, a screen at 100%, release build, with messages posted to the window, in a folder under `%TEMP%`: a frame
dragged, also past the bottom; a chosen file renamed, one deleted and a new one made by another program; a folder whose name is not
valid Unicode opened and left again; the folder deleted while shown.

With another program renaming 1,000 files a second and Down pressed about every 10 ms, how long the window took to answer:

| Folder | Median | 99 of 100 | Longest |
| --- | --- | --- | --- |
| 42 entries | 0.2 ms | 5.0 ms | 15.4 ms |
| 100,000 files | 0.4 ms | 6.1 ms | 10.0 ms |

The longest include waiting for more than one event. Putting 500 renames into 100,000 entries alone takes 4 to 5 ms.

Not tried: a USB stick being ejected, folders on servers, file systems other than NTFS, Ctrl and Shift with a real keyboard and mouse
(they have tests), other scales.

## Turned down

- **`mochi_windows::filewatch`**: `docs/files.md` says why.
- **Reading the folder again after every change.** Simple, but a busy folder of 100,000 files would be read all the time.
