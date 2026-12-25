# 0013: The window's place is remembered for each set of screens

## Decision

- **A set of screens is known by the places, sizes and scales of its screens**, not by their names, which Windows gives out anew. A laptop at
  the desk, at home and alone has three places. The last 20 sets are kept, in `window.txt`.
- **What is kept is where the window is seen**, so a snapped one comes back where it was snapped. Of a maximised one it is that and where it
  goes when it no longer is; of a minimised one, where it was before.
- **When the screens change while the window is open**, it goes to its place on the new set, one second after the last change. Until then
  Windows moves windows about, and where they are is not noted. A set not seen before leaves it where Windows put it.
- **A window that is maximised, or is to be, is then moved only when it is in front**, since restoring and maximising bring it there.
- **100 pixels of its title strip can always be reached** when it opens, in case a taskbar has come since.
- **Only the first window's place is kept**, as with its tabs ([0008](0008-one-window.md)). One beside it opens 32 DIPs further on.
- **No setting**: the file has numbers of screens and nothing of the user's.

## Found

While a window is maximised, Windows tells where it goes afterwards counted from the work area of the screen it is on. Mochi's
`placement::placement` counts from the main screen's, which is off by the height of a bar on one screen only. `window/src/stand.rs` puts that
right for this program; the shell should do so itself.

## Limits

- The place is noted when the window changes its size, comes to the front, goes behind another or closes. Moved and then ended by force, it
  opens where it was before.

## Checked

On two screens (3440 × 1440 with a bar at the top, 1440 × 2560 to its left, both at 100%), each time with a restart: moved, on the second
screen, maximised on either and restored after it, closed while minimised, mostly outside, out of reach, a file with something else in it. A
second window beside the first. Windows telling of the same screens again moves nothing.

Not tried: screens that really come and go, and screens with different scales.
