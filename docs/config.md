# files.toml

`%APPDATA%\MochiFiles\files.toml`, made with every option switched off when Mochi Files first starts. Saved changes apply at once.
A mistake is shown at the bottom of the window with its line, and the last settings that worked stay.

How things look is not here: colours, corners, fonts, text size and motion are Mochi Shell's `[glaze]`, in
`%APPDATA%\MochiShell\mochi.toml` or Mochi Tune.

## [view]

| Option | Default | Values |
| --- | --- | --- |
| `hidden` | `false` | `true` shows hidden files and folders, paler. Files marked as both hidden and the system's never show |
| `row_height` | `32` | 24 to 64 DIPs |
| `remember` | `true` | each folder is shown as it was the last time: as rows or a grid, and in its order; and the columns are as you made them. `false` forgets that when the window closes, and deletes what was remembered |

## [tabs]

| Option | Default | Values |
| --- | --- | --- |
| `restore` | `true` | `false` begins with one tab each time, keeps no list of tabs and deletes the last one |
| `sidebar` | `false` | `true` shows the tabs in the sidebar, below the places. A window too narrow for a sidebar has them in the title strip |
