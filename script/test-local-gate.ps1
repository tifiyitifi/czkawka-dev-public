# Exercises the local privacy gate against a throwaway repository.
#
# The deny list is gitignored, so the only place the check can run is a hook on
# this machine. This proves the installer writes the list without a byte-order
# mark, adds the account only once, and that the hooks reject it.
#
#   pwsh -NoProfile -File script/test-local-gate.ps1
#   powershell -NoProfile -ExecutionPolicy Bypass -File script/test-local-gate.ps1
#   just verify_local_gate

param(
    [switch]$Keep
)

$ErrorActionPreference = "Stop"
$source = $PSScriptRoot
$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("czkawka-local-gate-" + [Guid]::NewGuid().ToString("N"))
$shell = (Get-Process -Id $PID).Path
if (-not $env:USERNAME -or $env:USERNAME.Length -lt 3) {
    throw "the installer adds the account only when USERNAME has at least three characters"
}

function Assert-True {
    param([bool]$Condition, [string]$Message)

    if (-not $Condition) {
        throw "FAIL: $Message"
    }
}

function Invoke-Script {
    param([string]$Path, [string[]]$Arguments = @())

    & $shell -NoProfile -ExecutionPolicy Bypass -File $Path @Arguments | Out-Null
    return $LASTEXITCODE
}

function Read-AccountCount {
    param([string]$Path)

    return @(Get-Content -LiteralPath $Path -Encoding UTF8 | Where-Object { $_.Trim() -eq $env:USERNAME }).Count
}

function Assert-NoBom {
    param([string]$Path)

    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $hasBom = $bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF
    Assert-True (-not $hasBom) "the deny list starts with a UTF-8 byte-order mark"
}

