# 0018: Taken names are asked about first, and what is replaced can come back

Follows [0017](0017-copying.md), which left out what to do where a name is taken.

## Decision

- **All questions come before anything is changed.** Nobody comes back after an hour to a copy that has waited since the second file. Escape
  calls all of it off, and then nothing has happened.
- **Keep both, Replace, Skip**, in this order, for this one or all others. The keyboard is on "Keep both", which loses nothing. Both files are
  there side by side, with date and size, and which is newer and larger.
- **Replacing puts the old one into the Recycle Bin**, and Ctrl+Z brings it back. The new one is whole and beside it by then
  (`notes.txt.copying`, also when it is only moved): a copy that fails costs nobody their place.
- **The answer is about the file that was shown.** When there is another by that name later, it stays, and the window says so.
- A copy beside its original gets another name without a question.

## Without a bin

Whether Windows has one is only known when it is tried (0016). Then the window asks once more: "Replace for good". This is the one question
that can come in the middle. After a yes the old one steps aside under another name, the new one takes its place, and only then does the old one
go. Such a step cannot bring it back when it is undone.

## Folders

Replacing a folder puts all of the old one into the bin, and the question says so. Merging is an answer of its own: [0044](0044-merging-folders.md). It
also changed two things here: "the same for all others" is said of folders or of files, not of both at once, and files are replaced up to 100 at a time.

A folder cannot be replaced by something that is in it: that would take it along.

## Pausing and stopping

- One place in the footer: a line for how far it is, the speed of the last second or so, "Pause" and "Stop" with their keys. Only for copies that
  take longer than 0.3 s; all else is over sooner than one could press.
- A paused job waits without using the processor (`services/src/flow.rs`). It keeps the files it has open.
- **Stopping takes away what is half there and keeps what is whole.** What was copied until then can be undone as always.
- The job waits for the answer to a question for as long as it takes. Closing the window is no answer: nothing more is done.

## Limits

- One job after another, whatever drives they are on. A second copy waits for the first, also while that is paused or asks.
- Moving into the bin and deleting for good cannot be stopped.
- How long it will still take is not said.
- Two files chosen in different folders with the same name: the second gets a number, or stays when it is moved. Nobody is asked, since the name
  was free at first.

## Checked

Automatically, in folders under `%TEMP%`: copying and moving, on one drive and as if on two; replacing files and folders, undone and done again
twice; an answer for each and one for all; giving up at the second question; no bin, with each answer; the old file changed while the question was
open; a new one that cannot be read; a folder and what is in it; pausing, going on, stopping, closing.

In the window, with posted messages: the same questions with the real bin and on `\\localhost\C$`, 8 GB paused, gone on with and stopped, and
closed while it asked.

Not tried: a screen reader, a real server, a stick.
