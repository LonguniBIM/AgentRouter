# Release package (PLAN 5.5 §7, M8): builds aq.exe and aq-gui.exe in the release profile and
# assembles dist\ai-quota-<version>\ with the capability matrix, the release notes, the installer
# (install.cmd, install.ps1), VERSION and SHA256SUMS,
# plus a zip of that folder. Publishes nothing, tags nothing.
#
# The build uses its own target folder (target\package), so a running window from target\ does
# not lock it, and test builds never change these binaries (a test build of aq-gui carries an
# extra renderer, M4 report finding 2). Paths of this machine are remapped, so the binaries
# carry no user or folder names (T25).
param(
    [switch]$WithDriver  # also build the test-only aq-e2e-driver.exe (never packaged)
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Set-Location $repo

$version = (cargo metadata --no-deps --format-version 1 | ConvertFrom-Json).packages |
    Where-Object name -eq 'aq-cli' | Select-Object -ExpandProperty version
$target = Join-Path $repo 'target\package'
$remap = @(
    "--remap-path-prefix=$env:USERPROFILE=home",
    "--remap-path-prefix=$repo=aq",
    "--remap-path-prefix=$env:USERPROFILE\.cargo=cargo",
    "--remap-path-prefix=$env:USERPROFILE\.rustup=rustup"
) -join ' '

$env:CARGO_TARGET_DIR = $target
$env:RUSTFLAGS = $remap
try {
    cargo build --release --locked -p aq-cli -p aq-gui
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    if ($WithDriver) {
        cargo build --release --locked -p aq-e2e-driver
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
} finally {
    Remove-Item Env:CARGO_TARGET_DIR, Env:RUSTFLAGS -ErrorAction SilentlyContinue
}

$name = "ai-quota-$version"
$dist = Join-Path $repo 'dist'
$out = Join-Path $dist $name
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item (Join-Path $target 'release\aq.exe') $out
Copy-Item (Join-Path $target 'release\aq-gui.exe') $out
Copy-Item (Join-Path $repo 'crates\aq-providers\data\capability-matrix.json') $out
Copy-Item (Join-Path $repo 'docs\release\RELEASE-NOTES-0.1.md') (Join-Path $out 'RELEASE-NOTES.md')
Copy-Item (Join-Path $repo 'scripts\install\install.ps1') $out
Copy-Item (Join-Path $repo 'scripts\install\install.cmd') $out
Set-Content -Path (Join-Path $out 'VERSION') -Value $version -Encoding ascii -NoNewline

$sums = Get-ChildItem $out -File | Sort-Object Name | ForEach-Object {
    '{0}  {1}' -f (Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower(), $_.Name
}
Set-Content -Path (Join-Path $out 'SHA256SUMS') -Value $sums -Encoding ascii

$zip = Join-Path $dist "$name-windows-x64.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path (Join-Path $out '*') -DestinationPath $zip

Get-ChildItem $out -File | Sort-Object Name | ForEach-Object {
    '{0,-28} {1,12:N0} bytes  {2}' -f $_.Name, $_.Length, (Get-FileHash $_.FullName -Algorithm SHA256).Hash
}
'{0,-28} {1,12:N0} bytes  {2}' -f (Split-Path -Leaf $zip), (Get-Item $zip).Length, (Get-FileHash $zip -Algorithm SHA256).Hash
