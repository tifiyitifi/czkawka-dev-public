# Release publisher for Czkawka ImgPlus.
#
# Flow:
#   1. release commit on the development branch (Cargo version bump + Changelog)
#   2. local quality and privacy gates
#   3. one squashed commit whose parent is public/<publicBranch> and whose tree is
#      the release tree
#   4. development branch push, squash-only backup push to the private remote,
#      fast-forward public branch and release trigger branch push
#   5. optional CI watch and JSON report
#
# Nothing is pushed before the gates pass. Public branches are never force-pushed.
# Repository-specific configuration stays in CLI parameters or a gitignored profile.
#
#   pwsh -NoProfile -File script/release-publish.ps1 -SelfTest
#   pwsh -NoProfile -File script/release-publish.ps1 -Version 12.1.0 -Headline "..." -NotesFile .ai_tmp/release-notes.md -DryRun
#   pwsh -NoProfile -File script/release-publish.ps1 -Version 12.1.0 -Headline "..." -NotesFile .ai_tmp/release-notes.md -Watch

[CmdletBinding()]
param(
    [string]$Version = "",
    [string]$Headline = "",
    [string]$Message = "",
    [string]$NotesFile = "",
    [string]$Config = "",
    [string]$DevBranch = "",
    [string]$PrivateRemote = "",
    [string]$PublicRemote = "",
    [string]$PublicBranch = "",
    [string]$BackupBranch = "",
    [string]$TriggerBranch = "",
    [string]$UpstreamRemote = "",
    [string]$VersionFile = "",
    [string]$UpstreamVersionFile = "",
    [string]$ChangelogPath = "",
    [string]$ReportPath = "",
    [int]$RetryCount = 0,
    [switch]$DryRun,
    [switch]$SelfTest,
    [switch]$NoPush,
    [switch]$SkipGate,
    [switch]$SkipTests,
    [switch]$Watch
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

try {
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
} catch {
    # No console attached.
}

$script:bound = $PSBoundParameters
$script:cfg = @{}
$script:configPath = ""
$script:tempFiles = @()
$script:repoRoot = ""
$script:retryCount = 5

function Info([string]$Text) { Write-Host "[release] $Text" }
function Ok([string]$Text) { Write-Host "[ok] $Text" }
function Warn([string]$Text) { Write-Host "[warn] $Text" }

function Cleanup-TempFiles {
    foreach ($path in $script:tempFiles) {
        Remove-Item -LiteralPath $path -Force -ErrorAction SilentlyContinue
    }
    $script:tempFiles = @()
}

function Fail([string]$Text) {
    Write-Host "[fail] $Text"
    Cleanup-TempFiles
    exit 1
}

function New-TempFile([string]$Label) {
    $path = Join-Path ([System.IO.Path]::GetTempPath()) ("czkawka-release-" + $Label + "-" + [guid]::NewGuid().ToString("N") + ".txt")
    $script:tempFiles += $path
    return $path
}

# --- pure helpers (covered by -SelfTest) ------------------------------------

function Get-ForkVersionParts([string]$Value) {
    if ($Value -notmatch '^(\d+)\.(\d+)\.(\d+)$') {
        throw "not a fork version: '$Value' (expected X.Y.Z)"
    }
    return @([int]$Matches[1], [int]$Matches[2], [int]$Matches[3])
}

function Compare-ForkVersion([string]$Left, [string]$Right) {
    $a = Get-ForkVersionParts $Left
    $b = Get-ForkVersionParts $Right
    for ($i = 0; $i -lt 3; $i++) {
        if ($a[$i] -ne $b[$i]) {
            return [Math]::Sign($a[$i] - $b[$i])
        }
    }
    return 0
}

function Get-DisplayVersion([string]$ForkVersion, [string]$UpstreamVersion) {
    $null = Get-ForkVersionParts $ForkVersion
    $null = Get-ForkVersionParts $UpstreamVersion
    return "$ForkVersion-upstream-$UpstreamVersion"
}

function Get-ReleaseHeading([string]$DisplayVersion, [datetime]$Date) {
    return "## Version $DisplayVersion - $($Date.ToString('dd.MM.yyyy'))"
}

function Get-ChangelogSection {
    param([string[]]$Lines, [string]$DisplayVersion)
    $pattern = '^##\s+Version\s+' + [regex]::Escape($DisplayVersion) + '(?:\s+-\s+.*)?\s*$'
    $start = -1
    for ($i = 0; $i -lt $Lines.Count; $i++) {
        if ($Lines[$i] -match $pattern) {
            $start = $i
            break
        }
    }
    if ($start -lt 0) { return $null }
    $section = New-Object System.Collections.Generic.List[string]
    for ($i = $start + 1; $i -lt $Lines.Count; $i++) {
        if ($Lines[$i].StartsWith('## ')) { break }
        $section.Add($Lines[$i])
    }
    while ($section.Count -gt 0 -and [string]::IsNullOrWhiteSpace($section[0])) {
        $section.RemoveAt(0)
    }
    while ($section.Count -gt 0 -and [string]::IsNullOrWhiteSpace($section[$section.Count - 1])) {
        $section.RemoveAt($section.Count - 1)
    }
    if ($section.Count -eq 0) { return $null }
    return ,$section.ToArray()
}

function Add-ChangelogSection {
    param([string]$Text, [string]$Heading, [string]$Notes)
    $normalized = $Text.Replace("`r`n", "`n")
    if ($Heading -notmatch '^##\s+Version\s+(\S+)') {
        throw "release heading is malformed: $Heading"
    }
    $display = $Matches[1]
    $pattern = '(?m)^##\s+Version\s+' + [regex]::Escape($display) + '(?:\s+-\s+.*)?\s*$'
    if ([regex]::IsMatch($normalized, $pattern)) {
        throw "Changelog already has a section for this version"
    }
    $cleanNotes = $Notes.Trim()
    if (-not $cleanNotes) {
        throw "release notes are empty"
    }
    $block = $Heading + "`n`n" + $cleanNotes + "`n`n"
    if ($normalized.Length -eq 0) {
        return $block.TrimEnd() + "`n"
    }
    return $block + $normalized
}

function Assert-ReleaseMessage([string]$Text) {
    if (-not $Text) { throw "release message is empty" }
    if (-not $Text.StartsWith("[AI] ")) { throw "release message must start with '[AI] '" }
    return $Text
}

function Get-RepoSlug([string]$Url) {
    if ($Url -match 'github\.com[:/](?<owner>[^/]+)/(?<repo>[^/]+?)(?:\.git)?$') {
        return "$($Matches['owner'])/$($Matches['repo'])"
    }
    return ""
}

function Test-RemoteUrl([string]$Url) {
    return ($Url -notmatch '^[a-zA-Z][a-zA-Z0-9+.-]*://[^/@]*:[^/@]*@')
}

function Test-PushDisabled([string]$Url) {
    return ($Url -match '^(no_push|DISABLE)$')
}

function Format-Template([string]$Template, [hashtable]$Values) {
    $text = $Template
    foreach ($key in $Values.Keys) {
        $text = $text.Replace('{' + $key + '}', [string]$Values[$key])
    }
    return $text
}

function Get-SettingValue {
    param([bool]$CliBound, $CliValue, [hashtable]$ConfigValues, [string]$Key, $Default)
    if ($CliBound) { return $CliValue }
    if ($ConfigValues.ContainsKey($Key) -and $null -ne $ConfigValues[$Key]) {
        return $ConfigValues[$Key]
    }
    return $Default
}

function Get-PrivacyPathReference([string]$Line) {
    if ($Line -match '^FAIL: local path at (.+?):(\d+):') {
        return @{ File = $Matches[1]; LineNumber = [int]$Matches[2] }
    }
    return $null
}

function Test-LineExistsInUpstreamFile([string]$ReleaseLine, [string[]]$BaseLines) {
    $target = $ReleaseLine.TrimEnd("`r")
    foreach ($line in $BaseLines) {
        if (([string]$line).TrimEnd("`r") -eq $target) { return $true }
    }
    return $false
}

function Test-PrivacySummaryLine([string]$Line) {
    return ($Line -match '^FAIL: \d+ local or private item\(s\) would be committed$')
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

    Check "display and tag version" {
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
    Check "fork version comparison" {
        if ((Compare-ForkVersion "12.1.0" "12.0.2") -le 0) { throw "newer not greater" }
        if ((Compare-ForkVersion "12.0.2" "12.0.2") -ne 0) { throw "equal" }
        if ((Compare-ForkVersion "12.0.2" "12.1.0") -ge 0) { throw "older not smaller" }
    }
    Check "release heading uses display version and date" {
        $heading = Get-ReleaseHeading "12.1.0-upstream-12.0.2" ([datetime]::new(2026, 12, 22))
        if ($heading -ne "## Version 12.1.0-upstream-12.0.2 - 22.12.2026") { throw $heading }
    }
    Check "changelog section extraction" {
        $lines = @(
            "## Version 12.1.0-upstream-12.0.2 - 22.12.2026r",
            "",
            "### Core",
            "- change",
            "",
            "## Version 12.0.2 - 09.09.2026r",
            "- old"
        )
        $section = Get-ChangelogSection -Lines $lines -DisplayVersion "12.1.0-upstream-12.0.2"
        if ($null -eq $section) { throw "section not found" }
        if ($section.Count -ne 2 -or $section[0] -ne "### Core" -or $section[1] -ne "- change") {
            throw ($section -join "|")
        }
        if ($null -ne (Get-ChangelogSection -Lines $lines -DisplayVersion "12.0.20-upstream-12.0.2")) {
            throw "wrong version matched"
        }
    }
    Check "changelog insertion prepends the section" {
        $old = "## Version 12.0.2 - 09.09.2026r`n`n- old`n"
        $new = Add-ChangelogSection -Text $old -Heading "## Version 12.1.0-upstream-12.0.2 - 22.12.2026" -Notes "- new"
        if (-not $new.StartsWith("## Version 12.1.0-upstream-12.0.2 - 22.12.2026`n`n- new`n`n## Version 12.0.2")) {
            throw $new
        }
    }
    Check "duplicate changelog heading is rejected" {
        $failed = $false
        try {
            $text = "## Version 12.1.0-upstream-12.0.2 - 22.12.2026`n`n- old`n"
            $null = Add-ChangelogSection -Text $text -Heading "## Version 12.1.0-upstream-12.0.2 - 22.12.2026" -Notes "- new"
        } catch { $failed = $true }
        if (-not $failed) { throw "duplicate heading accepted" }
    }
    Check "release messages start with the AI prefix" {
        if ((Assert-ReleaseMessage "[AI] Release 1.0.0-upstream-1.0.0") -ne "[AI] Release 1.0.0-upstream-1.0.0") {
            throw "valid message rejected"
        }
        $failed = $false
        try { $null = Assert-ReleaseMessage "Release without prefix" } catch { $failed = $true }
        if (-not $failed) { throw "missing prefix accepted" }
    }
    Check "github slug parsing and credentials" {
        if ((Get-RepoSlug "https://github.com/acme/app.git") -ne "acme/app") { throw "https" }
        if ((Get-RepoSlug "git@github.com:acme/app.git") -ne "acme/app") { throw "ssh" }
        if ((Get-RepoSlug "https://example.test/acme/app.git") -ne "") { throw "non-github accepted" }
        if (-not (Test-RemoteUrl "https://github.com/acme/app.git")) { throw "plain url rejected" }
        $credentialUrl = "https://" + "user" + ":" + "pass" + "@github.com/acme/app.git"
        if (Test-RemoteUrl $credentialUrl) { throw "credential url accepted" }
    }
    Check "setting precedence" {
        if ((Get-SettingValue $true "cli" @{ key = "cfg" } "key" "def") -ne "cli") { throw "cli" }
        if ((Get-SettingValue $false "cli" @{ key = "cfg" } "key" "def") -ne "cfg") { throw "config" }
        if ((Get-SettingValue $false "cli" @{} "key" "def") -ne "def") { throw "default" }
    }
    Check "template replacement" {
        $text = Format-Template "{version} - {headline}" @{ version = "9.9.9"; headline = "x" }
        if ($text -ne "9.9.9 - x") { throw $text }
    }
    Check "privacy path reference parsing" {
        $ref = Get-PrivacyPathReference "FAIL: local path at a/b.rs:42: sample"
        if ($null -eq $ref -or $ref.File -ne "a/b.rs" -or $ref.LineNumber -ne 42) { throw "path not parsed" }
        if ($null -ne (Get-PrivacyPathReference "FAIL: private term at a/b.rs:42: hidden")) {
            throw "private term parsed as a path"
        }
        if (-not (Test-PrivacySummaryLine "FAIL: 10 local or private item(s) would be committed")) {
            throw "summary line not recognized"
        }
        if (Test-PrivacySummaryLine "FAIL: local path at a/b.rs:42: sample") {
            throw "path line parsed as a summary"
        }
    }
    Check "upstream inherited line matching" {
        $base = @("first line", "second line")
        if (-not (Test-LineExistsInUpstreamFile "second line" $base)) { throw "existing line not matched" }
        if (Test-LineExistsInUpstreamFile "new line" $base) { throw "new line matched" }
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

# --- configuration ----------------------------------------------------------

function Read-Config {
    param([string]$Path)
    $values = @{}
    if (-not $Path) { return $values }
    if (-not (Test-Path -LiteralPath $Path)) { Fail "config file not found: $Path" }
    $raw = Get-Content -LiteralPath $Path -Raw -Encoding utf8
    if ([string]::IsNullOrWhiteSpace($raw)) { Fail "config file is empty: $Path" }
    $json = $raw | ConvertFrom-Json
    $known = @(
        "devBranch", "privateRemote", "publicRemote", "publicBranch", "backupBranch",
        "triggerBranch", "upstreamRemote", "versionFile", "upstreamVersionFile",
        "changelogPath", "reportPath", "retryCount", "watch", "skipGate", "skipTests",
        "headline", "message", "notesFile"
    )
    foreach ($property in $json.PSObject.Properties) {
        if ($known -notcontains $property.Name) {
            Warn "unknown config key '$($property.Name)' ignored"
        } else {
            $values[$property.Name] = $property.Value
        }
    }
    return $values
}

function Resolve-Setting {
    param([string]$CliName, $CliValue, [string]$Key, $Default)
    return Get-SettingValue -CliBound $script:bound.ContainsKey($CliName) -CliValue $CliValue `
        -ConfigValues $script:cfg -Key $Key -Default $Default
}

# --- native helpers ---------------------------------------------------------

function Invoke-Native {
    param([string]$Exe, [string[]]$Arguments)
    $output = & $Exe @Arguments 2>&1
    $code = $LASTEXITCODE
    if ($code -ne 0) {
        $detail = (($output | Out-String).Trim())
        if ($detail.Length -gt 1200) { $detail = $detail.Substring($detail.Length - 1200) }
        throw "$Exe $($Arguments -join ' ') exited with $code`n$detail"
    }
    return $output
}

function Invoke-Git {
    param([string[]]$Arguments)
    return Invoke-Native "git" (@("-C", $script:repoRoot) + $Arguments)
}

function Get-GitText {
    param([string[]]$Arguments)
    return ((Invoke-Git $Arguments) -join "`n").Trim()
}

function Get-GitOutputLines {
    param([string[]]$Arguments)
    $output = Invoke-Git (@("-c", "core.autocrlf=false", "-c", "core.safecrlf=false", "-c", "core.quotepath=false") + $Arguments)
    return @($output | ForEach-Object { [string]$_ } | Where-Object { $_ -notmatch '^(warning|hint): ' })
}

function Get-RemoteHead {
    param([string]$Remote, [string]$Branch)
    $line = Invoke-WithRetry "ls-remote $Remote" {
        Invoke-Git @("ls-remote", "--heads", $Remote, "refs/heads/$Branch")
    }
    $rows = @($line | Where-Object { $_ })
    if ($rows.Count -eq 0) { return "" }
    return ([string]$rows[0]).Split()[0]
}

function Get-RemoteTag {
    param([string]$Remote, [string]$Tag)
    $line = Invoke-WithRetry "ls-remote tags $Remote" {
        Invoke-Git @("ls-remote", "--tags", $Remote, "refs/tags/$Tag", "refs/tags/$Tag^{}")
    }
    $plain = ""
    $peeled = ""
    foreach ($row in @($line | Where-Object { $_ })) {
        $parts = ([string]$row).Split()
        if ($parts.Count -lt 2) { continue }
        if ($parts[1] -eq "refs/tags/$Tag^{}") {
            $peeled = $parts[0]
        } elseif ($parts[1] -eq "refs/tags/$Tag") {
            $plain = $parts[0]
        }
    }
    if ($peeled) { return $peeled }
    return $plain
}

function Invoke-WithRetry {
    param([string]$What, [scriptblock]$Action, [int]$Attempts = $script:retryCount)
    for ($attempt = 1; $attempt -le $Attempts; $attempt++) {
        try {
            return & $Action
        } catch {
            if ($attempt -ge $Attempts) {
                throw "$What failed after $Attempts attempt(s): $($_.Exception.Message)"
            }
            $delay = [Math]::Min(30, 2 * $attempt)
            Warn "$What failed ($($_.Exception.Message)); retrying in ${delay}s ($attempt/$Attempts)"
            Start-Sleep -Seconds $delay
        }
    }
}

function Push-Ref {
    param(
        [string]$Remote,
        [string]$Refspec,
        [string[]]$Extra = @(),
        [string]$ExpectedBranch = "",
        [string]$ExpectedSha = ""
    )
    try {
        Invoke-WithRetry "push $Remote $Refspec" {
            Invoke-Git (@("push") + $Extra + @($Remote, $Refspec)) | Out-Null
        }
    } catch {
        if ($ExpectedBranch -and $ExpectedSha) {
            $head = Get-RemoteHead $Remote $ExpectedBranch
            if ($head -eq $ExpectedSha) {
                Ok "$Remote/$ExpectedBranch already at $ExpectedSha despite the push error"
                return
            }
        }
        throw
    }
}

function Invoke-PrivacyGate {
    param([string[]]$Arguments)
    $gatePath = Join-Path $script:repoRoot "script/check-local-paths.ps1"
    $output = & pwsh -NoProfile -ExecutionPolicy Bypass -File $gatePath @Arguments 2>&1
    return [pscustomobject]@{
        ExitCode = $LASTEXITCODE
        Lines    = @($output | ForEach-Object { [string]$_ })
    }
}

function Test-UpstreamInheritedLine {
    param([string]$ReleaseCommit, [string]$UpstreamBase, [string]$File, [int]$LineNumber)
    if (-not $UpstreamBase) { return $false }
    try {
        $releaseLines = @(Invoke-Git @("show", "${ReleaseCommit}:$File") | ForEach-Object { [string]$_ })
        if ($LineNumber -lt 1 -or $LineNumber -gt $releaseLines.Count) { return $false }
        $baseLines = @(Invoke-Git @("show", "${UpstreamBase}:$File") | ForEach-Object { [string]$_ })
        return (Test-LineExistsInUpstreamFile $releaseLines[$LineNumber - 1] $baseLines)
    } catch {
        return $false
    }
}

function Resolve-PrivacyGateFailures {
    param([string[]]$Lines, [string]$ReleaseCommit, [string]$UpstreamBase)
    $blocking = New-Object System.Collections.Generic.List[string]
    $inherited = New-Object System.Collections.Generic.List[string]
    foreach ($line in $Lines) {
        if ($line -notmatch '^FAIL:') { continue }
        if (Test-PrivacySummaryLine $line) { continue }
        $ref = Get-PrivacyPathReference $line
        if ($null -ne $ref -and (Test-UpstreamInheritedLine $ReleaseCommit $UpstreamBase $ref.File $ref.LineNumber)) {
            $inherited.Add("$($ref.File):$($ref.LineNumber)")
        } else {
            $blocking.Add($line)
        }
    }
    return [pscustomobject]@{
        Blocking  = @($blocking.ToArray())
        Inherited = @($inherited.ToArray())
    }
}

function Get-WorktreeChanges {
    $items = @()
    $items += @(Get-GitOutputLines @("diff", "--name-only"))
    $items += @(Get-GitOutputLines @("diff", "--cached", "--name-only"))
    $items += @(Get-GitOutputLines @("ls-files", "--others", "--exclude-standard"))
    return @($items | Where-Object { $_ } | ForEach-Object {
            ([string]$_).Replace('\', '/').Trim('"')
        } | Sort-Object -Unique)
}

function Get-CargoVersionFromText([string]$Text) {
    $found = [regex]::Matches($Text, '(?m)^version\s*=\s*"([^"]+)"\s*$')
    if ($found.Count -lt 1) { throw "cannot find package version" }
    return $found[0].Groups[1].Value
}

function Read-UpstreamVersion([string]$Path) {
    $raw = ([System.IO.File]::ReadAllText($Path)).Trim()
    $null = Get-ForkVersionParts $raw
    return $raw
}

function Write-Utf8NoBom([string]$Path, [string]$Text) {
    [System.IO.File]::WriteAllText($Path, $Text, [System.Text.UTF8Encoding]::new($false))
}

function Get-NotesBody([string]$Path) {
    if (-not (Test-Path -LiteralPath $Path)) {
        Fail "release notes file not found: $Path"
    }
    $raw = ([System.IO.File]::ReadAllText($Path)).Replace("`r`n", "`n").Trim()
    if (-not $raw) { Fail "release notes file is empty: $Path" }
    foreach ($line in ($raw -split "`n")) {
        if ($line.StartsWith("# ") -or $line.StartsWith("## ")) {
            Fail "release notes file must contain the section body, not a top-level heading"
        }
    }
    return $raw
}

function Find-ReleaseCommit([string]$DisplayVersion) {
    $lines = @(Get-GitOutputLines @("log", "-n", "50", "--format=%H%x09%s"))
    foreach ($line in $lines) {
        if ($line -match '^([0-9a-f]{40})\t(.+)$') {
            $sha = $Matches[1]
            $subject = $Matches[2]
            if ($subject.StartsWith("[AI] chore(release): $DisplayVersion")) {
                return @{ Sha = $sha; Subject = $subject }
            }
        }
    }
    return $null
}

# --- main -------------------------------------------------------------------

$rootOutput = & git rev-parse --show-toplevel 2>&1
if ($LASTEXITCODE -ne 0) { Fail "not inside a git repository" }
$script:repoRoot = (($rootOutput | ForEach-Object { [string]$_ }) -join "`n").Trim()
if (-not $script:repoRoot) { Fail "not inside a git repository" }
Set-Location -LiteralPath $script:repoRoot

$configCandidate = $Config
if (-not $configCandidate) {
    $defaultConfig = Join-Path $script:repoRoot ".ai_tmp/release-profile.json"
    if (Test-Path -LiteralPath $defaultConfig) { $configCandidate = $defaultConfig }
}
if ($configCandidate) {
    if (-not [System.IO.Path]::IsPathRooted($configCandidate)) {
        $configCandidate = Join-Path $script:repoRoot $configCandidate
    }
    $script:cfg = Read-Config $configCandidate
    $script:configPath = $configCandidate
    Info "config: $configCandidate"
}

$DevBranch = Resolve-Setting "DevBranch" $DevBranch "devBranch" "czkawka-dev"
$PrivateRemote = Resolve-Setting "PrivateRemote" $PrivateRemote "privateRemote" "origin"
$PublicRemote = Resolve-Setting "PublicRemote" $PublicRemote "publicRemote" "public"
$PublicBranch = Resolve-Setting "PublicBranch" $PublicBranch "publicBranch" "img-plus"
$BackupBranch = Resolve-Setting "BackupBranch" $BackupBranch "backupBranch" "squash-only"
$TriggerBranch = Resolve-Setting "TriggerBranch" $TriggerBranch "triggerBranch" "squash-release"
$UpstreamRemote = Resolve-Setting "UpstreamRemote" $UpstreamRemote "upstreamRemote" "upstream"
$VersionFile = Resolve-Setting "VersionFile" $VersionFile "versionFile" "czkawka_core/Cargo.toml"
$UpstreamVersionFile = Resolve-Setting "UpstreamVersionFile" $UpstreamVersionFile "upstreamVersionFile" "upstream-version.txt"
$ChangelogPath = Resolve-Setting "ChangelogPath" $ChangelogPath "changelogPath" "Changelog.md"
$ReportPath = Resolve-Setting "ReportPath" $ReportPath "reportPath" ""
$Headline = Resolve-Setting "Headline" $Headline "headline" ""
$Message = Resolve-Setting "Message" $Message "message" ""
$NotesFile = Resolve-Setting "NotesFile" $NotesFile "notesFile" ""
$retryFromConfig = Resolve-Setting "RetryCount" $RetryCount "retryCount" 5
$script:retryCount = [Math]::Max(1, [int]$retryFromConfig)
$WatchEnabled = [bool](Resolve-Setting "Watch" ([bool]$Watch) "watch" $false)
$SkipGateEnabled = [bool](Resolve-Setting "SkipGate" ([bool]$SkipGate) "skipGate" $false)
$SkipTestsEnabled = [bool](Resolve-Setting "SkipTests" ([bool]$SkipTests) "skipTests" $false)

# 1. repository and working tree preflight
$currentBranch = Get-GitText @("rev-parse", "--abbrev-ref", "HEAD")
if ($currentBranch -eq "HEAD") { Fail "detached HEAD; check out '$DevBranch' first" }
if ($currentBranch -ne $DevBranch) {
    Fail "on '$currentBranch', expected the release branch '$DevBranch'"
}

$dirty = @(Get-GitOutputLines @("status", "--porcelain") | Where-Object { $_.Trim() })
if ($dirty.Count -gt 0) {
    Fail ("working tree is not clean: " + (($dirty | Select-Object -First 8) -join ", "))
}

$versionPath = Join-Path $script:repoRoot $VersionFile
$upstreamVersionPath = Join-Path $script:repoRoot $UpstreamVersionFile
$changelogFullPath = Join-Path $script:repoRoot $ChangelogPath
if (-not (Test-Path -LiteralPath $versionPath)) { Fail "version file not found: $VersionFile" }
if (-not (Test-Path -LiteralPath $upstreamVersionPath)) { Fail "upstream version file not found: $UpstreamVersionFile" }
if (-not (Test-Path -LiteralPath $changelogFullPath)) { Fail "changelog not found: $ChangelogPath" }

$currentForkVersion = Get-CargoVersionFromText ([System.IO.File]::ReadAllText($versionPath))
$null = Get-ForkVersionParts $currentForkVersion
$upstreamVersion = Read-UpstreamVersion $upstreamVersionPath

$localHead = Get-GitText @("rev-parse", "HEAD")
$headSubject = (Get-GitText @("log", "-1", "--format=%s"))
$resumeFromHead = $false
$releaseCommitInfo = $null
if ($Version) {
    $targetForkVersion = $Version
    $null = Get-ForkVersionParts $targetForkVersion
    if ($currentForkVersion -eq $targetForkVersion) {
        $candidateDisplay = Get-DisplayVersion $targetForkVersion $upstreamVersion
        $releaseCommitInfo = Find-ReleaseCommit $candidateDisplay
        if ($null -ne $releaseCommitInfo) {
            $resumeFromHead = $true
        } else {
            Fail "version $targetForkVersion is already set but no matching release commit was found"
        }
    } elseif ((Compare-ForkVersion $targetForkVersion $currentForkVersion) -lt 0) {
        Fail "target version '$targetForkVersion' is lower than current version '$currentForkVersion'"
    }
} else {
    $candidateDisplay = Get-DisplayVersion $currentForkVersion $upstreamVersion
    $releaseCommitInfo = Find-ReleaseCommit $candidateDisplay
    if ($null -ne $releaseCommitInfo) {
        $targetForkVersion = $currentForkVersion
        $resumeFromHead = $true
    } else {
        Fail "pass -Version X.Y.Z (no implicit bump)"
    }
}

$displayVersion = Get-DisplayVersion $targetForkVersion $upstreamVersion
$tagName = $displayVersion
$isResume = $resumeFromHead

if ($isResume) {
    Warn "version $displayVersion is already committed; continuing as a resumed release"
    if ($releaseCommitInfo.Sha -ne $localHead) {
        Warn "HEAD includes commits after the release commit; publishing the current HEAD tree"
    }
    if (-not $Headline) {
        if ($releaseCommitInfo.Subject -match '^\[AI\] chore\(release\): \S+ - (.+)$') {
            $Headline = $Matches[1]
        } else {
            $Headline = "release"
        }
    }
}

if (-not $Headline -and -not $Message) {
    Fail "pass -Headline (or -Message) for the release and squash commit"
}
if ($Headline -and $Headline -match "[`r`n]") {
    Fail "-Headline must be a single line"
}

# 2. changelog and notes preflight
$changelogText = [System.IO.File]::ReadAllText($changelogFullPath)
$hasSection = $null -ne (Get-ChangelogSection -Lines ($changelogText -split "`r?`n") -DisplayVersion $displayVersion)
$notesBody = ""
if ($hasSection -and -not $isResume) {
    Fail "Changelog already has a section for $displayVersion but HEAD is not a matching release commit"
}
if (-not $hasSection) {
    if ($isResume) {
        Fail "resumed release commit does not contain a Changelog section for $displayVersion"
    }
    if (-not $NotesFile) {
        Fail "release notes are missing for $displayVersion; pass -NotesFile"
    }
    $notesPath = $NotesFile
    if (-not [System.IO.Path]::IsPathRooted($notesPath)) {
        $notesPath = Join-Path $script:repoRoot $notesPath
    }
    $notesBody = Get-NotesBody $notesPath
} elseif ($NotesFile) {
    Warn "Changelog already has a section for $displayVersion; -NotesFile is ignored"
}

# 3. remotes
$remoteNames = @(Invoke-Git @("remote"))
foreach ($remoteName in @($PrivateRemote, $PublicRemote, $UpstreamRemote)) {
    if ($remoteNames -notcontains $remoteName) {
        Fail "git remote '$remoteName' does not exist; configure it before releasing"
    }
}
foreach ($remoteName in @($PrivateRemote, $PublicRemote)) {
    $url = Get-GitText @("remote", "get-url", $remoteName)
    if (-not (Test-RemoteUrl $url)) {
        Fail "remote '$remoteName' embeds credentials in its URL; use a credential helper"
    }
}
$upstreamPush = Get-GitText @("remote", "get-url", "--push", $UpstreamRemote)
if (-not (Test-PushDisabled $upstreamPush)) {
    Fail "remote '$UpstreamRemote' has an enabled push URL; disable it before releasing"
}
$publicSlug = Get-RepoSlug (Get-GitText @("remote", "get-url", $PublicRemote))
if ($WatchEnabled -and -not $publicSlug) {
    Fail "-Watch needs a github.com public remote"
}

# 4. read-only remote state
$privateDevTip = Get-RemoteHead $PrivateRemote $DevBranch
$publicTip = Get-RemoteHead $PublicRemote $PublicBranch
$triggerTip = Get-RemoteHead $PublicRemote $TriggerBranch
$backupTip = Get-RemoteHead $PrivateRemote $BackupBranch
$existingTag = Get-RemoteTag $PublicRemote $tagName

if ($DryRun) {
    if (-not $publicTip) { Fail "$PublicRemote/$PublicBranch does not exist; run script/bootstrap-public.ps1 first" }
    if ($existingTag) { Fail "tag $tagName already exists on $PublicRemote; pick the next version" }
    if ($triggerTip -and $triggerTip -ne $publicTip) {
        Fail "$PublicRemote/$TriggerBranch ($triggerTip) differs from $PublicRemote/$PublicBranch ($publicTip)"
    }
    $pendingNotes = if ($hasSection) { "existing" } elseif ($NotesFile) { $NotesFile } else { "missing" }
    $preview = [ordered]@{
        version          = $targetForkVersion
        displayVersion   = $displayVersion
        tag              = $tagName
        currentVersion   = $currentForkVersion
        upstreamVersion  = $upstreamVersion
        resume           = $isResume
        notes            = $pendingNotes
        devBranch        = $DevBranch
        privateRemote    = $PrivateRemote
        publicRemote     = $PublicRemote
        publicBranch     = $PublicBranch
        backupBranch     = "$PrivateRemote/$BackupBranch"
        triggerBranch    = "$PublicRemote/$TriggerBranch"
        localHead        = $localHead
        privateDevTip    = $privateDevTip
        publicTip        = $publicTip
        triggerTip       = $triggerTip
        backupTip        = $backupTip
        dryRun           = $true
    }
    Write-Host ""
    $preview | ConvertTo-Json -Depth 4
    Ok "dry run complete; nothing was fetched, written or pushed"
    exit 0
}

Info "fetching $PrivateRemote and $PublicRemote"
Invoke-WithRetry "fetch $PrivateRemote" { Invoke-Git @("fetch", $PrivateRemote, "--prune", "--no-tags") | Out-Null }
Invoke-WithRetry "fetch $PublicRemote" { Invoke-Git @("fetch", $PublicRemote, "--prune", "--tags") | Out-Null }

$privateDevTip = Get-RemoteHead $PrivateRemote $DevBranch
$publicTip = Get-RemoteHead $PublicRemote $PublicBranch
$triggerTip = Get-RemoteHead $PublicRemote $TriggerBranch
$backupTip = Get-RemoteHead $PrivateRemote $BackupBranch
$existingTag = Get-RemoteTag $PublicRemote $tagName

if (-not $publicTip) { Fail "$PublicRemote/$PublicBranch does not exist; run script/bootstrap-public.ps1 first" }
if ($existingTag) { Fail "tag $tagName already exists on $PublicRemote; pick the next version" }
if ($triggerTip -and $triggerTip -ne $publicTip) {
    Fail "$PublicRemote/$TriggerBranch ($triggerTip) differs from $PublicRemote/$PublicBranch ($publicTip)"
}
if ($privateDevTip) {
    & git -C $script:repoRoot merge-base --is-ancestor $privateDevTip $localHead
    if ($LASTEXITCODE -ne 0) {
        Fail "$PrivateRemote/$DevBranch has commits not present in local HEAD; sync the branch first"
    }
}
& git -C $script:repoRoot cat-file -e "${publicTip}^{commit}"
if ($LASTEXITCODE -ne 0) { Fail "public tip $publicTip is not present locally after fetch" }
Ok "$PublicRemote/$PublicBranch = $publicTip"

# 5. release commit on the development branch
$allowedReleasePaths = @(
    "cedinia/android/app/build.gradle.kts",
    "cedinia/ui/screens/settings_screen.slint",
    "misc/cargo/PublishCore.sh",
    "misc/cargo/PublishOther.sh",
    ".github/ISSUE_TEMPLATE/bug_report.md",
    "README.md",
    "czkawka_core/Cargo.toml",
    "czkawka_cli/Cargo.toml",
    "krokiet/Cargo.toml",
    "cedinia/Cargo.toml",
    "Cargo.lock",
    "data/com.github.qarmin.czkawka.metainfo.xml",
    "data/io.github.qarmin.krokiet.metainfo.xml",
    $ChangelogPath
)

$releaseHeadline = $Headline
if (-not $releaseHeadline -and $Message) {
    $firstLine = ($Message -split "`r?`n")[0].Trim()
    $releaseHeadline = ($firstLine -replace '^\[AI\]\s+', '')
}

if (-not $isResume) {
    Info "bumping Cargo version $currentForkVersion -> $targetForkVersion"
    $python = Get-Command python -ErrorAction SilentlyContinue
    if ($python) {
        & $python.Source (Join-Path $script:repoRoot "misc/change_version.py") $targetForkVersion
    } else {
        $uv = Get-Command uv -ErrorAction SilentlyContinue
        if (-not $uv) { Fail "python or uv is required to run misc/change_version.py" }
        & $uv.Source run python (Join-Path $script:repoRoot "misc/change_version.py") $targetForkVersion
    }
    if ($LASTEXITCODE -ne 0) { Fail "misc/change_version.py failed" }

    $heading = Get-ReleaseHeading $displayVersion (Get-Date)
    $updatedChangelog = Add-ChangelogSection -Text $changelogText -Heading $heading -Notes $notesBody
    Write-Utf8NoBom $changelogFullPath $updatedChangelog

    $changed = @(Get-WorktreeChanges)
    $unexpected = @($changed | Where-Object { $allowedReleasePaths -notcontains $_ })
    if ($unexpected.Count -gt 0) {
        Fail ("version bump produced unexpected changes: " + (($unexpected | Select-Object -First 8) -join ", "))
    }
    $stagePaths = @($allowedReleasePaths | Where-Object { Test-Path -LiteralPath (Join-Path $script:repoRoot $_) })
    Invoke-Git (@("add", "--") + $stagePaths) | Out-Null

    $privacy = Invoke-PrivacyGate @()
    if ($privacy.ExitCode -ne 0) {
        Fail ("privacy gate rejected the release commit: " + ($privacy.Lines -join " | "))
    }
    Ok "privacy gate passed for the release commit"

    $commitSubject = if ($releaseHeadline) { "[AI] chore(release): $displayVersion - $releaseHeadline" } else { "[AI] chore(release): $displayVersion" }
    Invoke-Git @("commit", "-m", $commitSubject) | Out-Null
    $releaseSha = Get-GitText @("rev-parse", "HEAD")
    Ok "release commit $($releaseSha.Substring(0, 12))"
} else {
    $releaseSha = $localHead
    Ok "resuming release commit $($releaseSha.Substring(0, 12))"
}

$treeVersion = Get-CargoVersionFromText (Get-GitText @("show", "${releaseSha}:$VersionFile"))
if ($treeVersion -ne $targetForkVersion) {
    Fail "release commit has $VersionFile version $treeVersion, expected $targetForkVersion"
}
$treeUpstream = ([string]((Invoke-Git @("show", "${releaseSha}:$UpstreamVersionFile")) -join "`n")).Trim()
if ($treeUpstream -ne $upstreamVersion) {
    Fail "release commit has $UpstreamVersionFile version $treeUpstream, expected $upstreamVersion"
}
$treeChangelog = [string]((Invoke-Git @("show", "${releaseSha}:$ChangelogPath")) -join "`n")
if ($null -eq (Get-ChangelogSection -Lines ($treeChangelog -split "`r?`n") -DisplayVersion $displayVersion)) {
    Fail "release commit does not contain a Changelog section for $displayVersion"
}
$releaseTree = Get-GitText @("rev-parse", "${releaseSha}^{tree}")

# 6. local gates
if (-not $SkipGateEnabled) {
    $just = Get-Command just -ErrorAction SilentlyContinue
    if (-not $just) { Fail "just is required for the release gate (or pass -SkipGate)" }
    Info "running just fix"
    & $just.Source fix
    if ($LASTEXITCODE -ne 0) { Fail "just fix failed; release commit remains local and nothing was pushed" }
    Ok "just fix passed"
} else {
    Warn "skipping just fix (-SkipGate)"
}
if (-not $SkipTestsEnabled) {
    Info "running cargo test -p krokiet"
    & cargo test -p krokiet
    if ($LASTEXITCODE -ne 0) { Fail "cargo test -p krokiet failed; release commit remains local and nothing was pushed" }
    Ok "cargo test -p krokiet passed"
} else {
    Warn "skipping cargo test (-SkipTests)"
}

$dirtyAfterGate = @(Get-GitOutputLines @("status", "--porcelain") | Where-Object { $_.Trim() })
if ($dirtyAfterGate.Count -gt 0) {
    Fail ("gate left working-tree changes: " + (($dirtyAfterGate | Select-Object -First 8) -join ", ") + "; amend the release commit and rerun")
}

$devRange = if ($privateDevTip) { "$privateDevTip..$releaseSha" } else { "4b825dc642cb6eb9a060e54bf8d69288fbee4904..$releaseSha" }
$devPrivacy = Invoke-PrivacyGate @("-Pushed", "-Range", $devRange)
if ($devPrivacy.ExitCode -ne 0) {
    Fail ("privacy gate rejected the development push: " + ($devPrivacy.Lines -join " | "))
}
Ok "privacy gate passed for the development push"

# 7. squashed commit on the public baseline
$squashMessage = $Message
if (-not $squashMessage) {
    $squashMessage = if ($Headline) { "[AI] Release $displayVersion - $Headline" } else { "[AI] Release $displayVersion - $releaseHeadline" }
}
$null = Assert-ReleaseMessage $squashMessage
$messageFile = New-TempFile "message"
Write-Utf8NoBom $messageFile $squashMessage
$squashSha = Get-GitText @("commit-tree", $releaseTree, "-p", $publicTip, "-F", $messageFile)
Invoke-Git @("branch", "-f", $BackupBranch, $squashSha) | Out-Null
Invoke-Git @("branch", "-f", $TriggerBranch, $squashSha) | Out-Null

$squashParent = Get-GitText @("rev-parse", "$TriggerBranch^")
$squashTree = Get-GitText @("rev-parse", "$TriggerBranch^{tree}")
if ($squashParent -ne $publicTip) { Fail "squash parent is $squashParent, expected $publicTip" }
if ($squashTree -ne $releaseTree) { Fail "squash tree is $squashTree, expected $releaseTree" }
& git -C $script:repoRoot diff --quiet $TriggerBranch $releaseSha -- .
if ($LASTEXITCODE -ne 0) { Fail "squash tree differs from the release tree" }
Ok "squash commit $($squashSha.Substring(0, 12)) (parent $($publicTip.Substring(0, 12)))"

$publicRangeGate = Invoke-PrivacyGate @("-Pushed", "-Range", "$publicTip..$squashSha")
if ($publicRangeGate.ExitCode -eq 0) {
    Ok "privacy gate passed for the public push"
} else {
    if ($publicRangeGate.ExitCode -ne 1) {
        Fail "privacy gate itself failed while checking the public push (exit $($publicRangeGate.ExitCode))"
    }
    $upstreamBase = ""
    $upstreamRef = "refs/remotes/$UpstreamRemote/master"
    $baseOutput = & git -C $script:repoRoot merge-base $upstreamRef $releaseSha 2>$null
    if ($LASTEXITCODE -eq 0) {
        $upstreamBase = ($baseOutput -join "").Trim()
    }
    $gateDecision = Resolve-PrivacyGateFailures -Lines $publicRangeGate.Lines -ReleaseCommit $releaseSha -UpstreamBase $upstreamBase
    if ($gateDecision.Blocking.Count -gt 0) {
        Fail ("privacy gate rejected the public push: " + ($gateDecision.Blocking -join " | "))
    }
    if ($gateDecision.Inherited.Count -eq 0) {
        Fail "privacy gate rejected the public push without a parseable path failure"
    }
    Warn ("privacy gate allowed {0} upstream-inherited path line(s): {1}" -f $gateDecision.Inherited.Count, ($gateDecision.Inherited -join ", "))
    Ok "privacy gate passed for the public push (upstream-inherited path lines only)"
}

if ($NoPush) {
    Warn "-NoPush: stopping before any remote update"
    Info "release commit: $releaseSha"
    Info "squash commit:  $squashSha"
    Cleanup-TempFiles
    exit 0
}

# 8. development branch push
Info "pushing $DevBranch to $PrivateRemote"
Push-Ref -Remote $PrivateRemote -Refspec "$DevBranch`:refs/heads/$DevBranch" -ExpectedBranch $DevBranch -ExpectedSha $releaseSha
$devRemote = Get-RemoteHead $PrivateRemote $DevBranch
if ($devRemote -ne $releaseSha) {
    Fail "$PrivateRemote/$DevBranch is $devRemote after the push, expected $releaseSha"
}
Ok "$PrivateRemote/$DevBranch = $releaseSha"

# 9. private squash backup
$backupExtra = @()
if ($backupTip) {
    $backupExtra += "--force-with-lease=refs/heads/$($BackupBranch):$backupTip"
}
Info "pushing $BackupBranch backup to $PrivateRemote"
Push-Ref -Remote $PrivateRemote -Refspec "$BackupBranch`:refs/heads/$BackupBranch" `
    -Extra $backupExtra -ExpectedBranch $BackupBranch -ExpectedSha $squashSha
$backupRemote = Get-RemoteHead $PrivateRemote $BackupBranch
if ($backupRemote -ne $squashSha) {
    Fail "$PrivateRemote/$BackupBranch is $backupRemote after the push, expected $squashSha"
}
Ok "$PrivateRemote/$BackupBranch = $squashSha"

# 10. public fast-forward and trigger push
Info "pushing $PublicBranch to $PublicRemote"
Push-Ref -Remote $PublicRemote -Refspec "$TriggerBranch`:refs/heads/$PublicBranch" -ExpectedBranch $PublicBranch -ExpectedSha $squashSha
$publicRemoteSha = Get-RemoteHead $PublicRemote $PublicBranch
if ($publicRemoteSha -ne $squashSha) {
    Fail "$PublicRemote/$PublicBranch is $publicRemoteSha after the push, expected $squashSha"
}
Ok "$PublicRemote/$PublicBranch = $squashSha"

Info "pushing $TriggerBranch to $PublicRemote (triggers the release workflow)"
try {
    Push-Ref -Remote $PublicRemote -Refspec "$TriggerBranch`:refs/heads/$TriggerBranch" -ExpectedBranch $TriggerBranch -ExpectedSha $squashSha
} catch {
    Warn "the trigger push failed; $PublicRemote/$PublicBranch already contains the release tree"
    Warn "retry with: git push $PublicRemote $($TriggerBranch):refs/heads/$TriggerBranch"
    throw
}
$triggerRemote = Get-RemoteHead $PublicRemote $TriggerBranch
if ($triggerRemote -ne $squashSha) {
    Fail "$PublicRemote/$TriggerBranch is $triggerRemote after the push, expected $squashSha"
}
Ok "$PublicRemote/$TriggerBranch = $squashSha"

# 11. optional CI watch and release verification
$releaseUrl = if ($publicSlug) { "https://github.com/$publicSlug/releases/tag/$tagName" } else { "" }
$watchResult = "not-run"

function Write-ReleaseReport {
    $path = $ReportPath
    if (-not $path) { $path = Join-Path $script:repoRoot ".ai_tmp/release-$displayVersion.json" }
    if (-not [System.IO.Path]::IsPathRooted($path)) { $path = Join-Path $script:repoRoot $path }
    $directory = Split-Path -Parent $path
    if ($directory -and -not (Test-Path -LiteralPath $directory)) {
        New-Item -ItemType Directory -Force -Path $directory | Out-Null
    }
    $report = [ordered]@{
        version        = $targetForkVersion
        displayVersion = $displayVersion
        tag            = $tagName
        devBranch      = $DevBranch
        releaseCommit  = $releaseSha
        squashCommit   = $squashSha
        privateRemote  = $PrivateRemote
        publicRemote   = $PublicRemote
        publicBranch   = $PublicBranch
        triggerBranch  = $TriggerBranch
        backupBranch   = $BackupBranch
        publicTip      = $publicRemoteSha
        releaseUrl     = $releaseUrl
        watch          = $watchResult
        timestamp      = (Get-Date).ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ssZ")
    }
    Write-Utf8NoBom $path (($report | ConvertTo-Json -Depth 4) + "`n")
    Ok "report: $path"
}

function Get-Json {
    param([string]$Exe, [string[]]$Arguments)
    $raw = (Invoke-Native $Exe $Arguments) -join "`n"
    if ([string]::IsNullOrWhiteSpace($raw)) { return $null }
    return $raw | ConvertFrom-Json
}

function Wait-ReleaseRunId {
    param([string]$RepoSlug, [string]$Sha, [int]$Attempts = 60)
    for ($i = 1; $i -le $Attempts; $i++) {
        $runs = @(Get-Json "gh" @(
                "run", "list", "-R", $RepoSlug, "--workflow", "release-windows.yml", "--limit", "30",
                "--json", "databaseId,headSha,status,conclusion"
            ))
        $match = $runs | Where-Object { $_.headSha -eq $Sha } | Select-Object -First 1
        if ($match) { return [string]$match.databaseId }
        Start-Sleep -Seconds 10
    }
    throw "no release-windows.yml run found for $($Sha.Substring(0, 12))"
}

function Get-ReleaseView {
    param([string]$RepoSlug, [string]$Tag)
    for ($i = 1; $i -le 30; $i++) {
        try {
            return Get-Json "gh" @("release", "view", $Tag, "-R", $RepoSlug, "--json", "isDraft,isPrerelease,assets,url")
        } catch {
            Start-Sleep -Seconds 10
        }
    }
    throw "release $Tag did not appear"
}

function Assert-ReleaseAssets {
    param($Release, [string]$Display)
    if ($Release.isDraft -or $Release.isPrerelease) { throw "release is a draft or a prerelease" }
    $expected = @(
        "czkawka-imgplus-windows-$Display-portable.zip",
        "czkawka-imgplus-windows-$Display-portable.7z",
        "SHA256SUMS.txt"
    )
    $names = @($Release.assets | ForEach-Object { $_.name })
    foreach ($name in $expected) {
        if ($names -notcontains $name) { throw "missing release asset: $name" }
    }
}

if ($WatchEnabled) {
    try {
        Invoke-Native "gh" @("auth", "status") | Out-Null
        $runId = Wait-ReleaseRunId -RepoSlug $publicSlug -Sha $squashSha
        Info "watching run $runId"
        Invoke-Native "gh" @("run", "watch", $runId, "-R", $publicSlug, "--exit-status", "--interval", "20") | Out-Null
        $tagRemote = Get-RemoteTag $PublicRemote $tagName
        if ($tagRemote -ne $squashSha) { throw "tag $tagName is $tagRemote, expected $squashSha" }
        $release = Get-ReleaseView -RepoSlug $publicSlug -Tag $tagName
        Assert-ReleaseAssets -Release $release -Display $displayVersion
        $latestTag = ((Invoke-Native "gh" @("api", "repos/$publicSlug/releases/latest", "--jq", ".tag_name")) -join "").Trim()
        if ($latestTag -ne $tagName) { throw "latest release is '$latestTag', expected '$tagName'" }
        $watchResult = "passed"
        Ok "release verified: $releaseUrl"
    } catch {
        $watchResult = "failed"
        Write-ReleaseReport
        Warn "publish was pushed, but CI or verification failed: $($_.Exception.Message)"
        Warn "inspect: gh run list -R $publicSlug --limit 5"
        Warn "retry (if the tag does not exist yet): gh workflow run release-windows.yml --ref $TriggerBranch -R $publicSlug"
        Cleanup-TempFiles
        exit 1
    }
}

Write-ReleaseReport
Cleanup-TempFiles
Ok "release $displayVersion pushed"
