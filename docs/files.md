# Files on Windows: what goes wrong

What to know before touching files or Windows' shell. Each point is there because file managers get it wrong. Points marked
**check** are how Windows is known to behave but were not tried in this project; try them before relying on them, and
write down what you find.

## Names and paths

- **Try every feature with these names**: one with 255 characters; a path longer than 260; `zażółć 🍡.txt`; names that differ only in
  case; a name ending in a dot or space (made through `\\?\`); `con.txt`; one with half a surrogate pair, which is not valid
  Unicode; a name in Hebrew or Arabic.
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
  be renamed or deleted. Before this program renames a folder (phase 3), it has to let go of what it watches below.
- Some servers send no changes. The folder is read again when the window comes to the front.

## Copying, moving, deleting

- **Begin with `IFileOperation`** (phase 3, step 1). It knows permissions, links, streams, the Recycle Bin, conflicts and undo. It
  needs a single-threaded apartment and a thread of its own, and an `IFileOperationProgressSink` for progress. It is slow with many small
  files, which is what the second step is for.
- **An engine of its own comes second**, only for local copies of many files, and only once it can do everything the first does:
  attributes, dates, alternate streams (`Zone.Identifier` above all, which warns about downloads), permissions, compressed, encrypted
  and sparse files, links, paths over 260. `CopyFile2` does a whole file with its streams, and clones blocks on ReFS and Dev Drives.
- One file at a time on a spinning disk, several on an SSD. Ask the drive (`IOCTL_STORAGE_QUERY_PROPERTY`, seek penalty).
- Write to a name beside the target, then rename. A half-written file never has the real name.
- Check the free space before starting. FAT32 has no files over 4 GB; exFAT and FAT have coarser dates.
- **Undo** keeps what was done, item by item, and checks that a file is still the one it left before undoing.
- Not enough rights: do the rest, then offer to do what is left as administrator, in a process started for just that. The window
  itself never runs as administrator.
- "In use by another program": the Restart Manager (`RmGetList`) says which. Say its name.

## Windows' shell

- **Other programs' extensions never run in this process.** Context menus, property sheets, thumbnails, previews and overlay
  icons are other people's code: they hang, leak and crash. Start `mochi-files.exe` again in a role for them (as the shell does with
  its helper roles), talk over a pipe, give up after a time, and end it when it hangs.
- The shell's own icons and thumbnails come from `IShellItemImageFactory`. `SIIGBF_INCACHEONLY` first, for what is in sight, then
  the rest in the helper. Icons by extension are asked once for each extension, except for `.exe`, `.lnk`, `.ico` and folders
  with an icon of their own.
- `HICON`s and `HBITMAP`s cost handles, 10,000 for a process at most. Keep a limited number, and prefer `Picture`.
- The clipboard and drag and drop are in `mochi_windows::dragdrop`: copy, cut and paste work with Explorer both ways. After a cut and
  paste, tell the source (`Performed DropEffect`).
- Dropping offers copy by default. Moving within a drive is what Explorer does: show which it will be, by word, while dragging.
- **Opening folders instead of Explorer** is a few values under `HKCU\Software\Classes\Directory` and `Drive`. Keep what was
  there before, put it back on switching off and on uninstalling, and list every key in `docs/system-changes.md`. A mistake here
  can keep folders from opening at all: test it in a virtual machine first.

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
