# 0045: Words in files are found with `text:`

Follows [0031](0031-finding.md), which looked at names only.

## Decision

- **Only when it is asked for:** `text:invoice`, `text:"two words"`. Without it no file is opened, as before.
- **The rest of the text narrows down what is read.** `*.md text:invoice` opens only files of that kind, so it comes first, whatever the order it is written in.
- **A file that is only online is never read.** Its marks are looked at in the list of the folder, before it is opened and once it is open. How many files were left out for that, or since they could not be read, is said.
- **Only text:** UTF-8, UTF-16 with its mark, and the letters from before Unicode that this Windows has. What has a zero in its first 8 KB is none, and nothing more is read of it.
- **Not in archives, and not for choosing with Ctrl+Shift+A.** Both say so. The first would have to unpack everything, and the second is done on the thread of the window.
- **Nothing is written down,** and the index stays one of names.
- **The preview shows the first line with one of the words,** with them marked, and says its number. It may be anywhere in the file: `services/src/around.rs` reads as far as it has to, for 3 s at most, and the preview
  gets 256 KB from 200 lines before it. In a line that is very long it begins a little before the word. In a log of 334 MB the last line but fifty took 0.7 s, 2.3 s with a letter like ż.

## How

- `services/src/inside.rs` looks into one file, 128 KB at a time, so a file of any size takes the same room. Our own code reads plain bytes, so there is no helper.
- The eight threads that look through folders read the files too, 16 at a time and before the next folders, or a great many would wait. On a disk that spins there is one thread.
- It begins 250 ms after the last letter, since every letter is another search.

## Tried

This project with all that was built of it, 28 GB in 16,000 files: 0.6 s, 9.5 s the first time, when every program was still read 128 KB far. The files found were the same as those of `rg -uu -i -l`, one by one, for "wallpaper" (78) and for "żółw" (5).

## Known

- PDF and Word files are not looked into.
- A text that goes over the end of a line is not found.

Not tried: a hard disk, a server, a real cloud drive (a file marked like one is in the tests), Narrator.
