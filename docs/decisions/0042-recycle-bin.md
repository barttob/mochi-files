# 0042: The Recycle Bin is a folder in the sidebar, read and changed without Windows' shell

## Decision

- **It is a place like the others,** after the user's folders: it can be moved and taken out, and Ctrl+K shows it from anywhere. What was deleted on all drives is one list, the last first.
- **Enter puts back what is chosen,** to where it was. A folder that is gone by now is made again. Where a name is taken by now the file comes back under a free one, which is said; nothing is replaced. Ctrl+Z puts it into
  the bin again, and never deletes it.
- **A double click looks into a file and does nothing else.** Whoever clicks twice wants to see it, and a file that vanished from the list by that would be a surprise.
- **Delete is for good there, and always asks.** So does emptying. It deletes what the list showed when it was asked, and nothing that was deleted since. From the sidebar's menu the bin is shown first, so that everybody sees what goes.
- **Nothing else can be done with what is in it:** no renaming, copying, dragging out or opening. The files wait there under names of Windows' own (`$R1A2B3C.txt`), which mean nothing anywhere else.
- **Files dropped on it are deleted,** into the bin, from any drive.

## How

- `files_windows::bin` reads the notes that Windows keeps beside the files (`$I…`), in the two forms there have been since Vista. No code of other programs runs for that, and it does not wait for Explorer's locks as the shell's own list
  of the bin can (`docs/files.md`).
- `services/src/binned.rs` makes the list and follows it: a thread for each drive that has a bin, only while the bin is shown. Any change has it read again.
- Putting back is the rename that undo has done since [0015](0015-changing-files.md), for files deleted by any program at any time.
- A note is not trusted: one without a whole path is left out, and a file goes nowhere but to a free name.

## Instead of

- **Opening Explorer on it,** which is what the click could have done in a day. Files would come back in another program, without undo here.
- **`IShellFolder` for the list and `SHEmptyRecycleBin` for emptying.** Both can hang for minutes, and the second takes what came after the question too.

## Not there

Bins of network folders that Windows redirects, and drives that are shown in a folder and have no letter. A drive whose first file is deleted while the bin is shown appears after F5.

## Not tried

A stick (exFAT and FAT32), a bin with a hundred thousand files, Narrator, 150 and 200%.
