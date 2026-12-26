# 0030: A grid shows what is in pictures, and the preview can stay beside the list

## Decision

- **In a grid, pictures, films, PDFs and songs with a cover show that instead of an icon.** Tiles are 124 × 156 now, for a picture of 96: at the 48 of before nobody
  tells one photo from another. Rows and columns keep their icons. `[view] thumbnails = false` ends it, and then nothing runs for it.
- **Windows' thumbnails first, then our own.** Windows keeps those it has made, for Explorer too, so the second visit is fast. This program stores none on the disk.
- **A helper of its own finds them** (`mochi-files.exe thumbs-helper`), by the same queue as icons (`services/src/icons.rs`): what came into sight last comes first, and a folder that was left is
  given up. A film that takes long holds up no icon.
- **What is only online is never read,** told by its mark when the folder is read and once more in the helper.
- **Alt+P shows the preview beside the list, as in Explorer.** It is the one of [0029](0029-preview.md) in another place: it follows the cursor, takes no keys, and Space makes it large.
  `[view] preview = true` has it there from the start. Where the list would have less than 260 it is hidden.

## Limits

About 4 MB of pictures are kept beside those in sight, and 1 MB behind the helper. Through 302 files three times and with the preview beside them: 35.9 MB. With 9 MB more kept it was
41 MB, over the budget. On a large screen at 200% those in sight alone may take more than that.

## Tried

At 100%: 24 photos of 24 megapixels in sight after 1 s the first time and 0.2 s the second. The window's thread was busy for 7 ms at most while scrolling.

Not tried: 150 and 200% in a real window, a real cloud drive, a server, HEIC and raw photos, Narrator.

## Known

- The shell's painter keeps 16 pictures, so with more in sight every one is scaled and sent again when the list is drawn. It is fast enough, but belongs changed there.
- The width of the preview goes with that of the window and cannot be dragged yet.
- Alt+P holds until the window closes, or until `files.toml` is changed.
