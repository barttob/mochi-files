# 0006: Screen readers are answered from a scene, a picture of the window in words

Mochi has nothing for screen readers yet, so this is the family's first. Nothing in it but `window/src/aloud.rs` knows Mochi Files:
the rest could move to `mochi-windows`.

## Decision

- **`aloud.rs` turns `State` into a `Scene`**, as `view.rs` turns it into a drawing: pure, whole each time, and tested without
  Windows. A scene is a list of nodes with a role, a name, a place on the screen and what can be done with them.
- **`files_windows::reader` gives the last scene to UI Automation.** Windows asks on threads of its own and is answered from the scene,
  so a reader never waits for the window, nor the window for a reader.
- **A reader's wishes come back as `Act`s**, through a channel and a `Waker` like all other news, and do what a click or key does.
- **Nodes stand for names, not places.** The id of a row comes from its folder and its real name. So a wish reaches the file that was
  meant, however the list has changed since, and one for a file that is gone does nothing. The list of another folder is another
  list: that is why its name is read on arriving.
- **What changed is found by comparing two scenes**, and told by a thread that starts with the first change there is somebody to
  hear. Of more than 20 changes in what is chosen, readers are told only that there were many.
- **What no node tells is said as a notification**: something that went wrong, how much is chosen, how much a folder holds once it
  is counted, and the folder a typed path would go on with. Each is said once.
- **No scene is made until somebody asks.** The question itself makes the first.
- **The window is subclassed for `WM_GETOBJECT`**, because `mochi-windows` keeps its messages to itself.

## Limits

- **Only the rows in sight, and the one under the cursor, are in the scene**; each says which one of how many it is. A reader that goes
  through the list by itself, instead of with the arrow keys, has to scroll. Elements for rows that are not made yet
  (`ItemContainerPattern`) would be the way out.
- A typed path is read as a whole. Reading it letter by letter with the caret needs `TextPattern`, which `mochi_ui`'s editor
  would have to help with.
- Once somebody has asked, a scene is made after every change until the window closes, also when the reader has gone.
- No scene is given while rows are gliding, or while a folder is being opened and the last one's rows still show.

## Checked

On Windows build 26300, a screen at 100%, with a client of UI Automation, which is what readers are: the whole window walked in 26 ms;
two files chosen, the list scrolled and a folder opened from there; with keys posted to the window, the client heard the row the
cursor went to, the list of the folder it opened, the row it came back to, and the place that Tab went to. Tests do the same with
a window of their own.

**Not tried: a screen reader.** Nobody has listened to it with Narrator or NVDA yet, and a tree that is right can still be tiring to
hear. Other scales were not tried either.

## Turned down

- **Answering from `State` on the window's thread**, as many programs do. Every question of a reader, and there are thousands, would wait
  for the window and hold it up.
- **AccessKit**, which does this for several systems. It is a good library, but a dependency for what is one file here, and its scene would
  still have to be made.
