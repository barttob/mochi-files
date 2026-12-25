# 0012: Favourites are places like the others, in a file that every window writes

## Decision

- **A favourite is a `Place` of its own group**, between the user's folders and the drives. A click, the middle button, the keyboard and screen
  readers treat it like the rest. `State::places` is the only list; what is written to the file is read off it.
- **A folder is dragged by its icon or name; anywhere else in the row a frame begins**, as in Explorer. In the grid it is the middle of the
  tile. Files begin a frame everywhere until they can be dragged somewhere (ROADMAP, phase 4).
- **A favourite opens when the button is let go**, since pressing it may be the start of a drag. The other places cannot be moved and open
  at once.
- **Letting go anywhere but among the places does nothing.** Removing is a choice in the menu or the Delete key, never a drag that went
  wrong. Nothing here touches the folder itself, and the words say "in the sidebar".
- **Every window writes `favourites.txt`, at once, and reads it again when it comes to the front.** Tabs and views belong to the first window
  ([0008](0008-one-window.md)), but a favourite added in the second would be lost that way. What was changed in a window while it was
  reading is newer and stays. No setting forgets favourites, because the user put them there.
- **Places scroll when there is no room for all**, by whole rows; before, the last ones could not be reached with the mouse.

## Limits

- Two windows side by side show different favourites until the one behind is used.
- A folder that was moved or renamed stays in the sidebar and says that it is gone when opened.
- A folder whose name is not valid Unicode cannot be kept.
- Ctrl+Shift+D and not Ctrl+D, which deletes in Explorer.

## Checked

On the PC, with posted messages as in [0003](0003-following.md): adding by drag and by keys, moving, naming, removing, Escape during a drag, a
restart, a second window, a window 360 high. From a move of the pointer to the next frame while a folder is carried: 2.8 ms at worst.

Not tried: a real mouse; other scales; a screen reader.
