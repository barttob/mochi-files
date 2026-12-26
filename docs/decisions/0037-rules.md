# 0037: Rules say how folders are shown, by what is in them or where they are

## Decision

- **`[rules]` in `files.toml`:** `pictures`, `films`, `music` and `documents` for what is in a folder, or the whole path of one, which holds for those in it too. Each says a view, an order and columns: `grid by modified down with size`.
- **What the user has shown in another way goes first,** then the rule for the path (the nearest folder), then that for what is in it, then rows by name. Only what differs from the rule is remembered for a folder.
- **A folder is pictures when two of three of its files are,** of at least three files, and unless it has more folders than files. Pictures and films count together for whichever are more, since cameras make both.
- **The thread that reads the folder decides,** before it puts it in order. The window gets it in the right order at once, and nothing jumps or is sorted twice. A slow folder is decided by its first part.
- **It is decided once for each visit.** Files that come and go do not turn a folder around while somebody looks at it.
- **Columns of a rule are of that folder only.** One shown or hidden there by hand is so until the folder is left. Widths and order stay the same everywhere.
- **None at first.** The settings window has the four kinds with the usual answers; paths are written into the file.

## Known

- The view in columns belongs to a tab and is in no rule.
- With rules, a tab that comes back takes its order from the rule or from what was remembered for its folder, not from the list of tabs.
