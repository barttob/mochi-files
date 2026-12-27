# Footprint

Measurements of `mochi-files.exe` against the budgets in [AGENTS.md](../AGENTS.md#budgets). `scripts/measure.ps1 -Record` adds rows.

- **Memory**: private working set (Task Manager's "Memory"), after a few seconds idle.
- **Processor**: average over the sample, as a share of all logical processors.
- **Start**: from the process being made to its first frame. The folder is usually read by then, but not always.

| Date | Commit | Run | Memory | Processor | Size | Start |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-25 | the foundation | `C:\Windows` | 16.7 MB | 0.000 % | 1.18 MB | 180 ms (209 at most in three runs) |
| 2026-12-25 | following and choosing | `C:\Windows` | 17.0 MB | 0.010 % | 1.21 MB | 182 ms |
| 2026-12-25 | following and choosing | 100,000 files | 30.8 MB | not measured | 1.21 MB | not measured alone |
| 2026-12-25 | scrolling, parts, typed paths | `C:\Windows` | 16.4 MB | 0.003 % | 1.27 MB | 181 ms |
| 2026-12-25 | icons, counting, dates | `C:\Windows` | 16.4 MB | 0.000 % | 1.38 MB | 191 ms |
| 2026-12-25 | screen readers | `C:\Windows` | 16.6 MB | 0.000 % | 1.44 MB | 175 ms |
| 2026-12-25 | tabs | `C:\Windows` | 18.1 MB | 0.003 % | 1.50 MB | 185 ms |
| 2026-12-25 | one window, tabs in the sidebar | `C:\Windows` | 17.0 MB | 0.000 % | 1.52 MB | 178 ms |
| 2026-12-25 | two folders side by side | `C:\Windows` | 16.8 MB | 0.000 % | 1.53 MB | 185 ms |
| 2026-12-25 | grid, a view for each folder | `C:\Windows` | 16.7 MB | 0.000 % | 1.55 MB | 199 ms, 167 ms (median of 20) on a calmer PC, the same as before it |
| 2026-12-25 | columns to choose, move and widen | `C:\Windows` | 17.6 MB | 0.005 % | 1.57 MB | 206 ms; median of 24 168 ms, 167 to 247 |
| 2026-12-25 | favourites in the sidebar | `C:\Windows` | 16.6 MB | 0.000 % | 1.59 MB | 185 ms; median of 20 164 ms, and 166 ms with kept tabs and favourites |
| 2026-12-25 | the window opens where it was | `C:\Windows` | 16.9 MB | 0.003 % | 1.61 MB | 173 ms; with everything kept, medians of 20: 178 ms, and 172 ms maximised |
| 2026-12-25 | folders in columns | `C:\Windows` | 16.3 MB | 0.000 % | 1.63 MB | 187 ms; with everything kept, medians of 20: 167 ms in rows, 170 ms in columns |
| 2026-12-25 | new folders and files, names, undo | `C:\Windows` | 17.0 MB | 0.000 % | 1.69 MB | 180 ms; with everything kept, median of 20: 173 ms |
| 2026-12-25 | deleting | `C:\Windows` | 16.5 MB | 0.003 % | 1.74 MB | 191 ms; median of 20: 183 ms, from 167 to 344 ms |
| 2026-12-25 | copying, moving, the clipboard | `C:\Windows` | 16.7 MB | 0.000 % | 1.80 MB | 193 ms; median of 20: 167 ms, from 166 to 197 ms |
| 2026-12-25 | taken names, pausing and stopping | `C:\Windows` | 16.1 MB | 0.000 % | 1.84 MB | 184 ms; median of 20: 167 ms, from 162 to 205 ms |
| 2026-12-26 | who has a file open, trying again | `C:\Windows` | 17.0 MB | 0.003 % | 1.85 MB | 183 ms; median of 20: 166 ms, from 161 to 189 ms |
| 2026-12-26 | several jobs at once | `C:\Windows` | 16.8 MB | 0.003 % | 1.87 MB | 189 ms; median of 40: 178 ms, from 171 to 188 ms; the program before it, in turn with this one: 178 ms too |
| 2026-12-26 | doing it as administrator | `C:\Windows` | 16.7 MB | 0.008 % | 1.92 MB | 198 ms; median of 20: 172 ms, from 167 to 222 ms |
| 2026-12-26 | the list of actions | `C:\Windows` | 17.3 MB | 0.000 % | 1.94 MB | 187 ms; median of 20: 169 ms, from 161 to 198 ms |
| 2026-12-26 | Windows' own menu, open with | `C:\Windows` | 16.7 MB | 0.003 % | 1.98 MB | 184 ms; median of 20: 170 ms, from 165 to 198 ms |
| 2026-12-26 | dragging | `C:\Windows` | 17.1 MB | 0.005 % | 2.00 MB | 173 ms; median of 20: 166 ms, from 160 to 216 ms |
| 2026-12-26 | renaming many | `C:\Windows` | 17.4 MB | 0.005 % | 2.06 MB | 170 ms; median of 20: 173 ms, from 169 to 254 ms |
| 2026-12-26 | with Mochi Shell, shortcuts | `C:\Windows` | 17.7 MB | 0.005 % | 2.10 MB | 191 ms; median of 20: 178 ms, from 170 to 214 ms |
| 2026-12-26 | installer, updates, crash reports | `C:\Windows` | 16.9 MB | 0.008 % | 2.22 MB | 187 ms; median of 25: 176 ms, from 170 to 375 ms; that of "dragging" in turn with it: 175 ms |
| 2026-12-26 | preview | `C:\Windows` | 18.3 MB | 0.010 % | 2.29 MB | 194 ms; median of 20: 176 ms, from 170 to 198 ms. With a preview after 156 large photos: 29.1 MB |
| 2026-12-26 | thumbnails, preview beside the list | `C:\Windows` | 17.3 MB | 0.000 % | 2.30 MB | 180 ms; median of 20: 176 ms, from 175 to 187 ms. A grid of 302 photos scrolled through eight times: 32.9 MB, with the preview 35.9 MB |
| 2026-12-26 | finding files | `C:\Windows` | 17.2 MB | 0.000 % | 2.35 MB | 175 ms; median of 20: 179 ms, from 170 to 220 ms. With 22,000 files found on `C:\`: 38.3 MB |
| 2026-12-26 | index of names (off) | `C:\Windows` | 18.1 MB | 0.005 % | 2.42 MB | 188 ms; median of 20: 178 ms, from 170 to 208 ms. Switched on, its helper takes 124 MB for 2.2 million names |
| 2026-12-26 | opening folders instead of Explorer (off) | `C:\Windows` | 16.5 MB | 0.000 % | 2.45 MB | 195 ms; median of 20: 171 ms, from 165 to 197 ms |
| 2026-12-26 | ZIP files like folders | `C:\Windows` | 17.1 MB | 0.003 % | 2.51 MB | 191 ms; median of 20: 171 ms, from 165 to 211 ms |
| 2026-12-26 | settings window | `C:\Windows` | 16.5 MB | 0.000 % | 2.63 MB | 195 ms; median of 20: 171 ms, from 166 to 183 ms. The settings window, a process of its own: 17.5 MB while it is open |
| 2026-12-26 | arranging, rules for folders | `C:\Windows` | 16.6 MB | 0.000 % | 2.67 MB | 197 ms; median of 20: 171 ms, from 166 to 203 ms |
| 2026-12-26 | sizes as a picture | `C:\Windows` | 16.6 MB | 0.003 % | 2.75 MB | 194 ms; median of 20: 172 ms, from 166 to 177 ms. The window with sizes, a process of its own: 93 MB with all of `C:\`, 1,036,141 files in about 4 s |
| 2026-12-27 | making ZIP files, TAR files | `C:\Windows` | 16.4 MB | 0.000 % | 2.83 MB | 187 ms; median of 20: 167 ms, from 166 to 180 ms. 21 MB after packing 708 MB |
| 2026-12-27 | files out of archives to other programs | `C:\Windows` | 16.5 MB | 0.000 % | 2.85 MB | 195 ms; median of 20: 177 ms, from 166 to 200 ms |
| 2026-12-27 | benchmark | `C:\Windows` | 17.0 MB | 0.000 % | 2.89 MB | median of 10: 171 ms, from 166 to 177 ms. From here on `mochi-files benchmark` measures the start and memory ([benchmarks.md](benchmarks.md)) |
| 2026-12-27 | many small files at once, every name | `C:\Windows` | 17.0 MB | 0.016 % | 2.91 MB | median of 10: 172 ms, from 166 to 182 ms |
| 2026-12-27 | width of the preview, pages of a PDF | `C:\Windows` | 16.9 MB | 0.003 % | 2.91 MB | median of 10: 178 ms, up to 181 ms |
| 2026-12-27 | other names for what was found | `C:\Windows` | 17.1 MB | 0.000 % | 2.95 MB | median of 10: 171 ms, up to 182 ms |
| 2026-12-27 | films and songs play | `C:\Windows` | 16.4 MB | 0.000 % | 3.01 MB | median of 10: 179 ms, up to 183 ms |
| 2026-12-27 | the Recycle Bin in the sidebar | `C:\Windows` | 16.9 MB | 0.003 % | 3.04 MB | 194 ms, once |

Of the start, about 142 ms are Direct3D making its device, most of it the graphics card's driver being loaded (RTX 4070 Ti, in the shell's shared
`mochi-windows/src/paint.rs`), and that varies by 35 ms by itself. All of this program's own work is about 25 ms.
