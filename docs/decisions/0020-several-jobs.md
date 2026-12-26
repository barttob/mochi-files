# 0020: Jobs go on beside each other, unless they are about the same files

## Decision

- **Each job has a thread of its own**, from when it is asked for until it is over, and a number. A `Board`
  (`services/src/change/board.rs`) says when it may start. With nothing to do there is no thread.
- **A job waits for all before it that are about the same files**: one of its paths is, or holds, or is in one of theirs, where
  they go included. So copying a folder and deleting it right after still copies it first, and a folder cannot be renamed
  away from under its copy.
- **Quick jobs go one after another, at the front.** Renaming, making and deleting are, and so are copies of less than 16 MB,
  where each file counts as 32 KB more. A copy knows how much it is once it has looked at everything; then a large one leaves
  the front.
- **Large ones on the same drive take turns**, whether they read or write there. On other drives they go on together.
- **One that is paused holds nobody up.** When it goes on it does so at once, beside whoever took its place: the user has said so.
- **What waited looks again** before it copies, since files may have come and gone meanwhile.
- **Undo is about what was asked for last**, not what happened to be over last. While that is still being copied, undoing it
  waits. A rename made beside a long copy is undone at once. The list of what was done is in the order of the numbers.
- **Files that change their numbers** are looked up in that list only. A job that already took a step out of it finds "another
  file" and leaves it: safe, and rare.

## In the window

- The footer tells of one job, and how many more there are. With one, it can be paused and stopped there. With several,
  "Show all" (Ctrl+J) has a list of them, and Ctrl+P and Ctrl+. open it rather than guess which is meant.
- **The keyboard is on a job, not on a line.** When that job ends, the keyboard is on none, and the list stays until it is closed.
  Otherwise a Delete pressed at that moment would stop another job, or delete a file. The first version did that.
- What several jobs ask about taken names comes one question after another.

## Tried

Automatically: who waits for whom, turns on drives, pausing, stopping before the beginning, undo while something is copied,
closing. In the window, with posted messages, 6 and 4 GB on C: and D:: renaming beside a copy (3 ms), undoing that, renaming what is
copied (it waits), pausing the first (the second goes on), stopping, closing with two at it (0.2 s, both originals whole).

Not tried: a spinning disk, a stick, a server that hangs while others go on.

## Known

- "Drive" is the volume. Two on one spinning disk are taken for two drives.
- Looking at a very large folder before copying it happens at the front: some seconds for 100,000 files (reckoned,
  not measured), in which quick jobs wait.
- Names in other letters than a to z count as others when only their size differs. Then two jobs may go on together, and the checks
  of [0017](0017-copying.md) are what is left.

## Instead of

- **A thread for each drive.** Moving between two needs both, and quick jobs none.
- **Always one after another**, as it was. One paused copy held up deleting, renaming and undoing.
