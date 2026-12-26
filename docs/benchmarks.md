# Benchmarks

What the [README](../README.md) and the budgets in [AGENTS.md](../AGENTS.md#budgets) say about speed and memory can be checked on any PC, by the
program itself:

```powershell
mochi-files benchmark | Out-Host
```

`| Out-Host` has PowerShell wait for it. `> result.md` keeps the table. It takes about 45 seconds. Close what keeps the PC busy, and leave it alone
until it is done: windows open and close by themselves.

|Option|What|
|---|---|
|`--files <n>`|so many files instead of 100,000, from 1,000 to 1,000,000. Only 100,000 has a budget for reading|
|`--no-windows`|leaves out the start and memory, for which windows open|

It ends with 1 when something is over its budget.

## What it does to the PC

It makes `%TEMP%\mochi-files-benchmark-<number>` with empty files in it, and deletes that at the end. Nothing else is written, none of your folders is
changed, and nothing goes online. If it is closed before its end, delete that folder yourself.

A drive keeps the room for the list of its files once it has grown. With 1,000,000 files that is about 1 GB, for good.

## What the lines mean

|Line|What is measured|
|---|---|
|Read a folder: something to show|from asking for the folder to its first rows. After 50 ms there is a first part, unless everything is read by then|
|Read a folder: everything, in order|until all files are there, sorted by name. **Budget 250 ms**|
|The same by Windows alone|only listing the names, in no order, with nothing done to them. Nobody can be quicker. When it takes much longer than in another run, the PC was busy|
|Find names in it|every file with "kyoto" and "12" in its name, without an index|
|An event: …|how long the window hears nothing else: working out what the event means, and drawing all of the window after it. **Budget 8 ms**|
|Start, to the first frame|from the process being made to its first picture, on the folder of Windows, with every setting at its default. **Budget 200 ms**|
|Memory|what Task Manager shows as "Memory", 4 seconds after the start. **Budget 40 MB**, and 30 MB more for each 100,000 files|

- **Middle** is the median, and the budget holds for it. For events it holds for **95 of 100**, since one that is late is felt.
- The files were just made, so Windows has them in memory. A first look after the PC has started is slower, on a hard disk many times.
- Before the events, some frames are drawn that do not count: the graphics card gets ready once, which is a part of the start.
- Events are drawn at 100%, to surfaces that nobody sees. The window leaves out what has not changed, so it is quicker than this.

Not in it: the processor while idle (`scripts/measure.ps1`), copying and archives ([0039](decisions/0039-packing.md)), and other programs. A comparison with
Explorer would need its first frame, which nobody can ask it for.

## On one PC

2026-12-27, Intel Core i5-14600K, 32 GB, NVMe SSD, Windows 11 with Defender on. One of three runs in a row, which were alike.

|What|Middle|95 of 100|Worst|Budget|
|---|---|---|---|---|
|Read a folder: something to show|112 ms|115 ms|115 ms||
|Read a folder: everything, in order|115 ms|124 ms|124 ms|250 ms|
|The same by Windows alone, in no order|27 ms|28 ms|28 ms||
|Find names in it, without an index|51 ms|52 ms|52 ms||
|An event: show the list that was read|4.97 ms|5.34 ms|5.81 ms|8 ms|
|An event: a page further|1.62 ms|1.89 ms|2.27 ms|8 ms|
|An event: scroll|1.60 ms|1.89 ms|2.12 ms|8 ms|
|An event: find a name by its first letter|2.02 ms|2.31 ms|2.72 ms|8 ms|
|An event: choose everything, or one again|1.95 ms|2.25 ms|2.54 ms|8 ms|
|An event: 100 new files in it|2.99 ms|3.55 ms|4.91 ms|8 ms|
|Start, to the first frame|171 ms|177 ms|177 ms|200 ms|
|Memory, an ordinary folder|17.0 MB|||40 MB|
|Memory, 100,000 files|32.6 MB|||70 MB|

With a compiler running beside it, showing the list (95 of 100: 10 ms) and the start (244 ms) were over budget.
