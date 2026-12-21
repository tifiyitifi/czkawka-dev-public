# Checks that local, private material is not about to be committed.
#
# The repository is shared and may be published; the machine it is built on is
# not. Three shapes must never reach a tracked file or a commit message:
#
#   1. a local path        a drive letter with a separator, a UNC share, a home
#                          directory or a leading `~/`
#   2. local data          anything under `.ai_tmp/`
#   3. a private term      a real person, project name or machine-specific term
#                          name; the list is `.ai_tmp/local_text/deny-list.txt`
#
# Modes:
#
#   (default)   check what is staged, file names included. If nothing is
#               staged, check the working diff of tracked files. A staged binary
#               file is named in a warning: its bytes are never read, only its
#               name is checked.
#   -All        audit every tracked file: names everywhere, paths in the text
#               types below, deny terms in every text file. A drive letter that
#               is already committed is a warning, not a failure, so the mode
#               stays usable as an audit.
#   -Pushed     check the commits that are about to leave the machine. The
#               pre-push hook passes the exact `<remote sha>..<local sha>`
#               range git reported, so only what this push publishes is read;
#               without a range the branch upstream (or the last commit) is
#               used. Unlike -All, a path here is a failure: it belongs to
#               this push. A local path line that also exists unchanged in the
#               same file at an upstream/master commit is reported as an
#               inherited warning instead, so a fork based on an older upstream
#               commit can be published over a newer mirror without hiding new
#               or private paths.
#   -Message    check the message git just wrote. It is found with
#               `git rev-parse --git-path COMMIT_EDITMSG`, because a linked
#               worktree keeps it under the main repository's .git, not beside
#               the sources.
#
# A path inside `tests/` fails like any other: a tracked test is expected to use
# the stand-in roots listed below, and a real path there is still local
# material.
#
# The stand-in roots are a deliberate trade-off: the repository already uses
# `C:\work\...`, `C:\videos\...`, `C:\a\...` and a few others in its tests and
# docs, so those roots are accepted. A real name below one of them is not
# detectable here; the deny list and the manual rule in AGENTS.md cover it.
#
# The script is deliberately plain ASCII: Windows PowerShell 5.1 reads a .ps1
# without a byte-order mark in the system code page, so a pattern written with a
# literal non-ASCII character silently becomes a different pattern there, and the
# check then passes on everything. Samples are assembled at run time for the
# same reason, and the self-test below fails loudly if a pattern ever stops
# matching what it is supposed to.
#
# Exit code 1 means something it must not. Exit code 2 means the check itself is
# broken (a pattern or a filter no longer answers its sample).

param(
    [switch]$All,
    [switch]$Pushed,
    [switch]$Message,
    [string]$Range = "",
    [string]$Tag = "",
    [string]$Root = ""
)

$ErrorActionPreference = "Stop"

# Git writes paths and diff text as UTF-8; 5.1 reads native output with the
# console encoding, so name the encoding instead of hoping for the default.
try {
    [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false)
} catch {
    # No console attached; git output is then decoded with the default.
}

# -Root exists for the test suite, which runs the script against a throwaway
# repository. The hooks never pass it.
if (-not $Root) {
    $Root = Split-Path -Parent $PSScriptRoot
}
$root = [System.IO.Path]::GetFullPath($Root)

# Hooks are shared by every worktree but .ai_tmp is not: a linked worktree has
# no deny list of its own, so fall back to the main worktree's copy.
$mainRoot = $root
$commonDir = git -C $root rev-parse --git-common-dir 2>$null
if ($commonDir) {
    if (-not [System.IO.Path]::IsPathRooted($commonDir)) { $commonDir = Join-Path $root $commonDir }
    $mainRoot = Split-Path -Parent ([System.IO.Path]::GetFullPath($commonDir).TrimEnd([char[]]'\/'))
}
$denyList = @(
    (Join-Path $root ".ai_tmp/local_text/deny-list.txt")
    (Join-Path $mainRoot ".ai_tmp/local_text/deny-list.txt")
) | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1

