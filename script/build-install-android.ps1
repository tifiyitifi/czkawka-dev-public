# Builds a Cedinia APK and installs the matching ABI on the connected Android device.
#
# The device handling follows the fork's Aves build_install.sh: one ready device by default,
# -Serial for several devices, an ABI check before installing, and a dumpsys verification after
# the install. Cedinia currently ships arm64 only, so an unsupported device fails before the
# build starts.
#
# Modes:
#   Debug    cargo dev profile, debug keystore
#   Profile  Cargo rdebug profile (release code + debug symbols), default
#   Release  cargo release profile
#
# Signing:
#   Set FORK_KEYSTORE and FORK_KEYSTORE_PASSWORD to use one keystore for Profile/Release.
#   The keystore must contain exactly one private key entry, alias release (the project's
#   existing convention); cargo-apk does not pass --ks-key-alias.
#   Debug uses the normal Android debug keystore and needs no environment.
#
# Examples:
#   pwsh -NoProfile -File script/build-install-android.ps1 -Mode Profile
#   pwsh -NoProfile -File script/build-install-android.ps1 -Mode Profile -Serial <serial>
#   pwsh -NoProfile -File script/build-install-android.ps1 -Mode Profile -BuildOnly
#   pwsh -NoProfile -File script/build-install-android.ps1 -Mode Profile -DryRun

