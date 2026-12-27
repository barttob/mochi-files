# 0028: It is installed for one user, updated after a click once its windows are closed, and says when it crashed

Made after Mochi Shell's `tools/fresh` (`reference/docs/decisions/0014-tune-and-fresh.md` and `0034-releases.md`), whose checks of signatures, versions and
addresses are taken over with their tests. This is where a file explorer differs.

## Decision

- **The setup program is the program.** Called `MochiFilesSetup.exe`, also with a number behind it, it installs when it is told nothing. For one user, without an
  administrator's rights. `docs/system-changes.md` lists all it changes.
- **A program that runs is never replaced, and no window is closed for it.** The shell puts its old program aside and goes on. Here a copy may be going on, and a window
  of the old version would start helpers of the new one, among them the one that deletes. So setup waits 10 seconds and then says what is open.
- **An update comes after two clicks:** look, and "Update". Then this window closes by itself, unless files are being changed. Setup starts the new version, and the tabs
  come back. Looking once a day is a setting, off at first.
- **Only what is signed is run.** The release has a small file with version, address, size and checksum, and its signature by a key of this program's own. The address must be
  one of this repository's releases. Without a public key in `fresh/update-key.txt` nothing is looked for.
- **The signing key stays on the PC of whoever makes releases.** (No longer: see [0046](0046-releases.md).) `scripts/release.ps1 -Publish` builds and signs there, pushes the files on a branch of their own and the tag, and
  `.github/workflows/release.yml` looks whether they belong together and the checks have passed, publishes them and deletes the branch. So GitHub never has the key, as it has the shell's.
  The price: whoever makes a release needs that PC, and what is published was not built where everyone can look.
- **Removing asks what to do with settings, and keeps them unless told.** The keyboard is on "Cancel".
- **A crash is written down on this PC and said at the next start,** with the report one key away. Nothing sends it. Reports of helpers are kept but not said: nobody has seen
  them end. The last 20 stay.

## How

- `files_fresh` does it; `window/src/setup.rs` is the window for it. "Look at the report" and "Update" are where "Try again" is, on Ctrl+R.
- The program is written from its bytes and not copied: a copy keeps Windows' note that it was downloaded, and Windows would ask at every start.
- Its folder goes when the window that removed it is closed, by a `cmd` that waits for that. Only a folder that ends in `\Programs\MochiFiles` is ever removed so.
- All of it is done after the first frame or in a process of its own, so the start takes no longer (175 ms before, 176 ms after, 25 starts each in turn).

## Tried

With folders for settings and programs of its own, but Windows' real Start menu and list of apps: installing from a file marked as downloaded, opening from there, a crash
made from outside (a thread at an address that is none) and the notice after it, an update with a window open, then closed, removing with the settings. Nothing was left. A release signed
with a trial key, and looking for one where there is none.

Not tried: an update from GitHub to a newer version, since 0.1.0 is the first; a PC that has never seen it; Narrator.

## Known

- The program has no certificate, so Windows may warn when the setup program is started. Certificates cost money each year; the shell has none either.
- Whoever has the signing key can publish an update that installed copies trust. Whoever loses it can publish none any more.
- Setup writes no shortcut for the taskbar or the desktop. Windows lets only the user do the first.

## Instead of

- **MSI or MSIX,** for the shell's reasons: rights, and a certificate.
- **Closing the windows for the user.** One of them may be the one with a copy of an hour behind it.
- **Sending reports, even after a question.** They may name files, and a program that never sends anything is easier to trust.
