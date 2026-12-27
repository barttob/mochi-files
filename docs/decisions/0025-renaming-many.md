# 0025: Many files get other names in one job, after every new name was shown

Follows [0015](0015-changing-files.md) for what a rename does.

## Decision

- **F2 with several chosen opens a panel** with what each is called now and would be called then. It is worked out anew with every letter typed, and
  when the folder changes. The panel is about the files it was opened for, whatever else happens.
- **Two fields are the whole rule:** what to find, and what comes in its place. With nothing to find, the second is the new name. In it `{01}` counts on
  from that number with as many digits, `{date}` is the day the file was changed last, as 2026-12-17, and `{name}` is the old name. Anything else in
  braces is as it is written. Upper and lower case are the same when finding.
- **The extension stays** unless "Extensions too" is on. Then it is searched too, and its letters change. A new name never replaces it.
- **Numbers go by the order of the list.** Sort by date first, and they follow that.
- **Files that a search has found can be in many folders.** Each stays in its own, the panel says which that is, and the same name may be given once in each. A search does not show what else is
  there, so those folders are looked at when the panel opens, hidden files too, and nothing is renamed before that is known.
- **Nothing is renamed while one name cannot be.** Those are at the top, with why: not allowed, taken by a file that stays, or used twice.

## Never losing a file

- **A name is only given once it is free.** With 1 to 2 and 2 to 3, the second goes first. No file is ever replaced; what came meanwhile, or is hidden
  and was not in the list, keeps its name, and it is said.
- **Where names go round (a to b, b to a), one is called "b.renaming" in between.** Such a circle is gone through whole or not at all: when one in it cannot
  be renamed, the others get their old names back. Stopping waits for the end of a circle.
- **One undo takes all back,** and what cannot go back now can be tried again. Before each step it is checked that it is still the same file.
- **Of a folder and what is in it, the folder comes last,** and first when it is undone, so every path in the history is as it was before the job. When a file keeps its name, the folders around it wait:
  otherwise its path would lead nowhere when it is tried again.
- If the program is killed within a circle, one file may keep the name with ".renaming". It is whole.

## How

- `files_core::rename` makes the names, `services/src/change/many.rs` puts them in order, `window/src/logic/many.rs` has the panel.
- The watch tells every rename again a moment later. Where one file has the name another one had, that would move what is chosen and the cursor to the
  wrong file, so `State::ahead` knows which of them are shown already.
- Folders that change names with one another are followed all at once in tabs, favourites and views, or both would lead to the same one.
- Working out the names takes about 1 ms for 1,000 files, 8 ms for 10,000 and 90 ms for 100,000. So from some 9,000 on, each letter takes longer than
  the 8 ms an event may. That is felt only far above that, and a thread for it would show names that are out of date.

## Tried

In the window: 1,000 files each taking the next one's name (0.15 s), undone and redone; one of them open in another program, then tried again; a hidden file in the
way; other extensions, with the pointer; the smallest window. In tests: circles with others waiting on them, each file in one open in turn, a stop
at every step, and hard names.

Not tried: Narrator, servers, FAT drives.

## Instead of

- **Regular expressions.** They need a library or one of our own, and few people read them. They may come if someone misses them.
- **A temporary name for all, then the new ones.** Simpler, but a power cut in the middle would leave a whole folder without its names.
- **Leaving out the names that cannot be and renaming the rest.** Half a series of numbers is worse than none.
