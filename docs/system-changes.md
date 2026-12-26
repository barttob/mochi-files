# What Mochi Files changes in Windows

Everything is for the user who installs it. Nothing needs an administrator's rights, and nothing is changed for other users.

| When | What | What undoes it |
| --- | --- | --- |
| Installing | the program, `%LOCALAPPDATA%\Programs\MochiFiles\mochi-files.exe` | removing it: the folder goes a few seconds after the window is closed |
| Installing | `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\MochiFiles`, its entry in Settings, Apps | removing it |
| Installing | `Mochi Files.lnk` in the Start menu | removing it |
| Starting | its own files, which `docs/privacy.md` lists | removing it, when you choose not to keep them |

## When folders are to open here

Only when you choose "Open folders with Mochi Files, not Explorer" on Ctrl+K. All of it is below `HKCU\Software\Classes`:

| Key | Values |
| --- | --- |
| `Directory\shell` and `Drive\shell` | (Default) = `open` |
| `Directory\shell\open\command`, `Drive\shell\open\command`, and the same with `explore` | (Default) = `"<program>" --instead-of-explorer "%1"`, `DelegateExecute` = empty |
| `Directory\shell\explore` and `Drive\shell\explore` | `ProgrammaticAccessOnly` = empty |
| `CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` | (Default) = `"<program>"`, `DelegateExecute` = empty |

What these values were before is kept in `HKCU\Software\MochiFiles\Before`. "Open folders as before" on Ctrl+K, `mochi-files instead-of-explorer off` and removing Mochi Files put it back, except
where another program has changed a value since, and delete the keys that are empty then.

While it is on and a window is open, that window takes Win+E from the keyboard. This ends with the window.

**If folders do not open at all** because the program's folder was deleted by hand: install it again and remove it in Settings. Or press Win+R, type `regedit`, and delete `open` and `explore` below
`Directory\shell` and `Drive\shell`, and the default value of both, in `HKEY_CURRENT_USER\Software\Classes`.

It does not start with Windows, and adds nothing to other programs' menus. Without that switch it leaves Explorer as it is.
