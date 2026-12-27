# 0039: ZIP files are made here too, and TAR files open like folders

## Decision

- **"Pack it into a ZIP file"** on a right click and Ctrl+K makes one beside what is chosen, named after it, or after the folder when several things are chosen. A name that is taken gets a number.
- **It is a job like copying** ([0017](0017-copying.md)): under a waiting name first, whole or not at all, with pause and stop. Undo puts the archive into the bin. The originals are never touched.
- **An archive that is there is still never written to** ([0034](0034-archives.md)). Nothing can be added to one.
- **`.tar`, `.tar.gz` and `.tgz` open like folders** and are unpacked as ZIP files are. They are not made.
- **Both are this program's own code,** without `unsafe` and without a dependency, beside the reader of 0034.

## Why a mistake in the packer cannot cost a file

People delete the originals once there is an archive. So:

- Every part of 512 KB is unpacked again, by the reader, and compared before it is written. One that came out wrong would be stored as it is instead.
- The list is read again from the finished file and compared, and the file is on the drive before it gets its name.
- One file that cannot be read ends the whole job, and says which one.

## TAR files

- A packed one has no list, so all of it is unpacked to know what is in it. That is remembered for the last one.
- The first file out of one costs unpacking what is before it. When a job wants more, all of it goes into a file in `%TEMP%` that Windows deletes as soon as the job is over.
- Links in one come out as small text files, as from a ZIP file. A second name of a file is that file again.
- A plain TAR file has no sums: damage in the bytes of a file cannot be noticed. In a packed one it is.

## Tried

| 708 MB, 433 files | Time | Size |
| --- | --- | --- |
| packed here, eight threads, compared | 4.3 s | 147.9 MB |
| Windows' `tar`, to ZIP | 9.9 s | 147.1 MB |

Unpacked by Python, Windows' `tar` and PowerShell: every byte the same. The other way round, TAR files by Windows and Python (GNU and PAX) and ZIP files by Windows: the same. In the window: packing, progress, stop, undo, looking into a `.tar.gz` and unpacking it.

Not tried: a file above 4 GB (only its numbers, in a test), an archive on a server, Explorer opening one of ours, Narrator.

## Known

- Links are left out of a ZIP file, and it is said how many. So are streams, for which a ZIP file has no place.
- Files that are only online are fetched to be packed.
- No passwords, and no choice of how small.
- `.tar.xz`, `.tar.zst`, `.tar.bz2`, 7z and RAR do not open. Each needs a decision of its own: a dependency, or `tar.exe` as a helper.
