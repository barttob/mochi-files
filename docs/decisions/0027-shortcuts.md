# 0027: Shortcuts are the user's, by the names of actions

Follows [0022](0022-actions.md): an action is its key.

## Decision

- **`[keys]` in files.toml gives an action another shortcut**, one where there was none, or none. The names, the usual shortcuts and the checks are one table in
  `files_core::keys`; the window has no list of its own.
- **Only what is written changes.** In mochi.toml a `[keys]` table replaces all usual ones, which suits its five. With more than thirty nobody would write
  them all to change one.
- **Two actions never share a shortcut.** Taking one that is in use is a mistake with its line, not a silent loss of the other.
- **A shortcut is turned into the usual key of its action**, and all else goes on as before. So a new shortcut cannot do anything else than the old one. A usual key
  that has lost its action does nothing.
- **What is shown is what holds:** in the list of actions, the menu, the footer and for screen readers.

## What cannot be a shortcut

- What writes text, moves the keyboard, chooses or gives up, and the few keys for what is not an action (pausing, stopping, trying again, the other folder).
- Win, and Ctrl+Alt with a letter: that is AltGr, with which Polish, German and many others write letters.

## Known

- Fields, panels and the sidebar have fixed keys: F2 on a favourite renames that, whatever `rename` is. Ctrl+C in a field copies its text.
- There is no window to set them in yet (ROADMAP, phase 7).

## Instead of

- **Naming keys and what each does,** as `"Ctrl+E" = "rename"`: the shell has it the other way round, and nothing would say which key an action has.
