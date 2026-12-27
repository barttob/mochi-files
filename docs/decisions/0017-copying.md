# 0017: Copies are made by ourselves, whole or not at all

Follows [0015](0015-changing-files.md). That one, docs/files.md and the ROADMAP meant to begin with `IFileOperation`, and to write an engine of
our own later. Trying it changed that.

## Why not the shell

A folder copied with `IFileOperation`, on NTFS, Windows 11. It said "done" for all of it:

| In the folder | What came out |
| --- | --- |
| a folder deeper than 260 characters | nothing: it is missing |
| `dot.` beside `dot` | `dot` a second time, under another name. `dot.` is missing |
| a junction | an empty folder |

And it may run other programs' code, so it would need the helper. A move to another drive that trusts such a copy deletes the only good one.

## Decision

- **`CopyFileExW` for each file** (`files_windows::copy`), with paths letter for letter. It brings the content, streams, attributes and the date of
  change, and never replaces. Links are made anew, never followed. Folders keep their dates and marks.
- It runs no code of others, so it is in the window's process, on the thread for all changes. No helper.
- **Under a waiting name first**: `notes.txt.copying`, beside its place. What is there is compared with the original, and then it gets its name. So
  nothing half copied ever has the name of the whole, also after a crash. What fails or is stopped is taken away again.
- **All or nothing for each thing chosen.** One file in a folder that cannot be read: that folder is not copied, and the window says which file.
- **Moving on the same drive is a rename**, the one from 0015: at once, whatever is in it. The file takes the permissions of its new folder; those
  of its own stay.
- **Moving to another drive** is a copy, written through to the drive, compared byte count by byte count; then a look whether the original is
  still as it was; and only then does that go. Whatever is in doubt stays, and the window says so.

## Many small files

Files below 1 MB, from 16 in one folder on, are copied by 8 threads, when both drives say that they do not spin (`files_windows::spin`). Those that say nothing,
as servers and many sticks, get one after another. Folders, links and larger files come first, one by one. One thread hands the files out, so a pause or a stop lets
at most 8 of them go on to their end, and everything above holds as it did.

| 5,000 files of 200 to 9,000 bytes | One by one | 8 threads |
| --- | --- | --- |
| copied to another drive | 1.05 s | 0.71 s |
| moved to another drive, each written through to it | 4.5 s | 2.3 s |
| copied on the same drive | 1.8 s | 1.6 s |

Tried with 1,000 stops and 100 killed processes, on one drive and again between two: every file whole at one end or the other.

## Names that are taken

The user is asked: [0018](0018-taken-names.md). A free name is the next with a number, `notes (2).txt`.

## Undo

- Copies go into the bin, not away for good: something may have been done with them since. Where there is no bin, the window asks.
- What was moved goes back the same way, if its old name is free.

## The clipboard

- Plain `CF_HDROP` with `Preferred DropEffect`, as Explorer has it (`files_windows::clip`). `mochi_windows::dragdrop` takes paths as text, which not
  all are, and does not say whether files were cut.
- Read and written on a thread of its own, in order: the program that has the files may take long to answer.
- After files that were cut are moved, the clipboard is emptied, if they are still on it. Nobody can paste files that are gone.
- Files cut here are faint until then. That is known from the clipboard's number, without a listener.

## Closing the window

While a job takes long, closing says so and stays. Closing again stops the copy, which is taken away.

## Limits

- Not brought along: permissions of a file's own to another place (as in Explorer), that a file is sparse, streams of folders. FAT and exFAT
  keep no streams, and Windows does not say so.
- Symbolic links can only be made by administrators and developers. Then what holds them is not copied, and the window says why.
- Files from programs that have no path (attachments, inside an archive) cannot be pasted.
- Undo knows nothing of what came about by a crash.

## Checked

Automatically, in folders under `%TEMP%`: a tree with the names of docs/files.md, also deeper than 260, with streams, marks, dates, links to
elsewhere and into itself, there with and without its dates; stopped at each moment there is to stop, more than 40; files that are open, gone,
changed meanwhile, or cannot be deleted; taken names, also of 255 characters; permissions; undo and redo, on the same drive and as if on another.

In the window, with posted messages: from and to Explorer's side with the shell's own paste and data object; 4 GB to `\\localhost\C$`, stopped by
closing. 5,000 files of 4 KB: 1.55 s, `robocopy` with one thread 1.77 s.

Not tried: real other drives and sticks, a full one, OneDrive, a server that goes away, Explorer's own window, a screen reader.
