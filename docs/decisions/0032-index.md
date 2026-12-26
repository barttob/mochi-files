# 0032: An index of the names on the drives, which catches up from the drives' own journals

## Decision

- **`[find] index = true` keeps the names of all files on the drives in the PC, so that a search takes milliseconds.** It is off at first: it takes room, and a list of all names is a file about the
  user. Off means no process and no file: switching it off deletes them.
- **A helper keeps it and ends with the window** (`mochi-files.exe index-helper`, `services/src/index.rs`). Nothing runs in the background, starts with Windows or holds up an update.
- **What changed while it was away is in the journal NTFS keeps anyway.** Users without an administrator's rights may read it. It then names no files, but the folder of each change, and those folders
  are read again. So there is nothing to miss, and no drive is held open, which would keep it from being ejected.
- **A drive without a journal has no index,** and is searched as in [0031](0031-finding.md), like servers, FAT drives, and any drive while its index is still being made. Starting a journal would take an
  administrator.
- **It finds the same as reading the drive does**: hidden files only when they are shown, no links followed, folders counted that cannot be looked into.

## How

- `core/src/index.rs` has the tree of names, 24 bytes and the name for each. Folders are known by the number the drive gives them, so one that moves takes all that is in it along. The files are
  checked with a sum, and one that is damaged or of another journal is made anew.
- It is made with threads that step back for everything else. Before each answer it catches up, and every 5 minutes. The file is written when more than 2,000 folders were read again.
- Only the window's own search asks it. The shell's Pop could, once it is worth a pipe of its own.

## Tried

A drive with 1.28 million files: made in 10 to 16 s, 68 MB on the disk, read from there in 30 ms. A search takes 12 to 16 ms, before 3.8 s, and found the same files, for a rare word and one with
24,000. Two drives with 2.2 million: ready 1.5 s after the window, 124 MB for the helper, no processor time in 20 idle seconds. Files changed while no window was open, a folder renamed, the helper killed, a damaged file, switching it off.

Not tried: a hard disk, ejecting a drive, ReFS, a PC that ran for weeks without it.

## Known

- The helper's memory is not in the budget of the window: about 55 MB for each million files.
- Dates before 1970 are shown as 1970 in what it finds.
- Windows writes the size of a file that is being written into its folder only now and then, so it may be old in what is found, as without the index.
