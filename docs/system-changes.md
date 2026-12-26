# What Mochi Files changes in Windows

Everything is for the user who installs it. Nothing needs an administrator's rights, and nothing is changed for other users.

| When | What | What undoes it |
| --- | --- | --- |
| Installing | the program, `%LOCALAPPDATA%\Programs\MochiFiles\mochi-files.exe` | removing it: the folder goes a few seconds after the window is closed |
| Installing | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MochiFiles`, its entry in Settings, Apps | removing it |
| Installing | `Mochi Files.lnk` in the Start menu | removing it |
| Starting | its own files, which `docs/privacy.md` lists | removing it, when you choose not to keep them |

It does not start with Windows, adds nothing to other programs' menus, and leaves Explorer as it is.
