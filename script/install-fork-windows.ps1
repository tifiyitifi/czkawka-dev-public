# Optional developer helper: installs a Czkawka ImgPlus Windows archive into a stable directory
# and maintains its .lnk shortcuts. The portable archive remains the release target.
#
# The package lives in <Root>\current, the previous version in <Root>\previous, and the
# registered shortcuts in <Root>\shortcuts.json. Shortcuts point at current\czkawka-imgplus.exe,
# so replacing current keeps every shortcut valid. Settings and cache stay in the user profile.
#
# Nothing is written to the registry. Only shortcuts recorded in shortcuts.json are updated or
# removed; a same-name shortcut written by another tool is left alone unless -Force is passed.
#
# Examples:
#   pwsh -NoProfile -File script/install-fork-windows.ps1 -SelfTest
#   pwsh -NoProfile -File script/install-fork-windows.ps1 -Source dist/czkawka-imgplus-windows-12.0.2-portable.7z
#   pwsh -NoProfile -File script/install-fork-windows.ps1 -Sync
#   pwsh -NoProfile -File script/install-fork-windows.ps1 -Register "$env:USERPROFILE\Desktop\Czkawka ImgPlus.lnk"
#   pwsh -NoProfile -File script/install-fork-windows.ps1 -Remove

param(
    [string]$Source = "",
    [string]$Root = "",
    [ValidateSet("Desktop", "StartMenu", "Both")]
    [string]$ShortcutScope = "Both",
    [string[]]$Register = @(),
    [switch]$Sync,
    [switch]$Remove,
    [switch]$SelfTest,
    [switch]$NoShortcuts,
    [switch]$DryRun,
    [switch]$Force
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$ShortcutName = "Czkawka ImgPlus"
$LauncherName = "czkawka-imgplus.exe"
$ExeName = "czkawka-imgplus.exe"
$IconName = "czkawka-imgplus.ico"
$RepoRoot = Split-Path -Parent $PSScriptRoot

if (-not $Root) {
    $Root = Join-Path $env:LOCALAPPDATA $ShortcutName
}
$Root = [System.IO.Path]::GetFullPath($Root)
$Current = Join-Path $Root "current"
$Previous = Join-Path $Root "previous"
$New = Join-Path $Root "current.new"
$StorePath = Join-Path $Root "shortcuts.json"

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message"
}

function Ensure-Directory {
    param([string]$Path)
    if (-not $DryRun) {
        New-Item -ItemType Directory -Force -Path $Path | Out-Null
    }
}

function Get-ShortcutStore {
    if (-not (Test-Path -LiteralPath $StorePath)) {
        return @()
    }
    try {
        $data = Get-Content -LiteralPath $StorePath -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($null -eq $data -or $null -eq $data.shortcuts) {
            return @()
        }
        return @($data.shortcuts)
    } catch {
        Write-Warning "Ignoring unreadable shortcut store: $StorePath"
        return @()
    }
}

function Save-ShortcutStore {
    param([object[]]$Shortcuts)
    $payload = [ordered]@{
        version = 1
        shortcuts = @($Shortcuts)
    }
    $json = $payload | ConvertTo-Json -Depth 5
    if (-not $DryRun) {
        Ensure-Directory $Root
        [System.IO.File]::WriteAllText($StorePath, $json, [System.Text.UTF8Encoding]::new($false))
    }
}

function Get-TrackedShortcuts {
    return @(Get-ShortcutStore | ForEach-Object { $_.path } | Where-Object { $_ })
}

function Add-TrackedShortcut {
    param([string]$Path, [string]$Arguments = "")
    $full = [System.IO.Path]::GetFullPath($Path)
    $items = @(Get-ShortcutStore)
    if ($items | Where-Object { $_.path -eq $full }) {
        return
    }
    $items += [ordered]@{ path = $full; arguments = $Arguments; name = [System.IO.Path]::GetFileNameWithoutExtension($full) }
    Save-ShortcutStore $items
}

function New-Shortcut {
    param(
        [string]$Path,
        [string]$TargetPath,
        [string]$Arguments,
        [string]$WorkingDirectory,
        [string]$IconPath
    )
    Write-Host "    shortcut $Path -> $TargetPath"
    if ($DryRun) {
        return
    }
    Ensure-Directory (Split-Path -Parent $Path)
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    $shortcut.TargetPath = $TargetPath
    $shortcut.Arguments = $Arguments
    $shortcut.WorkingDirectory = $WorkingDirectory
    if ($IconPath) {
        $shortcut.IconLocation = "$IconPath,0"
    }
    $shortcut.Description = "$ShortcutName - image duplicate scanner"
    $shortcut.WindowStyle = 1
    $shortcut.Save()
}

function Get-ShortcutInfo {
    param([string]$Path)
    $shell = New-Object -ComObject WScript.Shell
    $shortcut = $shell.CreateShortcut($Path)
    return [pscustomobject]@{
        TargetPath = $shortcut.TargetPath
        Arguments = $shortcut.Arguments
        WorkingDirectory = $shortcut.WorkingDirectory
        IconLocation = $shortcut.IconLocation
    }
}

