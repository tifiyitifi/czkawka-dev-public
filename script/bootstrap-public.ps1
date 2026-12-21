# One-time bootstrap of the empty public repository.
#
# The public repository starts with one branch, `img-plus`, pointing at the current
# upstream master commit. Upstream branches and tags are then mirrored under the
# `upstream/` namespace. No private branch, private tag, README or release trigger is
# created. The script refuses to run against a non-empty remote.
#
#   pwsh -NoProfile -File script/bootstrap-public.ps1 -SelfTest
#   pwsh -NoProfile -File script/bootstrap-public.ps1 -DryRun
#   pwsh -NoProfile -File script/bootstrap-public.ps1

param(
    [string]$Remote = "public",
    [string]$BaseBranch = "img-plus",
    [string]$UpstreamRemote = "upstream",
    [switch]$DryRun,
    [switch]$SelfTest
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

try {
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
} catch {
    # No console attached.
}

$root = [System.IO.Path]::GetFullPath((Split-Path -Parent $PSScriptRoot))

function Fail([string]$Message) {
    Write-Host "[fail] $Message"
    exit 1
}

function Invoke-Git {
    param([string[]]$Arguments, [switch]$AllowFailure)
    $output = & git -C $root @Arguments 2>&1
    $code = $LASTEXITCODE
    if ($code -ne 0 -and -not $AllowFailure) {
        throw "git $($Arguments -join ' ') failed with exit code ${code}:`n$($output -join "`n")"
    }
    return [pscustomobject]@{
        Code   = $code
        Output = @($output | ForEach-Object { [string]$_ })
    }
}

function Get-GitText {
    param([string[]]$Arguments, [switch]$AllowFailure)
    $result = Invoke-Git -Arguments $Arguments -AllowFailure:$AllowFailure
    if ($result.Code -ne 0) {
        return ""
    }
    return (($result.Output -join "`n").Trim())
}

function Get-RepoSlug {
    param([string]$Url)
    if ($Url -match 'github\.com[:/](?<owner>[^/]+)/(?<repo>[^/]+?)(?:\.git)?$') {
        return "$($Matches['owner'])/$($Matches['repo'])"
    }
    return ""
}

function Test-PushDisabled {
    param([string]$Url)
    return ($Url -match '^(no_push|DISABLE)$')
}

function Get-MirrorBranchRef {
    param([string]$Name)
    return "refs/heads/upstream/$Name"
}

function Get-MirrorTagRef {
    param([string]$Name)
    return "refs/tags/upstream/$Name"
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

    Check "repo slug from https url" {
        if ((Get-RepoSlug "https://github.com/acme/app.git") -ne "acme/app") { throw "https" }
        if ((Get-RepoSlug "https://github.com/acme/app") -ne "acme/app") { throw "https without .git" }
    }
    Check "repo slug from ssh url" {
        if ((Get-RepoSlug "git@github.com:acme/app.git") -ne "acme/app") { throw "ssh" }
        if ((Get-RepoSlug "https://example.test/acme/app.git") -ne "") { throw "non-github accepted" }
    }
    Check "push disabled marker" {
        if (-not (Test-PushDisabled "no_push")) { throw "no_push" }
        if (-not (Test-PushDisabled "DISABLE")) { throw "DISABLE" }
        if (Test-PushDisabled "https://github.com/acme/app.git") { throw "enabled push accepted" }
    }
    Check "mirror namespace" {
        if ((Get-MirrorBranchRef "master") -ne "refs/heads/upstream/master") { throw "branch" }
        if ((Get-MirrorTagRef "12.0.2") -ne "refs/tags/upstream/12.0.2") { throw "tag" }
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

# Preflight: remotes, empty target and upstream baseline.
$remoteUrl = Get-GitText @("remote", "get-url", $Remote) -AllowFailure
if (-not $remoteUrl) {
    Fail "remote '$Remote' is not configured"
}
if ($remoteUrl -match '^[a-zA-Z][a-zA-Z0-9+.-]*://[^/@]*:[^/@]*@') {
    Fail "remote '$Remote' embeds credentials; use a credential helper"
}
$slug = Get-RepoSlug $remoteUrl
if (-not $slug) {
    Fail "remote '$Remote' is not a github.com repository, so its default branch cannot be checked"
}

$upstreamUrl = Get-GitText @("remote", "get-url", $UpstreamRemote) -AllowFailure
if (-not $upstreamUrl) {
    Fail "remote '$UpstreamRemote' is not configured"
}
$upstreamPush = Get-GitText @("remote", "get-url", "--push", $UpstreamRemote) -AllowFailure
if (-not (Test-PushDisabled $upstreamPush)) {
    Fail "remote '$UpstreamRemote' has an enabled push URL; disable it before bootstrapping"
}

$existing = Invoke-Git -Arguments @("ls-remote", $Remote)
if ($existing.Code -ne 0) {
    Fail "cannot list refs on remote '$Remote'"
}
if ($existing.Output.Count -gt 0) {
    Fail "remote '$Remote' is not empty; bootstrap is a one-time operation for a new repository"
}

if (-not $DryRun) {
    $gateScript = Join-Path $root "script/check-local-paths.ps1"
    & pwsh -NoProfile -ExecutionPolicy Bypass -File $gateScript -All
    if ($LASTEXITCODE -ne 0) {
        Fail "privacy gate rejected the working tree"
    }
}

Write-Host "[bootstrap] fetch $UpstreamRemote"
$fetched = Invoke-Git -Arguments @("fetch", $UpstreamRemote, "--prune", "--tags") -AllowFailure
if ($fetched.Code -ne 0) {
    Fail "git fetch $UpstreamRemote failed:`n$($fetched.Output -join "`n")"
}

$upstreamMaster = Get-GitText @("rev-parse", "--verify", "refs/remotes/$UpstreamRemote/master") -AllowFailure
if (-not $upstreamMaster) {
    Fail "refs/remotes/$UpstreamRemote/master does not exist"
}

$branchList = Invoke-Git -Arguments @("for-each-ref", "--format=%(refname:short)", "refs/remotes/$UpstreamRemote")
$branches = @($branchList.Output | Where-Object {
        $_ -and $_ -notmatch '/HEAD$' -and $_ -match "^$([regex]::Escape($UpstreamRemote))/"
    })
$tagList = Invoke-Git -Arguments @("ls-remote", "--tags", $UpstreamRemote)
$tags = New-Object System.Collections.Generic.List[string]
foreach ($line in $tagList.Output) {
    if ($line -match '^[0-9a-f]{40}\s+refs/tags/(.+)$') {
        $tag = $Matches[1]
        if (-not $tag.EndsWith("^{}")) {
            $tags.Add($tag)
        }
    }
}

if ($DryRun) {
    Write-Host "would: push refs/remotes/$UpstreamRemote/master -> $Remote/refs/heads/$BaseBranch"
    Write-Host "would: ensure the default branch of $slug is $BaseBranch"
    foreach ($ref in $branches) {
        $name = $ref.Substring($UpstreamRemote.Length + 1)
        Write-Host "would: push refs/remotes/$UpstreamRemote/$name -> $Remote/$(Get-MirrorBranchRef $name)"
    }
    foreach ($tag in $tags) {
        Write-Host "would: push refs/tags/$tag -> $Remote/$(Get-MirrorTagRef $tag)"
    }
    Write-Host "[bootstrap] dry run complete; nothing was pushed"
    exit 0
}

# The first branch becomes the GitHub default branch, avoiding master/main workflows.
Write-Host "[bootstrap] push $BaseBranch to $Remote"
$basePush = Invoke-Git -Arguments @("push", $Remote, "refs/remotes/$UpstreamRemote/master:refs/heads/$BaseBranch") -AllowFailure
if ($basePush.Code -ne 0) {
    Fail "push of $BaseBranch failed:`n$($basePush.Output -join "`n")"
}

$defaultBranch = ""
$gh = Get-Command gh -ErrorAction SilentlyContinue
if (-not $gh) {
    Fail "gh CLI is required to verify the default branch of $slug"
}
$view = & $gh.Source repo view $slug --json defaultBranchRef --jq '.defaultBranchRef.name' 2>$null
if ($LASTEXITCODE -eq 0) {
    $defaultBranch = ($view -join "").Trim()
}
if ($defaultBranch -ne $BaseBranch) {
    Write-Host "[bootstrap] set default branch to $BaseBranch"
    & $gh.Source repo edit $slug --default-branch $BaseBranch
    if ($LASTEXITCODE -ne 0) {
        Fail "could not set the default branch of $slug to $BaseBranch"
    }
}

# Mirror upstream branches and tags under the upstream/ namespace; no force or delete.
foreach ($ref in $branches) {
    $name = $ref.Substring($UpstreamRemote.Length + 1)
    $source = "refs/remotes/$UpstreamRemote/$name"
    $destination = Get-MirrorBranchRef $name
    Write-Host "[bootstrap] mirror branch $name"
    $pushed = Invoke-Git -Arguments @("push", $Remote, "${source}:${destination}") -AllowFailure
    if ($pushed.Code -ne 0) {
        Fail "mirror of branch '$name' was rejected; nothing was forced:`n$($pushed.Output -join "`n")"
    }
}
foreach ($tag in $tags) {
    $source = "refs/tags/$tag"
    $destination = Get-MirrorTagRef $tag
    Write-Host "[bootstrap] mirror tag $tag"
    $pushed = Invoke-Git -Arguments @("push", $Remote, "${source}:${destination}") -AllowFailure
    if ($pushed.Code -ne 0) {
        Fail "mirror of tag '$tag' was rejected; nothing was forced:`n$($pushed.Output -join "`n")"
    }
}

# Verify the remote refs against the upstream baseline.
$remoteRefs = Invoke-Git -Arguments @("ls-remote", $Remote)
$refMap = @{}
foreach ($line in $remoteRefs.Output) {
    if ($line -match '^([0-9a-f]{40})\s+(.+)$') {
        $refMap[$Matches[2]] = $Matches[1]
    }
}
if ($refMap["refs/heads/$BaseBranch"] -ne $upstreamMaster) {
    Fail "$Remote/$BaseBranch does not match $UpstreamRemote/master after bootstrap"
}
foreach ($ref in $branches) {
    $name = $ref.Substring($UpstreamRemote.Length + 1)
    $expected = Get-GitText @("rev-parse", $ref)
    if ($refMap[(Get-MirrorBranchRef $name)] -ne $expected) {
        Fail "mirrored branch upstream/$name does not match its upstream commit"
    }
}
foreach ($tag in $tags) {
    $expected = Get-GitText @("rev-parse", "refs/tags/$tag")
    if ($refMap[(Get-MirrorTagRef $tag)] -ne $expected) {
        Fail "mirrored tag upstream/$tag does not match its upstream tag"
    }
}

$finalDefault = (& $gh.Source repo view $slug --json defaultBranchRef --jq '.defaultBranchRef.name' 2>$null) -join ""
if ($finalDefault.Trim() -ne $BaseBranch) {
    Fail "default branch of $slug is '$($finalDefault.Trim())', expected $BaseBranch"
}

Write-Host "[bootstrap] complete: $slug default branch $BaseBranch at $upstreamMaster"
