# 0038: What takes room is shown as a list and a picture, in a window that changes nothing

## Decision

- **`mochi-files sizes <folder>`**, Ctrl+Shift+I or "Show what takes room here" opens a window for the chosen folder, or the one shown. At the left is what is in it by size; at the right the same as areas, with what is in the folders inside them.
- **It is a process of its own,** as the settings are ([0035](0035-settings-window.md)). The tree of a whole drive takes more than the window with folders may, and goes with it.
- **It only looks.** "Show in Mochi Files" (Ctrl+Enter) goes to the file in the window with folders, where deleting has its Recycle Bin and undo. A picture in which a slip of the mouse deletes a folder is no place for that.
- **It fills in while it counts,** five times a second. Eight threads look through folders, as the search does, and share its code (`services/src/pool.rs`).
- **The list says everything the picture does,** so that keys and screen readers need only the list.
- **One colour.** Kinds of files in colours would need a key to read them by, and Mochi's looks have one accent.

## What is counted

- The lengths of files, as everywhere in the program, and not what they take on the disk. Hard links count once for each name, so `C:\Windows` looks larger than it is.
- **Files that are only online count as nothing,** unlike in the size of a chosen folder: the question here is what fills the drive. The footer says how much they are.
- Links are not followed. Folders that Windows keeps closed are counted in the footer.
- At most 500 files of a folder are told apart, and once there are 200,000 in all, only those of 1 MB or more. The others are one line, "smaller files", and are in every sum.

## Known

- It does not follow changes: F5 counts again.
- A folder above the first one is not counted, so "up" ends there.
