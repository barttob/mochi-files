<#
.SYNOPSIS
Draws the pictures in docs\screenshots, which README.md shows, anew.

.DESCRIPTION
The program draws them itself, with the code that draws its window and with sample files, so nobody's own names are in them.
#>
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root
cargo build --release
if ($LASTEXITCODE -ne 0) { throw 'cargo build failed' }
$out = Join-Path $root 'target\screenshots'
& target\release\mochi-files.exe render --scale 150 --out $out | Out-Null
New-Item -ItemType Directory -Force -Path docs\screenshots | Out-Null
foreach ($name in 'list', 'two', 'many', 'actions') {
    Copy-Item (Join-Path $out "$name-wide.png") "docs\screenshots\$name.png" -Force
}