# A drive letter followed by a separator, a UNC share, a home directory or a
# leading `~/`. A bare `C:` in prose is not matched.
#
# The roots in $publicRoot name a tool, a documented stand-in or an existing
# fixture root. Anything else after a drive letter is local.
$publicRoot = '(Program Files|Windows|work|inbox|batch|clips|videos|a|my\.clips|path)'
# The rest of the stand-in roots are a path spelled inside a test string, not a
# place on a disk: `C:/tmp/a.png`. The form is pinned to a forward slash, which
# is how a fixture is written, so the same words written with backslashes - the
# way a real scratch folder is spelled - are still local.
$fixtureRoot = '(tmp|temp|out|another)'
# Existing *.test.ts fixtures use a wider set of roots. They are accepted only
# inside a test file or a tracked fixture, so a new path in source, docs or a
# commit message still fails. `Users` is handled separately and is never a
# fixture root.
# The single-letter roots are the ones the tests actually use, listed explicitly so a path under an
# arbitrary letter is still treated as local.
$testRoot = '(\.{1,3}|\.czkawka_work|clips|config|current|elsewhere|empty|evil\.zip|finished_merged|global|install|sample|log|merged|missing|old|older|OLDER|other|out|recent|src|updates|work[0-9A-Za-z]*|r[0-9]+|a|b|c|r|u|v|w|x)'
$pathPattern = ('\b[A-Za-z]:[\\/][^\s"''`)>]+' +
    '|\\\\[A-Za-z0-9._$-]{2,}[\\/][^\s"''`)>]*' +
    '|(^|[\s"''(])~[\\/][^\s"''`)>]*' +
    '|/Users/[A-Za-z0-9._-]+' +
    '|/home/[A-Za-z0-9._-]+')

# Files whose very presence in a commit is the leak.
$dataPattern = '(^|/)\.ai_tmp/'

# Text files worth reading in audit mode.
# Translations and docs are read too, because a pasted path can land there.
$textFilePattern = '\.(md|txt|json|ps1|psm1|cmd|bat|sh|ts|tsx|js|mjs|cjs|yml|yaml|py|html|css|xml|toml|csv)$'

$deny = @()
$denyMissing = -not $denyList
if (-not $denyMissing) {
    $deny = Get-Content -LiteralPath $denyList -Encoding UTF8 |
        ForEach-Object { $_.Trim() -replace '^\uFEFF', '' } |
        Where-Object { $_ -ne "" -and -not $_.StartsWith("#") }
}

# The machine's own profile and this checkout are local even when their root
# happens to be on the stand-in list. A generic placeholder account (the names
# the tests use) is skipped so the fixtures keep working.
$machinePrefixes = New-Object System.Collections.Generic.List[string]
foreach ($candidate in @($env:USERPROFILE, $env:HOME)) {
    if (-not $candidate) { continue }
    $full = [System.IO.Path]::GetFullPath($candidate).TrimEnd([char[]]'\/')
    $name = Split-Path -Leaf $full
    if ($name -in @('%USERNAME%', 'u', 'user', 'me', 'someone')) { continue }
    if ($full.Length -ge 4 -and -not $machinePrefixes.Contains($full)) { $machinePrefixes.Add($full) }
}
$rootFull = [System.IO.Path]::GetFullPath($root).TrimEnd([char[]]'\/')
# A checkout that lives under a documented stand-in root (e.g. C:\work) must
# not treat its own fixtures as the machine path.
if ($rootFull -notmatch '^[A-Za-z]:[\\/](work|inbox|batch|clips|videos|a|my\.clips|path)([\\/]|$)') {
    if ($rootFull.Length -ge 4) { $machinePrefixes.Add($rootFull) }
}

# A test file or a tracked fixture may use the wider stand-in roots.
function Test-FileName {
    param([string]$Name)
    return ($Name -match '\.test\.tsx?$') -or ($Name -match '(^|/)test/fixtures/')
}

