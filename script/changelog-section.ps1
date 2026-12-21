# Extracts one release section from Changelog.md.
#
# The section starts at a heading such as `## Version 12.1.0-upstream-12.0.2 - 22.12.2026`
# and ends before the next `## ` heading. Comments starting with `<!--` are not special.
#
#   pwsh -NoProfile -File script/changelog-section.ps1 -Version 12.1.0-upstream-12.0.2
#   pwsh -NoProfile -File script/changelog-section.ps1 -Version 12.1.0-upstream-12.0.2 -Output notes.md

param(
    [Parameter(Mandatory = $true)]
    [string]$Version,
    [string]$Changelog = "Changelog.md",
    [string]$Output = ""
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

if ($Version -notmatch '^\d+\.\d+\.\d+-upstream-\d+\.\d+\.\d+$') {
    throw "Version must look like X.Y.Z-upstream-X.Y.Z, got '$Version'"
}

$root = Split-Path -Parent $PSScriptRoot
if (-not [System.IO.Path]::IsPathRooted($Changelog)) {
    $Changelog = Join-Path $root $Changelog
}
if (-not (Test-Path -LiteralPath $Changelog)) {
    throw "Changelog not found: $Changelog"
}

$pattern = '^##\s+Version\s+' + [regex]::Escape($Version) + '(?:\s+-\s+.*)?\s*$'
$lines = [System.IO.File]::ReadAllLines($Changelog)
$start = -1
for ($i = 0; $i -lt $lines.Count; $i++) {
    if ($lines[$i] -match $pattern) {
        $start = $i
        break
    }
}
if ($start -lt 0) {
    throw "Changelog has no section for version $Version"
}

$section = New-Object System.Collections.Generic.List[string]
for ($i = $start + 1; $i -lt $lines.Count; $i++) {
    if ($lines[$i].StartsWith('## ')) {
        break
    }
    $section.Add($lines[$i])
}
while ($section.Count -gt 0 -and [string]::IsNullOrWhiteSpace($section[0])) {
    $section.RemoveAt(0)
}
while ($section.Count -gt 0 -and [string]::IsNullOrWhiteSpace($section[$section.Count - 1])) {
    $section.RemoveAt($section.Count - 1)
}
if ($section.Count -eq 0) {
    throw "Changelog section for $Version is empty"
}

if ($Output) {
    if (-not [System.IO.Path]::IsPathRooted($Output)) {
        $Output = Join-Path (Get-Location) $Output
    }
    $directory = Split-Path -Parent $Output
    if ($directory -and -not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Force -Path $directory | Out-Null
    }
    $text = ($section -join "`n") + "`n"
    [System.IO.File]::WriteAllText($Output, $text, [System.Text.UTF8Encoding]::new($false))
    return
}

$section | ForEach-Object { Write-Output $_ }
