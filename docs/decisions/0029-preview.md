# 0029: Space shows what is in a file, and a helper looks into it

## Decision

- **Space on a chosen file shows it, over the list; arrows go on to the next while it is open.** Space, Escape or a click beside it closes it. On a file that is not chosen Space
  still chooses, and Ctrl+Space chooses or no longer, always. In the middle of a typed name Space stays a letter.
- **Codecs never run in the window.** `mochi-files.exe preview-helper` reads the file and answers with pixels or lines. One that does not answer in time is ended, and so is one that
  has had no question for a while. A damaged file can end the helper, never the window.
- **Pictures through Windows' codecs, turned as the camera was held; the pages of a PDF through Windows; text in UTF-8, UTF-16 or the PC's old letters; of everything else
  the thumbnail Windows has.** Nothing was added for it: whatever codecs the user installs work too.
- **A file that is only online is never opened for this.** It says so instead.
- **Nothing flashes.** The last file stays until the next one is there. After 300 ms the name changes and it says that it is looking.
- **The pages of a PDF are turned with Page Up and Page Down, the wheel, or two buttons.** The page shown stays until the next is there, and one that was passed is dropped. Another file
  begins at its first page.
- **Beside the list it is as wide as its edge is dragged** ([0036](0036-arranging.md)), and leaves room for the list, or for both of two folders where that can be. Pressed twice, the edge
  goes back to a share of the window.
- Sound and film are not played: that needs a player that runs outside the window, with controls. A film shows its thumbnail.

## How

- `window/src/logic/preview.rs` decides, `services/src/preview.rs` asks and answers, `windows/src/preview.rs` decodes. The helper makes pictures as small as they are shown, so that no more than
  that goes through the pipe.
- The answer belongs to a name and a date. One that comes too late is dropped, and a file that is written to is looked into again.
- The shell's painter keeps the last 16 pictures and cannot be told to forget one. `shell.rs` pushes a large one out with 16 of one pixel. That belongs in the
  shell's `paint.rs` some day.

## Tried

A manual of 111 pages: 35 to 57 ms for each turn of the wheel, page 31 after 20 presses at once without showing those between.

Photos of 24 megapixels: 76 to 103 ms from the key to the picture, 110 ms with starting the helper. 156 of them, one after the other: 29.1 MB at most, 27 MB once closed, from 17 MB before.
A photo taken sideways, a clear PNG, one of 192 megapixels, a damaged one, a PDF with two pages, three kinds of text, a program, a film, files marked as online only, and a helper made to hang.

Not tried: a real cloud drive, a PDF with a password, HEIC and raw photos, Narrator.

## Known

- Text in old letters is read as this Windows is set up. A Polish one is wrong on a PC set to English, as in Notepad.
