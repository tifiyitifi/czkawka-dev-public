# Fork-local quality gate for the Windows desktop crates.
#
# Upstream `just fix` builds every crate with --all-features, which needs GTK and
# pkg-config because it also compiles the deprecated czkawka_gui frontend. This
# runs the same formatting, linting and Python checks the fork's desktop work
# needs, using the default features of czkawka_core and krokiet only.
#
#   pwsh -NoProfile -File script/fix-fork.ps1
#   pwsh -NoProfile -File script/fix-fork.ps1 -SkipTests
#   just fix          # Windows dispatch, -SkipTests
#   just fix_fork     # full gate with crate tests

param(
    [switch]$SkipTests,
    [switch]$SkipPython
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

function Invoke-Checked {
    param([string]$Label, [scriptblock]$Command)

    Write-Host "==> $Label"
    & $Command
    if ($LASTEXITCODE -ne 0) {
        throw "$Label failed with exit code $LASTEXITCODE"
    }
}

$shell = if (Get-Command pwsh -ErrorAction SilentlyContinue) { "pwsh" } else { "powershell" }

Invoke-Checked "dash and ellipsis normalization" {
    & $shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $root "script/fix-dashes.ps1") -Root $root
}
Invoke-Checked "cargo +nightly fmt" { cargo +nightly fmt }
Invoke-Checked "cargo fmt" { cargo fmt }
Invoke-Checked "clippy: czkawka_core and krokiet" {
    cargo clippy -p czkawka_core -p krokiet --all-targets -- -D warnings
}

if (-not $SkipTests) {
    Invoke-Checked "tests: czkawka_core and krokiet" {
        cargo test -p czkawka_core -p krokiet
    }
}

if (-not $SkipPython) {
    Copy-Item -LiteralPath (Join-Path $root "misc/pyproject.toml") -Destination (Join-Path $root "pyproject.toml") -Force
    $env:PYTHONIOENCODING = "utf-8"

    Invoke-Checked "uv sync" { uv sync }
    Invoke-Checked "ruff format" { uv run ruff format --line-length 120 --no-cache }
    Invoke-Checked "mypy" { uv run mypy misc --strict }
    Invoke-Checked "feature docs self-test" { uv run python misc/check_feature_docs.py --self-test }
    Invoke-Checked "feature docs" { uv run python misc/check_feature_docs.py }
    Invoke-Checked "unused Krokiet Slint imports" { uv run python misc/delete_unused_krokiet_slint_imports.py krokiet }
    Invoke-Checked "unused Krokiet translations" { uv run python misc/find_unused_fluent_translations.py krokiet }
    Invoke-Checked "unused core translations" { uv run python misc/find_unused_fluent_translations.py czkawka_core }
    Invoke-Checked "unused Krokiet Slint translations" { uv run python misc/find_unused_slint_translations.py krokiet }
    Invoke-Checked "unused Krokiet callbacks" { uv run python misc/find_unused_callbacks.py krokiet }
    Invoke-Checked "unused Krokiet settings" { uv run python misc/find_unused_settings_properties.py krokiet }
    Invoke-Checked "privacy audit" {
        & $shell -NoProfile -ExecutionPolicy Bypass -File script/check-local-paths.ps1 -All
    }
}

Write-Host "OK: fix_fork passed"
