# 0041: Films and songs play in the preview, by a helper that sends pictures

Follows [0029](0029-preview.md), which left this out because it needs a player outside the window.

## Decision

- **Nothing plays by itself.** Space shows a film as before; Ctrl+Space, the button or "Play it" on Ctrl+K plays it, and lets it wait. A preview that makes a sound while someone goes through a folder is
  worse than one more key.
- **It ends with the file.** Another file, another folder, closing the preview: silent at once. Opening the file in its own program lets it wait.
- **Shift+Left and Shift+Right go 5 seconds,** the time bar goes anywhere. The arrows alone still go to other files.
- **How loud it is belongs to Windows' mixer,** where this program has a line of its own while it plays.

## How

- `mochi-files.exe play-helper` has Windows' media engine (`files_windows::play`), which does sound, time and formats: whatever codecs the user installs work. A film that makes one crash or hang ends the
  helper, never the window. `services/src/play.rs` starts it with the first press of the button, and ends it with the film.
- **Each picture comes as pixels, as large as it is shown, 1280 at most.** The window keeps the newest only, so when it is slow it misses some and nothing piles up.
- **The window shows them on a surface of their own** (`Screen` in `shell.rs`), so that a picture costs no drawing of anything else. Where a question or menu lies over the film, it is drawn below that with
  everything else.
- **The graphics card decodes** when there is one. Without, the processor does.
- The file is read through a stream of ours, so any name works, and it can be renamed, moved and deleted while it plays.
- **On a PC with nothing that makes a sound** Windows' engine refuses at first. The helper then opens the file once more as muted, so a film can be seen. A song cannot be played there.
- `mfplat.dll` is loaded by the helper alone; linked, every start of the window would load it.

## Instead of

- **A video layer straight from the player into the window,** without copying. It is what a player should do, and needs the compositor, which `mochi-windows` keeps to itself. If the shell ever offers it, only `Screen` has to
  change.
- **A window of the player over ours.** It lags behind when the window is moved, and lies over menus.
- **Libraries such as FFmpeg or VLC.** Ten times the size of this program.

## Tried

On an i5-14600K with its graphics, percent of one core:

| | Window | Helper | Helper without the card |
| --- | --- | --- | --- |
| 1920 × 1080, 30 pictures a second | 16 | 10 | 44 |
| 3840 × 2160, 60 a second | 25 | 18 | 369 |
| the same in a window of 1900 × 1000 | 51 | 22 | |
| a song | 2 | 0.4 | |

The first picture comes after 80 to 360 ms. The window takes 65 MB at most while a film plays in a large window, and 30 to 40 MB after that; the helper 120 to 300 MB, which end with it.

MP4, MKV, WebM, MP3, FLAC, Ogg and M4A; upright films and those turned by the camera; cut off and other damaged files; the end and again from the start; the time bar; a question over the film; the edge of the
preview dragged; the film deleted while it played; the helper killed. All of it muted (`MOCHI_FILES_SILENT`), with test films.

Not tried: how it sounds, a real keyboard, a laptop without a graphics card, 150 and 200%, HEVC and AV1, films with copy protection, Narrator.
