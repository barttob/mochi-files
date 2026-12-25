# Footprint

Measurements of `mochi-files.exe` against the budgets in [AGENTS.md](../AGENTS.md#budgets). `scripts/measure.ps1 -Record` adds rows.

- **Memory**: private working set (Task Manager's "Memory"), after a few seconds idle.
- **Processor**: average over the sample, as a share of all logical processors.
- **Start**: from the process being made to its first frame. The folder is usually read by then, but not always.

| Date | Commit | Run | Memory | Processor | Size | Start |
| --- | --- | --- | --- | --- | --- | --- |
| 2026-12-25 | the foundation | `C:\Windows` | 16.7 MB | 0.000 % | 1.18 MB | 180 ms (209 at most in three runs) |
