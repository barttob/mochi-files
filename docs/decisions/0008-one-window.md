# 0008: The first window answers on a pipe, and later starts hand it their folder

## Decision

- **Whoever makes the pipe is the window for all folders** (`services/src/hand.rs`). A program started later sends its folder there and
  ends, before it has loaded anything for a window: about 12 ms. The folder is shown in the tab that has it, or in a new one.
- **The pipe is `mochi_windows::pipe`**, as Mochi Shell's: only for the same account, in the same Windows session, never from the network.
  Its name is `MochiFiles-<session>`, and has a number after it for each `--config`, so that trying something out never meets the
  real window.
- **A folder is handed over only once the window has taken it.** When the window hangs, the other start gives up after some 4 seconds and
  shows a window of its own. When it is just closing, the other start waits and becomes the first.
- **`--new-window` and Ctrl+N open another window.** It answers on no pipe.
- **Only the first window keeps its tabs.** Two would write over each other's.
- **The window comes to the front from the pipe's thread**, so that it hears of it as of any other change. The program that was started
  passes its right to do so on; without that right Windows blinks the button on the taskbar instead.

## Limits

- Tabs of a second window are gone when it closes, also when the first one was closed before it.
- A window that runs as administrator takes no folders from programs that do not; they show a window of their own after a second.
- A folder whose name is not valid Unicode gets a window of its own when there is one already.
- Nothing yet sends Explorer's folders here; that is a matter of the installer.

## Checked

On the PC, with programs started by a script: folders handed over, one that had a tab, a start without a folder, a minimised window that
came back, eight starts at once (one window, eight tabs), ten starts at the moment the window closed (none lost), and a window
that was held still (another after 4.2 s). Ctrl+N opened a second window, which left the first one's tabs file alone.

Not tried: coming to the front when the user starts the program, since a script has no right to that; administrator.

## Turned down

- **A window message to a window found by its title.** Any program could pose as ours, and nothing says that it arrived.
- **A process that stays without a window, for quick starts.** Off means off.
