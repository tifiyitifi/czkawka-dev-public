# Rewrite the typographic dash and ellipsis characters the style guide forbids.
# Mirrors the upstream `just fix` grep/perl step without POSIX tools.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File script/fix-dashes.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File script/fix-dashes.ps1 -Check
#
# -Check reports the files that would change and exits 1 without writing.

param(
    [string]$Root = (Split-Path -Parent $PSScriptRoot),
    [switch]$Check
)

$ErrorActionPreference = "Stop"
$Root = (Resolve-Path -LiteralPath $Root).Path

$extensions = @(".rs", ".slint", ".md", ".ftl")
$excludedNames = @("AGENTS.md", "justfile")
$changed = New-Object System.Collections.Generic.List[string]
$skipped = New-Object System.Collections.Generic.List[string]

Push-Location $Root
try {
    $tracked = git ls-files
} finally {
    Pop-Location
}

foreach ($relative in $tracked) {
    $extension = [IO.Path]::GetExtension($relative).ToLowerInvariant()
    if ($extensions -notcontains $extension) { continue }
    if ($excludedNames -contains [IO.Path]::GetFileName($relative)) { continue }

    $path = Join-Path $Root $relative
    if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { continue }

    $bytes = [IO.File]::ReadAllBytes($path)
    $hasBom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    $offset = if ($hasBom) { 3 } else { 0 }
    $utf8 = New-Object System.Text.UTF8Encoding($false, $true)
    try {
        $text = $utf8.GetString($bytes, $offset, $bytes.Length - $offset)
    } catch {
        $skipped.Add($relative)
        continue
    }

    $fixed = $text.Replace([string][char]0x2500, "-").Replace([string][char]0x2013, "-").Replace([string][char]0x2014, "-")
    $ellipsis = [string][char]0x2026
    $fixed = [regex]::Replace($fixed, "$ellipsis\.?", "...")

    if ($fixed -ceq $text) { continue }
    $changed.Add($relative)
    if ($Check) { continue }

    $body = (New-Object System.Text.UTF8Encoding($hasBom, $true)).GetBytes($fixed)
    if ($hasBom) {
        $output = New-Object byte[] ($body.Length + 3)
        $output[0] = 0xEF
        $output[1] = 0xBB
        $output[2] = 0xBF
        [Array]::Copy($body, 0, $output, 3, $body.Length)
        [IO.File]::WriteAllBytes($path, $output)
    } else {
        [IO.File]::WriteAllBytes($path, $body)
    }
}

if ($changed.Count -eq 0) {
    Write-Host "dash/ellipsis check: no changes"
} else {
    $verb = if ($Check) { "would change" } else { "changed" }
    Write-Host "$verb $($changed.Count) file(s):"
    $changed | ForEach-Object { Write-Host "  $_" }
}
if ($skipped.Count -gt 0) {
    Write-Warning "Skipped non-UTF-8 file(s): $($skipped -join ', ')"
}
if ($Check -and $changed.Count -gt 0) { exit 1 }
