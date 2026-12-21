# Sync this private fork with qarmin/czkawka.
#
# The safe default is a read-only report: fetch `upstream`, fast-forward the
# local `master` mirror, and print what the development branch is missing. The
# merge and the ref mirror are explicit switches, so a routine fetch can never
# rewrite a branch.
#
#   -Merge    merge upstream/master into the current development branch after
#             tagging the pre-merge commit
#   -Mirror   push upstream branches and tags to the target remote under the
#             `upstream/` namespace; no force, no delete
#   -DryRun   print what would happen without merging or pushing
#
# The script never pushes to `upstream`. Its push URL must be disabled; the
# check below refuses to continue otherwise.

param(
    [switch]$Merge,
    [switch]$Mirror,
    [switch]$DryRun,
    [string]$Remote = "upstream",
    [string]$DevBranch = "czkawka-dev",
    [string]$Target = "origin"
)

$ErrorActionPreference = "Stop"

try {
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
} catch {
    # No console attached; git output is decoded with the default.
}

$root = Split-Path -Parent $PSScriptRoot
$root = [System.IO.Path]::GetFullPath($root)

function Invoke-Git {
    param([string[]]$Arguments, [switch]$AllowFailure)
    $output = & git -C $root @Arguments 2>&1
    $code = $LASTEXITCODE
    if ($code -ne 0 -and -not $AllowFailure) {
        throw "git $($Arguments -join ' ') failed with exit code ${code}:`n$output"
    }
    $lines = @()
    if ($output) {
        $lines = @($output)
    }
    return @{ Code = $code; Output = $lines }
}

function Show-Plan {
    param([string]$Text)
    if ($DryRun) {
        Write-Host "would: $Text"
    } else {
        Write-Host $Text
    }
}

$fetch = Invoke-Git -Arguments @("remote", "get-url", $Remote) -AllowFailure
if ($fetch.Code -ne 0) {
    Write-Host "FAIL: remote '$Remote' is not configured"
    exit 2
}
$push = Invoke-Git -Arguments @("remote", "get-url", "--push", $Remote) -AllowFailure
$pushUrl = ($push.Output -join " ").Trim()
if ($push.Code -eq 0 -and $pushUrl -notmatch '^(no_push|DISABLE)$') {
    Write-Host "FAIL: remote '$Remote' has an enabled push URL; disable it before syncing"
    exit 2
}

Write-Host "fetch: $Remote"
$fetched = Invoke-Git -Arguments @("fetch", $Remote, "--prune", "--tags") -AllowFailure
if ($fetched.Code -ne 0) {
    Write-Host ($fetched.Output -join "`n")
    Write-Host "FAIL: fetch failed"
    exit 1
}

$upstreamRef = "$Remote/master"
$upstreamSha = Invoke-Git -Arguments @("rev-parse", "--verify", $upstreamRef) -AllowFailure
if ($upstreamSha.Code -ne 0) {
    Write-Host "FAIL: '$upstreamRef' does not exist"
    exit 2
}
$upstreamSha = ($upstreamSha.Output | Select-Object -First 1).Trim()

$current = (Invoke-Git -Arguments @("symbolic-ref", "--short", "HEAD") -AllowFailure).Output
$currentBranch = if ($current) { ($current | Select-Object -First 1).Trim() } else { "" }

$masterSha = Invoke-Git -Arguments @("rev-parse", "--verify", "master") -AllowFailure
if ($masterSha.Code -eq 0) {
    $masterSha = ($masterSha.Output | Select-Object -First 1).Trim()
    $ancestor = Invoke-Git -Arguments @("merge-base", "--is-ancestor", "master", $upstreamRef) -AllowFailure
    if ($ancestor.Code -eq 0 -and $masterSha -ne $upstreamSha) {
        if ($currentBranch -eq "master") {
            Show-Plan "fast-forward master to $upstreamSha"
            if (-not $DryRun) {
                $mergeMaster = Invoke-Git -Arguments @("merge", "--ff-only", $upstreamRef) -AllowFailure
                if ($mergeMaster.Code -ne 0) {
                    Write-Host "FAIL: master could not be fast-forwarded; resolve it before syncing the dev branch"
                    exit 1
                }
            }
        } else {
            Show-Plan "update master to $upstreamSha"
            if (-not $DryRun) {
                $null = Invoke-Git -Arguments @("update-ref", "refs/heads/master", $upstreamSha)
            }
        }
    } elseif ($ancestor.Code -ne 0) {
        Write-Host "warning: local master diverged from $upstreamRef; left untouched"
    }
}

$behind = Invoke-Git -Arguments @("rev-list", "--count", "$DevBranch..$upstreamRef") -AllowFailure
$ahead = Invoke-Git -Arguments @("rev-list", "--count", "$upstreamRef..$DevBranch") -AllowFailure
Write-Host ("branch: {0} | upstream not merged: {1} | private commits: {2}" -f
    $DevBranch,
    $(if ($behind.Code -eq 0) { ($behind.Output | Select-Object -First 1).Trim() } else { "?" }),
    $(if ($ahead.Code -eq 0) { ($ahead.Output | Select-Object -First 1).Trim() } else { "?" }))

