# Expires stale build artefacts for the desktop product before a large build.
#
# Safe by default: it only touches old dist archives and stale staging under
# .ai_tmp/. Build caches stay untouched unless -CleanIncremental or -Aggressive
# is passed, so the next debug build stays incremental. It never deletes files
# that a build rewrites in place (such as .pdb or the current build outputs).
#
#   pwsh -NoProfile -File script/clean-build.ps1 -DryRun
#   pwsh -NoProfile -File script/clean-build.ps1
#   pwsh -NoProfile -File script/clean-build.ps1 -CleanIncremental
#   pwsh -NoProfile -File script/clean-build.ps1 -CleanProfiles
#   pwsh -NoProfile -File script/clean-build.ps1 -Aggressive
#
# -CleanIncremental drops idle incremental sessions and older snapshots.
# -Aggressive removes target/debug, so the next debug build is a full rebuild.

param(
    [int]$MaxAgeDays = 14,
    [int]$KeepDist = 2,
    [switch]$CleanIncremental,
    [switch]$CleanProfiles,
    [switch]$CleanPackages,
    [switch]$Aggressive,
    [switch]$Quiet,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Root = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))
$TargetDir = Join-Path $Root "target"
$DistDir = Join-Path $Root "dist"
$AiTmp = Join-Path $Root ".ai_tmp"

$script:FreedBytes = [int64]0
$script:RemovedCount = [int64]0

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message"
}

function Get-PathSize {
    param([string]$Path)
    if (-not (Test-Path -LiteralPath $Path)) {
        return [int64]0
    }
    $item = Get-Item -LiteralPath $Path -Force
    if ($item.PSIsContainer) {
        $sum = (Get-ChildItem -LiteralPath $Path -Recurse -File -Force -ErrorAction SilentlyContinue |
            Measure-Object -Property Length -Sum).Sum
        if ($null -eq $sum) { return [int64]0 }
        return [int64]$sum
    }
    return [int64]$item.Length
}

function Assert-InsideRoot {
    param([string]$Path)
    $full = [System.IO.Path]::GetFullPath($Path)
    $rootFull = $Root.TrimEnd('\') + '\'
    if (-not $full.StartsWith($rootFull, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to touch a path outside the repository: $full"
    }
}

function Remove-Path {
    param([string]$Path, [string]$Reason)
    if (-not (Test-Path -LiteralPath $Path)) {
        return
    }
    Assert-InsideRoot $Path
    if ($Quiet -and -not $DryRun) {
        Remove-Item -LiteralPath $Path -Recurse -Force
        $script:RemovedCount++
        return
    }
    $size = Get-PathSize $Path
    $mb = [math]::Round($size / 1MB, 2)
    if ($DryRun) {
        Write-Host "    would remove $mb MB ($Reason)"
        return
    }
    Write-Host "    removing $mb MB ($Reason)"
    Remove-Item -LiteralPath $Path -Recurse -Force
    $script:FreedBytes += $size
}

function Remove-PackageArtifacts {
    param([string[]]$Packages)
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $cargo) {
        return
    }
    if ($DryRun) {
        Write-Host "    would run: cargo clean -p $($Packages -join ' -p ')"
        return
    }
    Push-Location $Root
    try {
        $cargoArgs = @("clean") + ($Packages | ForEach-Object { @("-p", $_) })
        & $cargo.Source @cargoArgs 2>&1 | Out-Null
    } finally {
        Pop-Location
    }
}

function Clear-StaleIncremental {
    param([int]$Days)
    $inc = Join-Path $TargetDir "debug\incremental"
    if (-not (Test-Path -LiteralPath $inc)) {
        return
    }
    $cutoff = (Get-Date).AddDays(-$Days)
    $sessions = @(Get-ChildItem -LiteralPath $inc -Directory -ErrorAction SilentlyContinue)
    foreach ($session in $sessions) {
        $snaps = @(Get-ChildItem -LiteralPath $session.FullName -Directory -Filter "s-*" -ErrorAction SilentlyContinue)
        if ($snaps.Count -eq 0) {
            Remove-Path $session.FullName "incremental session without snapshots"
            continue
        }
        $sorted = @($snaps | Sort-Object LastWriteTime -Descending)
        $newest = $sorted[0]
        if ($newest.LastWriteTime -lt $cutoff) {
            Remove-Path $session.FullName "incremental session idle for more than $Days days"
            continue
        }
        foreach ($old in ($sorted | Select-Object -Skip 1)) {
            Remove-Path $old.FullName "older incremental snapshot"
        }
        $keepPrefix = (($newest.Name -split '-')[0..2] -join '-')
        $locks = @(Get-ChildItem -LiteralPath $session.FullName -File -Filter "s-*.lock" -ErrorAction SilentlyContinue)
        foreach ($lock in $locks) {
            $prefix = (($lock.BaseName -split '-')[0..2] -join '-')
            if ($prefix -ne $keepPrefix) {
                Remove-Path $lock.FullName "orphan incremental lock"
            }
        }
    }
}

function Clear-OldArchives {
    param([int]$Keep)
    if ($Keep -lt 0) {
        return
    }
    if (-not (Test-Path -LiteralPath $DistDir)) {
        return
    }
    $files = @(Get-ChildItem -LiteralPath $DistDir -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -match '^czkawka-imgplus-.*\.(zip|7z|apk)$' })
    if ($files.Count -eq 0) {
        return
    }
    $groups = @($files |
        Group-Object { [System.IO.Path]::GetFileNameWithoutExtension($_.Name) } |
        Sort-Object { ($_.Group | Measure-Object LastWriteTime -Maximum).Maximum } -Descending)
    $index = 0
    foreach ($group in $groups) {
        if ($index -lt $Keep) {
            $index++
            continue
        }
        foreach ($file in $group.Group) {
            Remove-Path $file.FullName "old release archive (keep newest $Keep versions)"
        }
        $index++
    }
}

