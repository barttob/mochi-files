# Mochi Files: guidelines

## What this is

A file explorer for Windows 11, native Rust, one small program. Faster than Explorer, easier to use, made to the user's
liking, and part of the Mochi family: it looks and behaves as if it were a part of Mochi Shell, while being a program of its
own. Ideas come from Arke and rustyfiles (`docs/inspiration.md`); **Arke's code must not be copied** (AGPL).

Read before working: this file, then `docs/design.md` for anything seen, `docs/files.md` for anything that touches files or
Windows' shell, `docs/mochi.md` for the shared code. `ROADMAP.md` says what comes next and `docs/decisions/` why things are as
they are.

**What works now:** one window for all folders, which opens where it was on the screens there are, with tabs in the title strip or the sidebar that come back
after a restart, each with one folder or two side by side. It reads folders off the interface thread, follows their changes in
place, sorts, goes back, forward and up, goes to typed paths, opens ZIP and TAR files like folders and makes ZIP files, has a window for its settings, has its sidebar and bar arranged by dragging, shows folders as rules say, shows what takes room as a picture, finds files here and below, at once with an index if the user wants one, and those that are there more than once, shows rows (with columns to
choose, move and widen) or a grid as each folder remembers it, or folders beside those that hold them, finds names by typing, chooses several, scrolls smoothly, opens files, lists the user's folders,
favourites and drives, shows icons of programs and shortcuts, counts what is in folders, shows what is in a file with Space or beside the list, plays films and songs there, and small pictures of that in a grid, tells screen readers what it shows, follows Mochi's look live, and
follows `files.toml`. It makes new folders
and files, copies, moves and renames them, many at once too, and deletes them to the Recycle Bin, with undo, or for good after a question; it never
replaces one without asking. Files are dragged within it, to other programs and from them. Everything it can do is in one list, on Ctrl+K and in short on a right click, with shortcuts the user can change. Installed, it can open folders in place of Explorer. It shows the Recycle Bin, puts files back from it and empties it. With Mochi Shell it adds to Pocket, pins to Box and tells of long jobs in the Blob. Everything else is in the ROADMAP.

## Never lose a user's file

This rule goes before every other one, speed included.

- Never overwrite, merge or replace without having asked. Create with `create_new`; on a clash, ask or take a free name.
- Delete goes to the Recycle Bin. For good only when the user said so in those words, or there is no Recycle Bin and they
  agreed.
- A move across drives is a copy, a check, then a delete, in that order. A cancelled or failed one leaves the original
  whole and says what is where.
- Everything that changes files can be undone, or says beforehand that it cannot.
- Changes go through `services/src/change.rs`, whose `Board` orders them, and `files_windows::change`. Never `std::fs::rename`: it replaces
  what is there ([0015](docs/decisions/0015-changing-files.md)).
- Code that changes files is tested in a folder of its own under `%TEMP%`, with the hard names in `docs/files.md`. Never try it on
  the user's real folders.

## How it is built

```
Windows ──event──▶ window/shell.rs ──key, click──▶ State (window/logic.rs, pure) ──Ask──▶ Desk (services/)
                        ▲    │                                                              │ a thread for each job
                        │    └─State─▶ view::look (pure) ─DrawOps─▶ Painter                 │
                        └───────────────── Waker, News ◀────────────────────────────────────┘
look/ ──Theme──▶ window/shell.rs          mochi.toml, wallpaper, Windows ──▶ look/
```

- **`State` holds everything shown.** Events change it, `view::look` draws it whole each time, and only rows in sight are laid
  out. What has to happen outside comes back as an `Ask`. Never do work in `logic.rs` or `view.rs`.
- **The tab shown is the `State`**; the others wait in `State::tabs` with theirs, and nothing works for them.
- **Of two folders side by side the one in use is the `State`**, and the other is in it (`State::other`). What a function does to the
  window and not to one folder has to reach both: see `each` in `logic/panes.rs`.
- **A line may hold several entries.** Go from an index to a line and back through `across`, `at` and `lines_on` in `logic.rs`.
- **Every read has a number.** An answer that is not the latest is dropped. A server that hangs holds up its own thread only.
- **Rows shown are the old folder's until the first part of the new one is read**, so nothing flashes; `State::is_arriving` keeps
  them from being opened.
- **Rows have a surface of their own**, which cuts them off at the list's edges, and only a surface whose drawing changed is painted.
  What moves is moved by `frames.rs`, whose thread is there only while something does.
- **An action is its key.** Whatever can be done goes into `logic/actions.rs` too, with other words for it, and its name and usual key into
  `core/src/keys.rs` and `docs/config.md` ([0022](docs/decisions/0022-actions.md), [0027](docs/decisions/0027-shortcuts.md)). Windows sends Ctrl, Shift and Alt as keys of their own first: test keys that way.
- **A name can be a way.** What a search has found is an `Entry` whose `file_name` is the path below the folder. Go from a path to a row with `State::name_of`, never with
  `Path::file_name` ([0031](docs/decisions/0031-finding.md)).
- **The cursor belongs to a name, not a place.** After a refresh or a change it is on the same file, or on what took its place.
  What is chosen goes with its files too, and nothing is ever chosen in place of one that is gone.

