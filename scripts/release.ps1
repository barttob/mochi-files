<#
.SYNOPSIS
Builds a release of Mochi Files and its signed update manifest for GitHub Releases.

.DESCRIPTION
Builds the program and copies it to dist\v<version>\MochiFilesSetup.exe: it installs itself when it is called so. Beside it
goes mochi-files-update.txt (version, address, size, SHA-256, notes), signed with the key in %USERPROFILE%\.mochi-files-release
or, on a PC without that, in the environment variable MOCHI_FILES_UPDATE_KEY. The version is the one in Cargo.toml.

The key is made once, by whoever makes releases:
  cargo run -- release keygen
It prints the public half, which goes into fresh\update-key.txt and is committed. The private half stays in that folder,
encrypted for this Windows user. Keep a copy somewhere safe: without it installed copies take no update any more.

.EXAMPLE
scripts/release.ps1 -Notes "Previews with Space." -Publish
#>
param(
    # One line about what is new, shown beside "Update".
    [Parameter(Mandatory)][string]$Notes,
    # A file with what the page of the release says, in Markdown; the line above without one.
    [string]$Page,
    # Pushes the files on a branch of their own, and the tag, after which .github/workflows/release.yml makes the release.
    [switch]$Publish
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

if (-not (Get-Content fresh\update-key.txt -Raw)) {
    throw 'fresh\update-key.txt is empty. Make the key first: see the description of this script'
}
$cargo = Get-Content Cargo.toml -Raw
if ($cargo -notmatch '(?ms)\[workspace\.package\].*?^version\s*=\s*"([^"]+)"') { throw 'no version in Cargo.toml' }
$version = $Matches[1]

if ($Publish) {
    if (git status --porcelain) { throw 'Commit first: the release is of what is committed' }
    if ((git rev-parse HEAD) -ne (git rev-parse '@{upstream}')) { throw 'Push first, and wait for the checks' }
    if (git tag -l "v$version") { throw "There is a v$version already" }
}

cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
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

if ($Publish) {
    # A commit with these files and nothing else, which touches neither the folder nor any branch here.
    $text = if ($Page) { Get-Content $Page -Raw -Encoding UTF8 } else { "$line`n" }
    $said = Join-Path $dist 'notes.md'
    [System.IO.File]::WriteAllText($said, $text, (New-Object System.Text.UTF8Encoding $false))
    # Git must not touch line ends: the signature is for these bytes.
    $kept = Join-Path $dist '.gitattributes'
    [System.IO.File]::WriteAllText($kept, "* -text`n")
    $env:GIT_INDEX_FILE = Join-Path $dist 'index'
    try {
        Remove-Item $env:GIT_INDEX_FILE -ErrorAction SilentlyContinue
        foreach ($file in $setup, $manifest, "$manifest.sig", $said, $kept) {
            $blob = git hash-object -w --no-filters $file
            if ($LASTEXITCODE -ne 0) { throw 'git hash-object failed' }
            git update-index --add --cacheinfo "100644,$blob,$(Split-Path -Leaf $file)"
            if ($LASTEXITCODE -ne 0) { throw 'git update-index failed' }
        }
        $tree = git write-tree
        if ($LASTEXITCODE -ne 0) { throw 'git write-tree failed' }
    } finally {
        Remove-Item $env:GIT_INDEX_FILE -ErrorAction SilentlyContinue
        Remove-Item Env:GIT_INDEX_FILE
    }
    $commit = git commit-tree $tree -m "Signed files of v$version"
    if ($LASTEXITCODE -ne 0) { throw 'git commit-tree failed' }
    git push --quiet origin "${commit}:refs/heads/signed-v$version"
    if ($LASTEXITCODE -ne 0) { throw 'pushing the files failed' }
    git tag "v$version"
    git push --quiet origin "v$version"
    if ($LASTEXITCODE -ne 0) { throw 'pushing the tag failed' }
    Write-Host "Version $version is on its way: https://github.com/barttob/mochi-files/actions"
    return
}

Write-Host "Version $version is in $dist ($size bytes). Publish it with:"
Write-Host "  gh release create v$version `"$setup`" `"$manifest`" `"$manifest.sig`" --title `"Mochi Files $version`" --notes `"$line`""
