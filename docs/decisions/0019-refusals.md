# 0019: What Windows refuses is said with who and why, and can be tried again

## Decision

- **Who has it open is looked up after the refusal** (`files_windows::holders`), for the one file that the footer names, not for
  each. It changes nothing, and gives up after a second.
- **The file system says which processes, the Restart Manager what they are called.** The Restart Manager alone, as docs/files.md
  had it, refuses folders with error 5: neither a folder that a program works in nor "something in it is open" could be told.
  The file system's answer (`FileProcessIdsUsingFileInformation`) is one that Microsoft names but keeps to itself. If it ever
  goes, the footer says "another program" again, and nothing else changes.
- **In a folder the first thing in the way is named**: "letter.txt in docs is open in Word". Windows says "access denied" both for
  that and for missing rights. Opening each file as if to delete it tells them apart: 32 is in use, 5 is no right.
- **Missing rights are said with whose the file is**, unless it is the user's own.
- **"Try again" (Ctrl+R) does only what is left**, and only what may go well by then. It is there as long as the footer says what
  went wrong, not after a stop, and not while other jobs wait: "undo" would be about something else by then. For good, it asks
  again.
- **Not yet: doing it as administrator.** It needs a process of its own with those rights, that takes orders from this one, and
  Windows' question, which no script can answer. That is a point of its own in the ROADMAP.

## What the tests found

A move is now stopped at each moment it can be, and its process killed at moments all through it, with files to be replaced
(`services/src/change/torn.rs`). Thousands of rounds of that showed what single ones had not:

- **A folder tells old dates and sizes of its files** for a while after they are written. So a move to another drive could take a
  file for changed that was not and, worse, one for unchanged that was, and delete the original. Each file is asked itself now.
- A move stopped just after its copy was whole said that the original had been changed. It now ends what it has begun.
- The bin has two codes for "in use" and two for "no right". Only one of each was known, and the footer said a number.

After that, 6,000 stops and 5,658 kills lost nothing. Among some 15,000 kills before, a file in the folder to be replaced could not
be read right after the kill three times. In the two that were looked at, that folder was in its place. Why is not known: it did not
come again once the test was made to say it.
If it does, the test prints the reason, and fails when the file is not back within two seconds.

## Tried

Automatically: files opened with and without letting others delete them; a program that runs, and one that works in a folder; files
of Windows; names that end in a dot. In the window, with posted messages: a held file in a folder, then again; a move with a program
running in it; a folder without rights, for good.

Not tried: servers, where neither way knows the programs; Office, which holds files in ways of its own.

## Instead of

- **Closing the other program**, which the Restart Manager can. It would cost unsaved work.
- **Trying again by itself until it goes.** A file would vanish minutes later, when nobody thinks of it any more.
