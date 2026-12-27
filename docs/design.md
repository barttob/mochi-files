# Look, feel and words

What makes something Mochi's. This file is the same in Mochi Files and Mochi Tiles; change it in both. Where it and
Mochi Shell disagree, the shell is right: look at `reference/`, then correct this file.

**The test:** put a screenshot beside Mochi Tune, Pop and the Bar (`reference/docs/screenshots/`). If a stranger can tell
that it is a different program, something is off.

## Principles

1. **Lit, not painted.** Surfaces are almost black (or almost white). Colour is light: the wallpaper's two main colours
   shine in from two corners. Controls use one clear, pale accent of the same hue. There is no second accent.
2. **Shape before outlines.** Round corners and a slightly brighter fill separate things. Borders are off by default.
3. **Quiet until needed.** One thing is highlighted at a time. Nothing blinks, bounces twice, or asks for attention by
   itself.
4. **Nothing waits.** What is asked for shows at once or says that it is coming. A spinner is a failure of design.
5. **Everything has a key.** Whatever the mouse does, the keyboard does too.
6. **Off means off.** What is switched off has no window, thread, timer or hook.

## One theme for everything

Colours, corners, gaps, fonts, text size, border and motion come from `mochi_glaze::Theme`. It is made by `look/`, from
the user's `[glaze]` in Mochi Shell's own `mochi.toml`, the flavour and profiles in use, Windows' dark mode and accent,
and the wallpaper. So a change in Mochi Tune changes this program too, while it runs.

- **Never write a colour in the code.** Take it from `theme.palette`. The one exception is Windows' red under the Close
  button, `#c42b1c`, which the shell has too.
- **Never add a setting for how things look** to this program's own file. The place for it is `[glaze]`, in the shell.
- Without Mochi Shell installed, the defaults apply: the same look, lit by the wallpaper.
- `mochi_look::quick()` gives the theme for a first frame. `LookWatch` brings the wallpaper's colours a moment later and
  every change after that. Call `refresh()` on `WindowEvent::SettingChanged` and when a window comes to the front.

### Palette

| Name | For | With the sample wallpaper, dark |
| --- | --- | --- |
| `surface` | the panel; make it opaque with `.with_alpha(255)` unless it is glass | `#0e1019` |
| `raised` | laid over the surface; choose its strength with `.with_alpha(n)`, below | white |
| `text`, `text_muted` | what matters, and what only helps | white, a readable grey |
| `accent`, `on_accent` | the chosen thing and folders; text on a filled accent | pale blue, near black |
| `focus` | the ring of the keyboard | the accent |
| `warning` | something went wrong or needs care | amber |
| `border` | lines between parts, 1 DIP | white at 18% |

Every text colour has a contrast of at least 4.5 on the surface; the palette sees to it. For a colour from outside, such
as a tag's, use `palette.on_surface(colour)`.

