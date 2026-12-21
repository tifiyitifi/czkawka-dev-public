# Builds the Czkawka ImgPlus fork release artefacts.
#
# Windows: the supported portable archive. The top-level directory contains one all-backends
# executable, renderer launchers and a README. Settings and cache stay in the user profile;
# AntiDupl history may be written under the executable's history folder.
# Android: historical only; kept for reproducing the one-off APK.
#
# Nothing is published unless -Publish is passed with -Repo and -Tag. Keystore paths and
# passwords come from the environment and are never printed or written to a tracked file.
#
# Examples:
#   pwsh -NoProfile -File script/build-fork-release.ps1
#   pwsh -NoProfile -File script/build-fork-release.ps1 -Platform Windows -Version 12.1.0
#   pwsh -NoProfile -File script/build-fork-release.ps1 -SelfTest

param(
    [ValidateSet("Windows", "Android", "All")]
    [string]$Platform = "Windows",
    [string]$Version = "",
    [string]$OutDir = "dist",
    [switch]$DryRun,
    [switch]$Publish,
    [string]$Repo = "",
    [string]$Tag = "",
    [string]$Target = "",
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Brand = "Czkawka ImgPlus"
$Slug = "czkawka-imgplus"
$GuiExe = "czkawka-imgplus.exe"
$CliExe = "czkawka-imgplus-cli.exe"
$AndroidAppId = "io.github.czkawka.imgplus"
$AndroidLabel = "Czkawka ImgPlus"

# A fork build must never claim the upstream official-build marker.
$env:CZKAWKA_OFFICIAL_BUILD = "0"

$Root = Split-Path -Parent $PSScriptRoot
$Root = [System.IO.Path]::GetFullPath($Root)
if ([System.IO.Path]::IsPathRooted($OutDir)) {
    $OutDir = [System.IO.Path]::GetFullPath($OutDir)
} else {
    $OutDir = [System.IO.Path]::GetFullPath((Join-Path $Root $OutDir))
}
$WorkDir = Join-Path (Join-Path $Root ".ai_tmp") "release"
$BundleName = "Czkawka ImgPlus"
$Bundle = Join-Path (Join-Path $WorkDir "windows") $BundleName
$Rcedit = Join-Path (Join-Path $Root ".ai_tmp") "tools\rcedit-x64.exe"
$RceditUrl = "https://github.com/electron/rcedit/releases/download/v2.0.0/rcedit-x64.exe"
$RceditSha256 = "3E7801DB1A5EDBEC91B49A24A094AAD776CB4515488EA5A4CA2289C400EADE2A"
$UpstreamVersionFile = Join-Path $Root "upstream-version.txt"
$UpstreamVersion = ""
$DisplayVersion = ""
$FileVersion = ""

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

function Invoke-Checked {
    param(
        [string]$File,
        [string[]]$Arguments,
        [string]$WorkingDirectory = $Root
    )
    Write-Host "    $File $($Arguments -join ' ')"
    if ($DryRun) {
        return
    }
    Push-Location $WorkingDirectory
    try {
        & $File @Arguments
        if ($LASTEXITCODE -ne 0) {
            throw "$File failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

function Get-CargoVersion {
    $manifest = Join-Path (Join-Path $Root "czkawka_core") "Cargo.toml"
    $match = Select-String -Path $manifest -Pattern '^version = "([^"]+)"$' | Select-Object -First 1
    if (-not $match) {
        throw "Cannot read the package version from $manifest"
    }
    return $match.Matches[0].Groups[1].Value
}

function Get-UpstreamVersion {
    if (-not (Test-Path -LiteralPath $UpstreamVersionFile)) {
        throw "Missing upstream version file: $UpstreamVersionFile"
    }
    $value = ([System.IO.File]::ReadAllText($UpstreamVersionFile)).Trim()
    if ($value -notmatch '^\d+\.\d+\.\d+$') {
        throw "upstream-version.txt must use the X.Y.Z form, got '$value'"
    }
    return $value
}

function Get-DisplayVersion {
    param([string]$ForkVersion, [string]$Upstream)
    if ($ForkVersion -notmatch '^\d+\.\d+\.\d+$') {
        throw "Fork version must use the X.Y.Z form, got '$ForkVersion'"
    }
    if ($Upstream -notmatch '^\d+\.\d+\.\d+$') {
        throw "Upstream version must use the X.Y.Z form, got '$Upstream'"
    }
    return "$ForkVersion-upstream-$Upstream"
}

function Get-BinaryFileVersion {
    param([string]$ForkVersion)
    if ($ForkVersion -notmatch '^\d+\.\d+\.\d+$') {
        throw "Fork version must use the X.Y.Z form, got '$ForkVersion'"
    }
    return "$ForkVersion.0"
}

function Write-Checksums {
    param([string]$DestinationDir, [string]$ArchiveBase)
    $archives = @(@("$ArchiveBase.zip", "$ArchiveBase.7z") | Where-Object { Test-Path -LiteralPath $_ })
    if ($archives.Count -eq 0) {
        throw "No portable archives found for $ArchiveBase"
    }
    $lines = foreach ($archive in $archives) {
        $hash = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
        "$hash  $(Split-Path -Leaf $archive)"
    }
    $path = Join-Path $DestinationDir "SHA256SUMS.txt"
    $text = ($lines -join "`n") + "`n"
    [System.IO.File]::WriteAllText($path, $text, [System.Text.Encoding]::ASCII)
    Write-Host "    checksums $path"
}

function Copy-Binary {
    param([string]$Source, [string]$Destination)
    Write-Host "    copy $Source -> $Destination"
    if (-not $DryRun) {
        if (-not (Test-Path -LiteralPath $Source)) {
            throw "Missing build output: $Source"
        }
        Copy-Item -LiteralPath $Source -Destination $Destination -Force
    }
}

function Copy-Asset {
    param([string]$Source, [string]$Destination)
    Write-Host "    copy $Source -> $Destination"
    if (-not $DryRun) {
        if (-not (Test-Path -LiteralPath $Source)) {
            throw "Missing asset: $Source"
        }
        Copy-Item -LiteralPath $Source -Destination $Destination -Force
    }
}

function Get-Sha256 {
    param([string]$Path)
    return (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToUpperInvariant()
}

function Assert-RceditHash {
    param([string]$Path)
    $actual = Get-Sha256 $Path
    if ($actual -ne $RceditSha256) {
        throw "rcedit checksum mismatch at ${Path}: expected $RceditSha256, got $actual"
    }
}

function Ensure-Rcedit {
    if (Test-Path -LiteralPath $Rcedit) {
        Assert-RceditHash $Rcedit
        return
    }
    if ($DryRun) {
        Write-Host "    would download rcedit to $Rcedit"
        return
    }
    Ensure-Directory (Split-Path -Parent $Rcedit)
    Write-Step "Downloading rcedit"
    $download = "$Rcedit.download"
    try {
        Invoke-WebRequest -UseBasicParsing -Uri $RceditUrl -OutFile $download
        Assert-RceditHash $download
        Move-Item -LiteralPath $download -Destination $Rcedit -Force
    } finally {
        Remove-Item -LiteralPath $download -Force -ErrorAction SilentlyContinue
    }
}

function Set-ExeMetadata {
    param([string]$Path, [string]$InternalName, [string]$Description)
    $arguments = @(
        $Path,
        "--set-icon", (Join-Path (Join-Path $Root "krokiet") "icons\krokiet_logo_flag.ico"),
        "--set-version-string", "ProductName", $Brand,
        "--set-version-string", "FileDescription", $Description,
        "--set-version-string", "CompanyName", $Brand,
        "--set-version-string", "InternalName", $InternalName,
        "--set-version-string", "OriginalFilename", (Split-Path -Leaf $Path),
        "--set-version-string", "LegalCopyright", "$Brand contributors; based on Czkawka",
        "--set-file-version", $FileVersion,
        "--set-product-version", $FileVersion
    )
    Invoke-Checked $Rcedit $arguments
}

function Write-Launcher {
    param([string]$Name, [string]$Exe, [string]$Backend)
    $lines = @(
        "@echo off",
        "set `"SLINT_BACKEND=$Backend`"",
        "`"%~dp0$Exe`" %*"
    )
    $content = ($lines -join "`r`n") + "`r`n"
    $path = Join-Path $Bundle $Name
    Write-Host "    launcher $path"
    if (-not $DryRun) {
        [System.IO.File]::WriteAllText($path, $content, [System.Text.Encoding]::ASCII)
    }
}

function Write-Readme {
    $content = @"
Czkawka ImgPlus $DisplayVersion

Portable build. No installer, registry changes or shortcuts are required.

1. Extract the whole Czkawka ImgPlus folder to a writable location.
2. Run czkawka-imgplus.exe directly.
3. Settings are stored in %APPDATA%\Qarmin\Czkawka ImgPlus\config.
4. Cache files are stored in %LOCALAPPDATA%\Qarmin\Czkawka ImgPlus\cache.
5. AntiDupl scan history may be stored in this folder under history\.
6. To remove the application, delete this folder.

If the window stays blank, start one of the renderer launchers instead:
  czkawka-imgplus-femtovg-wgpu.bat    wgpu renderer (same as the direct exe)
  czkawka-imgplus-winit-femtovg.bat   OpenGL renderer
  czkawka-imgplus-vello.bat           vello renderer
  czkawka-imgplus-winit-software.bat  software renderer, no GPU

Command line frontend: czkawka-imgplus-cli.exe

This is an unofficial fork; it is not affiliated with or endorsed by qarmin/czkawka.
"@
    $path = Join-Path $Bundle "README.txt"
    Write-Host "    readme $path"
    if (-not $DryRun) {
        [System.IO.File]::WriteAllText($path, $content, [System.Text.Encoding]::ASCII)
    }
}

function Build-Windows {
    Write-Step "Windows: $Brand $DisplayVersion"
    if (-not $DryRun -and $env:OS -ne "Windows_NT") {
        throw "Windows packaging must run on Windows"
    }

    $cargo = "cargo"
    if (-not $DryRun) {
        $cargo = (Get-Command cargo -ErrorAction Stop).Source
    }

    # Expire old dist archives and staging before a build that writes large files.
    # Build caches, .pdb and current outputs stay untouched.
    $cleanScript = Join-Path (Join-Path $Root "script") "clean-build.ps1"
    if (Test-Path -LiteralPath $cleanScript) {
        Write-Step "Expiring old build artefacts"
        Invoke-Checked (Get-Command pwsh -ErrorAction Stop).Source @("-NoProfile", "-File", $cleanScript, "-Quiet")
    }

    $staging = Join-Path $WorkDir "windows"
    if (-not $DryRun) {
        Ensure-Directory $WorkDir
        Remove-Item -LiteralPath $staging -Recurse -Force -ErrorAction SilentlyContinue
        Ensure-Directory $Bundle
        Ensure-Rcedit
    } else {
        Write-Host "    would prepare $Bundle"
    }

    $targetArgs = @()
    $release = Join-Path (Join-Path $Root "target") "release"
    if ($Target) {
        $targetArgs = @("--target", $Target)
        $release = Join-Path (Join-Path (Join-Path $Root "target") $Target) "release"
    }
    # One all-backends build, the same model as misc/pack_all_backends.sh.
    $backendFeatures = "winit_femtovg,winit_software,femtovg_wgpu,vello"
    $guiArgs = @("build", "--release", "--locked", "--bin", "krokiet", "--no-default-features", "--features", $backendFeatures) + $targetArgs
    Invoke-Checked $cargo $guiArgs
    Copy-Binary (Join-Path $release "krokiet.exe") (Join-Path $Bundle $GuiExe)
    $cliArgs = @("build", "--release", "--locked", "--bin", "czkawka_cli") + $targetArgs
    Invoke-Checked $cargo $cliArgs
    Copy-Binary (Join-Path $release "czkawka_cli.exe") (Join-Path $Bundle $CliExe)

    Copy-Asset (Join-Path (Join-Path $Root "krokiet") "icons\krokiet_logo_flag.ico") (Join-Path $Bundle "$Slug.ico")

    Set-ExeMetadata (Join-Path $Bundle $GuiExe) $Slug "$Brand - image duplicate scanner"
    Set-ExeMetadata (Join-Path $Bundle $CliExe) "$Slug-cli" "$Brand - command line frontend"

    Write-Launcher "czkawka-imgplus-winit-femtovg.bat" $GuiExe "winit-femtovg"
    Write-Launcher "czkawka-imgplus-femtovg-wgpu.bat" $GuiExe "femtovg-wgpu"
    Write-Launcher "czkawka-imgplus-vello.bat" $GuiExe "vello"
    Write-Launcher "czkawka-imgplus-winit-software.bat" $GuiExe "winit-software"
    Write-Readme

    if (-not $DryRun) {
        foreach ($official in @("krokiet.exe", "czkawka_cli.exe")) {
            if (Test-Path -LiteralPath (Join-Path $Bundle $official)) {
                throw "Official executable name leaked into the staging directory: $official"
            }
        }
        $product = & $Rcedit (Join-Path $Bundle $GuiExe) "--get-version-string" "ProductName"
        if (($product -join " ").Trim() -ne $Brand) {
            throw "ProductName metadata was not applied to $GuiExe"
        }
    }

    $archiveBase = Join-Path $OutDir "$Slug-windows-$DisplayVersion-portable"
    $sevenZip = Get-Command 7z -ErrorAction SilentlyContinue
    if ($DryRun) {
        Write-Host "    would archive $Bundle to $archiveBase.zip and $archiveBase.7z"
        Write-Host "    would write $(Join-Path $OutDir 'SHA256SUMS.txt')"
        return
    }

    Ensure-Directory $OutDir
    $zip = "$archiveBase.zip"
    Compress-Archive -Path $Bundle -DestinationPath $zip -Force
    Write-Host "    built $zip"
    if ($sevenZip) {
        $archive = "$archiveBase.7z"
        Push-Location $staging
        try {
            & $sevenZip.Source a -t7z -mx=5 $archive $BundleName
            if ($LASTEXITCODE -ne 0) {
                throw "7z failed with exit code $LASTEXITCODE"
            }
        } finally {
            Pop-Location
        }
        Write-Host "    built $archive"
    }
    Write-Checksums -DestinationDir $OutDir -ArchiveBase $archiveBase
}

function Assert-AndroidIdentity {
    $cargoToml = Get-Content -Raw (Join-Path (Join-Path $Root "cedinia") "Cargo.toml")
    if ($cargoToml -notmatch [regex]::Escape("package = `"$AndroidAppId`"")) {
        throw "cedinia/Cargo.toml package is not $AndroidAppId"
    }
    if ($cargoToml -notmatch [regex]::Escape("label = `"$AndroidLabel`"")) {
        throw "cedinia/Cargo.toml label is not $AndroidLabel"
    }
    $gradle = Get-Content -Raw (Join-Path (Join-Path $Root "cedinia") "android\app\build.gradle.kts")
    if ($gradle -notmatch [regex]::Escape("applicationId = `"$AndroidAppId`"")) {
        throw "cedinia/android/app/build.gradle.kts applicationId is not $AndroidAppId"
    }
    if ($gradle -notmatch [regex]::Escape("versionName = `"$Version`"")) {
        throw "cedinia/android/app/build.gradle.kts versionName does not match $Version; run: just change-version $Version"
    }
    $strings = Get-Content -Raw (Join-Path (Join-Path $Root "cedinia") "res\values\strings.xml")
    if ($strings -notmatch [regex]::Escape(">$AndroidLabel<")) {
        throw "cedinia/res/values/strings.xml app_name is not $AndroidLabel"
    }
}

function Build-Android {
    Write-Step "Android: $AndroidAppId"
    Assert-AndroidIdentity

    $cargo = "cargo"
    if (-not $DryRun) {
        if (-not $env:ANDROID_HOME) {
            throw "ANDROID_HOME is not set"
        }
        if (-not $env:ANDROID_NDK_HOME) {
            throw "ANDROID_NDK_HOME is not set"
        }
        if (-not $env:FORK_KEYSTORE) {
            throw "FORK_KEYSTORE is not set"
        }
        if (-not (Test-Path -LiteralPath $env:FORK_KEYSTORE)) {
            throw "FORK_KEYSTORE does not exist: $env:FORK_KEYSTORE"
        }
        if (-not $env:FORK_KEYSTORE_PASSWORD) {
            throw "FORK_KEYSTORE_PASSWORD is not set"
        }
        $cargo = (Get-Command cargo -ErrorAction Stop).Source
        & $cargo apk --help 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 0) {
            throw "cargo-apk is not installed; run: cargo install cargo-apk --locked"
        }
        $env:CARGO_APK_RELEASE_KEYSTORE = $env:FORK_KEYSTORE
        $env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD = $env:FORK_KEYSTORE_PASSWORD
    } else {
        Write-Host "    would set CARGO_APK_RELEASE_KEYSTORE from FORK_KEYSTORE"
    }

    Invoke-Checked $cargo @("apk", "build", "-p", "cedinia", "--lib", "--release", "--target", "aarch64-linux-android")

    if ($DryRun) {
        Write-Host "    would copy target/release/apk/cedinia.apk to $OutDir\$Slug-android-$Version.apk"
        return
    }

    $apk = Join-Path (Join-Path (Join-Path $Root "target") "release") "apk\cedinia.apk"
    if (-not (Test-Path -LiteralPath $apk)) {
        $found = Get-ChildItem -Path (Join-Path $Root "target") -Recurse -Filter "cedinia.apk" -File -ErrorAction SilentlyContinue |
            Sort-Object LastWriteTime -Descending |
            Select-Object -First 1
        if (-not $found) {
            throw "Cannot find the built cedinia.apk under target/"
        }
        $apk = $found.FullName
    }

    Ensure-Directory $OutDir
    $target = Join-Path $OutDir "$Slug-android-$Version.apk"
    Copy-Item -LiteralPath $apk -Destination $target -Force
    Write-Host "    built $target"

    $buildTools = Get-ChildItem -Path (Join-Path $env:ANDROID_HOME "build-tools") -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if ($buildTools) {
        $aapt = Join-Path $buildTools.FullName "aapt.exe"
        if (-not (Test-Path -LiteralPath $aapt)) {
            $aapt = Join-Path $buildTools.FullName "aapt"
        }
        if (Test-Path -LiteralPath $aapt) {
            $badging = & $aapt dump badging $target | Select-String -Pattern "package: name=" | Select-Object -First 1
            if ($badging) {
                Write-Host "    $badging"
            }
        }
        $apksigner = Join-Path $buildTools.FullName "apksigner.bat"
        if (-not (Test-Path -LiteralPath $apksigner)) {
            $apksigner = Join-Path $buildTools.FullName "apksigner"
        }
        if (Test-Path -LiteralPath $apksigner) {
            & $apksigner verify --print-certs $target
            if ($LASTEXITCODE -ne 0) {
                throw "apksigner could not verify $target"
            }
        }
    }
}

function Publish-Release {
    if (-not $Publish) {
        return
    }
    if (-not $Repo -or -not $Tag) {
        throw "-Publish needs -Repo and -Tag"
    }

    $assetNames = @(
        "$Slug-windows-$DisplayVersion-portable.zip",
        "$Slug-windows-$DisplayVersion-portable.7z",
        "SHA256SUMS.txt"
    )
    if ($Platform -in @("Android", "All")) {
        $assetNames += "$Slug-android-$Version.apk"
    }
    $assets = @($assetNames | ForEach-Object { Join-Path $OutDir $_ } | Where-Object { Test-Path -LiteralPath $_ } | ForEach-Object { Get-Item -LiteralPath $_ })
    $assetPaths = @($assets | ForEach-Object { $_.FullName })
    if ($DryRun) {
        $names = @($assets | ForEach-Object { $_.Name })
        if ($names.Count -eq 0) {
            $names = $assetNames
        }
        Write-Host "    would publish $($names -join ', ') to $Repo as $Tag"
        return
    }
    if ($assets.Count -eq 0) {
        throw "No release artefacts for $DisplayVersion in $OutDir"
    }

    $notes = @"
$Brand $DisplayVersion

Czkawka ImgPlus is an unofficial fork of Czkawka. It is not affiliated with or endorsed by qarmin/czkawka.

Windows: portable build; settings and cache stay in the user profile (AntiDupl history may sit next to the executable).
Android: signed APK with a separate applicationId.
"@

    $gh = (Get-Command gh -ErrorAction Stop).Source
    & $gh release view $Tag --repo $Repo 2>&1 | Out-Null
    if ($LASTEXITCODE -eq 0) {
        $uploadArgs = @("release", "upload", $Tag) + $assetPaths + @("--repo", $Repo, "--clobber")
        Invoke-Checked $gh $uploadArgs
    } else {
        $createArgs = @("release", "create", $Tag) + $assetPaths + @("--repo", $Repo, "--title", "$Brand $DisplayVersion", "--notes", $notes)
        Invoke-Checked $gh $createArgs
    }
}

function Invoke-SelfTest {
    $script:stCases = 0
    $script:stFailed = 0
    function Check([string]$Name, [scriptblock]$Body) {
        $script:stCases++
        try {
            & $Body
            Write-Host "[PASS] $Name"
        } catch {
            $script:stFailed++
            Write-Host "[FAIL] $Name : $($_.Exception.Message)"
        }
    }

    Check "composite display version" {
        $display = Get-DisplayVersion "12.1.0" "12.0.2"
        if ($display -ne "12.1.0-upstream-12.0.2") { throw $display }
    }
    Check "malformed versions are rejected" {
        $failed = $false
        try { $null = Get-DisplayVersion "12.1" "12.0.2" } catch { $failed = $true }
        if (-not $failed) { throw "short fork version accepted" }
        $failed = $false
        try { $null = Get-DisplayVersion "12.1.0" "12.0.2.1" } catch { $failed = $true }
        if (-not $failed) { throw "four-part upstream version accepted" }
    }
    Check "numeric PE version" {
        if ((Get-BinaryFileVersion "12.1.0") -ne "12.1.0.0") { throw "mapping" }
        $failed = $false
        try { $null = Get-BinaryFileVersion "12.1.0-upstream-12.0.2" } catch { $failed = $true }
        if (-not $failed) { throw "display version accepted as PE version" }
    }
    Check "checksum file lists archives with lowercase sha256" {
        $temp = Join-Path ([System.IO.Path]::GetTempPath()) ("czkawka-checksum-" + [guid]::NewGuid().ToString("N"))
        try {
            New-Item -ItemType Directory -Force -Path $temp | Out-Null
            $base = Join-Path $temp "pkg"
            [System.IO.File]::WriteAllText("$base.zip", "zip-bytes")
            [System.IO.File]::WriteAllText("$base.7z", "seven-bytes")
            Write-Checksums -DestinationDir $temp -ArchiveBase $base
            $path = Join-Path $temp "SHA256SUMS.txt"
            if (-not (Test-Path -LiteralPath $path)) { throw "checksum file missing" }
            $lines = @(Get-Content -LiteralPath $path | Where-Object { $_ })
            if ($lines.Count -ne 2) { throw "line count $($lines.Count)" }
            foreach ($line in $lines) {
                if ($line -notmatch '^([0-9a-f]{64})  (pkg\.(zip|7z))$') { throw "bad format: $line" }
                $expected = (Get-FileHash -LiteralPath (Join-Path $temp $Matches[2]) -Algorithm SHA256).Hash.ToLowerInvariant()
                if ($Matches[1] -ne $expected) { throw "hash mismatch for $($Matches[2])" }
            }
        } finally {
            Remove-Item -LiteralPath $temp -Recurse -Force -ErrorAction SilentlyContinue
        }
    }

    if ($script:stFailed -gt 0) {
        Write-Host "[self-test] $($script:stFailed) of $($script:stCases) case(s) failed"
        exit 1
    }
    Write-Host "[self-test] all $($script:stCases) case(s) passed"
    exit 0
}

if ($SelfTest) {
    Invoke-SelfTest
}
if (-not $Version) {
    $Version = Get-CargoVersion
}
if ($Version -notmatch "^\d+\.\d+\.\d+$") {
    throw "-Version must use the fork X.Y.Z form"
}
$UpstreamVersion = Get-UpstreamVersion
$DisplayVersion = Get-DisplayVersion $Version $UpstreamVersion
$FileVersion = Get-BinaryFileVersion $Version

Write-Step "Czkawka ImgPlus $DisplayVersion"
if ($Platform -in @("Windows", "All")) {
    Build-Windows
}
if ($Platform -in @("Android", "All")) {
    Build-Android
}
if ($Publish) {
    Publish-Release
}
Write-Step "Done"
