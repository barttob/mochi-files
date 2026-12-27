<#
.SYNOPSIS
Prints the version the next release gets, and with -Write puts it into Cargo.toml and the program's manifest.

.DESCRIPTION
Cargo.toml says which series is being made (0.1.0 means 0.1) and the tags say what is out: the first release of a
series takes Cargo.toml's version, and each one after it the next number (0.1.1, 0.1.2 ...). To start a new series,
change the version in Cargo.toml, for example to 0.2.0. CI runs this; the changed files are not committed.

.PARAMETER Preview
A suffix such as preview.12, which sorts before the release of the same number.

.EXAMPLE
scripts/version.ps1
#>
param(
    [string]$Preview = '',
    [switch]$Write
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$file = Join-Path $root 'Cargo.toml'
$cargo = [System.IO.File]::ReadAllText($file)
$pattern = '(?ms)(\[workspace\.package\].*?^version\s*=\s*")(\d+)\.(\d+)\.(\d+)(")'
if ($cargo -notmatch $pattern) { throw 'no version like 0.1.0 in Cargo.toml' }
$series = "$($Matches[2]).$($Matches[3])"
$patch = [int]$Matches[4]

$tags = @(git -C $root tag -l "v$series.*")
if ($LASTEXITCODE -ne 0) { throw 'cannot list the tags' }
foreach ($tag in $tags) {
    if ($tag -match "^v$([regex]::Escape($series))\.(\d+)$") { $patch = [Math]::Max($patch, [int]$Matches[1] + 1) }
}

$version = "$series.$patch"
if ($Preview) { $version += "-$Preview" }
if ($Write) {
    $changed = [regex]::Replace($cargo, $pattern, "`${1}$version`${5}")
    $plain = New-Object System.Text.UTF8Encoding $false
    [System.IO.File]::WriteAllText($file, $changed, $plain)
    # Windows wants four numbers there, and knows no previews.
    $about = Join-Path $root 'app\app.manifest'
    $was = [System.IO.File]::ReadAllText($about)
    $name = '(name="Mochi\.Files" version=")[\d.]+(")'
    if ($was -notmatch $name) { throw 'no version in app\app.manifest' }
    [System.IO.File]::WriteAllText($about, [regex]::Replace($was, $name, "`${1}$series.$patch.0`${2}"), $plain)
}
$version
