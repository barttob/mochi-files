# 0031: Ctrl+F finds files here and below, and what is found is a list like any other

## Decision

- **Ctrl+F opens a field in place of the path, and the list shows what is found while it is typed.** Enter or Down goes to the list, Ctrl+F back to the field, Escape or the cross ends it and leaves
  the cursor on the folder the last file was in. Each tab and each of two folders has its own. Back from a folder that was found leads to the search again.
- **All words have to be in the name; `*` and `?` stand for the whole of it. `type:`, `size:` and `date:` narrow it down.** Words in the files themselves are not looked for: that would open every
  one, and download those that are only online.
- **A file that was found is an ordinary entry whose real name is the way to it from here.** So opening, copying, deleting, dragging, icons and the preview are the same code as anywhere. What takes a path apart
  goes through `State::name_of` and `changes_here` (`window/src/logic/search.rs`).
- **Nothing is written down.** Folders are read anew each time. An index, which would be quicker, is the next step and has a setting of its own.

## How

- `core/src/search.rs` says what the text asks for, `services/src/search.rs` looks: eight threads, near folders first. Links are not followed, and hidden files count only when they are shown.
- The first ones are told after 60 ms, others ever more rarely, sorted there: the window only merges two lists. With another letter the old search ends.
- Changes made elsewhere meanwhile are not followed; F5 looks again. What is done here is shown at once.
- 50,000 files at most. The way to each takes room: 100,000 took 59 MB.

## Tried

`C:\` for a word that hardly any file has: 3.8 s, 10 s the first time. For "system": 22,000 found, 38 MB, 26 MB once ended. The window's thread was busy for 5 ms at most; 54 ms when it still sorted.
Renaming, deleting and undoing files in folders below, in the window.

Not tried: a server, a hard disk, a real cloud drive, Narrator.

## Known

- Windows shows its menu and properties only for files of one folder, and several names can be given together only there. It says so.
- Folders that are only online, or that Windows does not let the user look into, are counted and said.
- In columns the results are rows, and the columns come back afterwards.
