# Verifies Czkawka ImgPlus portable release artefacts and the optional shortcut helper.
#
# Examples:
#   pwsh -NoProfile -File script/test-fork-release.ps1 -SelfTest
#   pwsh -NoProfile -File script/test-fork-release.ps1 -WindowsArchive dist/czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip
#   pwsh -NoProfile -File script/test-fork-release.ps1 -Apk dist/czkawka-imgplus-android-12.0.2.apk

param(
    [string]$WindowsArchive = "",
    [string]$Apk = "",
    [switch]$SelfTest,
    [switch]$ShortcutSelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Root = Split-Path -Parent $PSScriptRoot
$Root = [System.IO.Path]::GetFullPath($Root)
$Rcedit = Join-Path (Join-Path $Root ".ai_tmp") "tools\rcedit-x64.exe"
$Problems = New-Object System.Collections.Generic.List[string]

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message"
}

function Add-Problem {
    param([string]$Message)
    $Problems.Add($Message)
    Write-Host "FAIL: $Message"
}

function Find-SevenZip {
    $command = Get-Command 7z -ErrorAction SilentlyContinue
    if ($command) {
        return $command.Source
    }
    return ""
}

function Expand-ArchiveTo {
    param([string]$Archive, [string]$Destination)
    New-Item -ItemType Directory -Force -Path $Destination | Out-Null
    $extension = [System.IO.Path]::GetExtension($Archive).ToLowerInvariant()
    if ($extension -eq ".zip") {
        Expand-Archive -LiteralPath $Archive -DestinationPath $Destination -Force
        return
    }
    if ($extension -eq ".7z") {
        $sevenZip = Find-SevenZip
        if (-not $sevenZip) {
            throw "7z is required to read $Archive"
        }
        & $sevenZip x $Archive "-o$Destination" -y | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "7z failed with exit code $LASTEXITCODE"
        }
        return
    }
    throw "Unsupported archive: $Archive"
}