try {
    New-Item -ItemType Directory -Path (Join-Path $tempRoot "script") -Force | Out-Null
    New-Item -ItemType Directory -Path (Join-Path $tempRoot ".ai_tmp/local_text") -Force | Out-Null
    foreach ($name in @("install-git-hooks.ps1", "check-local-paths.ps1", "local-gate-deny-list.example.txt")) {
        Copy-Item -LiteralPath (Join-Path $source $name) -Destination (Join-Path $tempRoot "script/$name")
    }

    git -C $tempRoot init -q
    git -C $tempRoot config user.email "local-gate@example.invalid"
    git -C $tempRoot config user.name "Local Gate"
    git -C $tempRoot config commit.gpgsign false
    Set-Content -LiteralPath (Join-Path $tempRoot "clean.txt") -Value "clean" -Encoding ASCII
    git -C $tempRoot add clean.txt
    git -C $tempRoot commit -q -m "clean"
    Assert-True ($LASTEXITCODE -eq 0) "the throwaway repository could not make its first commit"

    $installer = Join-Path $tempRoot "script/install-git-hooks.ps1"
    $checker = Join-Path $tempRoot "script/check-local-paths.ps1"
    $deny = Join-Path $tempRoot ".ai_tmp/local_text/deny-list.txt"

    Assert-True ((Invoke-Script $installer) -eq 0) "the installer failed"
    Assert-True (Test-Path -LiteralPath $deny) "the installer did not create the deny list"
    Assert-NoBom $deny
    Assert-True ((Read-AccountCount $deny) -eq 1) "the first install did not add the account exactly once"

    Assert-True ((Invoke-Script $installer) -eq 0) "the second install failed"
    Assert-NoBom $deny
    Assert-True ((Read-AccountCount $deny) -eq 1) "the second install added the account again"

    $messagePath = git -C $tempRoot rev-parse --git-path COMMIT_EDITMSG
    if (-not [System.IO.Path]::IsPathRooted($messagePath)) {
        $messagePath = Join-Path $tempRoot $messagePath
    }
    Set-Content -LiteralPath $messagePath -Value ("subject " + $env:USERNAME) -Encoding UTF8
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Message")) -eq 1) "the message check accepted the account"

    Set-Content -LiteralPath $messagePath -Value "clean subject" -Encoding UTF8
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Message")) -eq 0) "the message check rejected a clean message"

    Set-Content -LiteralPath (Join-Path $tempRoot "leak.txt") -Value ("value " + $env:USERNAME) -Encoding UTF8
    git -C $tempRoot add leak.txt
    $previousPreference = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    & git -C $tempRoot commit -q -m "add leak" 2>&1 | Out-Null
    $commitCode = $LASTEXITCODE
    $ErrorActionPreference = $previousPreference
    Assert-True ($commitCode -ne 0) "pre-commit accepted a staged account name"
    git -C $tempRoot reset -q
    Remove-Item -LiteralPath (Join-Path $tempRoot "leak.txt") -Force

    Set-Content -LiteralPath (Join-Path $tempRoot "clean2.txt") -Value "clean" -Encoding ASCII
    git -C $tempRoot add clean2.txt
    Assert-True ((Invoke-Script $checker) -eq 0) "the staged check rejected a clean change"

    # A leak that a later commit removes is still in the pushed history.
    $beforeLeak = (git -C $tempRoot rev-parse HEAD).Trim()
    $leakPath = [char]67 + ':' + [char]92 + 'workx' + [char]92 + 'private' + [char]92 + 'a.png'
    Set-Content -LiteralPath (Join-Path $tempRoot "history-leak.txt") -Value $leakPath -Encoding UTF8
    git -C $tempRoot add history-leak.txt
    git -C $tempRoot commit -q --no-verify -m "add history leak"
    git -C $tempRoot rm -q history-leak.txt
    git -C $tempRoot commit -q --no-verify -m "drop history leak"
    $afterLeak = (git -C $tempRoot rev-parse HEAD).Trim()
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Pushed", "-Range", "$beforeLeak..$afterLeak")) -eq 1) "the push check missed a leak removed by a later commit"

    # A message written with --no-verify is checked again before the push.
    Set-Content -LiteralPath (Join-Path $tempRoot "clean3.txt") -Value "clean" -Encoding ASCII
    git -C $tempRoot add clean3.txt
    $leakyMessage = "see " + [char]67 + ":" + [char]92 + "workx" + [char]92 + "private"
    git -C $tempRoot commit -q --no-verify -m $leakyMessage
    $messageLeak = (git -C $tempRoot rev-parse HEAD).Trim()
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Pushed", "-Range", "$afterLeak..$messageLeak")) -eq 1) "the push check accepted a --no-verify message"

    Set-Content -LiteralPath (Join-Path $tempRoot "clean4.txt") -Value "clean" -Encoding ASCII
    git -C $tempRoot add clean4.txt
    git -C $tempRoot commit -q --no-verify -m "clean push"
    $cleanPush = (git -C $tempRoot rev-parse HEAD).Trim()
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Pushed", "-Range", "$messageLeak..$cleanPush")) -eq 0) "the push check rejected a clean range"

    # An annotated tag carries its own message, which no commit hook sees.
    git -C $tempRoot tag -a leaked-tag -m $leakyMessage
    $tagObject = (git -C $tempRoot rev-parse leaked-tag).Trim()
    Assert-True ($tagObject -ne $cleanPush) "the annotated tag did not create a tag object"
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Tag", $tagObject)) -eq 1) "the tag check accepted a leaking tag message"

    git -C $tempRoot tag clean-tag
    $lightTag = (git -C $tempRoot rev-parse clean-tag).Trim()
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Tag", $lightTag)) -eq 0) "the tag check rejected a lightweight tag"

    # Hooks are shared by worktrees, the deny list is not: a linked worktree must
    # find the main one's copy.
    $linked = Join-Path $tempRoot "linked"
    git -C $tempRoot worktree add -q --detach $linked
    Set-Content -LiteralPath (Join-Path $linked "clean5.txt") -Value "clean" -Encoding ASCII
    git -C $linked add clean5.txt
    Assert-True ((Invoke-Script $checker @("-Root", $linked)) -eq 0) "a linked worktree could not find the deny list"

    # A missing deny list stops a commit but keeps the audit usable.
    $denyBackup = "$deny.bak"
    Move-Item -LiteralPath $deny -Destination $denyBackup
    try {
        Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Message")) -eq 1) "the message check passed without a deny list"
        Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-All")) -eq 0) "the audit mode stopped without a deny list"
    } finally {
        Move-Item -LiteralPath $denyBackup -Destination $deny
    }
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-Message")) -eq 0) "the message check failed after the deny list was restored"

    # The audit reads deny terms in every text file, not only the listed types.
    $rustLeak = Join-Path $tempRoot "gate-leak.rs"
    Set-Content -LiteralPath $rustLeak -Value ("// " + $env:USERNAME) -Encoding UTF8
    git -C $tempRoot add gate-leak.rs
    Assert-True ((Invoke-Script $checker @("-Root", $tempRoot, "-All")) -eq 1) "the audit skipped a deny term in a .rs file"
    git -C $tempRoot reset -q
    Remove-Item -LiteralPath $rustLeak -Force

    Write-Host ("OK: local gate self-test passed under PowerShell {0}" -f $PSVersionTable.PSVersion)
} finally {
    if ($Keep) {
        Write-Host "kept: $tempRoot"
    } elseif (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
