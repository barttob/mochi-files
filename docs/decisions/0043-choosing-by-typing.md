# 0043: Files are chosen by typing, in the words of the search

## Decision

- **Ctrl+Shift+A opens a field in place of the path.** It knows what Ctrl+F knows: parts of names, `*.jpg`, `type:`, `size:` and `date:`. There is nothing second to learn.
- **What fits is chosen while typing,** so that it is seen before anything is done with it. Enter keeps it, Escape brings back what was chosen before.
- **The choice takes the place of the last one.** The cursor nearly always has a file chosen under it. Added to that, `*.tmp` and Delete would take along a file that nobody meant. For two kinds at once there is `type:jpg,png`.
- **Only the list is meant,** not the folders below. After Ctrl+F the list is what was found, and it chooses among that.
- **Any shortcut or click ends it and is about what is chosen by then.**
- **Ctrl+H shows hidden files for the window,** as Alt+P does the preview: `files.toml` stays as the user wrote it, and says how the next window begins.

## Known

- Files that come into the folder while something is typed are not chosen until the text changes.
- In the field for Ctrl+F, Ctrl+Shift+A selects the text, as Ctrl+A does. Enter goes to the list first.
