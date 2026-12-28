# files.toml

`%APPDATA%\MochiFiles\files.toml`, made when Mochi Files first starts, with every option described in it and switched off. Saved changes apply at once.
The settings window (Ctrl+,) writes this file for you and leaves your comments as they are.
A mistake is shown at the bottom of the window with its line, and the last settings that worked stay.

How things look is not here: colours, corners, fonts, text size and motion are Mochi Shell's `[glaze]`, in
`%APPDATA%\MochiShell\mochi.toml` or Mochi Tune.

## [view]

| Option | Default | Values |
| --- | --- | --- |
| `hidden` | `false` | `true` shows hidden files and folders, paler. Files marked as both hidden and the system's never show. Ctrl+H does it for one window, until it closes or this file changes |
| `row_height` | `32` | 24 to 64 DIPs |
| `remember` | `true` | each folder is shown as it was the last time: as rows or a grid, and in its order; and the columns are as you made them. `false` forgets that when the window closes, and deletes what was remembered |
| `thumbnails` | `true` | in a grid, pictures, films, PDFs and songs with a cover show that instead of an icon |
| `preview` | `false` | what is in the file under the cursor is shown beside the list from the start. Alt+P does it for one window |
| `archives` | `true` | ZIP and TAR files (`.zip`, `.tar`, `.tar.gz`, `.tgz`) open like folders. `false` leaves them to their program |

## [rules]

How folders are shown that you have not shown in another way yourself.

| Option | Default | Holds for |
| --- | --- | --- |
| `pictures`, `films`, `music`, `documents` | `""` | folders in which two of three files are that, of at least three |
| `'D:\Scans'` | | this folder and those in it; the nearest one counts, and goes before what is in it |

A rule has up to three parts: `rows` or `grid`; `by` name, modified, kind or size, with `down` for the largest or newest first; and
`with` the columns to show, or `with name` for none beside the name.

```toml
[rules]
pictures = "grid by modified down"
music = "rows with size"
'C:\Users\me\Downloads' = "rows by modified down with modified size"
```

## [tabs]

| Option | Default | Values |
| --- | --- | --- |
| `restore` | `true` | `false` begins with one tab each time, keeps no list of tabs and deletes the last one |
| `sidebar` | `false` | `true` shows the tabs in the sidebar, below the places. A window too narrow for a sidebar has them in the title strip |

## [find]

| Option | Default | Values |
| --- | --- | --- |
| `index` | `false` | `true` keeps the names of all files on the drives in your PC, so that Ctrl+F finds them at once. That takes about 55 MB on the disk, and of memory while a window is open, for each million files. `false` ends that and deletes them |

It works on drives with NTFS that keep a journal of their changes, as `C:` always does. Others are searched as before: folder by folder. For a drive of your own, an administrator can begin one
with `fsutil usn createjournal m=33554432 a=4194304 D:`.

## [shell]

What Mochi Files does together with Mochi Shell, while that runs. Without it nothing here has an effect, but for the file.

| Option | Default | Values |
| --- | --- | --- |
| `peek` | `true` | the Blob shows for a moment what came of a job that took more than 5 seconds, or that one waits for an answer, when another window is in front. `false` never does |
| `jobs` | `false` | `true` keeps `%LOCALAPPDATA%\MochiFiles\jobs.txt`: one line such as `Copying 3 items to Photos, 43%`, and nothing while nothing is going on. Switching it off deletes the file |

With `jobs = true`, this in Mochi Shell's `mochi.toml` shows copies in the Blob while they run. Add `"files"` to `bits` in `[blob]` too, beside those that
are there. Write your own name in the path, and leave out the Bit's `peek`: it would show each step.

```toml
[bit.files]
type = "custom"
file = 'C:\Users\you\AppData\Local\MochiFiles\jobs.txt'
every = "1s"
live = true
icon = "E8B7"
```

## [updates]

