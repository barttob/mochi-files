# 0005: Icons from a helper process, one question at a time over its standard input and output

## Decision

- **Only programs, shortcuts and folders with their own show Windows' icons.** Everything else keeps the icon font's, which belongs to
  the family's look and costs nothing. A program or folder that only has the icon all others have keeps the font's too.
- **The helper is this program again** (`mochi-files.exe icons-helper`), because drawing an icon may run other programs' code. It starts
  with the first icon needed and ends when nobody has asked for 10 seconds.
- **Its standard input and output carry the questions**, not a named pipe: no name that another program could take, no rights to
  set, and it ends by itself when the window does. A job ends it when it hangs and the window is killed.
- **One question at a time, 3 seconds for each.** After that the helper is ended, that file keeps the font's icon, and the next question
  starts a new helper. After three failures in a row there are no more until the program starts again.
- **The last ones asked for come first**, and those of a folder left behind are dropped. While one scrolls, what is in sight matters.
- **Icons are asked for at the size they are drawn at**, so nothing is scaled. Another screen scale asks again.

## Limits

- Until its icon is there, a file shows the font's; the first ones of a folder take as long as the helper takes to start.
- `mochi-windows` keeps 16 scaled pictures at a time and begins anew beyond that. With more different icons in sight they are made again
  for each frame. That was not slow (below), and the number is the shell's to change.
- Windows gives a few of the user's folders, such as Links, an icon of their own that looks nearly like the usual one. They are shown
  as Windows has them.

## Checked

On the PC and in the way of [0003](0003-following.md), only reading: `C:\Windows`, `System32`, the Start menu's programs, and the user's own
folder. Icons of programs, shortcuts and folders came. The helper took 21 MB, was gone a while after the last icon, and ended when the
window was killed. In the Start menu's folder, scrolling kept the window busy for 1.5 ms at most. Tests cover a helper that hangs, one that
ends, and answers that are none.

Not tried: an extension that really hangs, icons on servers, other scales.

## Turned down

- **A thread instead of a process.** A thread that hangs in somebody's extension cannot be ended, and a crash there takes the window along.
- **Several helpers at once.** One is quick enough for what is in sight.