function Get-LauncherPath {
    return Join-Path $Current $LauncherName
}

function Get-IconPath {
    $icon = Join-Path $Current $IconName
    if (Test-Path -LiteralPath $icon) {
        return $icon
    }
    return (Join-Path $Current $ExeName)
}

function Get-DefaultShortcutSpecs {
    $specs = @()
    if ($ShortcutScope -in @("Desktop", "Both")) {
        $specs += [pscustomobject]@{
            Path = Join-Path ([Environment]::GetFolderPath("Desktop")) "$ShortcutName.lnk"
            Arguments = ""
        }
    }
    if ($ShortcutScope -in @("StartMenu", "Both")) {
        $programs = [Environment]::GetFolderPath("Programs")
        $specs += [pscustomobject]@{
            Path = Join-Path (Join-Path $programs $ShortcutName) "$ShortcutName.lnk"
            Arguments = ""
        }
    }
    return $specs
}

function Sync-Shortcuts {
    $tracked = @(Get-TrackedShortcuts)
    if ($tracked.Count -eq 0) {
        Write-Host "    no tracked shortcuts"
        return
    }
    $target = Get-LauncherPath
    $workDir = $Current
    $icon = Get-IconPath
    foreach ($path in $tracked) {
        $parent = Split-Path -Parent $path
        if ($parent -and -not (Test-Path -LiteralPath $parent)) {
            Write-Host "    skip missing folder: $path"
            continue
        }
        $arguments = ""
        $item = Get-ShortcutStore | Where-Object { $_.path -eq $path } | Select-Object -First 1
        if ($item -and $item.arguments) {
            $arguments = [string]$item.arguments
        }
        New-Shortcut -Path $path -TargetPath $target -Arguments $arguments -WorkingDirectory $workDir -IconPath $icon
    }
}

function Create-DefaultShortcuts {
    $target = Get-LauncherPath
    $workDir = $Current
    $icon = Get-IconPath
    $tracked = @(Get-TrackedShortcuts)
    foreach ($spec in Get-DefaultShortcutSpecs) {
        $path = [System.IO.Path]::GetFullPath($spec.Path)
        if ($tracked -contains $path) {
            New-Shortcut -Path $path -TargetPath $target -Arguments $spec.Arguments -WorkingDirectory $workDir -IconPath $icon
            continue
        }
        if ((Test-Path -LiteralPath $path) -and -not $Force) {
            Write-Warning "kept untracked shortcut: $path (use -Force or -Register)"
            continue
        }
        New-Shortcut -Path $path -TargetPath $target -Arguments $spec.Arguments -WorkingDirectory $workDir -IconPath $icon
        Add-TrackedShortcut -Path $path -Arguments $spec.Arguments
    }
}

function Remove-Shortcuts {
    $tracked = @(Get-TrackedShortcuts)
    foreach ($path in $tracked) {
        if (Test-Path -LiteralPath $path) {
            Write-Host "    remove $path"
            if (-not $DryRun) {
                Remove-Item -LiteralPath $path -Force
            }
        }
    }
    if (-not $DryRun) {
        Save-ShortcutStore @()
        $startMenu = Join-Path ([Environment]::GetFolderPath("Programs")) $ShortcutName
        if ((Test-Path -LiteralPath $startMenu) -and -not (Get-ChildItem -LiteralPath $startMenu -Force -ErrorAction SilentlyContinue)) {
            Remove-Item -LiteralPath $startMenu -Force
        }
    }
}

function Expand-Release {
    param([string]$Archive, [string]$Destination)
    Ensure-Directory $Destination
    if (Test-Path -LiteralPath $Archive -PathType Container) {
        Write-Host "    copy $Archive -> $Destination"
        if (-not $DryRun) {
            Copy-Item -Path (Join-Path $Archive "*") -Destination $Destination -Recurse -Force
        }
        return
    }
    $extension = [System.IO.Path]::GetExtension($Archive).ToLowerInvariant()
    if ($extension -eq ".zip") {
        Write-Host "    expand $Archive -> $Destination"
        if (-not $DryRun) {
            Expand-Archive -LiteralPath $Archive -DestinationPath $Destination -Force
        }
        return
    }
    if ($extension -eq ".7z") {
        $sevenZip = Get-Command 7z -ErrorAction SilentlyContinue
        if (-not $sevenZip) {
            throw "7z is required to extract $Archive; add 7-Zip to PATH"
        }
        Write-Host "    7z x $Archive -o$Destination"
        if (-not $DryRun) {
            & $sevenZip.Source x $Archive "-o$Destination" -y | Out-Null
            if ($LASTEXITCODE -ne 0) {
                throw "7z failed with exit code $LASTEXITCODE"
            }
        }
        return
    }
    throw "Unsupported archive type: $Archive"
}