param(
    [ValidateSet("Debug", "Profile", "Release")]
    [string]$Mode = "Profile",
    [string]$Serial = "",
    [switch]$BuildOnly,
    [switch]$NoLaunch,
    [switch]$Reinstall,
    [switch]$DryRun
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$Package = "io.github.czkawka.imgplus"
$Activity = "android.app.NativeActivity"
$CargoTarget = "aarch64-linux-android"
$DeviceAbi = "arm64-v8a"
$Root = Split-Path -Parent $PSScriptRoot
$Root = [System.IO.Path]::GetFullPath($Root)

function Write-Step {
    param([string]$Message)
    Write-Host "==> $Message"
}

function Get-RepoVersion {
    $manifest = Join-Path (Join-Path $Root "czkawka_core") "Cargo.toml"
    $match = Select-String -Path $manifest -Pattern '^version = "([^"]+)"$' | Select-Object -First 1
    if (-not $match) {
        throw "Cannot read the package version from $manifest"
    }
    return $match.Matches[0].Groups[1].Value
}

function Find-Adb {
    $command = Get-Command adb -ErrorAction SilentlyContinue
    if ($command) {
        return $command.Source
    }
    if ($env:ANDROID_HOME) {
        $candidate = Join-Path (Join-Path $env:ANDROID_HOME "platform-tools") "adb.exe"
        if (Test-Path -LiteralPath $candidate) {
            return $candidate
        }
    }
    throw "adb not found; add platform-tools to PATH or set ANDROID_HOME"
}

function Get-AdbDevices {
    param([string]$Adb)
    $ready = @()
    $notReady = @()
    foreach ($line in (& $Adb devices)) {
        if ($line -match '^\s*$' -or $line -match '^List of devices') {
            continue
        }
        if ($line -match '^(\S+)\s+(device|unauthorized|offline|no permissions)\b') {
            if ($Matches[2] -eq "device") {
                $ready += $Matches[1]
            } else {
                $notReady += "$($Matches[1]) ($($Matches[2]))"
            }
        }
    }
    return @{ Ready = $ready; NotReady = $notReady }
}

function Select-Device {
    param([string]$Adb)
    if ($Serial) {
        $devices = Get-AdbDevices -Adb $Adb
        if ($devices.Ready -notcontains $Serial) {
            throw "device is not ready: $Serial (ready: $($devices.Ready -join ', '))"
        }
        return $Serial
    }
    $devices = Get-AdbDevices -Adb $Adb
    if ($devices.NotReady.Count -gt 0) {
        Write-Warning "device(s) not ready: $($devices.NotReady -join ', ')"
    }
    if ($devices.Ready.Count -eq 0) {
        throw "no connected device is ready for adb; connect the phone and enable USB debugging"
    }
    if ($devices.Ready.Count -gt 1) {
        throw "several devices are ready: $($devices.Ready -join ', ') (use -Serial SERIAL)"
    }
    return $devices.Ready[0]
}

function Get-DeviceAbi {
    param([string]$Adb, [string]$Device)
    $abi = (& $Adb -s $Device shell getprop ro.product.cpu.abi).Trim()
    if ($abi -eq $DeviceAbi) {
        return $abi
    }
    $list = (& $Adb -s $Device shell getprop ro.product.cpu.abilist).Trim()
    foreach ($candidate in $list.Split(",")) {
        if ($candidate.Trim() -eq $DeviceAbi) {
            return $DeviceAbi
        }
    }
    throw "unsupported device ABI: '$abi' (abilist: '$list'); Cedinia currently builds $CargoTarget only"
}

function Get-BuildArguments {
    switch ($Mode) {
        "Debug" {
            return @("apk", "build", "-p", "cedinia", "--lib", "--target", $CargoTarget)
        }
        "Profile" {
            return @("apk", "build", "-p", "cedinia", "--lib", "--profile", "rdebug", "--target", $CargoTarget)
        }
        "Release" {
            return @("apk", "build", "-p", "cedinia", "--lib", "--release", "--target", $CargoTarget)
        }
    }
}

function Assert-SingleKeyKeystore {
    param([string]$Keystore)
    $keytool = $null
    if ($env:JAVA_HOME) {
        $candidate = Join-Path (Join-Path $env:JAVA_HOME "bin") "keytool.exe"
        if (Test-Path -LiteralPath $candidate) {
            $keytool = $candidate
        }
    }
    if (-not $keytool) {
        $command = Get-Command keytool -ErrorAction SilentlyContinue
        if ($command) {
            $keytool = $command.Source
        }
    }
    if (-not $keytool) {
        Write-Warning "keytool not found; the keystore entry count was not checked"
        return
    }
    # Read the password from the environment so it never appears in the process command line.
    $listing = & $keytool -list -keystore $Keystore -storepass:env FORK_KEYSTORE_PASSWORD 2>&1
    if ($LASTEXITCODE -ne 0) {
        throw "keytool could not open the keystore (check FORK_KEYSTORE_PASSWORD)"
    }
    $entries = @($listing | Where-Object { $_ -match 'PrivateKeyEntry' }).Count
    if ($entries -ne 1) {
        throw "FORK_KEYSTORE must contain exactly one private key entry (found $entries); cargo-apk does not pass --ks-key-alias"
    }
}

function Find-Apk {
    $candidates = Get-ChildItem -Path (Join-Path $Root "target") -Recurse -Filter "cedinia.apk" -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending
    $found = $candidates | Select-Object -First 1
    if (-not $found) {
        throw "Cannot find the built cedinia.apk under target/"
    }
    return $found.FullName
}

function Invoke-Build {
    $arguments = Get-BuildArguments
    Write-Host "    cargo $($arguments -join ' ')"
    if ($DryRun) {
        return
    }

    $cargo = (Get-Command cargo -ErrorAction Stop).Source
    & $cargo apk --help 2>&1 | Out-Null
    if ($LASTEXITCODE -ne 0) {
        throw "cargo-apk is not installed; run: cargo install cargo-apk --locked"
    }
    if (-not $env:ANDROID_HOME) {
        throw "ANDROID_HOME is not set"
    }
    if (-not $env:ANDROID_NDK_HOME) {
        throw "ANDROID_NDK_HOME is not set"
    }

    if ($Mode -ne "Debug") {
        if (-not $env:FORK_KEYSTORE) {
            throw "FORK_KEYSTORE is not set (needed for $Mode signing)"
        }
        if (-not (Test-Path -LiteralPath $env:FORK_KEYSTORE)) {
            throw "FORK_KEYSTORE does not exist: $env:FORK_KEYSTORE"
        }
        if (-not $env:FORK_KEYSTORE_PASSWORD) {
            throw "FORK_KEYSTORE_PASSWORD is not set"
        }
        Assert-SingleKeyKeystore -Keystore $env:FORK_KEYSTORE
        $env:CARGO_APK_RELEASE_KEYSTORE = $env:FORK_KEYSTORE
        $env:CARGO_APK_RELEASE_KEYSTORE_PASSWORD = $env:FORK_KEYSTORE_PASSWORD
        $env:CARGO_APK_RDEBUG_KEYSTORE = $env:FORK_KEYSTORE
        $env:CARGO_APK_RDEBUG_KEYSTORE_PASSWORD = $env:FORK_KEYSTORE_PASSWORD
    }

    Push-Location $Root
    try {
        & $cargo @arguments
        if ($LASTEXITCODE -ne 0) {
            throw "cargo apk build failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

$version = Get-RepoVersion
Write-Step "Czkawka ImgPlus Android $Mode ($version)"
Write-Step "package $Package"

$adb = $null
if (-not $BuildOnly) {
    $adb = Find-Adb
    if ($DryRun) {
        try {
            $device = Select-Device -Adb $adb
            $abi = Get-DeviceAbi -Adb $adb -Device $device
            Write-Host "    device: $device ($abi)"
        } catch {
            Write-Host "    device: (none connected)"
            $device = "<serial>"
            $abi = $DeviceAbi
        }
    } else {
        $device = Select-Device -Adb $adb
        $abi = Get-DeviceAbi -Adb $adb -Device $device
        Write-Host "    device: $device ($abi)"
    }
}

Invoke-Build

if ($DryRun) {
    if (-not $BuildOnly) {
        Write-Host "    would install target/*/apk/cedinia.apk on $device"
        Write-Host "    would verify $Package with adb shell dumpsys package"
        if (-not $NoLaunch) {
            Write-Host "    would launch $Package/$Activity"
        }
    }
    Write-Step "Done"
    exit 0
}

$apk = Find-Apk
$dist = Join-Path $Root "dist"
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$localApk = Join-Path $dist "czkawka-imgplus-android-$version-$($Mode.ToLowerInvariant()).apk"
Copy-Item -LiteralPath $apk -Destination $localApk -Force
Write-Host "    apk: $localApk"

if ($BuildOnly) {
    Write-Step "Done"
    exit 0
}

Write-Step "Install $localApk"
$installOutput = & $adb -s $device install -r $localApk 2>&1
$installOutput | ForEach-Object { Write-Host "    $_" }
if ($LASTEXITCODE -ne 0) {
    $text = ($installOutput -join "`n")
    if ($Reinstall) {
        Write-Warning "install failed; uninstalling $Package (application data will be lost) and retrying"
        & $adb -s $device uninstall $Package | Out-Host
        $installOutput = & $adb -s $device install -r $localApk 2>&1
        $installOutput | ForEach-Object { Write-Host "    $_" }
        $text = ($installOutput -join "`n")
    }
    if ($LASTEXITCODE -ne 0) {
        if ($text -match 'INSTALL_FAILED_UPDATE_INCOMPATIBLE|INSTALL_FAILED_VERSION_DOWNGRADE|signature') {
            Write-Host "    hint: signature conflict or downgrade; pass -Reinstall to clear $Package (data loss)"
        }
        if ($text -match 'INSTALL_FAILED_USER_RESTRICTED') {
            Write-Host "    hint: MIUI blocked the install; enable 'Install via USB' and 'USB debugging (Security settings)' and confirm the on-device prompt"
        }
        throw "adb install failed"
    }
}

$info = (& $adb -s $device shell dumpsys package $Package) -join "`n"
$versionName = ""
$versionCode = ""
if ($info -match 'versionName=([^\s]+)') {
    $versionName = $Matches[1]
}
if ($info -match 'versionCode=(\d+)') {
    $versionCode = $Matches[1]
}
Write-Host "    installed $Package versionName=$versionName versionCode=$versionCode"

if (-not $NoLaunch) {
    & $adb -s $device shell am start -n "$Package/$Activity" | Out-Host
}
Write-Step "Done"
