# 0023: Windows' own menu is shown by a helper, and what it does to files is done here

Follows [0005](0005-icons.md) for helpers and [0022](0022-actions.md) for the menu it is reached from.

## Decision

- **"More from Windows…", properties and "Open with" run in `mochi-files.exe shell-helper`** (`services/src/shell.rs`,
  `windows/src/menu.rs`), one for each time. They load the code of other programs, which may hang, crash or leak.
- **This helper is not in the job that ends the others with the window.** A program started from the menu would end too, and a
  sheet of properties is the user's. It ends itself: after 15 s when nothing has come, and 2 s after the last of its windows is
  gone and nothing of other programs holds it.
- **Cut, copy, paste, delete, rename, undo and redo chosen in Windows' menu are done by the window**, and so is opening a folder.
  The helper gives back the line's name for programs. So deleting goes to our bin with our undo, and names that are taken are asked about.
- **Only to the same files.** While the menu is open jobs may end and choose something else. Then nothing is done, and that is said.
- **A name that Windows would tidy is refused**, as for the bin: it would show the menu of another file.

## Open with

- **The programs that Windows recommends are listed in the window** (`SHAssocEnumHandlers`), the usual one first. They come from the
  registry, but through the shell, so the helper asks.
- "Another program…" has Windows ask. That question belongs to a process of Windows' own. On the PC this was written on it never comes, for
  no program: `rundll32 shell32.dll,OpenAs_RunDLL` hangs there as well. So the helper looks for a window that was not there before, and without one it
  says so after 15 s. Which window is in front tells nothing: it changes as soon as Windows is asked.

## Known

- Windows' menu is dark when Windows is, through a call that is not documented (`uxtheme.dll`, number 135). Where it is
  missing the menu is light.
- Lines that other programs add for new and for old menus may be there twice, as "Rename with PowerRename" here.
- If the user closes "Another program…" by ending Windows' process, or it hangs once it is there, the helper stays until that process ends.
- Other lines of Windows' menu may change files in ways that we cannot undo: "Send to", what is in "New", or what a program does.

## Tried

In the window, with posted messages: the menu of a file and of a folder's empty space (300 to 640 ms), delete and undo, rename, the keyboard
coming back, properties that outlive the window, a picture opened in Paint that outlives it too, the chooser that never comes.

Not tried: a program in the menu that hangs (only that the helper is ended in time), a real mouse, two screens of different scales.

## Instead of

- **Our own copy of all lines, read from the registry.** Many are made by code only.
- **Leaving out the lines we have ourselves.** People look for them where they are used to.
