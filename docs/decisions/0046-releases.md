# 0046: Every merge to main is a release

As Mochi Shell does it (`reference/docs/decisions/0034-releases.md`). Takes the place of one point of [0028](0028-installing-and-updates.md): the
signing key is on GitHub too.

## Decision

- **Work happens on `dev`; `main` holds what is released.** A push to `main` that passes the checks publishes the next version
  (`.github/workflows/ci.yml`). A push to `dev` publishes a preview installer and removes the one before.
- **Versions count themselves** (`scripts/version.ps1`). `Cargo.toml` names the series, the tags say what is out: after 0.1.1 comes 0.1.2. A new series
  starts by changing `Cargo.toml`, for example to 0.2.0. CI writes the version into its own copy and commits nothing back.
- **Previews are `0.1.2-preview.<run>`**, before 0.1.2 and after 0.1.1, so whoever has one is offered the release after it. Nobody is offered a preview.
- **Commit subjects are the release notes.** One that starts with `Internal: ` is left out.
- **GitHub signs.** The key is the secret `MOCHI_FILES_UPDATE_KEY` of the environment `release`, which must allow only the branch `main`. Only the step that
  signs sees it. `mochi-files release copy-key` puts it on the clipboard for that, kept out of clipboard histories.
- **The C runtime is in the program** (`.cargo/config.toml`), and CI looks that it is. Up to 0.1.1 it needed `VCRUNTIME140.dll`, which a new Windows does not
  have: there it did not start.

## Turned down

- **Signing on the PC of whoever makes releases,** as until 0.1.1. The key never left it, but each merge would wait for a script run by hand.
- **Committing the version back.** It would need a token that may push to `main`, and `dev` would fall behind after each release.

## Limits

- Whoever controls the GitHub account, or gets code into `main`, can publish an update that installed copies trust.
- Another key needs a release signed with the old one that carries the new public half, which `release sign` refuses today.
- When several merges come while a release is made, GitHub keeps only the newest waiting; one release then holds them all.
