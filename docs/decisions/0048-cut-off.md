# 0048: What a job that was cut off has left is put into place at the next start

Follows [0044](0044-merging-folders.md), after which a crash or the power could leave files called `notes.txt.copying` that nobody gave their name.

## Decision

- **Each job writes down what it is about to put beside its place, before it does so,** in a file of its own in `%LOCALAPPDATA%\MochiFiles\unfinished`. When the job ends, however it does, the file goes.
- **The file is open for nobody else while the job goes on.** So one that can be opened is of a job that was cut off, whichever window it was in.
- **At the next start the footer says how many files are not in place, with "Put into place" beside it** (Ctrl+R). Ctrl+K has it too, for later. Nothing happens by itself.
- **What was moved on its drive is the only one there is.** It only ever gets a name: its own, or the next free one when something else has that by now.
- **A copy may be half of one, but its original is still there.** It goes into the Recycle Bin and is made again, by the same code as any copy. Without an original it stays, and that is said.
- **What was to be deleted for good stays,** under another name, where the user had said yes to that but it had not happened. One file too many is better than one too few.
- **It can be undone:** what was moved goes back to where it came from, and not beside its place.

## Known

- What the job had not begun with is still where it was, and has to be moved again. The footer says so.
- Windows is told to write the notes to the drive five times a second at most, since each time takes milliseconds. When the power goes, those of the last moment may be missing: then such a file keeps its name, as before.
- Notes about a drive that is not there are kept for 30 days.
- With the administrator's account of somebody else the notes are in that account, where nobody looks.

## Tried

Moves and merges whose process was killed at 100 moments each, between two folders as if on two drives and, for merges, on one: 264 of 300 times files were left waiting. Each time all of them were known, and had their place after "Put into place"; no file was lost,
and nothing was half (`services/src/change/torn.rs`).

Not tried: the power going, a server, a stick, Narrator.