| State | Fill |
| --- | --- |
| Sidebar behind its rows | `raised` at alpha 10 |
| Under the pointer | `raised` at 16 to 18 (28 for the window's own buttons) |
| Chosen, a row | `accent` at 34, with a 3 DIP bar in the accent at its left, half the row tall |
| Chosen, a tile or preview | `accent` at 40, with a 2 DIP ring in `focus` |
| What is in a file | a panel over the lists, 14 from its edges, the name and facts in 46 at the top; text in Consolas at 93% of the body size |
| The same beside the lists | 26% of the window, 240 to 480; the name and facts in 66; the picture right under them |
| Choosing by typing | a field like that of the path with a check list in it, in place of the path or the search; what fits is chosen in the list meanwhile |
| Finding files | a field like that of the path with a magnifier in it and a cross at its right; behind a name the folder it was found in, in `text_muted` |
| The keyboard is here | a 2 DIP ring in `focus`, 1 DIP inside. A list whose chosen row shows it already needs none |
| Cannot be used | the same place, its text at alpha 90; never removed, so nothing jumps |
| A frame dragged to choose | `accent` at 24, with a 1 DIP line in the accent, corners 4 |
| Dragged over a target | the target with `accent` at 40 and a 2 DIP ring in `focus`, a whole list with the ring alone; beside the pointer a panel of one line that says what letting go does, in `text_muted` when it does nothing |

### Light

Draw `DrawOp::wash(bounds, radius, theme)` first, under everything else on a panel. It gives nothing when the theme has
none. Large windows are solid with the wash on them; small things that float over the desktop (menus, pop-ups, overlays)
are glass: `Fill::panel(theme, scale)`.

## Type

| Use | Font | Size |
| --- | --- | --- |
| Names of pages, panels and their parts | `Font::heading` (Fredoka) | Title 20, Subtitle 15 |
| Everything else | `theme.font` (Nunito Sans) | Body 13 |
| Details: dates, sizes, headings of columns, footers | `theme.font`, mostly `text_muted` | Caption 11 |
| Icons | `theme.icon_font` (Segoe Fluent Icons), names in `mochi_ui::glyph` | 13 to 18, 28 and more when alone |

Always go through `theme.text_size(…)`: users change the size. **Never use the heading font for numbers that change or
for the user's own words**: its digits differ in width and it lacks many letters. Both fonts are inside the program.

## Sizes, in DIPs

Everything is laid out in DIPs and multiplied by `Monitor::scale()` or `dpi / 96` once, when it is drawn.

| What | Size |
| --- | --- |
| Rows with one line | 32 |
| Rows with two lines | 48, icon 28 |
| Space at the edge of a window's part | 12 (8 in a small panel) |
| Inside a row, before its icon and after its last word | 10 |
| Between an icon and its text | 10 to 12 |
| Sidebar | about 200, and left out of narrow windows |
| Title strip of a window | 32, its three buttons 46 wide each |
| Corners | `theme.radius` (16) for panels, 0.8 of it for rows in small panels, 0.6 in large windows |
| Lines | 1, in `border` |
| Tiles in the grid | at least 124 wide, 156 high, 2 apart from the next on each side; a picture of what is in it 96 or an icon 56, the name in two lines of 18, corners 0.6 of `theme.radius` |
| Tabs in the title strip | 28 high, 200 wide at most, 120 pinned, corners 8; the one shown with `raised` at 28 |
| Two folders side by side | the same width each, at least 260, with a line of 1 between them; the one in use has the line under its columns in `accent` |
| Tabs in the sidebar | the same, one below another, 2 apart and 12 below the places |
| Folders in columns | the same width each, at least 220, 17 apart with a line of 1 between them; only the one in use has the accent |
| Columns of a list | 64 to 600 wide, the name at least 160; the line at an edge shows only under the pointer, 2 wide in `accent` when it can be dragged |
| Something carried by the pointer | a panel of one line, at most 220 wide, 12 right of the pointer and 8 below; where it would go is a line of 2 in `accent` |
| Field for a name in a list | over the name, 3 inside the row, with a ring of 2 in `focus`, corners 6; all but the extension selected |
| Panel over a list | lines of 32, 4 inside its edge, 4 below what opened it; solid, with a line of 1 in `border` |
| Question | 340 × 148, 16 inside its edge, a little above the middle; title, what it is about, what follows from it, then the answers at the right. The one that changes nothing comes first and has the keyboard; the other is in `warning` |
| Question with two files | the same, 420 wide; the files side by side in fields of `raised` at 14, corners 8, 12 apart; under them what follows, in two lines when folders can be merged, then a choice for all others. In windows too low for it, without what follows |
| Something that can be tried again | what went wrong in `warning` at the left of the footer, "Try again" or "Do it as administrator" in `accent` with its key at the right |
| List of jobs | a panel 420 wide over the right end of the footer; each 52 high: what it does, how far it is in `text_muted`, a line of 2 under both, its buttons of 30 at the right. Paused ones have the line in `text_muted` |
| List of actions | a panel 440 wide in the middle, near the top: what it is about in `text_muted`, a field with a magnifier and no ring, then at most 10 lines of 32 with icon, words and key. The first has the keyboard while typing |
| Context menu | the same lines, 280 wide, where the pointer is, without the field; its last line opens the whole list. The programs to open a file with look the same, with what they are for in `text_muted` above them |
| Renaming many | a panel at most 620 wide, 16 inside its edge: two fields of 34 side by side, 8 apart, the one with the keyboard with a ring of 2; choices in lines of 30; then at most 14 files in lines of 24, the old name in `text_muted` and the new one beside it. What cannot be is in `warning`, first, and with why. The answers at the lower right, the one that does it in `accent`. In low windows without the signs |
| Installing and removing | a window of 480 × 290 with one question: title with the mark, at most 4 lines in `text_muted`, the answers at the lower right. Installing has the keyboard on "Install", removing on "Cancel" |
| How far a job is | a line of 2 over the footer in `accent`, on one in `border`; words at the left, what can be done at the right |
| Files that are cut | as faint as hidden ones, until they are pasted or something else is copied |
| Icons of programs in rows | 18, on whole pixels |
| Scroll bar | 3 wide, 6 under the pointer, in a strip of 12; at least 24 high |

An `App` window keeps its smallest size (`Window::set_min_size`), and at that size nothing overlaps or is cut off except
long names, which end in "…". A layout test checks it.

## Motion

- Windows runs every animation (`composition::Morph`, `Layer::reveal`, `Layer::conceal`), so an animation costs this program
  nothing per frame. `Motion::MOCHI` is for small panels; `Motion::BLOB`, calmer, for large ones.
- Opening may overshoot a little and settle. Closing never does, and is quicker.
- Pop-ups fade in over 120 ms while sliding a few pixels into place.
- A reaction to a key or click starts in the next frame. Never delay what the user asked for to show an animation.
- The wheel glides, a third of the way left after 50 ms. Keys and touchpads scroll at once.
- With `theme.motion` false (mochi.toml or Windows' own setting) everything is where it ends, at once.

## Keyboard

- Tab goes between parts, arrows within one, Enter opens, Escape closes or goes back one step, typing filters or finds.
- A button of the bar is a sign in 32 x 32, muted, and pale while it can do nothing. The footer says what it does while the pointer is on it.
- Things are arranged where they are, without a mode: dragged past 4 DIPs they move, an accent line 2 thick shows where to, and Escape gives up.
- Ctrl+K lists what can be done with the chosen thing, as in Pop. Ctrl+F searches, F2 renames, Ctrl+, opens settings.
- Settings are rows on panels: name and one line about it at the left, control at the right, and an arrow beside the name of what is not
  as usual. Large windows scroll on a surface of their own, so that the wash goes on under it.
- Sizes are areas in the accent, folders are panels around them with their name on top, 2 DIPs apart. What is chosen has the ring of the
  keyboard, and what is under the pointer a thin line. A picture always has a list beside it that says the same.
- What has the keyboard always shows it. After something is deleted, the keyboard goes to what took its place.
- Text fields: `mochi_ui::edit::Editor` with `Window::text_mouse`. Never edit typed text by hand.
- A surface that took the keyboard gives it back to the window it came from (`toplevel::give_back`).

## Heard, not seen

- Whatever is drawn or takes clicks has a name for screen readers, and the keyboard is always on one of them.
- First the name, then what else there is to know, in the order of the columns. No signs that only look good.
- What happens elsewhere than where the keyboard is, and matters, is said once, by itself.

## Words

Plain, short and calm, in British English ("colour", "minimise"), like a person who knows and does not show off.

- Say what happened and what to do: "This folder is gone", "Windows does not let you look into this folder".
  Never "An error occurred", never an error code alone, never "Oops".
- Buttons say what they do: "Delete 3 files", not "OK". Sentence case, no full stop on buttons and labels.
- No exclamation marks, no emoji, no "please", no "successfully".
- One thing has one name, in the window, the settings, the documents and the code.
- Names of parts are short, soft words (Pop, Flip, Puff, Pocket). A new one needs a reason: ordinary things keep
  ordinary names.

## Icon

`assets/make.py` draws it: the shell's character on something of this program's own, with the shell's three colours
(`#12131c`, `#ffffff`, `#82a5ff`) and line widths. At 24 pixels and less the face has eyes only. Run it with
`uv run assets/make.py`; never edit its output.

## Before showing anything

1. `render` it with sample data, dark and light, at 100, 150 and 200%, and look at the pictures.
2. Try it on the real desktop: with the keyboard alone, with a pale and a dark wallpaper, with animations off.
3. Try it with a long name, an empty list, 100,000 of it, and when it fails.