function Test-WindowsArchive {
    param([string]$Archive)
    Write-Step "Windows archive: $Archive"
    if (-not (Test-Path -LiteralPath $Archive)) {
        Add-Problem "archive does not exist: $Archive"
        return
    }
    $temp = Join-Path ([System.IO.Path]::GetTempPath()) ("czkawka-imgplus-verify-" + [guid]::NewGuid().ToString("N"))
    try {
        Expand-ArchiveTo -Archive $Archive -Destination $temp
        $bundle = Join-Path $temp "Czkawka ImgPlus"
        if (-not (Test-Path -LiteralPath (Join-Path $bundle "czkawka-imgplus.exe"))) {
            Add-Problem "portable archive has no top-level Czkawka ImgPlus folder"
            $bundle = $temp
        }
        $launchers = @(
            "czkawka-imgplus-winit-femtovg.bat",
            "czkawka-imgplus-femtovg-wgpu.bat",
            "czkawka-imgplus-vello.bat",
            "czkawka-imgplus-winit-software.bat"
        )
        foreach ($name in @("czkawka-imgplus.exe", "czkawka-imgplus-cli.exe", "czkawka-imgplus.ico", "README.txt") + $launchers) {
            if (-not (Test-Path -LiteralPath (Join-Path $bundle $name))) {
                Add-Problem "missing $name in archive"
            }
        }
        foreach ($official in @("krokiet.exe", "czkawka_cli.exe")) {
            if (Test-Path -LiteralPath (Join-Path $bundle $official)) {
                Add-Problem "official executable name leaked into archive: $official"
            }
        }
        foreach ($name in $launchers) {
            $path = Join-Path $bundle $name
            if (-not (Test-Path -LiteralPath $path)) {
                continue
            }
            $text = Get-Content -LiteralPath $path -Raw
            if ($text -notmatch 'SLINT_BACKEND=') {
                Add-Problem "$name does not select a renderer"
            }
            if ($text -match 'CZKAWKA_(CONFIG|CACHE)_PATH') {
                Add-Problem "$name redirects the config or cache folder"
            }
        }
        $readmePath = Join-Path $bundle "README.txt"
        if (Test-Path -LiteralPath $readmePath) {
            $readme = Get-Content -LiteralPath $readmePath -Raw
            foreach ($marker in @('%APPDATA%\Qarmin\Czkawka ImgPlus\config', '%LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache')) {
                if (-not $readme.Contains($marker)) {
                    Add-Problem "README.txt does not mention $marker"
                }
            }
            if ($readme -match 'settings? (are )?(stored|saved) (next to|beside)') {
                Add-Problem "README.txt claims settings live next to the executable"
            }
        }
        $exe = Join-Path $bundle "czkawka-imgplus.exe"
        if ((Test-Path -LiteralPath $exe) -and (Test-Path -LiteralPath $Rcedit)) {
            $product = & $Rcedit $exe "--get-version-string" "ProductName"
            if (($product -join " ").Trim() -ne "Czkawka ImgPlus") {
                Add-Problem "PE ProductName is not Czkawka ImgPlus"
            }
        } elseif (-not (Test-Path -LiteralPath $Rcedit)) {
            Write-Warning "rcedit not present; PE metadata was not checked"
        }
        $cli = Join-Path $bundle "czkawka-imgplus-cli.exe"
        if (Test-Path -LiteralPath $cli) {
            & $cli --version | Out-Null
            if ($LASTEXITCODE -ne 0) {
                Add-Problem "czkawka-imgplus-cli.exe --version failed"
            }
        }
        if (Test-Path -LiteralPath $exe) {
            $oldConfig = $env:CZKAWKA_CONFIG_PATH
            $oldCache = $env:CZKAWKA_CACHE_PATH
            try {
                $env:CZKAWKA_CONFIG_PATH = Join-Path $temp "config"
                $env:CZKAWKA_CACHE_PATH = Join-Path $temp "cache"
                $versionFile = Join-Path $temp "version.txt"
                $process = Start-Process -FilePath $exe -ArgumentList "--version" -Wait -PassThru `
                    -RedirectStandardOutput $versionFile -RedirectStandardError (Join-Path $temp "version.err")
                if ($process.ExitCode -ne 0) {
                    Add-Problem "czkawka-imgplus.exe --version failed"
                }
                $version = Get-Content -LiteralPath $versionFile -Raw -ErrorAction SilentlyContinue
                if ($version -notmatch "version") {
                    Add-Problem "czkawka-imgplus.exe --version did not print version information"
                }
            } finally {
                if ($null -ne $oldConfig) { $env:CZKAWKA_CONFIG_PATH = $oldConfig } else { Remove-Item Env:CZKAWKA_CONFIG_PATH -ErrorAction SilentlyContinue }
                if ($null -ne $oldCache) { $env:CZKAWKA_CACHE_PATH = $oldCache } else { Remove-Item Env:CZKAWKA_CACHE_PATH -ErrorAction SilentlyContinue }
            }
            if ((Test-Path -LiteralPath (Join-Path $bundle "config")) -or (Test-Path -LiteralPath (Join-Path $bundle "cache"))) {
                Add-Problem "the direct exe created settings folders next to itself"
            }
        }
    } finally {
        Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Test-Apk {
    param([string]$Path)
    Write-Step "Android APK: $Path"
    if (-not (Test-Path -LiteralPath $Path)) {
        Add-Problem "APK does not exist: $Path"
        return
    }
    if (-not $env:ANDROID_HOME) {
        Write-Warning "ANDROID_HOME is not set; APK metadata was not checked"
        return
    }
    $buildTools = Get-ChildItem -Path (Join-Path $env:ANDROID_HOME "build-tools") -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if (-not $buildTools) {
        Write-Warning "no Android build-tools found; APK metadata was not checked"
        return
    }
    $aapt = Join-Path $buildTools.FullName "aapt.exe"
    if (-not (Test-Path -LiteralPath $aapt)) {
        $aapt = Join-Path $buildTools.FullName "aapt"
    }
    if (Test-Path -LiteralPath $aapt) {
        $badging = & $aapt dump badging $Path
        $packageLine = $badging | Select-String -Pattern "package: name=" | Select-Object -First 1
        if ($packageLine -and $packageLine.Line -notmatch "io\.github\.czkawka\.imgplus") {
            Add-Problem "APK package is not io.github.czkawka.imgplus"
        }
        $labelLine = $badging | Select-String -Pattern "application-label:" | Select-Object -First 1
        if ($labelLine -and $labelLine.Line -notmatch "Czkawka ImgPlus") {
            Add-Problem "APK label is not Czkawka ImgPlus"
        }
    } else {
        Write-Warning "aapt not found; APK package label was not checked"
    }
    $apksigner = Join-Path $buildTools.FullName "apksigner.bat"
    if (-not (Test-Path -LiteralPath $apksigner)) {
        $apksigner = Join-Path $buildTools.FullName "apksigner"
    }
    $java = Get-Command java -ErrorAction SilentlyContinue
    if (Test-Path -LiteralPath $apksigner) {
        if (-not $env:JAVA_HOME -and -not $java) {
            Write-Warning "JAVA_HOME/java not found; APK signature was not checked"
        } else {
            & $apksigner verify --print-certs $Path | Out-Null
            if ($LASTEXITCODE -ne 0) {
                Add-Problem "apksigner could not verify the APK"
            }
        }
    } else {
        Write-Warning "apksigner not found; APK signature was not checked"
    }
}

if ($SelfTest) {
    Write-Step "Build script self-test"
    & pwsh -NoProfile -File (Join-Path $PSScriptRoot "build-fork-release.ps1") -SelfTest | Out-Null
    if ($LASTEXITCODE -ne 0) {
        Add-Problem "build script self-test failed"
    }

    Write-Step "Build script dry-run with composite version"
    $dryRunOutput = (& pwsh -NoProfile -File (Join-Path $PSScriptRoot "build-fork-release.ps1") -Platform Windows -Version 12.1.0 -DryRun 2>&1) -join "`n"
    if ($LASTEXITCODE -ne 0) {
        Add-Problem "Windows dry-run failed"
    } else {
        foreach ($needle in @(
                "Czkawka ImgPlus 12.1.0-upstream-12.0.2",
                "--set-file-version 12.1.0.0",
                "czkawka-imgplus-windows-12.1.0-upstream-12.0.2-portable.zip",
                "SHA256SUMS.txt"
            )) {
            if ($dryRunOutput -notlike "*$needle*") {
                Add-Problem "Windows dry-run output is missing '$needle'"
            }
        }
    }

    if ($ShortcutSelfTest) {
        Write-Step "Shortcut self-test"
        & pwsh -NoProfile -File (Join-Path $PSScriptRoot "install-fork-windows.ps1") -SelfTest
        if ($LASTEXITCODE -ne 0) {
            Add-Problem "shortcut self-test failed"
        }
    }
}

if ($WindowsArchive) {
    Test-WindowsArchive -Archive $WindowsArchive
}
if ($Apk) {
    Test-Apk -Path $Apk
}

if (-not $SelfTest -and -not $WindowsArchive -and -not $Apk) {
    Write-Host "Nothing to check. Pass -SelfTest, -WindowsArchive or -Apk."
    exit 2
}

if ($Problems.Count -gt 0) {
    Write-Host "FAIL: $($Problems.Count) release problem(s)"
    exit 1
}
Write-Step "All release checks passed"
