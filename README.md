<div align="center">
<img src="assets/icon.svg" alt="" width="112">

# Mochi Files

A quick, calm file explorer for Windows 11, lit by your wallpaper.<br>
A companion to [Mochi Shell](https://github.com/barttob/mochi). It works without it too.<br>
**[Website](https://barttob.github.io/mochi-suite/#files)**
</div>

> [!NOTE]
> This is an early version. It never replaces a file without asking, and is tested hard for that, but few people have used it yet: keep a copy of what matters.
> [ROADMAP.md](ROADMAP.md) says what comes next.

![A folder of pictures as a list](docs/screenshots/list.png)

| Two folders side by side | Other names for many files | Everything it can do |
| --- | --- | --- |
| ![Two folders](docs/screenshots/two.png) | ![Renaming many](docs/screenshots/many.png) | ![The list of actions](docs/screenshots/actions.png) |

The pictures are drawn by the program itself, with sample files.

## Try it

Download `MochiFilesSetup.exe` from the [latest release](https://github.com/barttob/mochi-files/releases/latest) and run it. It installs for you alone, without an administrator's rights; Settings, Apps
removes it again. The program has no certificate, so Windows may warn that it does not know it: "More info", then "Run anyway".

Want Mochi Shell and Mochi Tiles too? The [Mochi Suite installer](https://github.com/barttob/mochi-suite#install) installs whichever of the three you choose, all at once:
[`MochiSuiteSetup.exe`](https://github.com/barttob/mochi-suite/releases/latest/download/MochiSuiteSetup.exe).

To build it yourself you need Windows 11, [Rust](https://rustup.rs) 1.88 or newer and the MSVC build tools.

```powershell
cargo run --release -- C:\Users
```

`cargo run --release -- install` puts it into the Start menu.

| Key | What it does |
| --- | --- |
| Up, Down, Page Up, Page Down, Home, End | move through the list |
| Shift with those, or with a click | choose everything from there to here |
| Ctrl with those, then Ctrl+Space; or Ctrl with a click | choose one more, or one less |
| Space | show what is in the chosen file: a picture, text, a PDF, a film. Arrows go on to the next, Page Up and Page Down read on, Space or Escape closes it |
| Ctrl+Space, while that is shown | play the film or song, or let it wait; Shift+Left and Shift+Right go 5 seconds |
| Alt+P | keep that beside the list |
| Ctrl+A, Escape | choose everything, nothing |
| Ctrl+Shift+A | choose by typing: `*.jpg`, `type:pdf`, `size:>10MB`, `date:week`. Enter keeps the choice, Escape brings back the last one |
| Ctrl+K, then "others" | choose everything that is not chosen instead |
| Ctrl+H | show hidden files, or no longer |
| Dragging in the list | choose what the frame touches; with Ctrl, as well as what is chosen. Begin beside a name, not on it |
| Dragging by a name | take what is chosen into a folder, a tab, a place, the other folder or another program. Within a drive it moves, elsewhere it is copied; Shift moves, Ctrl copies, Escape gives up. A folder or tab opens when you rest on it |
| Dragging a folder between two favourites or below the places, Ctrl+Shift+D | keep it in the sidebar; the keys take the chosen folders, or the one shown |
| On a favourite: dragging, or Ctrl+Up, Ctrl+Down | move it |
| On a favourite: a right click, or F2, Delete | rename it in the sidebar, remove it from there. The folder itself stays as it is |
| Enter, double click | open |
| F2 | another name for the file under the cursor. Enter takes it, Escape does not |
| F2 with several chosen | other names for all of them: find and replace, or a new name such as `Kyoto {01}`, with `{date}` and `{name}` for the date and the old name. Every new name is shown before; one Ctrl+Z takes all back. Works on what Ctrl+F has found too, in as many folders as it is |
| Ctrl+Shift+N, Ctrl+Shift+F | a new folder, a new text file |
| Ctrl+C, Ctrl+X, Ctrl+V | copy, cut and paste files, also from and to Explorer. Where a name is taken it asks; what you replace goes to the Recycle Bin, and folders can be merged |
| Ctrl+P, Ctrl+. | while files are copied: pause or go on, stop |
| Drag a place in the sidebar, or a button beside the path | puts it elsewhere; a button dragged away is off the bar |
| Ctrl+K, then drag a line onto the bar, or Ctrl+B | gives that a button of its own |
| Ctrl+, | settings, and the shortcuts for all of this |
| Ctrl+K | everything that can be done with what is chosen, or with the folder. Type to find it: "path", "sort size", "terminal" |
| Enter on a ZIP or TAR file | look into it like a folder: Space, Ctrl+F and Ctrl+C work in it, nothing in it is ever changed. Drag files out of it to other programs. Ctrl+K, then "unpack" unpacks it beside itself |
| Ctrl+K, then "pack" | makes a ZIP file of what is chosen, beside it |
| Ctrl+K, then "pocket" or "box" | while Mochi Shell runs: put files into Pocket, pin a program or folder to Box |
| A right click, the menu key, Shift+F10 | the same in short. Letters look among everything; "More from Windows" has Windows' own menu |
| Ctrl+Shift+C | copy the paths of what is chosen, or of the folder, as text |
| Alt+Enter | the properties of what is chosen, or of the folder |
| Ctrl+J | everything that is going on, each to be paused or stopped |
| Ctrl+R | when something did not go, as with a file open in another program: try again; without the rights: do it as administrator, after Windows has asked |
| Delete | what is chosen goes to the Recycle Bin |
| Recycle Bin in the sidebar | what was deleted, on all drives, the last first. Enter puts back what is chosen, Space looks into it, Delete deletes it for good after a question. Files dropped on it are deleted. A right click on it, then "Empty", shows what is in it and asks |
| "Put into place" (Ctrl+R) in the footer, after a crash or when the power went | sees to files that a copy or a move had left half way. Ctrl+K has it too |
| Shift+Delete | delete it for good, after a question. This cannot be undone |
| Ctrl+Z, Ctrl+Y | undo the last of these changes, do it again. What was deleted for good stays gone |
| Ctrl+Enter, middle click | open a folder in a tab of its own |
| Ctrl+T, Ctrl+W, Ctrl+Shift+T | a new tab, close this one, bring back the last one closed |
| Ctrl+N | another window on this folder; its tabs are not kept |
| Ctrl+Shift+2, Ctrl+Shift+6, a button after the path | a grid of large icons, rows with details. Each folder keeps its own |
| Ctrl+Shift+3, the same button | in columns: the folders that hold this one at its left, the one under the cursor at its right. Stays until you choose another view |
| Left, Right, or a click in another column | in columns: out to the folder at the left, into the one at the right |
| A click on a heading | sort by it; again for the other way round |
| Dragging a heading, or its left edge | move that column, make it wider; a double click on the edge makes it as it was |
| Ctrl+Shift+H, a right click on a heading | choose the columns, their order and width |
| Ctrl+Shift+S, the button after the path | two folders side by side, or one again |
| F6 | the other of the two |
| Shift+F5, Shift+F6 | copy, or move, what is chosen to the other of the two |
| Ctrl+Tab, Ctrl+Shift+Tab | the next tab, the one before |
| Ctrl+Shift+Page Up, Ctrl+Shift+Page Down, dragging | move this tab |
| Ctrl+Shift+P, a click on its icon | pin this tab, or no longer |
| Ctrl+Shift+R, double click on it | name this tab |
| Backspace, Alt+Up | the folder above |
| Alt+Left, Alt+Right | back, forward |
| Ctrl+F, or the magnifier | find files here and below while you type. `*.pdf`, `type:photo`, `size:>10MB` and `date:week` work too, and `text:invoice` finds words in text files, and Space shows the line: see `docs/config.md`. Enter goes to the list, Escape ends it. `[find] index = true` makes it instant |
| Ctrl+K, then "duplicates" | find files that are here or below more than once, by their contents. "Choose all but one of each" chooses the rest, and Delete puts them into the Recycle Bin. The last one of a file goes only after a question |
| Ctrl+K, then "open folders" | in the installed program: folders open here instead of in Explorer, from other programs too, with Win+E while a window is open. The same line takes it back |
| Ctrl+L, Alt+D, or a click beside the path | type a path. `~`, `%TEMP%` and `shell:startup` work too; Tab completes a folder's name |
| Tab | to the places at the left, and back; of two folders side by side to the other one first |
| Letters | the next name that starts with them |
| Ctrl+I | count how much is in the chosen folders |
| Ctrl+Shift+I | what takes room in the folder, as a list and a picture; double click to go in, Ctrl+Enter to see it here |
| F5 | read the folder again |

Ctrl+, opens its settings. They are kept in `%APPDATA%\MochiFiles\files.toml` ([docs/config.md](docs/config.md)): among them another
shortcut for whatever you like. Colours, corners, fonts and motion
are Mochi Shell's: change them there and this window follows at once.

## For developers

`mochi-files benchmark | Out-Host` measures its speed and memory on your PC; [docs/benchmarks.md](docs/benchmarks.md) says what each line means.

Start with [AGENTS.md](AGENTS.md). It is written for people and coding agents alike.

MIT licence. Thanks to [Arke](https://github.com/Koimsurai/Arke) and
[rustyfiles](https://github.com/gelenmedya/rustyfiles) for showing how good a file explorer can be.
