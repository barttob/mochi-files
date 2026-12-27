# Files on Windows: what goes wrong

What to know before touching files or Windows' shell. Each point is there because file managers get it wrong. Points marked
**check** are how Windows is known to behave but were not tried in this project; try them before relying on them, and
write down what you find.

## Names and paths

- **Try every feature with these names**: one with 255 characters; a path longer than 260; `zażółć 🍡.txt`; names that differ only in
  case; a name ending in a dot or space (made through `\\?\`); `con.txt`; one with half a surrogate pair, which is not valid
  Unicode; a name in Hebrew or Arabic.
  `services/src/change/names.rs` does so with every operation: add new ones there. `MOCHI_OTHER`, a folder on another drive, has it and
  `torn.rs` go between two drives.
- A name that gets something at its end, as `.zip` or ` (2)`, may be too long with it: `copy::shortened` makes room.
- `Entry::name` is for showing and has stand-ins where a name is not valid Unicode; two files may look the same. For paths and for
  telling files apart, use `Entry::file_name`.
- A link in a folder may point to a folder above it. Never follow links and junctions when walking down; delete the link,
  not what it points to.
- Compare paths without case for "is it the same", but keep the case for showing. Whether a folder tells case apart can be set for each
  folder.
- The user's own folders come from `files_windows::known`, never from the registry or `%USERPROFILE%` with a name after it: they
  may be in OneDrive or on another drive.

## Reading folders

- `std::fs::read_dir` uses `FindFirstFileW`, which brings size, dates and attributes with each name. Never open a file, or call
  `fs::metadata` on a path, for a list: on a server each costs a round trip, and with OneDrive it may download the file.
- For very large folders `GetFileInformationByHandleEx` with `FileIdBothDirectoryInfo` and a large buffer should save calls
  (**check** with a benchmark before switching).
- Attributes decide: `REPARSE_POINT`, `OFFLINE`, `RECALL_ON_DATA_ACCESS`, `RECALL_ON_OPEN`. Files with the last three are
  online only. Never read their contents for a thumbnail, a preview, a search or a checksum unless the user asked.
- A folder opened for the first time comes in parts once it takes more than 50 ms (`read::folder`). A part is as large as sorting it
  costs an eighth of the time so far, and each comes four times later than the one before: parts of everything made 100,000 files
  take 60 ms longer.
- `std::path::absolute` and most of Windows drop a dot or space at a name's end. A typed path cannot lead to such a name.

## Following changes

- **Do not use `mochi_windows::filewatch::FileWatch::folder` for the folder shown.** It watches every folder below too, and only
  speaks once nothing has changed for 150 ms: on `C:\` it would never stop listening, and might never speak.
- `files_windows::watch` is for that: this folder only, what changed with sizes and dates, collected for 100 ms and sent at the
  latest after 500 ms however busy it is. `Event::Unknown` means that the folder has to be read again: too much changed at once, the
  file system tells no details, or a name may be the short one (`PROGRA~1`) of a file.
- `files_core::changes::apply` changes the list in place and keeps it sorted. The cursor and what is chosen stay on their files, also
  when a program saves by writing a new file and giving it the old one's name.
- A watch keeps a USB stick from being ejected. `Watch::follow_ejecting` lets go when Windows asks (**check** with a real stick).
- **While a folder is watched, Windows refuses to rename the folders above it** ("access denied"; tried on NTFS). The folder itself can
  be renamed or deleted. So a rename that is refused asks the window to let go of what it watches below, and tries again
  (`services/src/change.rs`).
- Some servers send no changes. The folder is read again when the window comes to the front.

## Copying, moving, deleting

- **`std::fs::rename` replaces a file that has the name already.** `files_windows::change::rename` does not, and it takes any name.
- A file made again under its old name has another number (`change::Id`): whoever remembers files by it has to be told. FAT may
  number a file anew when it gets another name.
- **Never copy with `IFileOperation`** (tried on Windows 11). It leaves out what is deeper than 260 characters, copies `dot` for `dot.`, makes
  empty folders of junctions, and says that all went well (docs/decisions/0017-copying.md).
- `services/src/copy.rs` copies: `CopyFileExW` for each file, which brings its streams (`Zone.Identifier` above all, which warns about
  downloads), marks and date of change. When it fails or is stopped it leaves nothing. Sizes in a listing may be behind; ask each file
  when it matters.
- **Folders can have streams too,** and nothing copies them by itself: `CopyFileExW` is for files, and making a folder anew loses them.
  `files_windows::copy::folder_streams` does it. A drive that cannot keep streams (FAT) loses those of files and folders without a word.
- A folder's date changes with everything put into it: set it last. A copied file that is read-only cannot be opened to be written
  through to the drive.
- Between folders with the same permissions a moved file keeps its own, so nothing has to be gone through (`access::same`).
- **The Recycle Bin** (`files_windows::bin`, tried on NTFS):
  - Where there is none (servers, many sticks), `IFileOperation` would delete for good without a word, by its documentation; it is never let.
    `PreDeleteItem` comes first, and `TSF_DELETE_RECYCLE_IF_POSSIBLE` is missing there (tried on `\\localhost\C$`).
  - Paths of 260 or more, and names with a dot or space at the end, cannot go there. A folder with such in it can, whole.
  - It has the file as `$R…` and a note with its old path as `$I…` beside it. The file keeps its number (`change::Id`).
  - A file loses the permissions it had from its folder, and gets the bin's. After bringing it back they have to be taken from the
    folder again, for all that is in it too. Those of its own stay.
  - What is in it is read from the notes (`files_windows::bin::held`): the version, the size, the time and the old path. Only the folder of this
    user (`X:\$Recycle.Bin\S-1-…`), on sticks and disks of this PC. Here the bin is the path `shell:RecycleBinFolder` (`files_core::bin`), which no
    other call of Windows' for files knows, and an entry in it has its whole `$R…` path as its real name
    ([0042](decisions/0042-recycle-bin.md)).
  - Whoever deletes a `$R…` for good deletes its note too (`bin::forget`), or Explorer lists a file that is gone.
  - It takes about 3 ms for each file in one operation, and 100 ms to begin.
- One file at a time on a spinning disk, several on an SSD. `files_windows::spin` asks the drive (`IOCTL_STORAGE_QUERY_PROPERTY`, seek
  penalty), which needs no rights. A folder can be another drive, so it asks for the volume and not the letter.
- Write to a name beside the target, then rename. A half-written file never has the real name.
- Check the free space before starting. FAT32 has no files over 4 GB; exFAT and FAT have coarser dates.
- **Undo** keeps what was done, item by item, and checks that a file is still the one it left before undoing.
- Not enough rights: do the rest, then offer to do what is left as administrator, in a process started for just that
  ([0021](decisions/0021-as-administrator.md)). The window itself never runs as administrator.
- **The bin can hang for minutes**, for every program: `IFileOperation` waits for a lock on Explorer's list of recent folders, which
  Explorer held for 30 s at a time after thousands of files had gone into the bin. Only the helper may wait for it, and tests that
  recycle in large numbers are not for everyday: after the long runs of `torn.rs` every test with the bin may hang for some minutes. Those that put much into it take turns (`turn` in
  `services/src/change.rs`): at the same time they did it every time.
- "In use by another program": `holders::why` says which, or whose the file is. Folders give "access denied" for both.
- A folder is behind with the dates and sizes of its files until a while after they are closed. Before deciding by them, ask the
  file itself (`symlink_metadata`, not `DirEntry::metadata`).

## Archives

- `services/src/archive/` reads ZIP and TAR files, and makes ZIP files (`pack.rs`). `archive::is` says whether a folder is an archive or in one, `archive::has` whether a path is of something in one, and `D:\a.zip\` with its backslash is all
  that is in it. No other call of Windows knows such paths.
- What an archive says is never trusted: not its names, its sizes or its places ([0034](decisions/0034-archives.md)).
- Explorer packs files of 2 GB and more with Deflate64, which most libraries do not know.
- Unpacked files need the archive's `Zone.Identifier`, or Windows does not ask before starting a program from the internet.

## Windows' shell

- **Other programs' extensions never run in this process.** Context menus, property sheets, thumbnails, previews and overlay
  icons are other people's code: they hang, leak and crash. Start `mochi-files.exe` again in a role for them (as the shell does with
  its helper roles), talk over a pipe, give up after a time, and end it when it hangs.
- The helper is `services/src/icons.rs`: `mochi-files.exe icons-helper`, asked over its standard input and output. Thumbnails and
  previews go the same way. It is ended after 3 s without an answer and after 10 s without a question, and with the window by a job.
- `services/src/preview.rs` (`preview-helper`) looks into files for the preview, in the same way ([0029](decisions/0029-preview.md)). Thumbnails (`thumbs-helper`) go the way of icons ([0030](decisions/0030-thumbnails.md)). All are kept by `services/src/helper.rs`.
- The index of names (`index-helper`) reads folders with their numbers (`windows/src/list.rs`) and the journal of NTFS (`windows/src/journal.rs`), and opens no file ([0032](decisions/0032-index.md)).
- Windows' own menu, properties and "Open with" are in `services/src/shell.rs` ([0023](decisions/0023-windows-own-menu.md)). That helper outlives the
  window, since what it starts is the user's. What Windows' menu would do to files is given back to the window.
- `IShellItemImageFactory` gives icons without the shortcut's arrow. Only programs, shortcuts and folders with their own have one here;
  `read::entry` marks them in `Entry::own_icon` from the name and attributes alone, and never one that is online only. All others
  have the icon font's, by kind.
- A folder has an icon of its own only when it is marked read-only or system; that is where Windows looks for a `desktop.ini`.
- Sizes of folders (`services/src/count.rs`) are the sum of the files' lengths, not of the space on the disk. Files with several names in
  it (hard links, as in `WinSxS`) count once for each. Links to elsewhere are left out.
  The window with sizes (`services/src/sizes.rs`) does the same, but files that are only online are nothing there.
- `HICON`s and `HBITMAP`s cost handles, 10,000 for a process at most. Keep a limited number, and prefer `Picture`.
- Files on the clipboard are in `files_windows::clip`, and work with Explorer both ways. After a cut and paste the clipboard is emptied:
  that is how whoever cut them hears of it. Drag and drop is in `files_windows::drag`. Files in archives are made for other programs only
  when those take them (`services/src/archive/give.rs`, [0040](decisions/0040-out-of-archives.md)).
- A terminal is started in its folder (`files_windows::open::terminal`), never given the path as words: Windows Terminal ends a command at a
  semicolon.
- Dropping moves within a drive and copies elsewhere, as Explorer does, and says which by word while dragging
  ([0024](decisions/0024-dragging.md)). Never tell another program that its files were moved: it would delete them.
- **Opening folders instead of Explorer** (`files_fresh::instead`, [0033](decisions/0033-instead-of-explorer.md)) is a few values under
  `HKCU\Software\Classes\Directory` and `Drive`. What was there is kept, and put back on switching off and on uninstalling; every value is in
  `docs/system-changes.md`. A mistake here can keep folders from opening at all: change it in a virtual machine first, never in the registry of the PC you
  work on.
- Windows ends a drive in quotes wrongly: `"D:\"` arrives as `D:"`. `app/src/args.rs` puts that right.

## Search

- The index of names is built off the interface thread, at low priority, and stored in `%LOCALAPPDATA%\MochiFiles`.
- Between runs, the change journal of NTFS says which folders changed. Without administrator rights
  `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL` gives changes without names (**check**); rustyfiles reports 0.2 s to catch up on a drive
  this way, where a walk takes 30.
- `mochi_windows::files` can ask Everything and Windows' index already. Use them until there is an index here.

## Being quick

- Measure with a release build, a folder that is in Windows' cache, and Defender as users have it. Say which when writing a number
  down.
- Sort on the worker, never on the interface thread. `Entry::key` is kept so that comparing needs no memory.
- Every row has a fixed height: that is what makes a million rows cost as much as twenty.
- `Laid`, `DrawOp` and texts are made anew for each frame. That is fine for the 30 rows in sight and nothing else.
