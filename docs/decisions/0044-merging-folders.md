# 0044: Folders are merged file by file

Follows [0018](0018-taken-names.md), which left this out until it was missed.

## Decision

- **"Merge" is an answer of its own** beside "Keep both", "Replace" and "Skip", where both are folders and neither is a link. The keyboard stays on "Keep both".
- **Everything in the folder is copied or moved for itself**, folders that both have in the same way. So each file is whole at one end or the other, as always, and there is no second engine.
- **All questions still come before anything is changed**: first about folders, then about each file that both have, with the folder it is in. Escape at the last one, and nothing has happened.
- **"The same for all others" is said of folders, or of files.** Whoever wants all files replaced does not mean that whole folders go into the bin.
- **All of it is one step to undo.**
- **The folder that is left empty goes into the bin**, not away for good. Something may come into it at the last moment, which is in the bin with it then; and it comes back with its marks, dates and permissions. Without a
  bin Windows takes it away only while it is empty, and it is made anew when that is undone.
- **What is skipped or did not go stays, with the folders it is in.**
- **`desktop.ini` and `thumbs.db`** that Windows has hidden are not asked about: the folder that is there keeps its own. Everything else is, also what no list shows.

## Files are replaced together

The bin takes 100 ms to begin, for one file or for many. Up to 100 files wait beside their places (`notes.txt.copying`), whole, until those that they replace are in the bin together. If the PC loses its power just then, some have
that name: nothing is lost, and they get the right one at the next start ([0048](0048-cut-off.md)).

| Merging 1,000 small files in 10 folders, on one SSD | Copied | Moved |
| --- | --- | --- |
| none of them there already | 1.6 s | 1.1 s |
| each replaces one, 100 together | 10 to 12 s | 11 s, once 25 s |
| each replaces one, one by one | 22 s | 38 s |

Measured without the helper process that puts files into the bin in the window; one by one it would have to start for each file as well.

## Known

- Copies of many small files in a folder that is merged are made one after another, not by 8 threads ([0017](0017-copying.md)). Folders that only one side has are copied whole, as quickly as ever.
- Two files that are the same are asked about like any others.
- Undoing puts each copy into the bin for itself.
- When something did not go, "Try again" asks about the folder again if what is left goes to several folders.

## Checked

Automatically, in folders under `%TEMP%`, on one drive and as if on two: copied and moved, undone and done again twice; skipped, kept both, given up at each question; stopped at each moment there is to stop; without a bin; a file that
comes in the meantime; a file open elsewhere, and tried again; a file where the other has a folder; a junction; a folder that goes into the one it is in; out of an archive; files that Windows hides.

The process killed at 100 moments all through a merge, on one drive and as if on two, and at 50 between two real ones (`services/src/change/torn.rs`): every file was whole at one end, in the bin, or beside its place. After four of five there were files called
`.copying`, since all that are replaced wait for the bin together.

Not tried: a server, a stick, OneDrive, Narrator.