function Find-Release {
    $dist = Join-Path $RepoRoot "dist"
    if (-not (Test-Path -LiteralPath $dist)) {
        throw "No -Source given and dist/ does not exist"
    }
    $candidate = Get-ChildItem -Path $dist -File -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -like "czkawka-imgplus-windows-*.7z" -or $_.Name -like "czkawka-imgplus-windows-*.zip" } |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if (-not $candidate) {
        throw "No czkawka-imgplus-windows archive in dist/"
    }
    return $candidate.FullName
}

function Flatten-PortableBundle {
    param([string]$Destination)
    if ($DryRun -or (Test-Path -LiteralPath (Join-Path $Destination $ExeName))) {
        return
    }
    $nested = Join-Path $Destination "Czkawka ImgPlus"
    if (-not (Test-Path -LiteralPath (Join-Path $nested $ExeName))) {
        return
    }
    Get-ChildItem -LiteralPath $nested -Force | Move-Item -Destination $Destination -Force
    Remove-Item -LiteralPath $nested -Recurse -Force
}

function Install-Release {
    param([string]$Archive)
    Write-Step "Install $Archive"
    Write-Host "    root: $Root"
    if (-not $DryRun) {
        Ensure-Directory $Root
        if (Test-Path -LiteralPath $New) {
            Remove-Item -LiteralPath $New -Recurse -Force
        }
    }
    Expand-Release -Archive $Archive -Destination $New
    Flatten-PortableBundle -Destination $New

    if (-not $DryRun) {
        foreach ($required in @($ExeName, $LauncherName)) {
            if (-not (Test-Path -LiteralPath (Join-Path $New $required))) {
                throw "Release is missing $required"
            }
        }
    }

    if (Test-Path -LiteralPath $Previous) {
        Write-Host "    remove previous"
        if (-not $DryRun) {
            Remove-Item -LiteralPath $Previous -Recurse -Force
        }
    }
    if (Test-Path -LiteralPath $Current) {
        Write-Host "    current -> previous"
        if (-not $DryRun) {
            Rename-Item -LiteralPath $Current -NewName "previous"
        }
    }
    Write-Host "    current.new -> current"
    if (-not $DryRun) {
        Rename-Item -LiteralPath $New -NewName "current"
    }
    if (-not $NoShortcuts) {
        Create-DefaultShortcuts
        Sync-Shortcuts
    }
}

function Invoke-SelfTest {
    Write-Step "Shortcut self-test"
    $temp = Join-Path ([System.IO.Path]::GetTempPath()) ("czkawka-imgplus-shortcut-" + [guid]::NewGuid().ToString("N"))
    Ensure-Directory $temp
    try {
        $bat = Join-Path $temp "launch.bat"
        $ico = Join-Path $temp "app.ico"
        Set-Content -LiteralPath $bat -Value "@echo off`r`nexit /b 0`r`n" -Encoding ASCII
        $iconSource = Join-Path (Join-Path $RepoRoot "krokiet\icons") "krokiet_logo_flag.ico"
        if (Test-Path -LiteralPath $iconSource) {
            Copy-Item -LiteralPath $iconSource -Destination $ico -Force
        } else {
            Set-Content -LiteralPath $ico -Value "" -Encoding ASCII
        }
        $lnk = Join-Path $temp "Czkawka ImgPlus.lnk"
        New-Shortcut -Path $lnk -TargetPath $bat -Arguments "" -WorkingDirectory $temp -IconPath $ico
        $info = Get-ShortcutInfo -Path $lnk
        if ([System.IO.Path]::GetFullPath($info.TargetPath) -ne [System.IO.Path]::GetFullPath($bat)) {
            throw "self-test: shortcut target mismatch"
        }
        if ([System.IO.Path]::GetFullPath($info.WorkingDirectory) -ne [System.IO.Path]::GetFullPath($temp)) {
            throw "self-test: shortcut working directory mismatch"
        }
        New-Shortcut -Path $lnk -TargetPath $bat -Arguments "--self-test" -WorkingDirectory $temp -IconPath $ico
        $info = Get-ShortcutInfo -Path $lnk
        if ($info.Arguments -ne "--self-test") {
            throw "self-test: shortcut update mismatch"
        }
        Remove-Item -LiteralPath $lnk -Force
        if (Test-Path -LiteralPath $lnk) {
            throw "self-test: shortcut removal failed"
        }
        Write-Host "self-test: shortcut create, update and remove passed"
    } finally {
        Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

if ($SelfTest) {
    Invoke-SelfTest
    exit 0
}

if ($Remove) {
    Write-Step "Remove shortcuts"
    Remove-Shortcuts
    exit 0
}

if ($Register.Count -gt 0) {
    Write-Step "Register shortcuts"
    foreach ($path in $Register) {
        if (-not (Test-Path -LiteralPath $path)) {
            throw "Shortcut does not exist: $path"
        }
        Add-TrackedShortcut -Path $path
    }
    Sync-Shortcuts
    exit 0
}

if ($Sync) {
    Write-Step "Sync shortcuts"
    Sync-Shortcuts
    exit 0
}

if (-not $Source) {
    $Source = Find-Release
}
if (-not (Test-Path -LiteralPath $Source)) {
    throw "Release not found: $Source"
}
Install-Release -Archive $Source
Write-Step "Done"
