# Release package (PLAN 5.11 §7, M8): builds aq.exe, aq-gui.exe and the shim in the release
# profile and assembles dist\ai-quota-<version>\ with the capability matrix, the release notes,
# the installer (install.cmd, uninstall.cmd, install.ps1), VERSION and SHA256SUMS,
# plus a zip of that folder. Publishes nothing, tags nothing.
#
# The shim (crate aq-shim, built as aq-shim.exe so a test build never shadows `codex`) is shipped
# as codex.exe at the top of the package. The installer copies the package to versions\<v>\ and
# bin\ is a junction to the active version (SPEC 6.7), so it lands as <root>\bin\codex.exe (D47).
# Nothing here or in the installer adds it to PATH: the user turns the shim on.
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
) -join [char]0x1f

$env:CARGO_TARGET_DIR = $target
$env:CARGO_ENCODED_RUSTFLAGS = $remap
try {
    cargo build --release --locked -p aq-cli -p aq-gui -p aq-shim
    if ($LASTEXITCODE) { exit $LASTEXITCODE }
    if ($WithDriver) {
        cargo build --release --locked -p aq-e2e-driver
        if ($LASTEXITCODE) { exit $LASTEXITCODE }
    }
} finally {
    Remove-Item Env:CARGO_TARGET_DIR, Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
}

$name = "ai-quota-$version"
$dist = Join-Path $repo 'dist'
$out = Join-Path $dist $name
if (Test-Path $out) { Remove-Item -Recurse -Force $out }
New-Item -ItemType Directory -Force $out | Out-Null
Copy-Item (Join-Path $target 'release\aq.exe') $out
Copy-Item (Join-Path $target 'release\aq-gui.exe') $out
Copy-Item (Join-Path $target 'release\aq-shim.exe') (Join-Path $out 'codex.exe')
Copy-Item (Join-Path $repo 'crates\aq-providers\data\capability-matrix.json') $out
$notes = 'RELEASE-NOTES-{0}.md' -f ($version -replace '^(\d+\.\d+).*$', '$1')
Copy-Item (Join-Path $repo "docs\release\$notes") (Join-Path $out 'RELEASE-NOTES.md')
Copy-Item (Join-Path $repo 'scripts\install\install.ps1') $out
Copy-Item (Join-Path $repo 'scripts\install\install.cmd') $out
Copy-Item (Join-Path $repo 'scripts\install\uninstall.cmd') $out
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
