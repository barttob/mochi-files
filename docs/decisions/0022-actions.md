# 0022: Everything that can be done is one list, and an action is its key

## Decision

- **There is one list of actions** (`window/src/logic/actions.rs`). Ctrl+K shows all of them that mean something now, with a field to
  find one in. A right click, or the menu key, shows a short choice of the same.
- **Doing an action is pressing its key.** The list calls `State::key` with it, so list and keyboard cannot differ, and the key shown
  beside an action is true. Only sorting and the terminal have none.
- **What cannot be done now is not in it.** [design.md](../design.md) has things keep their place otherwise. In a list that is searched they
  would only be in the way.
- **It is about what is chosen**, and says so above the field: one name, how many, or the folder when nothing is chosen. A right click on
  something not chosen chooses it first; beside all entries it chooses nothing.
- **Finding:** each word typed begins a word of the action, or one of a few that others use for it ("trash", "refresh", "permanently").
  Those that start with what was typed come first. Nothing is learnt or kept.
- **Letters typed in the short menu look among all actions**, so it needs no letters of its own to press.

## What must not happen

- **Enter must not do something else than what was read.** The keyboard is on an action, not on a line. When that one goes, the keyboard is on
  none.
- **What it is about must not change behind it.** A paste that ends, or a folder just made, is not chosen while the list is open, as it
  would be otherwise. A file that is deleted elsewhere just leaves.

## The terminal

- `wt.exe`, and without it PowerShell. It is started in the folder and told only `.`: Windows Terminal takes a semicolon in a path
  for the end of a command.
- In a folder whose name ends in a dot or a space it is refused, since Windows would begin in another one.

## A mistake this found

Windows sends Ctrl as a key of its own before every Ctrl with a letter. `State::key` took it for any other key: what had gone wrong was not
said any more, panels closed, and a name being typed was taken. So Ctrl+R never worked with a real keyboard, nor did Ctrl+V in a name
or Ctrl+Up among the columns. Tests and scripts had sent only the second key. A test sends Ctrl first now, and the scripts do too.

## Instead of

- **Windows' own menu at once.** It takes a moment to come, it is long, and other programs' code runs for it. It is behind "More" ([0023](0023-windows-own-menu.md)).
- **A list of all actions apart from the keys**, each with code of its own: two places to forget one in.
