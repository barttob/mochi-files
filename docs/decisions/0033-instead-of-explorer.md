# 0033: Folders open here instead of in Explorer when the user says so, and as before when they say that

## Decision

- **One action does it and takes it back:** "Open folders with Mochi Files, not Explorer" on Ctrl+K. It is off at first, and there only in the installed program: any other copy could be gone tomorrow,
  and folders would not open at all. Removing the program takes it back first of all. `mochi-files instead-of-explorer off` does so without a window.
- **Single values in the user's own registry, listed in `docs/system-changes.md`.** Other programs have entries in the same keys, so no key is ever removed that has something in it. What each value was is
  kept with its type, and put back only where the value is still this program's: what another one took since is its own.
- **`open` and `explore` themselves, and not a line of its own in the menu.** Many programs ask for "open" by name. With only another default those still got Explorer.
- **"Show in folder" chooses the file.** Windows opens the folder as set, then looks for a window of Explorer's with it to say which file is meant. For 5 seconds a hidden window stands in for that
  (`files_windows::stand_in`). The one that was started hands its folder over at once, and the file as soon as it is said.
- **Win+E is taken from the keyboard while a window is open.** Newer builds of Windows 11 start Explorer for it without a look into the registry (seen on 26300; other programs report it from 26100 on).
  So the first window has a keyboard hook as long as the switch is on. Without a window Win+E is Explorer's there.

## Tried

Which way goes where, with a program in place of this one that only wrote down what it was given:

| Asked for | Opens |
| --- | --- |
| a folder or drive by a double click, `open`, a shortcut to a folder, `shell:Downloads`, "Show in folder", `explorer` alone | here |
| `explorer D:\folder`, `explorer /select,…`, This PC, the Recycle Bin and all that is no folder on a drive | Explorer |
| Win+E, through the registry alone | Explorer, on build 26300 |

With this program, but without the registry: a file shown in a new window and in one that was open, a drive in quotes (`"D:\"` arrives as `D:"`), nobody saying a file, Win+E pressed. The switch in keys
made for the test: nothing left where nothing was, others' entries back, what another program took since.

Not tried: the switch itself in the real registry, `explore`, installing and removing with it on. `docs/files.md` wants that in a virtual machine first.

## Known

- Win+E is Explorer's too while a window of an administrator is in front: Windows keeps its keys from others.
- After opening a folder a process without a window stays for up to 5 seconds. Installing an update waits for it.
- Of several files that a program means only the first is chosen.
- If the program's folder is deleted by hand, folders do not open until it is installed and removed again, or the values are deleted.

## Instead of

- **A process that always runs for Win+E.** Nothing of Mochi Files runs without a window. Mochi Shell has a keyboard hook that always does: Win+E belongs there, if anywhere.
- **Replacing `explorer.exe` for all,** with a debugger entry in the registry: it takes an administrator, and Explorer is the taskbar and the desktop too.
- **`Folder` in place of `Directory` and `Drive`:** that is This PC, Control Panel and the Recycle Bin as well, which cannot be shown here.