function Clear-Staging {
    param([int]$Days)
    Remove-Path (Join-Path $AiTmp "release") "release staging"
    $portable = Join-Path $AiTmp "portable"
    if (Test-Path -LiteralPath $portable) {
        $cutoff = (Get-Date).AddDays(-$Days)
        foreach ($entry in Get-ChildItem -LiteralPath $portable -Force) {
            if ($entry.LastWriteTime -ge $cutoff) {
                continue
            }
            $history = Join-Path $entry.FullName "history"
            if (Test-Path -LiteralPath $history) {
                $historyFile = Get-ChildItem -LiteralPath $history -Recurse -File -ErrorAction SilentlyContinue | Select-Object -First 1
                if ($null -ne $historyFile) {
                    Write-Host "    kept $($entry.FullName): contains AntiDupl history"
                    continue
                }
            }
            Remove-Path $entry.FullName "portable test copy idle for more than $Days days"
        }
    }
}

function Clear-ExtraProfiles {
    foreach ($name in @("fastest", "rdebug", "fastci", "fast_release")) {
        Remove-Path (Join-Path $TargetDir $name) "unused build profile"
    }
}

Write-Step "Czkawka ImgPlus build cleanup"
if ($DryRun) {
    Write-Host "    dry run: nothing will be deleted"
}

if ($CleanIncremental) {
    Write-Step "Stale incremental cache (keep newest snapshot, max age $MaxAgeDays days)"
    Clear-StaleIncremental -Days $MaxAgeDays
}

Write-Step "Old release archives (keep newest $KeepDist versions)"
Clear-OldArchives -Keep $KeepDist

Write-Step "Stale staging under .ai_tmp"
Clear-Staging -Days $MaxAgeDays

if ($CleanPackages) {
    Write-Step "Package artifacts outside the desktop product"
    Remove-PackageArtifacts @("cedinia", "czkawka_gui")
}

if ($CleanProfiles) {
    Write-Step "Unused build profiles"
    Clear-ExtraProfiles
}

if ($Aggressive) {
    Write-Step "Aggressive: remove target/debug (next debug build is a full rebuild)"
    Remove-Path (Join-Path $TargetDir "debug") "aggressive debug cleanup"
}

if ($DryRun) {
    Write-Host "==> Dry run complete"
} elseif ($Quiet) {
    Write-Host "==> Expired $($script:RemovedCount) item(s)"
} else {
    $mb = [math]::Round($script:FreedBytes / 1MB, 2)
    Write-Host "==> Freed $mb MB"
}
