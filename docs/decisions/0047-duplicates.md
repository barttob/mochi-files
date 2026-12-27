# 0047: Duplicates are found with `is:duplicate`, in the list like all that is found

Follows [0031](0031-finding.md) and [0045](0045-words-in-files.md).

## Decision

- **A word of the search, and an action that writes it:** "Find duplicates here and below" in Ctrl+K. `type:photo`, `size:>10MB` and the rest narrow it down. What is found are ordinary files in the
  list, so that looking into them, deleting and undoing are what they are everywhere, and there is no second place that deletes.
- **The same means the same contents,** whatever the names and dates. Files of one size are read from their beginning, and whole where that is the same too; then their SHA-256 decides.
- **Files that are the same stay together** whatever the list is sorted by, with a line between them and the next. The largest come first.
- **"Choose all but one of each"** keeps the one in the fewest folders, then the one with the shortest name: `a.jpg` and not `a (2).jpg`. It only chooses. What goes is seen before Delete is pressed.
- **The last one of a file never goes without a question,** also into the Recycle Bin.
- **Before copies are deleted, all of their group are looked at again.** If one that is to stay is gone or was written to since, nothing is deleted, and it says which.

## Left out

- Empty files, which are all the same, and files that are only online, which would have to be downloaded. How many of those is said.
- Two names of one file (hard links): without one of them there is no more room.
- Archives and the Recycle Bin, and folders that are the same as a whole.

## Turned down

- **A window of its own, as for sizes** ([0038](0038-sizes.md)). It could not have deleted anything, and choosing there to delete here is one step too many.
- **Deleting all copies with one click.** Programs need the same file in several places; only the user knows which.

## Tried

This project with all that was built of it: 2,531 files in 0.9 s, 6 s the first time. Mochi Shell's: 6,238 in 1.2 s, 12 s the first time; a script of its own that reads every file of the same size whole found as many.

## Known

- Another letter in the field begins from nothing.
- What other programs change meanwhile is not followed; F5 compares again.

Not tried: a hard disk, a server, a real cloud drive, Narrator, 150 and 200%.
