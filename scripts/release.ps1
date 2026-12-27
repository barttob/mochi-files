<#
.SYNOPSIS
Builds a release of Mochi Files and its signed update manifest for GitHub Releases.

.DESCRIPTION
Builds the program and copies it to dist\v<version>\MochiFilesSetup.exe: it installs itself when it is called so. Beside it
goes mochi-files-update.txt (version, address, size, SHA-256, notes), signed with the key in %USERPROFILE%\.mochi-files-release
or, on GitHub, in the environment variable MOCHI_FILES_UPDATE_KEY. It publishes nothing: a push to main does that, and
.github/workflows/ci.yml calls this for it (docs/decisions/0046-releases.md).

The key is made once, by whoever makes releases:
  cargo run -- release keygen
It prints the public half, which goes into fresh\update-key.txt and is committed. The private half stays in that folder,
encrypted for this Windows user. Keep a copy somewhere safe: without it installed copies take no update any more.
`mochi-files release copy-key` puts it on the clipboard, for GitHub's secret.

.PARAMETER Version
The version of a program that is built already, with -NoBuild; otherwise it is the one in Cargo.toml. CI passes what
scripts/version.ps1 chose.

.EXAMPLE
scripts/release.ps1 -Notes "Previews with Space."
#>
param(
    # One line about what is new, shown beside "Update".
    [Parameter(Mandatory)][string]$Notes,
    [switch]$NoBuild,
    [string]$Version = ''
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Get-Content fresh\update-key.txt -Raw)) {
    throw 'fresh\update-key.txt is empty. Make the key first: see the description of this script'
}
if ($Version) {
    if (-not $NoBuild) { throw '-Version names a finished build: add -NoBuild' }
} else {
    $cargo = Get-Content Cargo.toml -Raw
    if ($cargo -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { throw 'no version in Cargo.toml' }
    $Version = $Matches[1]
}

if (-not $NoBuild) {
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
}
$exe = Join-Path $root 'target\release\mochi-files.exe'

$dist = Join-Path $root "dist\v$version"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$setup = Join-Path $dist 'MochiFilesSetup.exe'
Copy-Item $exe $setup -Force
$hash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLowerInvariant()
$size = (Get-Item $setup).Length
$line = ($Notes -replace '[\r\n]+', ' ').Trim()
$manifest = Join-Path $dist 'mochi-files-update.txt'
$text = @(
    "version=$version",
    "url=https://github.com/barttob/mochi-files/releases/download/v$version/MochiFilesSetup.exe",
    "size=$size",
    "sha256=$hash",
    "notes=$line"
) -join "`n"
# UTF-8 without a byte order mark: the signature is for exactly these bytes.
[System.IO.File]::WriteAllText($manifest, "$text`n", (New-Object System.Text.UTF8Encoding $false))

Remove-Item "$manifest.sig" -ErrorAction SilentlyContinue
# A program with a window: reading what it prints makes PowerShell wait for it.
$signed = & $exe release sign $manifest 2>&1 | Out-String
if (-not (Test-Path "$manifest.sig")) { throw "signing failed: $signed" }

Write-Host "Version $version is in $dist ($size bytes)"
