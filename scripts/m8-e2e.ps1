# M8 end-to-end tests on the release package (PLAN 5.5 §2 M8): T48, T51, T53 and T57 with the
# release-built driver and real process kills, then T23, T24, T25 and the shipped-program parts
# of T48, T53 and T57. Some tests open an AI Quota window for a few seconds.
#
# Every test uses its own temporary data root; nothing touches %LOCALAPPDATA%\AI-Quota,
# ~/.codex or the real USERPROFILE. Output: target\m8\*.log.
#
# T62 (m5b_release, and m5b_takeover with both drivers) and the v0.2.0 -> v0.2.1 upgrade tests
# need the v0.2.0 package (the released zip extracted) as -PreviousRelease, and the
# aq-e2e-driver.exe built from the source of v0.2.0 as -PreviousDriver. Without both, T62 is
# skipped, and a release needs it (PLAN 5.12 section 7).
param(
    [switch]$SkipPackage,     # reuse dist\ and target\package as they are
    [string]$PreviousRelease, # folder of the v0.2.0 package
    [string]$PreviousDriver,  # aq-e2e-driver.exe built from v0.2.0
    [string]$PatchRelease     # folder of a released v0.2.1+ package: upgrade from it and back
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
$skip = @()
if ($PreviousRelease) {
    $env:AQ_PREVIOUS_RELEASE_DIR = (Resolve-Path $PreviousRelease).Path
} else {
    Write-Warning 'No -PreviousRelease: the v0.2.0 -> v0.2.1 upgrade tests are skipped.'
    $skip = @('--skip', 't48_release_upgrade_from_the_v0_2_0_package')
}
if ($PatchRelease) {
    $env:AQ_PATCH_RELEASE_DIR = (Resolve-Path $PatchRelease).Path
} else {
    Write-Warning 'No -PatchRelease: the upgrade from an earlier patch and back is skipped.'
    $skip += @('--skip', 't48_release_an_earlier_patch_and_this_version_both_ways')
}
$t62 = $PreviousRelease -and $PreviousDriver
if ($t62) {
    $env:AQ_PREVIOUS_DRIVER = (Resolve-Path $PreviousDriver).Path
} else {
    Write-Warning 'No -PreviousRelease with -PreviousDriver: T62 on the package is skipped.'
}
$logs = Join-Path $repo 'target\m8'
New-Item -ItemType Directory -Force $logs | Out-Null
$failed = 0
try {
    cargo test -p aq-store --test m3_t48_activation --test m3_t51_recovery_content `
        --test m3_t53_recovery_files --test t57_blocked_recovery `
        --test m5b_takeover --test m5b_recovery 2>&1 |
        Tee-Object (Join-Path $logs 'store-e2e.log')
    if ($LASTEXITCODE) { $failed = $LASTEXITCODE }
    cargo test -p aq-cli --test m8_release -- --ignored --test-threads=1 --nocapture @skip 2>&1 |
        Tee-Object (Join-Path $logs 'release-e2e.log')
    if ($LASTEXITCODE) { $failed = $LASTEXITCODE }
    # T58 needs v0.2.0 too: it deletes an account that v0.2.0 made.
    if ($t62) {
        cargo test -p aq-cli --test m5b_release -- --ignored --test-threads=1 --nocapture 2>&1 |
            Tee-Object (Join-Path $logs 'm5b-release-e2e.log')
        if ($LASTEXITCODE) { $failed = $LASTEXITCODE }
    }
} finally {
    Remove-Item Env:AQ_RELEASE_DIR, Env:AQ_E2E_DRIVER, Env:AQ_PREVIOUS_RELEASE_DIR, Env:AQ_PREVIOUS_DRIVER, Env:AQ_PATCH_RELEASE_DIR -ErrorAction SilentlyContinue
}
exit $failed
