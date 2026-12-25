# 0016: Into the bin through a helper, back from it by ourselves

Follows [0015](0015-changing-files.md), whose rules for undo and for one job after another hold here too.

## Decision

- **Into the bin: `IFileOperation`, in a helper process** (`mochi-files.exe bin-helper`, one for each job, asked over its standard input and
  output as for icons). Other programs can have a say in what the shell does with files, and their code never runs in the window's process.
- **Back from it: our own rename**, the one from 0015: the same file by its number, never over another, any name. Then the bin's note about
  it (`$I…`) goes, and the file takes the permissions of its folder again. This runs no code of others.
- **For good: `std::fs`**, letter for letter. Links go, never what they point to.

## Nothing is deleted for good without a yes

- Where there is no bin, `IFileOperation` would delete for good and, without its own windows, say nothing. So the helper looks before each file (`PreDeleteItem`) whether
  it would go into the bin, and stops if not. The file stays, and the window asks.
- The shell cannot put paths of 260 or more, or names with a dot or space at the end, into the bin. For the latter it could even take
  another file. They never reach it: the window asks.
- The question has the keyboard on "Keep". Escape, Enter, Space, a click elsewhere, or going elsewhere all keep the files.
- Delete takes what is chosen, not what is only under the cursor. After a deletion nothing is chosen, so a key held down does not go on
  with the next file.

## Weighed

| | For | Against |
| --- | --- | --- |
| `IFileOperation` in the window's process | 60 ms quicker | others' code beside unsaved state |
| The shell's own way out of the bin ("undelete") | keeps up with changes in Windows | found by a word in the user's language; may replace; needs the helper |
| Moving into `$Recycle.Bin` ourselves | no helper | its format is not documented, and a mistake loses files |

Taking files back out does rely on the bin's two files, `$R…` and `$I…`. If that changes, the undo still brings the file back, and only a line
in the bin is left over.

## Limits

- **Undo lasts as long as the window.** Later the bin itself is the way back.
- If the helper hangs it is ended after 60 s and 0.1 s for each file. Files it took by then are in the bin, but cannot be undone from here.
- Deleting for good cannot be stopped yet, and says no more than "Deleting…". Both come with the jobs. Closing the window ends it where it is.
- 1,000 files take 3.8 s into the bin, nearly all of it Windows', and 0.9 s back.

## Checked

Automatically, in folders under `%TEMP%`: the names of docs/files.md, there and back or refused; permissions of a file's own, inherited ones and
cut-off ones; read-only; trees deeper than 260; junctions, with their targets; files in use, gone, replaced; a watched folder; a helper that
hangs or ends early. By a trial on `\\localhost\C$`: no bin, nothing deleted without a yes.

In the window, with posted messages: 71 to 96 ms from the key to gone, and a folder that the other pane was showing.

Not tried: USB sticks, a real server, a bin that is full or switched off, files of other users, OneDrive, a screen reader.
