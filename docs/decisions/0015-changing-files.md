# 0015: One job after another, never over a file, and undone only what is still the same

This is for all of phase 3. What is built so far: a new folder, a new file, another name, undo and redo for these.

## Which operations, and how

| Operation | How | Undone by |
| --- | --- | --- |
| New folder, new file | `create_dir` and `create_new`, with the first free name | taking it away, if nothing is in it |
| Another name | `SetFileInformationByHandle` with `FileRenameInfo`, not replacing | the old name |
| Delete to the Recycle Bin ([0016](0016-deleting.md)) | `IFileOperation` in a helper process | bringing it back from there |
| Copy, move ([0017](0017-copying.md)) | an engine of its own; on the same drive a move is the rename above | the copy goes into the bin; moving back |
| Delete for good (0016) | `std::fs`, after a question | nothing: the question says so |

- **`std::fs::rename` is never used on the user's files: it replaces without a word.** Windows refuses here itself when the name is taken, so
  nothing can come between looking and doing.
- **Everything goes through one handle**: opened without following links, asked which file it is, then changed. What was looked at is what is
  changed. A link gets another name, never what it points to.
- **Paths are passed on letter for letter** (`change::exact`, the `\\?\` form), so files with a dot or space at the end, with a device's name or
  a path over 260 can be dealt with. Names the user types are checked first (`files_core::names`), and such ones are not made.

## In which process, on which thread

- In the window's own process, on threads of their own ([0020](0020-several-jobs.md)). These jobs run no other program's code. What goes
  through `IFileOperation` may, so a helper process does that.
- **One list has what was done, by all of them.** An undo pressed right after a rename waits for it, and cannot catch the step before.

## What happens on a crash

- Each of these jobs is one step for Windows: it is done or it is not. Nothing is left half.
- Closing the window waits up to two seconds for jobs already asked for.
- For copying: to a name beside the target, then renamed. The original goes only once its copy is whole.

## Undo

- The last 100 steps, for as long as the window is open. Nothing about it is stored.
- **Before undoing, the file must still be the one it was** (volume and number, not the name). A new file with something in it by now, a new
  folder that is not empty, or another file with the name: it stays, and the window says why.
- A step that cannot be undone for a reason that passes (the file is open, the old name is taken) stays in the list. One that never can is
  dropped, so that it does not block those before it.
- A file made again by redo is a new one to Windows. The steps after it learn its number.

## In the window

- The list changes when the job is done, not before: what is shown is so. The watch tells the same a moment later, which changes nothing.
- A name that is refused comes back into its field, to be changed a little.
- **A folder can be renamed although this program shows one inside it.** Windows refuses that while something below is watched
  (docs/files.md), so the job asks the window to let go, tries again for up to a second, and the folders are read again. All tabs, both panes,
  Back and Forward, favourites and remembered views go along with the new name.

## Limits

- Several files get their names one at a time; many at once is phase 4.
- A server that hangs holds up the jobs after it too.
- Another program, or a second window of this one, that shows a folder below keeps it from being renamed.
- Undo belongs to one window.

## Checked

Automatically, in folders under `%TEMP%`: all names of docs/files.md, in a path over 260 too, there and back; clashes with files and folders, by
another case too; a junction; a file in use; a file changed or replaced since; a watched folder. In the window, with posted messages: 13 to 23 ms
from Enter to the new name of a folder that is open elsewhere.

Not tried: FAT and exFAT, where files are numbered by their place and undo may refuse; servers; folders of other users; a screen reader.
