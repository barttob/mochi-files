# 0035: The settings have a window of their own, in a process of its own

## Decision

- **`mochi-files settings`**, Ctrl+, or "Settings" on Ctrl+K opens one window for the options and shortcuts in `files.toml`. It is built like Mochi Tune, not a section in it.
- **It only writes `files.toml`.** Open windows follow that file already, so each change is seen at once, and there is one place where settings are. Comments and order stay. What has its default again leaves the file.
- **It is a process of its own**, since it is open for a minute a month: what it takes goes with it, and the window with folders neither starts later nor holds more for it.
- **A shortcut is pressed, not typed.** One that another action has is refused with that action's name.
- **With a mistake in the file nothing is changed**, and the line is said. A program that mends what it does not understand deletes what somebody wrote.
- **No undo.** Each option goes back with one press, or to its default with the arrow beside its name.

## Instead of

- **A section in Mochi Tune:** Mochi Files works without Mochi Shell, and Tune would have to know the options of a program with its own releases.
- **A page in the window with folders:** its code draws lists of files; settings would be a second kind of everything there.

## Known

- One window at a time, also for two different files given with `--config`.
- The order and names of the options are in `core/src/settings.rs`. An option missing there is missing in the window.
