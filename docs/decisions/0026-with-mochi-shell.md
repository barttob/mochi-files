# 0026: With Mochi Shell, files go to its Pocket and Box, and its Blob tells of long jobs

Follows [0020](0020-several-jobs.md) for jobs and [0022](0022-actions.md) for actions. The shell's side is in `docs/mochi.md`.

## Decision

- **"Add to Pocket" and "Pin to Box" are actions like any other**, there only while the shell runs. Whether it does is looked for after the first frame and
  whenever the window comes to the front, by asking Windows whether somebody answers on its pipe. Nothing is said to it for that.
- **Pin is for what Box can start:** one program, shortcut or folder, or the folder shown.
- **What came of it is said in the footer**, since nothing else here shows it. What went wrong comes in the shell's own words ("Pocket is off").
- **The Blob peeks when a job of more than 5 seconds is over, or one waits for an answer,** and only when another window is in front. Whoever stopped a job
  is not told. It can be switched off.
- **A copy shows in the Blob while it runs through a file,** which a custom Bit of the shell reads. That is off unless wanted, since it stores the names of
  files and needs lines in the shell's settings, which this program never writes.

## How

- `files_services::mochi` asks, on threads of its own, one line each. A shell that hangs holds up nothing but that.
- A path with a dot or a space at an end of a name, or with letters that are no text, is refused. The pipe carries text and takes spaces off, so the
  shell would get another file.
- Files go one after another, the last first, so that the first is on top in Pocket. The first refusal ends it and says how many are there.
- The file is one line that changes with each hundredth and not with the speed, so a copy writes it 100 times at most. It is emptied when nothing is going on and
  when the window closes. It is written whole beside its place and then gets its name.

## Tried

With the shell running here: that it is found, a peek in its Blob after a copy of 8 GB, the file from the first hundredth to the last, a pause, closing in the middle, switching it
off. With a pipe of the tests' own: what Pocket and Box are told.

Not tried: adding to a real Pocket and Box, since those are the user's; the Bit in a real Blob; a shell that runs as administrator, which refuses other programs.

## Known

- Two windows that copy at the same time write the same file, and the last one is read.
- After a crash the file keeps its last line until a window with the setting starts.

## Instead of

- **A peek every few seconds** in place of the file: they queue up and hide what else the Blob has.
- **Asking the shell something harmless to see whether it is there.** It answers one program at a time, and the look is asked for at the same moment.
