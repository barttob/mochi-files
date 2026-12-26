# 0021: An administrator's rights are for one job, in a process of its own

Follows [0019](0019-refusals.md), which says who has a file open and whose it is.

## Decision

- **The window never has these rights.** Whatever failed for lack of them is offered as "Do it as administrator" (Ctrl+R) in place
  of "Try again". Windows then asks the user, and a yes starts `mochi-files.exe admin-helper` for this one job. It ends with it.
- **The whole job is done there, by the same code** (`Changer`), not single steps on orders from the window. So taken names are asked about,
  progress is told, and pausing, stopping and undoing are as always. What it did comes back with the numbers of the files, and
  goes into the window's list. Undoing tries without the rights first, and offers them when it needs them.
- **For good still means a question here first**, then Windows' own.
- **While Windows asks, other jobs go on.** Saying no changes nothing, and the offer stays.
- When the helper itself is refused, nothing more is offered. The same goes for a window that was started as administrator by the user.

## How the two talk

- Through two pipes, one for each way: a process started with other rights cannot have our standard input and output. One pipe for both would do
  as well only with overlapped calls, since a read that waits holds up a write.
- Their name is made up each time and cannot be guessed. Only this user and administrators may open them, only from this PC, and only once.
  The window takes an end only from the process that Windows started for it.
- The helper takes one order, whole, and nothing after it but answers, pause and stop. Anything else ends it with nothing done. When the
  window is gone it stops as if told to.
- Both are the same program, so what is sent has no version. It is written out by hand (`services/src/change/wire.rs`): `serde` would need a
  binary format, which is another dependency.

## What this does not protect from

- Another program of the same user can start the helper too. Windows then asks the same question, with the name of Mochi Files in it. It could ask
  as well for any other program of Windows'.
- The program lies where the user can write, as long as there is no installer for all users. Whoever can replace it is asked about under
  its name. Signing it helps the user to tell; it comes with the installer.

## Tried

Automatically, with the helper as a thread or a process without more rights: replacing, undoing and doing again from either side;
files that get another number there; saying no; a helper that does not start; stopping; orders cut off, of another kind, or none; what is
offered for which refusal, with a folder that takes nothing.

In the window, with Windows' question answered by the user: a new folder, a copy that replaces a file, a rename, undoing both and doing the
copy again, each 1 to 2 s after the yes. That showed that a file could only be told from others with the right to delete it, so that
replacing was not even offered. Looking is enough now.

Not tried: a no to Windows' real question; an account that needs another one's password; whole folders of programs.

## Known

- With the password of another account, files go into that account's bin. Undo finds them there, with the same question again.
- A new folder made this way belongs to administrators, so naming it asks once more.

## Instead of

- **Restarting the window as administrator.** Everything opened from it would have these rights, and dragging from other programs would not
  work any more.
- **`IFileOperation` with Windows' own question.** It asks by itself, but copies as the shell does, which
  [0017](0017-copying.md) found to leave things out.
- **A service that stays.** It would be there for everybody, always.