| Option | Default | Values |
| --- | --- | --- |
| `daily` | `false` | `true` asks GitHub once a day whether there is a newer version, and says so at the bottom of the window. It is installed only after a click. `docs/privacy.md` says what GitHub hears |

"Look for a newer version" on Ctrl+K does it at once. Both are only there in the installed program.

## [keys]

What can be done, and its shortcut. **Only what you write here changes**; the others keep theirs (Mochi Shell's own `[keys]` replaces them all). `""` means none.
A shortcut that you give to something else does no more what it did.

```toml
[keys]
terminal = "Ctrl+Shift+E"
rename = "Ctrl+F2"
in_columns = ""
```

A shortcut is `Ctrl`, `Alt` or `Shift` and a letter, a digit, `F1` to `F24`, `Enter`, `Delete`, `Insert` or a sign (`Comma`, `Minus`, `Plus`, `Period`, `Backtick`), joined with `+`.
Letters need Ctrl or Alt. Arrows, `Home`, `End`, `PageUp` and `PageDown` are free with Alt alone. These are refused, with why:

- two for the same shortcut: give the other one another, or `""`;
- Win, which belongs to Windows and Mochi Shell; and Ctrl+Alt with a letter, which is AltGr on many keyboards;
- what is not in the list below and stays: Ctrl+P, Ctrl+Period, Ctrl+R, F6, Shift+F10, Alt+D, Alt+Space, Alt+F4, Tab, Escape, Backspace, Space and the arrows.

Text you are typing, panels and the sidebar have keys of their own, which stay too.

| Name | Usually | What |
| --- | --- | --- |
| `open` | `Enter` | open what is chosen |
| `preview` | none | show what is in the chosen file, or no longer; Space does it too, whatever you set here |
| `open_tab` | `Ctrl+Enter` | open the folder in a new tab |
| `open_with` | none | choose a program for the file |
| `cut` | `Ctrl+X` | cut |
| `copy` | `Ctrl+C` | copy |
| `copy_path` | `Ctrl+Shift+C` | copy the paths as text |
| `copy_over`, `move_over` | `Shift+F5`, `Shift+F6` | copy or move what is chosen to the other of two folders side by side |
| `unpack` | none | unpack ZIP and TAR files beside themselves |
| `pack` | none | make a ZIP file of what is chosen |
| `rename` | `F2` | another name, or names for several |
| `delete` | `Delete` | into the Recycle Bin |
| `delete_for_good` | `Shift+Delete` | for good, after a question |
| `put_back` | none | in the Recycle Bin: put what is chosen back to where it was; Enter does it too |
| `empty_bin` | none | in the Recycle Bin: delete everything in it for good, after a question |
| `add_to_pocket` | none | put into Mochi Shell's Pocket |
| `pin_to_box` | none | pin a program or folder to Mochi Shell's Box |
| `keep` | `Ctrl+Shift+D` | keep the folder in the sidebar |
| `count` | `Ctrl+I` | count the size of folders |
| `sizes` | `Ctrl+Shift+I` | show what takes room in a folder, as a picture |
| `terminal` | none | open a terminal |
| `properties` | `Alt+Enter` | Windows' properties |
| `windows_menu` | none | Windows' own menu |
| `paste` | `Ctrl+V` | paste |
| `new_folder` | `Ctrl+Shift+N` | new folder |
| `new_file` | `Ctrl+Shift+F` | new text file |
| `undo` | `Ctrl+Z` | undo |
| `redo` | `Ctrl+Y` | do again |
| `choose_all` | `Ctrl+A` | choose everything |
| `choose_by` | `Ctrl+Shift+A` | choose what fits the words you type, the same as for [finding files](#finding-files) |
| `choose_others` | none | choose everything that is not chosen, and nothing else |
| `choose_copies` | none | among duplicates: choose all but one of each |
| `refresh` | `F5` | read the folder again |
| `find` | `Ctrl+F` | find files in the folder and below |
| `duplicates` | none | find files that are there more than once, in the folder and below |
| `path` | `Ctrl+L` | type a path (Alt+D does too) |
| `up` | `Alt+Up` | the folder above |
| `back` | `Alt+Left` | back |
| `recycle_bin` | none | show the Recycle Bin |
| `forward` | `Alt+Right` | forward |
| `sort_name` | none | sort; again turns the order round |
| `sort_modified` | none | the same by date |
| `sort_kind` | none | the same by kind |
| `sort_size` | none | the same by size |
| `rows` | `Ctrl+Shift+6` | show as rows |
| `grid` | `Ctrl+Shift+2` | show as a grid |
| `in_columns` | `Ctrl+Shift+3` | show in columns |
| `columns` | `Ctrl+Shift+H` | choose the columns of the list |
| `show_hidden` | `Ctrl+H` | show hidden files, or no longer |
| `split` | `Ctrl+Shift+S` | two folders side by side, or one again |
| `preview_beside` | `Alt+P` | show what is in the file under the cursor beside the list, or no longer |
| `preview_wider`, `preview_narrower` | none | make it wider or narrower there |
| `next_page`, `page_before` | none | turn the pages of a PDF in the preview; over the list Page Up and Page Down do it too |
| `play` | none | play the film or song in the preview, or let it wait; over the list Ctrl+Space does it too |
| `new_tab` | `Ctrl+T` | new tab |
| `close_tab` | `Ctrl+W` | close the tab |
| `reopen_tab` | `Ctrl+Shift+T` | bring back the last closed tab |
| `pin_tab` | `Ctrl+Shift+P` | pin the tab, or no longer |
| `name_tab` | `Ctrl+Shift+R` | name the tab |
| `new_window` | `Ctrl+N` | new window |
| `jobs` | `Ctrl+J` | what is going on |
| `finish` | none | put files into place that a copy or a move which was cut off had left beside it |
| `actions` | `Ctrl+K` | the list of everything |
| `settings` | `Ctrl+Comma` | the settings window |
| `as_at_first` | | the sidebar and the bar as they were at first; favourites stay |
| `update` | none | look for a newer version |
| `instead_of_explorer` | none | open folders with Mochi Files instead of Explorer, or as before (only in the installed program) |

## Finding files

The words that Ctrl+F knows, and Ctrl+Shift+A for choosing in the list. All that is written has to fit.

| Written | Finds |
| --- | --- |
| `may report` | names with both words in them, in any order. Capitals do not matter |
| `"may report"` | names with just that in them |
| `*.pdf`, `img_????.jpg` | whole names: `*` is anything, `?` one character |
| `text:invoice`, `text:"two words"` | files with that in them, on one line. Capitals do not matter; two `text:` have to be in it both. Only in text and code, not in PDF, Word or archives. Only with Ctrl+F |
| `is:duplicate` | files that are there more than once, by their contents, whatever their names. Those that are the same are together, the largest first. Not empty ones, and not in archives or the Recycle Bin. Only with Ctrl+F |
| `type:pdf`, `type:jpg,png` | files with one of these endings |
| `type:folder`, `file`, `photo`, `video`, `music`, `document`, `archive`, `program`, `code` | what people call them |
| `size:10MB` | files that large or larger. `size:0` finds empty ones |
| `size:>1.5GB`, `size:<100KB`, `size:1MB..20MB` | between these sizes |
| `date:today`, `yesterday`, `week`, `month`, `year` | changed then, or in the last 7, 30 or 365 days |
| `date:2026`, `date:2026-05`, `date:2026-05-17` | changed in that year or month, or on that day |
| `date:>2026-05-17`, `date:<week`, `date:2024..2025` | after that, before that, between them |

Hidden files are found only when they are shown (`[view] hidden`). For `text:` files are read, which takes longer the more there are: `*.md text:invoice` reads only the first kind. Files
that are only online are never read, since that would download them; how many that were is said.
