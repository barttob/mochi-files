# Mochi Files and Mochi Shell

Mochi Files is a program of its own: its own repository, releases, settings and process. It works without Mochi Shell and
never needs it. With it, the two behave as one.

## What comes from the shell

| Here | What | Edited here? |
| --- | --- | --- |
| `mochi/` | The shell's shared crates, fonts and brand, compiled as they are | **Never** |
| `look/src/theme.rs` | How `[glaze]` becomes a theme | **Never** |
| `reference/` | The shell's own code, decisions and screenshots, to learn from; not compiled | **Never** |
| `look/src/lib.rs`, `docs/design.md`, `assets/make.py`, `scripts/sync-mochi.ps1` | The same in Mochi Files and Mochi Tiles | Yes, in both |

`mochi/REVISION` says which commit they are from. To take the shell's newer ones:

```powershell
scripts/sync-mochi.ps1 -From D:\DEV\mochi     # a checkout; without -From, the dev branch from GitHub
cargo clippy --workspace --all-targets -- -D warnings
```

`scripts/reference.txt` lists what goes into `reference/`. The shared crates take their dependencies' versions from this
workspace; the script says when the shell's differ.

### Something is missing in the shared crates

1. Is it only for Mochi Files? Put it in a crate of this project. A Windows call goes into `files-windows` (`windows/`), modelled on
   `mochi-windows`: the only other one with `unsafe`, a safe function around each call,
   a `// SAFETY:` note wherever a pointer is followed, `unsafe_op_in_unsafe_fn` denied.
2. Would the shell use it too, or is it a mistake in a shared crate? Change it **in the shell's repository** first, test it
   there, then sync. A change made in `mochi/` is lost at the next sync.

`WindowId::from_raw` and `raw` carry window handles between the two Windows crates.

## Names that must not collide

| | Mochi Shell | Mochi Files |
| --- | --- | --- |
| Program | `mochi.exe` | `mochi-files.exe` |
| Settings | `%APPDATA%\MochiShell\mochi.toml` | `%APPDATA%\MochiFiles\` |
| State | `%LOCALAPPDATA%\MochiShell` | `%LOCALAPPDATA%\MochiFiles` |
| Pipe | `\\.\pipe\MochiShell-<session>` | `\\.\pipe\MochiFiles-<session>` |
| Program folder | `%LOCALAPPDATA%\Programs\MochiShell` | `%LOCALAPPDATA%\Programs\MochiFiles` |

`%APPDATA%\MochiShell` and `%LOCALAPPDATA%\MochiShell` belong to the shell: read `mochi.toml`, write nothing there. The
shell's uninstaller may delete both folders. `mochi_windows::pipe::name()` is the shell's pipe; for your own, use
`pipe::name().replace("MochiShell", "MochiFiles")` with `PipeServer::start_at` and `pipe::send_to`.

`tasks::is_mochi` means "of this process". The shell's windows are another program's here, and this program's are to the
shell.

## Talking to the shell

One request line and one answer line on its pipe (`reference/docs/decisions/0036-poke.md`):

```rust
let reply = poke::read_reply(&pipe::send("run blob.peek Copied 3 files", Duration::from_millis(300))?);
```

- Always from a thread that may wait, never the interface thread. No answer means the shell is not running: carry on
  without it, and say nothing.
- `mochi_core::command::BUILT_IN` lists every command. A shell older or newer than this program may not know one: it
  answers `error: …`, which is as good as no answer.
- Only offer what has a use without the shell too. Nothing may depend on it.


### What fits together

| With the shell | How | Needs a change in the shell |
| --- | --- | --- |
| **The same look, live** | `look/` | no, done |
| "Add to Pocket" on files | `run pocket.add <path>`, one for each file | no |
| "Pin to Box" on programs and folders | `run box.pin <path>` | no |
| A long copy shows in the Blob and peeks when it is done | a custom Bit with `file` and `live` reading `jobs.txt` (`docs/config.md`, `[shell]`); `run blob.peek <text>` | no |
| Drag files to Pocket and out of it | `mochi_windows::dragdrop`, as with any program | no |
| Pop opens folders here, and "Show in folder" | `shell.launch` follows Windows' default for folders ([0033](decisions/0033-instead-of-explorer.md)). `shell.reveal` always starts Explorer | yes: `shell.reveal` should ask which program shows folders |
| Pop finds files with this program's index | the index answers on this program's pipe | yes: a source in `reference/services/pop/`, beside Everything |
| Win+E without a window | newer builds of Windows do not ask the registry for it; the shell's keyboard hook always runs | yes: take Win+E and start the default for folders, when that is not Explorer |
| Mochi Tiles tiles the window like any other | nothing to do: it is an ordinary resizable window. Dialogs must be owned windows so that they float | no |

A native Files Bit (recent folders, running jobs) comes last, once the custom Bit has shown what is worth having.

## Licences

Mochi Shell and this project are under the MIT licence, and so is everything in `mochi/` and `reference/`. The fonts are
under the SIL Open Font License, whose texts are beside them. For other projects' code see `docs/inspiration.md`: some of it
must not be copied.
