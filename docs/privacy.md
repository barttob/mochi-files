# Privacy

Mochi Files has no account, no telemetry and no ads. **It goes online only to look for a newer version, when
you ask for that.** If something is not listed here, Mochi Files does not do it.

## Going online

| When | What | Who hears of it |
| --- | --- | --- |
| You choose "Look for a newer version", or once a day with `[updates] daily = true` (off unless you switch it on) | reads two small files of the latest release | GitHub, as with any visit: your address on the internet and the time. Nothing about you or your files is sent |
| You choose "Update" after that | downloads the new version. It is installed only when its signature and checksum are right | the same |

Only the installed program does this, not one you have built yourself.

## Files elsewhere

A folder on a server, or in a cloud drive you set up in Windows, is read through Windows when you go there. Mapped network drives are
looked for when Mochi Files starts and when a drive comes or goes. While you type a path, the folder you have typed so far is
read for its names, on a server too.

A shortcut can say that its icon is on a server. Windows then asks that server for it when the shortcut comes into sight, as it does in
Explorer.

Copying or cutting files, or their paths, puts the paths on Windows' clipboard, where every program can read them. Mochi Files reads the clipboard only when
you paste.

Deleted files are in Windows' Recycle Bin. Mochi Files reads that list on this PC while you look at the bin, and keeps none of it.

## What it reads besides the folders you open

| What | Why |
| --- | --- |
| Mochi Shell's `mochi.toml`, and from the running shell which profiles apply | to look the same |
| Your wallpaper, Windows' dark mode and accent colour | for its colours |

Finding files (Ctrl+F) reads the names, sizes and dates in the folder and all below it, on a server too when the folder is on one. A file is opened only when you
look for words in files with `text:`, on this PC and with nothing kept of it; never one that is only online. Neither what you look for nor what is found is kept. Only with `[find] index = true` are the names kept: see below.

A file is read to show what is in it only when you press Space on it or choose "Look into it", and while that is open each one the cursor goes to. Nothing of
it is kept by Mochi Files. Of a film, and other files it does not know, it asks Windows for the thumbnail, which Windows may keep, as for Explorer. Files that are only online are
not opened for it. A film or song is played only when you press play, by Windows' own player, and nothing is noted of that.

A file that you open or look into in a ZIP or TAR file is unpacked into `%TEMP%\MochiFiles` for that. It is deleted when Mochi Files starts a day later or more.
The same goes for files that another program takes out of an archive, by dragging or pasting; those that were changed there since stay.
`mochi-files benchmark` makes a folder with empty files in `%TEMP%`, and deletes it at its end.
A `.tar.gz` that is unpacked or copied out of takes a file beside that folder for as long as the job goes on, which Windows deletes with its end.

With the preview beside the list (Alt+P) each file the cursor goes to is read in this way. In a grid the pictures, films, PDFs and songs in sight are too, for
their thumbnails; `[view] thumbnails = false` ends that.

## What it keeps on your PC

| Where | What |
| --- | --- |
| `%APPDATA%\MochiFiles\files.toml` | your settings |
| `%LOCALAPPDATA%\MochiFiles\tabs.txt` | the tabs of the last window: their folders (both, when there are two side by side), order, whether they are in columns, and the names you gave them, as plain text. `[tabs] restore = false` keeps none and deletes the file. `tabs.unreadable` beside it is one that could not be read |
| `%LOCALAPPDATA%\MochiFiles\views.txt` | the last 500 folders you chose a view or an order for, with that, and which columns lists have, as plain text. `[view] remember = false` keeps none and deletes the file. `views.unreadable` as above |
| `%LOCALAPPDATA%\MochiFiles\favourites.txt` | the folders you put in the sidebar and what you call them there, as plain text; and once you have arranged the sidebar or the bar, the paths of your own folders and drives in their order, those you took out, the names of the buttons, and how wide you made the preview. With no favourites left and everything as at first the file is deleted. `favourites.unreadable` as above |
| `%LOCALAPPDATA%\MochiFiles\window.txt` | where the window was on each of the last 20 sets of screens: their places, sizes and scales, and the window's. `window.unreadable` as above |
| `%LOCALAPPDATA%\MochiFiles\unfinished` | while files are copied, moved or packed: where from and where to, so that it can be put right after a crash. Each file goes when its job ends; after a crash, once everything has its place |
| `%LOCALAPPDATA%\MochiFiles\jobs.txt` | only with `[shell] jobs = true`: what is being copied, moved or deleted just now and where to, in one line of plain text. Empty when nothing is. Switching it off deletes the file |
| `%LOCALAPPDATA%\MochiFiles\names` | only with `[find] index = true`: a file for each drive with the names, sizes and dates of all files and folders on it that you may see, with no text from inside them. **Whoever can read your files can read this list too.** Setting it back to `false` deletes them |
| `%LOCALAPPDATA%\MochiFiles\crashes` | when Mochi Files ends by itself: the time, the version, and where in the program it happened. The words of the mistake may name a file. The last 20 are kept. **Nothing sends them**; each says where to, if you want to |
| `%LOCALAPPDATA%\MochiFiles\update-check.txt`, `update` | when a newer version was looked for last, and a downloaded one until it is installed |

It keeps no other list of the folders and files you open. Windows, and the programs you open files with, may keep their own.

While Mochi Shell runs, "Add to Pocket" and "Pin to Box" give it the paths, which it keeps. When a long job is over and another window is in front, the shell
gets the line that shows in its Blob, with the name of the file or how many there were; `[shell] peek = false` ends that.

"Do it as administrator" starts Mochi Files once more with those rights, after Windows has asked you, for that one job. The two talk through
pipes with a name made up each time, which only programs of your own account and administrators on this PC could use, and only that one does.

Only when folders are to open with Mochi Files instead of Explorer, and only while its first window is open: Windows tells it of each key that is pressed anywhere, so that it can take Win+E. It
looks for that alone, and passes on and forgets everything else at once.

A Mochi Files started while its window is open tells that window which folder to show, through a pipe that only programs of your own account
on this PC can use.

Removing Mochi Files leaves these files unless you say otherwise there. `docs/system-changes.md` has what installing changes in Windows.