$privateLog = Invoke-Git -Arguments @("log", "--oneline", "--no-decorate", "$upstreamRef..$DevBranch") -AllowFailure
if ($privateLog.Code -eq 0 -and $privateLog.Output.Count -gt 0) {
    Write-Host "private commits:"
    $privateLog.Output | ForEach-Object { Write-Host "  $_" }
}
$upstreamLog = Invoke-Git -Arguments @("log", "--oneline", "--no-decorate", "$DevBranch..$upstreamRef") -AllowFailure
if ($upstreamLog.Code -eq 0 -and $upstreamLog.Output.Count -gt 0) {
    Write-Host "upstream commits not merged:"
    $upstreamLog.Output | Select-Object -First 20 | ForEach-Object { Write-Host "  $_" }
    if ($upstreamLog.Output.Count -gt 20) {
        Write-Host "  ... ($($upstreamLog.Output.Count - 20) more)"
    }
}

if ($Merge) {
    if ($currentBranch -ne $DevBranch) {
        Write-Host "FAIL: -Merge must run on '$DevBranch', current branch is '$currentBranch'"
        exit 2
    }
    if (-not $DryRun) {
        $dirty = Invoke-Git -Arguments @("status", "--porcelain")
        if ($dirty.Output.Count -gt 0) {
            Write-Host "FAIL: the working tree is not clean; commit or stash before merging"
            exit 1
        }
    }
    $alreadyMerged = Invoke-Git -Arguments @("merge-base", "--is-ancestor", $upstreamRef, "HEAD") -AllowFailure
    if ($alreadyMerged.Code -eq 0) {
        Write-Host "merge: already up to date"
    } else {
        $tag = "pre-upstream-merge-" + (Get-Date -Format "yyyyMMdd-HHmmss")
        Show-Plan "merge $upstreamRef into $DevBranch"
        Show-Plan "tag $tag at HEAD"
        if (-not $DryRun) {
            $null = Invoke-Git -Arguments @("tag", $tag)
            Write-Host "merging $upstreamRef into $DevBranch"
            $merged = Invoke-Git -Arguments @("merge", "--no-edit", $upstreamRef) -AllowFailure
            if ($merged.Code -ne 0) {
                Write-Host ($merged.Output -join "`n")
                Write-Host "FAIL: merge has conflicts. Resolve them, then commit; the pre-merge tag is $tag."
                Write-Host "      To back out: git merge --abort"
                exit 1
            }
            Write-Host "merge: ok"
        }
    }
}

if ($Mirror) {
    $targetCheck = Invoke-Git -Arguments @("remote", "get-url", $Target) -AllowFailure
    if ($targetCheck.Code -ne 0) {
        Write-Host "FAIL: target remote '$Target' is not configured"
        exit 2
    }
    Write-Host "mirror: upstream branches and tags -> $Target/upstream/*"
    $branchRefs = Invoke-Git -Arguments @("for-each-ref", "--format=%(refname:short)", "refs/remotes/$Remote")
    if ($branchRefs.Code -ne 0) {
        Write-Host "FAIL: could not list remote branches"
        exit 1
    }
    foreach ($ref in $branchRefs.Output) {
        if (-not $ref -or $ref -match '/HEAD$' -or $ref -notmatch "^$([regex]::Escape($Remote))/") { continue }
        $name = $ref.Substring($Remote.Length + 1)
        $source = "refs/remotes/$Remote/$name"
        $destination = "refs/heads/upstream/$name"
        Show-Plan "push $source -> $destination"
        if (-not $DryRun) {
            $pushed = Invoke-Git -Arguments @("push", $Target, "${source}:${destination}") -AllowFailure
            if ($pushed.Code -ne 0) {
                Write-Host ($pushed.Output -join "`n")
                Write-Host "FAIL: mirror of branch '$name' was rejected; nothing was forced"
                exit 1
            }
        }
    }
    $remoteTags = Invoke-Git -Arguments @("ls-remote", "--tags", $Remote)
    foreach ($line in $remoteTags.Output) {
        if ($line -notmatch '^([0-9a-f]{40})\s+refs/tags/(.+)$') { continue }
        $tag = $Matches[2]
        if ($tag.EndsWith("^{}")) { continue }
        $source = "refs/tags/$tag"
        $destination = "refs/tags/upstream/$tag"
        Show-Plan "push $source -> $destination"
        if (-not $DryRun) {
            $pushed = Invoke-Git -Arguments @("push", $Target, "${source}:${destination}") -AllowFailure
            if ($pushed.Code -ne 0) {
                Write-Host ($pushed.Output -join "`n")
                Write-Host "FAIL: mirror of tag '$tag' was rejected; nothing was forced"
                exit 1
            }
        }
    }
}

if ($DryRun) {
    Write-Host "dry run: nothing was merged or pushed"
}
