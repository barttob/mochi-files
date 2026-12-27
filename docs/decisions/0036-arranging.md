# 0036: The sidebar and the bar are arranged by dragging, right on the window

## Decision

- **There is no mode for arranging.** A place or a button is pressed and does what it does when the button of the mouse comes up again; dragged, it moves. A line shows where to.
- **Places stay in their group:** the user's folders, the favourites, the drives. Any can be taken out, with Delete or a right click. The user's folders and drives come back from the same menu; a favourite is forgotten, as before.
- **The bar takes any action.** It is dragged there from the list on Ctrl+K, or Ctrl+B puts the one with the keyboard on it and takes it off. A button dragged away from the bar is off it. Ten at most, and in a narrow window the path goes before all but two.
- **A button says what it does in the footer,** with its key, while the pointer is on it. One that can do nothing now is pale and stays where it is.
- **"Sidebar and bar as at first" on Ctrl+K** brings everything back, also when nothing is left to right-click on. Favourites stay.
- **It is kept in `favourites.txt`,** which every window shares already, and only once something was changed. The old form is read as before.
- **The width of the preview beside the list** is dragged by its edge and kept with the rest. For the keyboard there are "Wider preview" and "Narrower preview" on Ctrl+K.
- **A drive that is not there keeps its place.** What is new goes after what it usually follows.

## Instead of

- **Options in `files.toml`:** the window would have to write into the user's own file for each drag.
- **Mixing the groups:** without the gaps between them a list of twenty places is hard to read.

## Not arranged

Back, forward, up and the path; the buttons of the title strip; the footer.
