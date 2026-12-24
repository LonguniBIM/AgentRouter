# AI Quota installer (PLAN 5.5 section 7.2): copies this package to
# %LOCALAPPDATA%\AI-Quota\versions\<version>\ and runs the activation procedure of SPEC 6.7
# with that version's own aq.exe. Used for install and upgrade; a rollback is
# `aq activate <older>` (see RELEASE-NOTES.md). Changes nothing outside the data root except a
# Start Menu shortcut. Does not change PATH.
#
# Runs on Windows PowerShell 5.1 and PowerShell 7. Started by install.cmd.
param(
    # For tests: another data root instead of %LOCALAPPDATA%\AI-Quota.
    [string]$DataRoot = (Join-Path $env:LOCALAPPDATA 'AI-Quota'),
    [switch]$NoShortcut,
    [switch]$NoLaunch
)
$ErrorActionPreference = 'Stop'
$here = $PSScriptRoot

# SHA-256 with .NET only: the hash cmdlet lives in a module that Windows PowerShell 5.1 may fail
# to load when it is started from PowerShell 7 (an inherited PSModulePath).
function Get-Sha256([string]$path) {
    $sha = [System.Security.Cryptography.SHA256]::Create()
    $stream = [System.IO.File]::OpenRead($path)
    try {
        return ([System.BitConverter]::ToString($sha.ComputeHash($stream)) -replace '-', '').ToLower()
    } finally {
        $stream.Dispose()
        $sha.Dispose()
    }
}

function Stop-Install([string]$message, [int]$code) {
    Write-Host ''
    Write-Host "Not installed: $message" -ForegroundColor Red
    exit $code
}

# 1. The package: its version and its files, checked against SHA256SUMS.
$versionFile = Join-Path $here 'VERSION'
if (-not (Test-Path $versionFile)) { Stop-Install 'VERSION is missing from the package folder.' 2 }
$version = (Get-Content $versionFile -Raw).Trim()
if ($version -notmatch '^\d+\.\d+\.\d+$') { Stop-Install "VERSION holds '$version', not a version." 2 }
Write-Host "AI Quota $version"

$sumsFile = Join-Path $here 'SHA256SUMS'
if (-not (Test-Path $sumsFile)) { Stop-Install 'SHA256SUMS is missing from the package folder.' 2 }
$files = @()
foreach ($line in Get-Content $sumsFile) {
    if ($line -notmatch '^([0-9a-f]{64})  (\S+)$') { continue }
    $want = $Matches[1]; $name = $Matches[2]
    $path = Join-Path $here $name
    if (-not (Test-Path $path)) { Stop-Install "$name is missing from the package folder." 2 }
    $got = (Get-Sha256 $path)
    if ($got -ne $want) { Stop-Install "$name does not match SHA256SUMS; download the package again." 2 }
    $files += $name
}
foreach ($need in 'aq.exe', 'aq-gui.exe') {
    if ($files -notcontains $need) { Stop-Install "$need is not listed in SHA256SUMS." 2 }
}
Write-Host "  files checked: $($files.Count) match SHA256SUMS"

# 2. Copy to versions\<version>\. Files that are already there and equal are kept, so running
#    the installer again is harmless. A file in use (an open window of this same version) is
#    reported instead of half-copied.
$dest = Join-Path (Join-Path $DataRoot 'versions') $version
New-Item -ItemType Directory -Force $dest | Out-Null
$copy = @($files + 'SHA256SUMS' + 'VERSION' + 'install.ps1' + 'install.cmd' | Select-Object -Unique |
    Where-Object { Test-Path (Join-Path $here $_) })
foreach ($name in $copy) {
    $src = Join-Path $here $name
    $dst = Join-Path $dest $name
    if ((Test-Path $dst) -and
        (Get-Sha256 $dst) -eq (Get-Sha256 $src)) {
        continue
    }
    try {
        Copy-Item $src $dst -Force
    } catch {
        Stop-Install "could not write $name in $dest. Close AI Quota and run install.cmd again." 3
    }
}
Write-Host "  copied to $dest"

# 3. Activate with this version's own aq.exe (SPEC 6.7). It asks a running window to close.
$aq = Join-Path $dest 'aq.exe'
$env:AQ_DATA_ROOT = $DataRoot
Write-Host "  activating $version ..."
& $aq activate $version
$code = $LASTEXITCODE
Remove-Item Env:AQ_DATA_ROOT -ErrorAction SilentlyContinue
switch ($code) {
    0 { }
    7 { Stop-Install 'the state was written by a later version, so this one can only read it. Run that version''s installer, or its aq.exe activate.' 7 }
    8 { Stop-Install 'the activation is blocked or the lock was busy. Open AI Quota, resolve what it shows, then run install.cmd again; it continues where it stopped.' 8 }
    9 { Stop-Install 'another activation or recovery is running. Wait for it to finish, then run install.cmd again.' 9 }
    default { Stop-Install "aq activate exited $code." $code }
}
$bin = Join-Path $DataRoot 'bin'
$gui = Join-Path $bin 'aq-gui.exe'
if (-not (Test-Path $gui)) { Stop-Install "$gui was not found after the activation." 1 }

# 4. Start Menu shortcut to bin\, which always points at the active version.
if (-not $NoShortcut) {
    $programs = [Environment]::GetFolderPath('Programs')
    $lnk = Join-Path $programs 'AI Quota.lnk'
    $shell = New-Object -ComObject WScript.Shell
    $s = $shell.CreateShortcut($lnk)
    $s.TargetPath = $gui
    $s.WorkingDirectory = $bin
    $s.Description = 'AI Quota'
    $s.Save()
    Write-Host "  Start Menu shortcut: $lnk"
}

Write-Host ''
Write-Host "Installed: AI Quota $version is active." -ForegroundColor Green
Write-Host "  window:       $gui"
Write-Host "  command line: $(Join-Path $bin 'aq.exe') read"
if (-not $NoLaunch) {
    Start-Process -FilePath $gui -WorkingDirectory $bin
}
exit 0