# A drive path under a public root names a tool or a documented stand-in. The
# match keeps the whole path, so the root can be compared as a word.
function Find-LocalPath {
    param([string]$Text, [switch]$InTest)

    foreach ($match in [regex]::Matches($Text, $pathPattern)) {
        $value = $match.Value.Trim([char[]]' "''(,.;:')
        # A drive path written with escaped separators (`C:\\work`) is the same
        # stand-in; compare the collapsed form.
        $normalized = $value
        if ($normalized -match '^[A-Za-z]:') {
            $normalized = $normalized -replace '([\\/])\1+', '$1'
        }
        # A JSON escape (`B:\n[file1]`) is not a path.
        if ($normalized -match '^[A-Za-z]:[\\/](n|r|t)(?=[\[\]{}",])') { continue }
        # An interpolated test path (`C:/${name}`) names no machine.
        if ($normalized -match '^[A-Za-z]:[\\/]\$\{') { continue }
        # A bare drive root is a fixture, not a file path.
        if ($InTest -and $normalized -match '^[A-Za-z]:[\\/]?$') { continue }
        # A test fixture for UNC handling is allowed; a real share is not.
        if ($InTest -and $normalized -match '^[\\/]{2,}server[\\/]+share([\\/]|$)') { continue }
        # A user profile is never a stand-in, even in a test. Only the generic
        # placeholders and the upstream maintainer's public handle pass.
        if ($normalized -match '^[A-Za-z]:[\\/]Users([\\/]|$)') {
            if ($normalized -match '^[A-Za-z]:[\\/]Users[\\/](%USERNAME%|USERNAME|me|u|user|qarmin)([\\/]|$)') {
                continue
            }
            return $value
        }
        if ($InTest -and $normalized -match ('^[A-Za-z]:[\\/](' + $testRoot + ')([\\/]|$|[^\w])')) {
            continue
        }
        if ($normalized -match ('^[A-Za-z]:[\\/](' + $publicRoot + ')([\\/]|$|[^\w])')) {
            continue
        }
        if ($normalized -match ('^[A-Za-z]:/(' + $fixtureRoot + ')(/|$|[^\w])')) {
            continue
        }
        # Documented Unix paths and the public maintainer's examples.
        if ($normalized -match '^/Users/(qarmin|u|user)(/|$)') { continue }
        if ($normalized -match '^/home/(u|user)(/|$)') { continue }
        if ($normalized -match '^~/(\.config/(czkawka|czkawkaimgplus)|\.cargo|Library/Application Support/Czkawka)(/|$)') {
            continue
        }
        # "Program Files" has a space, so the path pattern stops before it.
        if ($Text.Substring($match.Index) -match '^[A-Za-z]:[\\/]Program Files([\\/]|$|[^\w])') {
            continue
        }
        if ($value) { return $value }
    }
    return $null
}

