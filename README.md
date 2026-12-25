<div align="center">
<img src="assets/icon.svg" alt="" width="112">

# Mochi Files

A quick, calm file explorer for Windows 11, lit by your wallpaper.<br>
A companion to [Mochi Shell](https://github.com/barttob/mochi). It works without it too.
</div>

> [!NOTE]
> This is the beginning: Mochi Files shows folders and opens files. It does not copy, move, rename or delete anything yet.
> [ROADMAP.md](ROADMAP.md) says what comes next.

## Try it

You need Windows 11, [Rust](https://rustup.rs) 1.88 or newer and the MSVC build tools.

```powershell
cargo run --release -- C:\Users
```

| Key | What it does |
| --- | --- |
| Up, Down, Page Up, Page Down, Home, End | move through the list |
| Shift with those, or with a click | choose everything from there to here |
| Ctrl with those, then Space; or Ctrl with a click | choose one more, or one less |
| Ctrl+A, Escape | choose everything, nothing |
| Dragging in the list | choose what the frame touches; with Ctrl, as well as what is chosen |
| Enter, double click | open |
| Backspace, Alt+Up | the folder above |
| Alt+Left, Alt+Right | back, forward |
| Ctrl+L, Alt+D, or a click beside the path | type a path. `~`, `%TEMP%` and `shell:startup` work too; Tab completes a folder's name |
| Tab | to the places at the left, and back |
| Letters | the next name that starts with them |
| Ctrl+I | count how much is in the chosen folders |
| F5 | read the folder again |

Its settings are in `%APPDATA%\MochiFiles\files.toml` ([docs/config.md](docs/config.md)). Colours, corners, fonts and motion
are Mochi Shell's: change them there and this window follows at once.

## For developers

Start with [AGENTS.md](AGENTS.md). It is written for people and coding agents alike.

MIT licence. Thanks to [Arke](https://github.com/Koimsurai/Arke) and
[rustyfiles](https://github.com/gelenmedya/rustyfiles) for showing how good a file explorer can be.
