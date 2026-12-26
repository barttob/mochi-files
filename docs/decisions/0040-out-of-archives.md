# 0040: Files go from an archive to other programs when those take them

## Decision

- **Files in an archive are dragged and copied to other programs like any others.** Those know no path in an archive, so they are given paths in `%TEMP%\MochiFiles`.
- **Nothing is unpacked before somebody wants it:** at the moment a drag is let go of over another program, or when one asks the clipboard for the files. Looking, dragging about and changing one's mind cost nothing.
- **Within Mochi Files they still come right from the archive,** as a job with progress, stop and undo.
- **They can only be copied.** Another program is never told that it may move them, and an archive is never changed.
- **All of them arrive or none.** When one cannot be unpacked, the drop is called off and the window says why.

## How long that takes

- **Dragged:** the window goes on while it unpacks, says how far it is after 0.3 s, and Escape stops it.
- **Pasted:** the other program waits, and the clipboard is taken for everybody until then. So this is offered up to 256 MB. Above that only Mochi Files can paste them, which is said when they are copied. Dragging has no limit.

## What becomes of the copies

- A folder in `%TEMP%\MochiFiles` for each time. It goes when Mochi Files starts a day later or more.
- **One in which something was written stays.** A program that opens what is dropped on it works on that copy, and its user may have saved there. It is known by a file with a date after the folder was made.
- They can be written to, unlike a file that is opened from an archive: a copy that Explorer makes would be read-only too.

## Instead of

- **Unpacking at once:** gigabytes for a drag that ends where it began.
- **Files as streams** (`CFSTR_FILECONTENTS`), as Explorer's own ZIP folders have them: nothing in `%TEMP%`, but many programs take only paths.

## Tried

PowerShell, as another program, pasted folders and files out of a ZIP file, twice, and got nothing once the archive had become another. What happens at a drop is tested by its parts.

Not tried: a drag with a real mouse into Explorer, a browser or a mail program, and pasting in Explorer.

## Known

- A program that looks whether files are there while they are still over it finds nothing yet, and may refuse them.
- When Mochi Files closes, what it had copied out of an archive is no longer on the clipboard.
- A program that keeps a history of the clipboard may ask for the files at once, which unpacks them.