# Returns @{ Kind = 'path' | 'private'; Message = '...' } or $null.
function Find-Problem {
    param([string]$Where, [string]$Text, [switch]$InTest)

    foreach ($prefix in $machinePrefixes) {
        if ($Text.IndexOf($prefix, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            return @{ Kind = 'path'; Message = "local machine path at ${Where}: $prefix" }
        }
    }
    $path = Find-LocalPath -Text $Text -InTest:$InTest
    if ($path -ne $null) {
        return @{ Kind = 'path'; Message = "local path at ${Where}: $path" }
    }
    return Find-PrivateTerm -Where $Where -Text $Text
}

# Deny terms only: for files whose paths are not audited line by line.
function Find-PrivateTerm {
    param([string]$Where, [string]$Text)

    foreach ($term in $deny) {
        if ($Text.IndexOf($term, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            return @{ Kind = 'private'; Message = "private term at ${Where}: $term" }
        }
    }
    return $null
}

# A NUL byte in the first block marks a binary file, whose bytes are never read.
function Test-BinaryFile {
    param([string]$Path)

    try {
        $stream = [System.IO.File]::OpenRead($Path)
    } catch {
        return $true
    }
    try {
        $buffer = New-Object byte[] 8192
        $read = $stream.Read($buffer, 0, $buffer.Length)
    } finally {
        $stream.Dispose()
    }
    return [Array]::IndexOf($buffer, [byte]0, 0, $read) -ge 0
}

# A file whose name is the leak never reaches Find-Problem: only its content
# does. Returns a message or $null.
function Find-NameProblem {
    param([string]$Name)

    if ($Name -match $dataPattern) { return "local data in a file name: $Name" }
    if ($Name -match $pathPattern) { return "local path in a file name: $Name" }
    foreach ($term in $deny) {
        if ($Name.IndexOf($term, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
            return "private term in a file name: $Name"
        }
    }
    return $null
}

$checkedNames = New-Object System.Collections.Generic.HashSet[string] ([StringComparer]::OrdinalIgnoreCase)

# A name is checked once, however many commits touched it.
function Test-Name {
    param([string]$Name)

    if (-not $Name -or -not $checkedNames.Add($Name)) { return }
    $problem = Find-NameProblem -Name $Name
    if ($problem -ne $null) { $problems.Add($problem) }
}

$script:upstreamMasterRef = $null

function Get-UpstreamMasterRef {
    if ($null -eq $script:upstreamMasterRef) {
        $value = & git -C $root rev-parse --verify --quiet upstream/master 2>$null
        if ($LASTEXITCODE -eq 0 -and $value) {
            $script:upstreamMasterRef = "upstream/master"
        } else {
            $script:upstreamMasterRef = ""
        }
    }
    return $script:upstreamMasterRef
}

$script:upstreamFileLineSets = @{}

function Initialize-UpstreamFileLines {
    param([string]$File)

    if ($script:upstreamFileLineSets.ContainsKey($File)) { return }
    $set = New-Object System.Collections.Generic.HashSet[string] ([StringComparer]::Ordinal)
    $upstream = Get-UpstreamMasterRef
    if ($upstream) {
        $patch = @(& git -C $root -c core.quotepath=false log -p -m --pretty=format: $upstream -- $File 2>$null)
        if ($LASTEXITCODE -eq 0) {
            foreach ($line in $patch) {
                $text = [string]$line
                if (-not $text.StartsWith("+") -or $text.StartsWith("+++")) { continue }
                $null = $set.Add($text.Substring(1).TrimEnd([char]13))
            }
        }
    }
    $script:upstreamFileLineSets[$File] = $set
}

# True only when the exact line exists in the same file in upstream/master history.
function Test-LineInUpstreamHistory {
    param([string]$File, [string]$Text)

    Initialize-UpstreamFileLines -File $File
    $set = $script:upstreamFileLineSets[$File]
    return $set.Contains($Text.TrimEnd([char]13))
}

# Feeds one unified diff through the line checks, whatever produced it.
function Test-DiffText {
    param([string[]]$Diff, [switch]$AllowUpstreamInherited)

    $file = ""
    $number = 0
    foreach ($line in ($Diff -split "`n")) {
        if ($line -match '^\+\+\+ b/(.+?)\s*$') {
            $file = $Matches[1]
            $number = 0
            Test-Name $file
            continue
        }
        if ($line -match '^\s*(?:rename|copy) to (.+?)\s*$') {
            Test-Name $Matches[1]
            continue
        }
        if ($line -match '^@@ .* \+(\d+)') {
            $number = [int]$Matches[1]
            continue
        }
        if ($line -notmatch '^\+' -or $line -match '^\+\+\+') { continue }
        $inTest = Test-FileName -Name $file
        $text = $line.Substring(1)
        $problem = Find-Problem -Where "${file}:${number}" -Text $text -InTest:$inTest
        if ($problem -ne $null) {
            if ($AllowUpstreamInherited -and $problem.Kind -eq 'path' -and (Test-LineInUpstreamHistory -File $file -Text $text)) {
                $warnings.Add("upstream-inherited path at ${file}:${number}")
            } else {
                $problems.Add($problem.Message)
            }
        }
        $number++
    }
}

# Checks one commit: its message, the names it touches and its patch.
function Test-Commit {
    param([string]$Commit)

    $short = $Commit.Substring(0, 7)
    $number = 0
    foreach ($line in (git -C $root log -1 --format=%B $Commit)) {
        $number++
        $problem = Find-Problem -Where "${short} message:${number}" -Text $line
        if ($problem -ne $null) { $problems.Add($problem.Message) }
    }
    foreach ($name in @(git -C $root -c core.quotepath=false diff-tree -r --name-only --diff-filter=ACMR -M --root $Commit)) {
        Test-Name $name
    }
    $parents = @((git -C $root rev-list --parents -n 1 $Commit) -split '\s+')
    $diff = if ($parents.Count -gt 2) {
        # diff-tree shows no patch for a merge; compare it with its first parent.
        git -C $root -c core.quotepath=false diff -M -U0 --no-color $parents[1] $Commit
    } else {
        git -C $root -c core.quotepath=false diff-tree -p -M --root -U0 --no-color $Commit
    }
    Test-DiffText -Diff $diff -AllowUpstreamInherited
}

# Samples are assembled here so that this file contains none of the shapes it
# refuses. Each entry says what the path pattern must answer.
$BS = [string][char]92
$FS = [string][char]47
$C = [string][char]67
$D = [string][char]68
$E = [string][char]69
$selfTests = @(
    @{ what = 'a drive letter with a backslash'; text = ($C + ':' + $BS + 'work' + $BS + 'a.mp4'); path = $true },
    @{ what = 'a drive letter with a slash'; text = ($C + ':' + $FS + 'work' + $FS + 'a.mp4'); path = $true },
    @{ what = 'a UNC share'; text = ($BS + $BS + 'server' + $BS + 'share' + $BS + 'a.mp4'); path = $true },
    @{ what = 'a home directory'; text = ($FS + 'home' + $FS + 'someone' + $FS + 'a.mp4'); path = $true },
    @{ what = 'a Mac home directory'; text = ($FS + 'Users' + $FS + 'someone' + $FS + 'a.mp4'); path = $true },
    @{ what = 'a tilde path'; text = ('~' + $FS + 'Videos' + $FS + 'a.mp4'); path = $true },
    @{ what = 'a URL'; text = ('https' + ':' + $FS + $FS + 'example.com' + $FS + 'a'); path = $false },
    @{ what = 'a drive letter in prose'; text = ('the ' + $C + ': drive'); path = $false },
    @{ what = 'a relative path'; text = ('docs' + $FS + 'features' + $FS + 'a.md'); path = $false },
    @{ what = 'a drive path with spaces'; text = ($C + ':' + $BS + 'Users' + $BS + 'someone' + $BS + 'My Videos' + $BS + 'a.mp4'); path = $true }
)

foreach ($case in $selfTests) {
    $hitPath = [bool]($case.text -match $pathPattern)
    if ($hitPath -ne $case.path) {
        Write-Host ("FAIL: self-test, {0}: path={1}" -f $case.what, $hitPath)
        Write-Host "FAIL: the check itself is broken; fix the pattern before trusting a green run"
        exit 2
    }
}

# The public roots are a filter, not a pattern, so they get their own samples.
$filterTests = @(
    @{ what = 'a documented tool root'; text = ($C + ':' + $FS + 'Program Files' + $FS + 'Qt' + $FS + 'bin'); local = $false },
    @{ what = 'a Visual Studio root'; text = ($C + ':' + $BS + 'Program Files' + $BS + 'Microsoft Visual Studio'); local = $false },
    @{ what = 'a Windows root'; text = ($C + ':' + $BS + 'Windows' + $BS + 'System32'); local = $false },
    @{ what = 'a stand-in work root'; text = ($C + ':' + $BS + 'work' + $BS + 'a.mp4'); local = $false },
    @{ what = 'a stand-in inbox root'; text = ($D + ':' + $FS + 'inbox'); local = $false },
    @{ what = 'a stand-in batch root'; text = ($E + ':' + $BS + 'work' + $BS + 'batch' + $BS + 'x.mp4'); local = $false },
    @{ what = 'a stand-in videos root'; text = ($C + ':' + $BS + 'videos' + $BS + 'a.mp4'); local = $false },
    @{ what = 'a stand-in letter root'; text = ($C + ':' + $BS + 'a' + $BS + 'README.md'); local = $false },
    @{ what = 'a stand-in clips root'; text = ($C + ':' + $BS + 'my.clips' + $BS + 'README'); local = $false },
    @{ what = 'a documented path root'; text = ($C + ':' + $FS + 'path' + $FS + 'to' + $FS + 'input.mp4'); local = $false },
    @{ what = 'a user placeholder'; text = ($C + ':' + $BS + 'Users' + $BS + '%USERNAME%' + $BS + 'AppData'); local = $false },
    @{ what = 'a fixture root spelled with a slash'; text = ($C + ':' + $FS + 'tmp' + $FS + 'a.png'); local = $false },
    @{ what = 'a fixture root on another drive'; text = ($D + ':' + $FS + 'out' + $FS + 'a.png'); local = $false },
    @{ what = 'a real user account'; text = ($C + ':' + $BS + 'Users' + $BS + 'someone' + $BS + 'Videos' + $BS + 'a.mp4'); local = $true },
    @{ what = 'a real user account in a test'; text = ($C + ':' + $BS + 'Users' + $BS + 'someone' + $BS + 'Videos' + $BS + 'a.mp4'); local = $true; inTest = $true },
    @{ what = 'a public placeholder account'; text = ($C + ':' + $BS + 'Users' + $BS + 'u' + $BS + 'Videos' + $BS + 'a.mp4'); local = $false; inTest = $true },
    @{ what = 'a test fixture root in a test'; text = ($C + ':' + $BS + 'src' + $BS + 'a.mp4'); local = $false; inTest = $true },
    @{ what = 'a test fixture root outside a test'; text = ($C + ':' + $BS + 'src' + $BS + 'a.mp4'); local = $true },
    @{ what = 'a documented Unix home'; text = ($FS + 'Users' + $FS + 'qarmin' + $FS + 'Desktop'); local = $false },
    @{ what = 'a real Unix home'; text = ($FS + 'Users' + $FS + 'someone' + $FS + 'Desktop'); local = $true },
    @{ what = 'a documented tilde path'; text = ('~' + $FS + '.config/czkawka' + $FS + 'keys'); local = $false },
    @{ what = 'a documented fork tilde path'; text = ('~' + $FS + '.config/czkawkaimgplus' + $FS + 'keys'); local = $false },
    @{ what = 'a real downloads folder'; text = ('~' + $FS + 'Downloads' + $FS + 'a.mp4'); local = $true },
    @{ what = 'a root that only starts with a public word'; text = ($C + ':' + $BS + 'workx' + $BS + 'a.mp4'); local = $true },
    @{ what = 'a real folder whose name is a fixture root'; text = ($D + ':' + $BS + 'tmp' + $BS + 'a.png'); local = $true },
    @{ what = 'a non-public root'; text = ($D + ':' + $BS + 'personal' + $BS + 'a.mp4'); local = $true }
)

foreach ($case in $filterTests) {
    $hit = Find-LocalPath -Text $case.text -InTest:([bool]$case['inTest'])
    if ([bool]$hit -ne $case.local) {
        Write-Host ("FAIL: self-test, {0}: local={1}" -f $case.what, (-not $case.local))
        Write-Host "FAIL: the check itself is broken; fix the public roots before trusting a green run"
        exit 2
    }
}

$problems = New-Object System.Collections.Generic.List[string]
$warnings = New-Object System.Collections.Generic.List[string]

if ($denyMissing) {
    if (-not $All) {
        Write-Host "FAIL: the deny list was not found in this worktree or the main one"
        Write-Host "FAIL: run script/install-git-hooks.ps1 in the main worktree to create it"
        exit 1
    }
    $warnings.Add("deny list not found - private terms are not checked")
}

if ($Message) {
    # `git rev-parse --git-path` is the only reliable way to find this: in a
    # linked worktree the file lives under the main repository's .git, not
    # beside the sources.
    $gitPath = git -C $root rev-parse --git-path COMMIT_EDITMSG 2>$null
    if (-not $gitPath) {
        Write-Host "OK: no commit message to check"
        exit 0
    }
    $path = $gitPath
    if (-not [System.IO.Path]::IsPathRooted($path)) {
        $path = Join-Path $root $path
    }
    if (-not (Test-Path -LiteralPath $path)) {
        Write-Host "OK: no commit message to check"
        exit 0
    }
    $number = 0
    foreach ($line in (Get-Content -LiteralPath $path -Encoding UTF8)) {
        $number++
        $problem = Find-Problem -Where "the commit message:${number}" -Text $line
        if ($problem -ne $null) { $problems.Add($problem.Message) }
    }
    Write-Host ("message: {0} line(s) of the commit message" -f $number)
} elseif ($Tag) {
    $type = git -C $root cat-file -t $Tag 2>$null
    if ($LASTEXITCODE -ne 0) {
        Write-Host "FAIL: the tag object cannot be read"
        exit 2
    }
    if ($type -eq "tag") {
        $number = 0
        foreach ($line in (git -C $root cat-file -p $Tag)) {
            $number++
            $problem = Find-Problem -Where "the tag object:${number}" -Text $line
            if ($problem -ne $null) { $problems.Add($problem.Message) }
        }
        Write-Host ("tag: {0} line(s) of the tag object" -f $number)
    }
    $target = git -C $root rev-parse --quiet --verify "$Tag^{commit}" 2>$null
    if ($target) { $target = $target.Trim() }
    if ($target) {
        $contained = @(git -C $root branch -r --contains $target 2>$null)
        if ($contained.Count -eq 0) {
            # Nothing on the remote has this commit yet, so the tag publishes it too.
            Write-Host "tag: the target commit is on no remote branch, checking it"
            Test-Commit -Commit $target
        }
    }
} elseif ($All) {
    $tracked = @(git -C $root -c core.quotepath=false ls-files)
    foreach ($file in $tracked) {
        $nameProblem = Find-NameProblem -Name $file
        if ($nameProblem -ne $null) { $problems.Add($nameProblem) }
        $full = Join-Path $root $file
        if (-not (Test-Path -LiteralPath $full)) { continue }
        # Paths are audited only in the text types below; deny terms are checked
        # in every text file, because a private name is never a public example.
        $auditPaths = $file -match $textFilePattern
        if (-not $auditPaths -and (Test-BinaryFile -Path $full)) { continue }
        $number = 0
        $inTest = Test-FileName -Name $file
        foreach ($line in (Get-Content -LiteralPath $full -Encoding UTF8)) {
            $number++
            $problem = if ($auditPaths) {
                Find-Problem -Where "${file}:${number}" -Text $line -InTest:$inTest
            } else {
                Find-PrivateTerm -Where "${file}:${number}" -Text $line
            }
            if ($problem -eq $null) { continue }
            if ($problem.Kind -eq 'path') { $warnings.Add($problem.Message) }
            else { $problems.Add($problem.Message) }
        }
    }
    Write-Host ("audit: {0} tracked files, {1} warning(s)" -f $tracked.Count, $warnings.Count)
} else {
    $scope = ""
    if ($Pushed) {
        if ($Range) {
            # The hook passes shas reported by git, never a branch expression.
            if ($Range -notmatch '^[0-9a-fA-F]{4,40}\.\.[0-9a-fA-F]{4,40}$') {
                Write-Host "FAIL: invalid push range"
                exit 2
            }
            $scope = $Range
        } else {
            # A branch has no remote range yet (new branch, or no upstream). Compare it
            # with its upstream merge base or the closest default branch, never only
            # with the last commit: a path in an earlier commit of a new branch must be
            # caught too. With no base at all, the whole branch is checked.
            $scope = "4b825dc642cb6eb9a060e54bf8d69288fbee4904..HEAD"
            $hasParent = $false
            try {
                $hasParent = [bool](git -C $root rev-parse --verify "HEAD~1" 2>$null)
            } catch {
                $hasParent = $false
            }
            if ($hasParent) {
                $current = $null
                try {
                    $current = git -C $root symbolic-ref --short HEAD 2>$null
                } catch {
                    $current = $null
                }
                $base = $null
                $upstream = $null
                try {
                    $upstream = git -C $root rev-parse --abbrev-ref --symbolic-full-name "@{u}" 2>$null
                } catch {
                    $upstream = $null
                }
                if ($upstream -and $upstream -notmatch '^\s*$') {
                    try {
                        $base = git -C $root merge-base $upstream HEAD 2>$null
                    } catch {
                        $base = $null
                    }
                }
                if (-not $base -or $base -match '^\s*$') {
                    foreach ($candidate in @("origin/HEAD", "origin/main", "origin/master", "upstream/master", "main", "master")) {
                        # Comparing the default branch with itself is empty; only another branch
                        # narrows the range. The current branch itself falls through to "whole tree".
                        if ($current -and $candidate -eq $current) { continue }
                        try {
                            $candidateBase = git -C $root merge-base $candidate HEAD 2>$null
                        } catch {
                            $candidateBase = $null
                        }
                        if ($candidateBase -and $candidateBase -notmatch '^\s*$') {
                            $base = $candidateBase
                            break
                        }
                    }
                }
                if ($base -and $base -notmatch '^\s*$') { $scope = "$base..HEAD" }
            }
        }
        Write-Host ("push: checking {0}" -f $scope)
        $staged = @(git -C $root -c core.quotepath=false diff --name-only --diff-filter=ACMR $scope)
        $commits = @(git -C $root rev-list $scope 2>$null)
        if ($LASTEXITCODE -ne 0) {
            Write-Host "FAIL: cannot list the commits in $scope - fetch the remote history first"
            exit 2
        }
        # Every commit is checked, not just the endpoint diff: a leak added and
        # removed again inside the range is still in the pushed history.
        foreach ($commit in $commits) {
            Test-Commit -Commit $commit
        }
    } else {
        $staged = @(git -C $root -c core.quotepath=false diff --cached --name-only --diff-filter=ACMR)
        if ($staged.Count -gt 0) {
            $diff = git -C $root -c core.quotepath=false diff --cached -U0 --no-color
            $scope = "cached"
        } else {
            $diff = git -C $root -c core.quotepath=false diff -U0 --no-color
            $scope = "worktree"
        }
        foreach ($name in $staged) {
            Test-Name $name
        }
        Test-DiffText -Diff $diff
    }

    # git prints no `+` line for a binary file, so its bytes were never read: the
    # name was checked, the content was not. Say so instead of letting the run look
    # complete. A real video or a screenshot whose name says nothing is exactly the
    # case this cannot decide.
    if ($staged.Count -gt 0) {
        $numstat = if ($Pushed) {
            git -C $root -c core.quotepath=false diff --numstat $scope
        } elseif ($scope -eq "cached") {
            git -C $root -c core.quotepath=false diff --cached --numstat
        } else {
            git -C $root -c core.quotepath=false diff --numstat
        }
        foreach ($line in $numstat) {
            if ($line -match "^-\t-\t(.+)$") {
                $warnings.Add("binary file not scanned: $($Matches[1])")
            }
        }
    }
}

foreach ($warning in $warnings) { Write-Host "warning: $warning" }

if ($problems.Count -gt 0) {
    foreach ($problem in $problems) { Write-Host "FAIL: $problem" }
    Write-Host ("FAIL: {0} local or private item(s) would be committed" -f $problems.Count)
    exit 1
}

Write-Host "OK: nothing local in the change"
exit 0
