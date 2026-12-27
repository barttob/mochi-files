# Decisions

One file for each choice, numbered in the order made. Each says what was chosen, what was found or measured, its limits, and what
was turned down and why. Superseded ones stay; the newer one links back. Mochi Shell's own are in `reference/docs/decisions/`
and hold here too unless one here says otherwise.

| # | Decision | Status |
| --- | --- | --- |
| [0001](0001-foundation.md) | A program of its own on a copy of Mochi's shared crates, looking like the shell's settings say | Accepted |
| [0002](0002-window.md) | One state, drawn whole, with only the rows in sight; a thread for each read | Accepted |
| [0003](0003-following.md) | The thread that read a folder follows it, and changes go into the list in place | Accepted |
| [0004](0004-scrolling.md) | Rows on a surface of their own, moved by a thread that is there only while they move | Accepted |
| [0005](0005-icons.md) | Icons from a helper process, one question at a time over its standard input and output | Accepted |
| [0006](0006-screen-readers.md) | Screen readers are answered from a scene, a picture of the window in words | Accepted |
| [0007](0007-tabs.md) | The tab shown is the state itself; the others wait with theirs | Accepted |
| [0008](0008-one-window.md) | The first window answers on a pipe, and later starts hand it their folder | Accepted |
| [0009](0009-two-folders.md) | Of two folders side by side, the one in use is the state itself | Accepted |
| [0010](0010-views.md) | A grid is rows with several entries in each; what differs from the usual view is remembered | Accepted |
| [0011](0011-columns.md) | The columns are the same in every folder, and the name has what they leave | Accepted |
| [0012](0012-favourites.md) | Favourites are places like the others, in a file that every window writes | Accepted |
| [0013](0013-window-place.md) | The window's place is remembered for each set of screens | Accepted |
| [0014](0014-view-in-columns.md) | In columns, the folder in use is the state itself, and its neighbours hand their rows over | Accepted |
| [0015](0015-changing-files.md) | One job after another, never over a file, and undone only what is still the same | Accepted |
| [0016](0016-deleting.md) | Into the bin through a helper, back from it by ourselves; for good only after a yes | Accepted |
| [0017](0017-copying.md) | Copies are made by ourselves, whole or not at all | Accepted |
| [0018](0018-taken-names.md) | Taken names are asked about first, and what is replaced can come back | Accepted |
| [0019](0019-refusals.md) | What Windows refuses is said with who and why, and can be tried again | Accepted |
| [0020](0020-several-jobs.md) | Jobs go on beside each other, unless they are about the same files | Accepted |
| [0021](0021-as-administrator.md) | An administrator's rights are for one job, in a process of its own | Accepted |
| [0022](0022-actions.md) | Everything that can be done is one list, and an action is its key | Accepted |
| [0023](0023-windows-own-menu.md) | Windows' own menu is shown by a helper, and what it does to files is done here | Accepted |
| [0024](0024-dragging.md) | Files are dragged with OLE, and what letting go does is always said | Accepted |
| [0025](0025-renaming-many.md) | Many files get other names in one job, after every new name was shown | Accepted |
| [0026](0026-with-mochi-shell.md) | With Mochi Shell, files go to its Pocket and Box, and its Blob tells of long jobs | Accepted |
| [0027](0027-shortcuts.md) | Shortcuts are the user's, by the names of actions | Accepted |
| [0028](0028-installing-and-updates.md) | It is installed for one user, updated after a click once its windows are closed, and says when it crashed | Accepted |
| [0029](0029-preview.md) | Space shows what is in a file, and a helper looks into it | Accepted |
| [0030](0030-thumbnails.md) | A grid shows what is in pictures, and the preview can stay beside the list | Accepted |
| [0031](0031-finding.md) | Ctrl+F finds files here and below, and what is found is a list like any other | Accepted |
| [0032](0032-index.md) | An index of the names on the drives, which catches up from the drives' own journals | Accepted |
| [0033](0033-instead-of-explorer.md) | Folders open here instead of in Explorer when the user says so, and as before when they say that | Accepted |
| [0034](0034-archives.md) | ZIP files open like folders to look into and copy out of, and are never written to | Accepted |
| [0035](0035-settings-window.md) | The settings have a window of their own, in a process of its own | Accepted |
| [0036](0036-arranging.md) | The sidebar and the bar are arranged by dragging, right on the window | Accepted |
| [0037](0037-rules.md) | Rules say how folders are shown, by what is in them or where they are | Accepted |
| [0038](0038-sizes.md) | What takes room is shown as a list and a picture, in a window that changes nothing | Accepted |
| [0039](0039-packing.md) | ZIP files are made here too, and TAR files open like folders | Accepted |
| [0040](0040-out-of-archives.md) | Files go from an archive to other programs when those take them | Accepted |
| [0041](0041-playing.md) | Films and songs play in the preview, by a helper that sends pictures | Accepted |
| [0042](0042-recycle-bin.md) | The Recycle Bin is a folder in the sidebar, read and changed without Windows' shell | Accepted |
| [0043](0043-choosing-by-typing.md) | Files are chosen by typing, in the words of the search, and the choice takes the place of the last | Accepted |
| [0044](0044-merging-folders.md) | A folder can go into one of the same name, file by file, and all of it is one step to undo | Accepted |
| [0045](0045-words-in-files.md) | Ctrl+F finds words in text files when they are asked for with `text:` | Accepted |
| [0046](0046-releases.md) | Every merge to main is a release, signed on GitHub | Accepted |
| [0047](0047-duplicates.md) | Ctrl+F finds duplicates with `is:duplicate`, and the last one of a file goes only after a question | Accepted |
| [0048](0048-cut-off.md) | Jobs write down what they put beside its place, so that it can be put right after a crash | Accepted |