| Path | What |
| --- | --- |
| `app/` | `mochi-files.exe`: arguments, `render`, `benchmark`, the roles of the helpers (`icons-`, `bin-`, `shell-`, `preview-`, `play-`, `thumbs-`, `index-` and `admin-helper`), icon and manifest |
| `core/` | `files-core`: entries, their order and their changes, history, sizes, `files.toml`. No Windows, no I/O |
| `services/` | `files-services`: `Desk` (work off the interface thread), reading and following a folder, ZIP and TAR files (`archive/`), places, the icon helper, counting, the files of tabs, views, favourites and the window's place, the pipe that makes it one window |
| `windows/` | `files-windows`: this program's own Windows calls: known folders, opening files, the folder watch, icons, dates, screen readers, clicks in the title strip |
| `window/` | `files-window`: `logic.rs` (state; tabs, panes, columns of folders, headings, places and actions in `logic/`), `view.rs` (drawing and hits), `shell.rs` (the window), `stand.rs` (where it is), `frames.rs` (motion), `aloud.rs` (the window in words), `settings/` (the settings window, `mochi-files settings`), `sizes/` (what takes room, `mochi-files sizes`) |
| `fresh/` | `files-fresh`: the installer and uninstaller, opening folders instead of Explorer, signed updates, making releases, crash reports |
| `look/` | `mochi-look`: Mochi's theme, live |
| `mochi/`, `reference/` | From Mochi Shell. **Never edit**; see `docs/mochi.md` |
| `assets/` | `make.py` makes the icon. Never edit its output |

Where to look in `reference/` before writing something new:

| For | See |
| --- | --- |
| Lists with a filter, an action list on Ctrl+K, key caps | `reference/surfaces/pop/` |
| An app window with settings, lists that drop down, dragging | `reference/tools/tune/kit.rs`, `dropdown.rs` and `settings/` beside it |
| Grids with previews | `reference/surfaces/flip/view.rs` |
| Drag and drop, in and out | `reference/services/pocket/`, `mochi/core/mochi-windows/src/dragdrop.rs` |
| Pictures of files, small | `reference/services/thumbs.rs` |
| Files that must not tear | `reference/services/store.rs` |
| A pipe that answers commands | `reference/services/commands/`, `reference/app/src/roles/run.rs` |
| Installer, updates, crash reports | `reference/tools/fresh/` |

## Commands

```powershell
cargo run -- D:\some\folder                          # the window
cargo run -- D:\some\folder --config test.toml       # without touching the real settings and tabs
cargo run -- render --scale 150 [--light]            # the looks as PNGs in target\render: look at them after a visual change
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p files-core -p files-fresh -p files-services -p files-window -p files-windows -p mochi-files -p mochi-look
scripts/measure.ps1 [-Record]                        # memory, processor, size and start against the budgets
target\release\mochi-files benchmark | Out-Host      # speed and memory against the budgets, see docs/benchmarks.md
scripts/screenshots.ps1                              # the pictures in README.md
scripts/release.ps1 -Notes "..."                     # a signed release in dist\, published by nobody
scripts/version.ps1                                  # the version that the next release gets
scripts/sync-mochi.ps1 -From <checkout of Mochi>     # the shared code
```

**Branches and releases ([0046](docs/decisions/0046-releases.md)).** Work on `dev`, never on `main`. Every push to `main` that passes CI is published as the next
version, so merge `dev` into `main` only when the user asks for a release. The version counts itself from `Cargo.toml` and the tags; a new series starts by
changing `Cargo.toml`, for example to `0.2.0`. A push to `dev` publishes a preview installer.

## Budgets

| What | Limit |
| --- | --- |
| Start to the first frame | 200 ms |
| A folder of 100,000 files, from the key press to the sorted list | 250 ms |
| Work on the interface thread for one event | 8 ms |
| Memory, one window with an ordinary folder | 40 MB |
| Memory for each 100,000 files listed | 30 MB |
| Processor, idle | 0.1% |
| Program | 10 MB |

## Code conventions

The shell's, unchanged (`reference/mochi-guidelines.md` has them at length):

- Every file opens with a one-sentence `//!` doc that says what it is for. rustfmt with `rustfmt.toml`; clippy without a
  warning. Rust 1.88 or newer, edition 2024, MSVC, Cargo only.
- `unsafe` is forbidden in every crate but the two Windows ones, and WinRT calls count as Windows calls. See
  `docs/mochi.md` for where a new Windows call goes.
- **Pure where it decides, thin where it acts.** What to show and what a key means are plain functions and structs with
  tests. Windows, threads and files are at the edge.
- **The interface thread never waits**: no file, network, registry, process or COM call that can block. Work runs on a
  named thread, sends its news through a channel and wakes the window (`Waker`).
- A window handler that is busy gets no nested events. After `destroy()` call `window::quit()` yourself
  (`mochi/core/mochi-windows/src/window.rs`, `dispatch`).
- Dependencies: `windows`, `windows-core`, `windows-numerics`, `serde`, `toml`. Anything else needs a decision record that
  says what it costs in size, time to build and trust. No web view, no async runtime, no GPUI or other UI framework.
- Sizes are DIPs until they are drawn. Off means off.
- Comments say why, not what, in plain English. British spelling, in the code too (`colour`, `centre`, `minimise`).
- Tests guard behaviour someone would miss, with real cases and edges. None for wiring or for what a type already says.
- Commit subjects are written for users, since they become the release notes: "Folders open in the background with a
  middle click". Start one with `Internal: ` when users would not notice.

## A change is finished when

- it does one thing, and what it decides has tests;
- switched off, it creates no window, thread, timer or hook;
- it works at 100, 150 and 200% and on two screens with different scales;
- it works with the keyboard alone and with animations off;
- what is new in the window is in `aloud.rs` too, with a name that says enough when heard;
- a new setting has a default, a check that names its line, a test, and its place in `TEMPLATE`, `core/src/settings.rs` and `docs/config.md`;
- whatever goes online or is stored is in `docs/privacy.md`, in the same change;
- no budget is broken, and the ROADMAP's box is ticked only for what was tried.
