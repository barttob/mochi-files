# Mochi Files roadmap

What to build, in which order, and how to tell that each phase is finished. A box is ticked when it was tried, not when it was
written. What a finished change needs is in [AGENTS.md](AGENTS.md#a-change-is-finished-when).

| Phase | Builds | Release |
| --- | --- | --- |
| 0 | The foundation: Mochi's look, a window that lists folders | none |
| 1 | A list that is quick and complete, and changes nothing | none |
| 2 | Tabs, two panes, views | 0.1, private |
| 3 | Copy, move, delete, rename, undo | 0.2, private |
| 4 | Menus, Ctrl+K, dragging, renaming many | 0.3, first public alpha |
| 5 | Previews and thumbnails | 0.4 |
| 6 | Search, and opening folders instead of Explorer | 0.5, beta |
| 7 | Archives, settings window, layouts | 0.6 |
| 8 | Finish | 1.0 |

The first release was 0.1.0, with what is ticked in phases 0 to 7.

Nothing that changes files goes out before phase 3's tests pass. Nobody else gets the program before the installer, crash
reports and the privacy page are there.

## Phase 0: foundation

- [x] A workspace with Mochi's shared crates, and a script that brings them up to date
- [x] Mochi's look from `mochi.toml`, the flavour, the profiles and the wallpaper, live
- [x] A window in the family's look, resizable, with its own title strip
- [x] Folders read and sorted off the interface thread; late answers dropped
- [x] Back, forward, up, the path, places, drives, finding by typing, opening files
- [x] `files.toml`, live, with mistakes shown and their line
- [x] `render` for looking at changes without a desktop
- [ ] Tried at 150 and 200% on a real screen, and dragged between screens with different scales
- [ ] Icon, name and window title seen in the taskbar, in Mochi's Tasks and in Flip
- [x] CI has run on GitHub

## Phase 1: the list

**Goal:** the best place to look at a folder, before it can change one.

### In this order
1. [x] `files-windows`, the crate for this project's own Windows calls, with known folders as its first
2. [x] `Entry` keeps the real name (`OsString`); names that are not valid Unicode open too
3. [x] A watch for the folder shown only, that speaks even while the folder keeps changing (`docs/files.md`)
    - [ ] Tried with a USB stick that is ejected, and with a folder on a server
4. [x] Changes go into the list in place; the cursor, what is chosen and the scroll stay
5. [x] Choosing several: Ctrl, Shift, Ctrl+A, dragging a frame, Space. By name, as the cursor is
    - [ ] Ctrl and Shift tried in the window by hand (so far in tests only)
6. [x] Smooth scrolling by pixels, and a scroll bar to drag
    - [ ] Tried with a real touchpad
7. [x] Large folders come in parts, the first screen at once
8. [x] The path as text on Ctrl+L, with completion; `%VAR%`, `shell:` and `~` work
9. [x] Icons of programs, shortcuts and folders with their own, from a helper process
10. [x] The size of what is chosen, at the bottom; the sizes of folders when asked
11. [x] Dates in the user's own format, with daylight saving as it was on that day
12. [x] What a screen reader says: UI Automation for the list, the places and the path. Mochi has none yet, so this is new for the
    family; begin with a decision record
    - [ ] Listened to with Narrator and with NVDA

### Done when
- [ ] 100,000 files are listed within the budget (done), and a million can be scrolled without a dropped frame (each frame takes
      4 ms at most here; not yet counted on a screen)
- [x] A folder in which another program renames 1,000 files a second can be used
- [ ] An unplugged server spoils nothing but its own folder
- [ ] You use it for a week to find things

## Phase 2: tabs, panes and views

- [x] Tabs in the title strip: open, close, move, pin, name; Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+Shift+T
    - [ ] The keys tried in the window by hand (so far in tests, and Ctrl+T, Ctrl+W, Ctrl+Tab by a script)
- [x] Tabs in the sidebar instead, for those who have many
- [x] Two folders side by side; the one in use is clear; F6 or Tab goes to the other
    - [x] Shift+F5 and Shift+F6 copy and move to the other one
        - [ ] Tried by hand
- [x] One window for folders opened from elsewhere, through a pipe of its own; a new window when asked
    - [ ] It comes to the front when started by hand, and with a window that runs as administrator
- [x] Tabs come back after a restart. This is the first thing stored: `docs/privacy.md` in the same change
- [x] Views: details and grid. Each folder remembers its own, and its order
- [x] A view in columns, a folder beside the one that holds it
    - [ ] Tried with a server that hangs, in one of the columns
- [x] Columns of the list: which, in what order, how wide
    - [ ] Dragged with a real mouse, with the pointer's shape over an edge seen
- [x] Favourites in the sidebar: drag a folder there, move, name, remove
    - [ ] Dragged with a real mouse
- [x] The window remembers its place on each set of screens
    - [ ] Tried with a screen that is plugged in and out, and with screens of different scales

**Done when** two projects can be worked on in one window for a day without opening Explorer.

## Phase 3: changing files

**Goal:** nobody ever loses a file. Read `docs/files.md` first.

- [x] A decision record: which operations, in which process, what happens on a crash, how undo is kept
- [x] New folder, new file, rename in place (the name without its extension chosen)
    - [ ] Tried on a FAT or exFAT stick and on a server
- [x] Delete to the Recycle Bin; for good with Shift and a question
    - [ ] Tried on a stick, on a server, and with a bin that is full or switched off
- [x] The Recycle Bin in the sidebar: what is in it, putting it back, deleting it for good, emptying it ([0042](docs/decisions/0042-recycle-bin.md))
    - [ ] Tried with a stick, a very full bin and Narrator, and at 150 and 200%
- [x] Copy, cut, paste, both ways with Explorer
    - [ ] Tried with a window of Explorer, by hand
- [x] Copying and moving with an engine of its own, on a thread of its own
    - [x] Moving tried to another drive
    - [ ] Both on a stick, a server and OneDrive
- [x] Jobs: progress, speed, pause, stop
- [x] Several jobs at once, large ones on the same drive one after another
    - [ ] Tried with a spinning disk, and with a server that hangs
- [x] Clashes: keep both, replace, skip, for this one or all, with sizes and dates side by side
    - [x] Merging folders ([0044](docs/decisions/0044-merging-folders.md))
        - [x] Tried by hand
        - [ ] Tried on a server, a stick and OneDrive, and listened to with Narrator
- [x] Undo and redo of all of these
- [x] "In use by" and "not enough rights" say who, and what is left can be tried again
    - [ ] Tried with Office and on a server
- [x] What is left for lack of rights done as administrator, in a process started for just that
    - [ ] A no to Windows' question, and an account that needs another one's password, tried by hand
- [x] Many small files at the same time, on drives that gain by it ([0017](docs/decisions/0017-copying.md))

### Tests that must pass, automatically
- [x] Every operation with every name in `docs/files.md`, undone and done again (`services/src/change/names.rs`), also between two real drives
- [x] Cancelled at every moment that it can be, 1,000 times: each file is whole at one end or the other
- [x] The process killed at a moment all through it, 100 times: the same
    - [x] Also while folders are merged
    - [x] What waits beside its place then is put there at the next start ([0048](docs/decisions/0048-cut-off.md))
        - [ ] Tried with the power going, a stick and a server
    - [x] Both between two real drives, two SSDs with NTFS (`MOCHI_OTHER`)
- [ ] The target full, unplugged, FAT32 with a 5 GB file (needs a stick, or an administrator for a disk in a file)
- [x] Copies equal their originals in contents, dates, attributes and streams, folders' own streams too

## Phase 4: doing things

- [x] Ctrl+K: every action for what is chosen, found by typing (`reference/surfaces/pop/`)
- [x] Choosing by typing on Ctrl+Shift+A, choosing the others, hidden files on Ctrl+H ([0043](docs/decisions/0043-choosing-by-typing.md))
    - [x] Tried by hand
    - [ ] Listened to with Narrator
- [x] A short context menu of its own
    - [ ] Both tried with a real mouse and keyboard, and listened to with Narrator
- [x] "More" in it has Windows' own, run in a helper process
    - [ ] Tried with a program in it that hangs, on a server, and on screens of different scales
- [x] Dragging within the window, to and from other programs, to tabs and places; folders open under a resting drag
    - [ ] Tried by hand, with other programs than Explorer, and between screens of different scales
    - [ ] What other programs have only as data: from mail, browsers and archives
- [x] Renaming many: find and replace, numbers, dates, letters; every new name shown before
    - [ ] Listened to with Narrator, and tried on a server and a FAT drive
    - [ ] The day a photo was taken, and names from the tags of music
- [x] Open a terminal here, copy the path
- [x] Open with, properties
    - [ ] Windows' own choice of programs, on a PC where it works
- [x] With Mochi Shell: Add to Pocket, Pin to Box, long copies in the Blob (`docs/mochi.md`)
    - [ ] Tried with a real Pocket and Box, and the custom Bit in the Blob
- [x] Shortcuts that can be changed, `[keys]` as in mochi.toml

### Before others get it
- [x] Installer and uninstaller for one user, signed updates after a click, local crash reports (from `reference/tools/fresh/`,
      with this program's own names and **its own signing key**)
    - [x] The key made by whoever makes releases (`scripts/release.ps1`), and the repository on GitHub
    - [x] Every merge to `main` is a release, and every push to `dev` a preview ([0046](docs/decisions/0046-releases.md))
        - [ ] The first one made so
    - [ ] One update seen from end to end, from GitHub
    - [ ] The setup program tried on a PC that has never seen it, where Windows warns of programs without a certificate
- [x] `docs/privacy.md` is true
- [x] README with real screenshots, made by a script as the shell's are

## Phase 5: seeing inside

- [x] Space shows a preview; arrows go on while it is open; Space or Escape closes it
- [x] Pictures, text and code, the pages of a PDF, and Windows' thumbnail of anything else, decoded in a helper process
  - [x] Sound and video play when asked to ([0041](docs/decisions/0041-playing.md))
    - [ ] Tried: with sound, HEVC and AV1, a PC without a graphics card
  - [x] The other pages of a PDF: Page Up and Page Down, the wheel, two buttons
  - [ ] Tried: HEIC and raw photos, a PDF with a password, Narrator
- [x] A preview beside the list
  - [x] Its width by dragging, kept for all windows
- [x] Thumbnails in the grid, for what is in sight first, kept within a limit
  - [ ] Tried at 150 and 200% on a large screen, where more is in sight: memory
- [ ] Online-only files are never downloaded for any of this
  - [x] For the preview and thumbnails, with files marked so
  - [ ] Tried in a real cloud drive

## Phase 6: finding, and being the one that opens

- [x] Ctrl+F finds in this folder and below as you type; with `type:`, `size:` and `date:`
  - [ ] Tried: a server, a hard disk, a cloud drive, Narrator
  - [x] Words in text files with `text:` ([0045](docs/decisions/0045-words-in-files.md))
    - [x] Tried by hand
    - [ ] Tried on a hard disk and a server, and with a real cloud drive
    - [x] The line that was found in the preview, with the words marked
    - [ ] In Word files and PDFs
  - [x] Duplicates with `is:duplicate`, and choosing all but one of each ([0047](docs/decisions/0047-duplicates.md))
    - [ ] Tried by hand; on a hard disk, a server and with a real cloud drive; with Narrator, and at 150 and 200%
  - [x] Other names for several files that were found in different folders
- [x] An index of names for the drives, kept up to date, at low priority; off means no process and no file
  - [ ] Tried: a hard disk, ejecting a drive, ReFS
- [ ] The shell's Pop can ask it (a change in the shell)
- [ ] Opening folders with this program instead of Explorer, Win+E too, back with one click and on uninstalling
  - [x] "Show in folder" of other programs chooses the file; Win+E while a window is open
  - [x] The switch, in keys made for its tests
  - [ ] Tried in a virtual machine: switching it on and off, restarting Windows, removing the program while it is on
  - [ ] Win+E without a window, on builds that do not ask the registry (a change in the shell)
- [x] `docs/system-changes.md`: every key it writes and what undoes it
- [ ] The shell's `shell.reveal` uses it (a change in the shell)

## Phase 7: made to fit

- [x] ZIP files open like folders, and are unpacked beside themselves; without a dependency ([0034](docs/decisions/0034-archives.md))
  - [ ] Tried: a file opened from one with its program, a server, hundreds of thousands of files, Narrator
  - [x] Copied and dragged out of one to other programs ([0040](docs/decisions/0040-out-of-archives.md))
    - [ ] Dragged with a real mouse into Explorer, a browser and a mail program; pasted in Explorer
  - [x] TAR, plain and with gzip, to look into and unpack
  - [ ] 7z, RAR and other packed TAR files, to look into and unpack
  - [x] Making a ZIP file ([0039](docs/decisions/0039-packing.md))
  - [ ] Tried: a file above 4 GB packed, Explorer opening one of ours, a server
- [x] A settings window like Tune, which writes `files.toml` ([0035](docs/decisions/0035-settings-window.md))
  - [ ] Tried with Narrator, and at 150 and 200%
  - [ ] The switch for opening folders in it, tried in the installed program (in a virtual machine first)
- [x] What the bar and the sidebar show, arranged by dragging ([0036](docs/decisions/0036-arranging.md))
  - [ ] Tried with Narrator, and at 150 and 200%
- [x] Rules for folders: which view, order and columns, by what is in them or where they are ([0037](docs/decisions/0037-rules.md))
- [x] Folder sizes as a picture, in a window of its own that changes nothing ([0038](docs/decisions/0038-sizes.md))
  - [ ] Tried on a server, a hard disk and with files that are only online; with Narrator, and at 150 and 200%

## Phase 8: 1.0

- [x] A speed test inside the program, and [`docs/benchmarks.md`](docs/benchmarks.md) that says how to repeat it
  - [ ] Run on another PC, and on one with a hard disk
- [ ] Two weeks on ten PCs without a lost file, a hang or a crash
- [ ] A screen reader user has used it for a day
- [ ] Every budget is met on an old laptop with a hard disk
