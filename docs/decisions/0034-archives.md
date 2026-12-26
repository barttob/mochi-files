# 0034: ZIP files open like folders to look into and copy out of, and are never written to

TAR files, and making ZIP files, came with [0039](0039-packing.md).

## Decision

- **A ZIP file opens in the window like a folder,** with a path that goes on in it: `D:\a.zip\photos`. Rows, grid, preview, search, sizes, tabs and typed paths work as elsewhere.
  `[view] archives = false` leaves ZIP files to their program.
- **Nothing in it can be changed,** and the window says so. Writing into an archive means writing all of it anew, and a mistake there costs everything in it. The jobs refuse it as well as the window, so
  that no way leads around.
- **Unpacking is copying.** "Unpack it here", and Ctrl+C in the archive and Ctrl+V elsewhere, are the jobs of [0017](0017-copying.md) and [0018](0018-taken-names.md): under a waiting name first, whole or not
  at all, asking where a name is taken, with pause, stop and undo.
- **What is unpacked has one folder around it, not two and not none:** the one that the archive has, or else one with its name.
- **The reader is this program's own** (`services/src/archive/`), about 1,100 lines without `unsafe`. No dependency.

## What an archive may not do

- Lead out of the folder: `..`, drives and the start of a path are left out of names, and signs that Windows does not take become `_`. Links in it come out as small text files.
- Take the place of a file: of two with the same name the second is `x (2)`, as everywhere here.
- Fill the drive: a file that is larger than the archive says ends there.
- Come out damaged without a word: the sum of every file is checked.
- Lose that it is from the internet: Windows' note of that goes to every file, so that Windows still asks before a program from it starts.

A file opened in an archive is a copy in `%TEMP%\MochiFiles`, which cannot be written to, so that nobody's changes are lost with it. It goes after a day. Programs are not started from there: they miss what is
beside them.

## Tried

Archives by Python, Windows' `tar`, PowerShell and Explorer, with 306 files: every byte the same. One of 2.3 GB by Explorer, which is Deflate64: the same, 9.1 s, about 250 MB a second. The list of 316 entries takes 1 to 10 ms.
Cut off after every byte, and with bytes and bits turned: an error, or files that fail their sum, never a crash. In the window: going in and out, preview, search, copying out, unpacking, undo.

Not tried: opening a file from an archive with its program, a ZIP on a server or only online, archives of several hundred thousand files, Narrator.

## Known

- Files with a password, in several parts, or packed with anything but Deflate say so and are not unpacked.
- Files copied in an archive can be pasted in Mochi Files only, and cannot be dragged. Other programs would need them unpacked first.
- An archive in an archive opens with its program.
- The window does not follow changes of an archive by itself; it reads it again when it comes to the front, or with F5.

## Instead of

- **The crate `zip`** with `flate2` or `miniz_oxide`: 10 to 20 crates more to trust, most of it for writing and for ways of packing that hardly occur.
- **Windows' own ZIP folders** through its shell: another program's code, in a helper, slow with many files, and it says nothing of damaged ones.
- **`tar.exe`,** which comes with Windows and knows 7z and RAR too: a way to those later, as a helper. It cannot be asked file by file.
