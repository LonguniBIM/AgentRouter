# M8 end-to-end tests on the release package (PLAN 5.5 §2 M8): T48, T51, T53 and T57 with the
# release-built driver and real process kills, then T23, T24, T25 and the shipped-program parts
# of T48, T53 and T57. Some tests open an AI Quota window for a few seconds.
#
# Every test uses its own temporary data root; nothing touches %LOCALAPPDATA%\AI-Quota,
# ~/.codex or the real USERPROFILE. Output: target\m8\*.log.
param(
    [switch]$SkipPackage  # reuse dist\ and target\package as they are
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo
if (-not $SkipPackage) {
    & (Join-Path $PSScriptRoot 'package.ps1') -WithDriver
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
}
$version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -eq 'aq-cli' | Select-Object -ExpandProperty version
$env:AQ_RELEASE_DIR = Join-Path $repo "dist\ai-quota-$version"
$env:AQ_E2E_DRIVER = Join-Path $repo 'target\package\release\aq-e2e-driver.exe'
$logs = Join-Path $repo 'target\m8'
New-Item -ItemType Directory -Force $logs | Out-Null
$failed = 0
try {
    cargo test -p aq-store --test m3_t48_activation --test m3_t51_recovery_content `
        --test m3_t53_recovery_files --test t57_blocked_recovery 2>&1 |
        Tee-Object (Join-Path $logs 'store-e2e.log')
    if ($LASTEXITCODE) { $failed = $LASTEXITCODE }
    cargo test -p aq-cli --test m8_release -- --ignored --test-threads=1 --nocapture 2>&1 |
        Tee-Object (Join-Path $logs 'release-e2e.log')
    if ($LASTEXITCODE) { $failed = $LASTEXITCODE }
} finally {
    Remove-Item Env:AQ_RELEASE_DIR, Env:AQ_E2E_DRIVER -ErrorAction SilentlyContinue
}
exit $failed
