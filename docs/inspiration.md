# What others do well

Read on 2026-12-25. Numbers are the projects' own, from their READMEs, on their PCs.

## Licences come first

| Project | Licence | What that means here |
| --- | --- | --- |
| [Arke](https://github.com/Koimsurai/Arke) | AGPL-3.0, with its own name and logo protected | **Ideas only. Do not copy or translate its code, icons or texts**, or this program would have to be AGPL too. Do not paste its files into a coding agent as a model to follow. Its documents say what it does and why, and that is what to learn from |
| [rustyfiles](https://github.com/gelenmedya/rustyfiles) | MIT | Code may be used when its copyright line and licence go into `THIRD-PARTY-NOTICES.md` beside a note of what was taken. Parts of it come from elsewhere: check its own `THIRD-PARTY-NOTICES.md` first |

Both use GPUI. This program draws with Mochi's own `mochi-ui` and Windows' composition, so their interface code would not fit
anyway.

## What to take

| Idea | From | Phase |
| --- | --- | --- |
| Nothing ever waits on the disk; an unreachable server spoils only its own folder | both | 0, done |
| Opening 100,000 files in a tenth of a second, a million in under three | both | 1 |
| Vertical tabs in the sidebar, pinned and named; a closed tab comes back with its history | Arke | 2 |
| Two folders side by side in one tab, browsing together or compared | both | 2 |
| Copying many small files at once: 10,000 in 1.0 s where Explorer takes 17 | rustyfiles | 3 |
| A whole folder to the Recycle Bin in one step: 20,000 files in 0.02 s, where Explorer takes seconds | both | 3 |
| Jobs that pause one by one, and undo for everything | both | 3 |
| A quick context menu of its own, with Windows' full one a click away and run in another process | Arke | 4 |
| Space for a preview, arrows to go on while it is open | both | 5 |
| A list of names of all drives, kept up to date by folder watching and NTFS' journal, without administrator rights | rustyfiles | 6 |
| Opening folders instead of Explorer, switched back with one click | both | 6 |
| Archives that open like folders | both | 7 |
| Each folder remembers its view; a layout to arrange by dragging, right on the window | Arke | 2, 7 |
| Rename many at once, with a preview | both | 4 |
| A speed test inside the program, so that anyone can check its claims | rustyfiles | 8 |
| A page that lists everything the program changes on the PC and how to undo it | Arke | 6 |

## What to do better

- **It is one with the desktop.** Look, words, motion and keys are the shell's, and change with it while running.
- **Pocket instead of a shelf.** Mochi has a place for collecting files already, on every screen, in reach of every program.
- **Ctrl+K.** Everything that can be done with what is chosen, found by typing, as in Pop. The context menu can stay short.
- **Smaller and quieter.** No background process unless the user wants folders to open faster; then it says what it costs.
- **Fewer settings, better defaults.** What can be decided once for everybody is not a setting.

## What not to build

- Cloud drives, FTP, sending files between computers, converting files, a video engine, a dock or a taskbar: other programs do
  them, some of them Mochi's own.
- Plug-ins that run inside this program. Others talk to it over the pipe.
- Code inside other programs, such as their Open and Save windows.
- A tag system of its own before the rest is excellent.
