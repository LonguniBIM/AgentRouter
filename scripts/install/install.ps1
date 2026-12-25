# AI Quota installer (PLAN 5.5 section 7.2): copies this package to
# %LOCALAPPDATA%\AI-Quota\versions\<version>\ and runs the activation procedure of SPEC 6.7
# with that version's own aq.exe. Used for install and upgrade; a rollback is
# `aq activate <older>` (see RELEASE-NOTES.md). Changes nothing outside the data root except a
# Start Menu shortcut. Does not change PATH: the package ships the codex shim (codex.exe, which
# becomes bin\codex.exe), but only the user turns it on (D47).
#
# -Uninstall (uninstall.cmd): runs `aq shim disable` before it deletes anything, so the User PATH
# loses the app's entry and nothing else (D47); then removes the Start Menu shortcut, bin\ and
# versions\. The accounts, logins, settings and backups in the data root are kept.
#
# Runs on Windows PowerShell 5.1 and PowerShell 7. Started by install.cmd or uninstall.cmd.
param(
    # For tests: another data root instead of %LOCALAPPDATA%\AI-Quota.
    [string]$DataRoot = (Join-Path $env:LOCALAPPDATA 'AI-Quota'),
    [switch]$NoShortcut,
    [switch]$NoLaunch,
    [switch]$Uninstall,
    # With -Uninstall: do not ask before removing.
    [switch]$Yes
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

if ($Uninstall) {
    function Stop-Uninstall([string]$message, [int]$code) {
        Write-Host ''
        Write-Host "Not uninstalled: $message" -ForegroundColor Red
        exit $code
    }
    $DataRoot = [System.IO.Path]::GetFullPath($DataRoot).TrimEnd('\')
    $bin = Join-Path $DataRoot 'bin'
    $versions = Join-Path $DataRoot 'versions'
    if (-not (Test-Path $bin) -and -not (Test-Path $versions)) {
        Write-Host "AI Quota is not installed in $DataRoot; nothing to do."
        exit 0
    }
    Write-Host "Uninstall AI Quota from $DataRoot"
    Write-Host '  removes: bin\, versions\ and the Start Menu shortcut'
    Write-Host '  keeps:   accounts, logins, settings and backups in that folder'
    if (-not $Yes) {
        $answer = Read-Host 'Continue? (y/N)'
        if ($answer -notmatch '^(y|yes)$') { Write-Host 'Nothing changed.'; exit 0 }
    }

    # 1. Nothing of the installed build may be running: a window, aq.exe, or a codex started
    #    through the shim. Paths are checked as bin\ and as versions\ (bin\ is a junction).
    $running = @(Get-Process -ErrorAction SilentlyContinue | Where-Object {
            $p = $null
            try { $p = $_.Path } catch { }
            $p -and ($p.StartsWith("$bin\", 'OrdinalIgnoreCase') -or
                $p.StartsWith("$versions\", 'OrdinalIgnoreCase'))
        })
    if ($running.Count) {
        $names = ($running | ForEach-Object { $_.ProcessName } | Sort-Object -Unique) -join ', '
        Stop-Uninstall "programs of AI Quota are running ($names). Close AI Quota and any codex started through it, then run uninstall.cmd again. Nothing changed." 3
    }

    # 2. `aq shim disable` before anything is deleted (D47). The active build's aq.exe; the
    #    uninstaller's own one if bin\ is gone. If neither can disable, nothing is deleted.
    #    uninstall.cmd runs this script from a copy in %TEMP% and says where it came from.
    $from = if ($env:AQ_UNINSTALL_FROM) { $env:AQ_UNINSTALL_FROM } else { $here }
    $aq = @((Join-Path $bin 'aq.exe'), (Join-Path $from 'aq.exe')) |
        Where-Object { Test-Path $_ } | Select-Object -First 1
    if (-not $aq) { Stop-Uninstall 'no aq.exe was found to turn the shim off. Nothing changed.' 2 }
    $env:AQ_DATA_ROOT = $DataRoot
    # Windows PowerShell 5.1 turns a native program's stderr into an error under 'Stop'.
    $ErrorActionPreference = 'Continue'
    $said = (& $aq shim disable 2>&1 | ForEach-Object { "$_" }) -join ' '
    $code = $LASTEXITCODE
    $ErrorActionPreference = 'Stop'
    Remove-Item Env:AQ_DATA_ROOT -ErrorAction SilentlyContinue
    if ($code -ne 0) {
        Stop-Uninstall "aq shim disable exited $code ($said). The User PATH may still hold $bin; nothing was deleted." 4
    }
    Write-Host "  $said"

    # 3. The Start Menu shortcut, only if it is ours (it points into bin\).
    if (-not $NoShortcut) {
        $lnk = Join-Path ([Environment]::GetFolderPath('Programs')) 'AI Quota.lnk'
        if (Test-Path $lnk) {
            $shell = New-Object -ComObject WScript.Shell
            $t = $shell.CreateShortcut($lnk).TargetPath
            if ($t -and $t.StartsWith("$bin\", 'OrdinalIgnoreCase')) {
                Remove-Item $lnk -Force
                Write-Host "  removed $lnk"
            }
        }
    }

    # 4. bin\: the junction itself (never what it points to), or an older plain folder. Then
    #    versions\.
    if (Test-Path $bin) {
        $item = Get-Item $bin -Force
        try {
            if ($item.Attributes -band [System.IO.FileAttributes]::ReparsePoint) {
                [System.IO.Directory]::Delete($bin, $false)
            } else {
                Remove-Item $bin -Recurse -Force
            }
        } catch {
            Stop-Uninstall "could not remove $bin ($($_.Exception.Message)). The shim is off. Close AI Quota and run uninstall.cmd again." 3
        }
        Write-Host "  removed $bin"
    }
    if (Test-Path $versions) {
        try {
            Remove-Item $versions -Recurse -Force
        } catch {
            Stop-Uninstall "could not remove $versions ($($_.Exception.Message)). The shim is off. Close AI Quota and run uninstall.cmd again." 3
        }
        Write-Host "  removed $versions"
    }
    Write-Host ''
    Write-Host 'Uninstalled: AI Quota. The shim is off and the User PATH no longer holds its entry.' -ForegroundColor Green
    Write-Host "  kept: $DataRoot (accounts, logins, settings, backups); delete it yourself to remove them."
    exit 0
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
foreach ($need in 'aq.exe', 'aq-gui.exe', 'codex.exe') {
    if ($files -notcontains $need) { Stop-Install "$need is not listed in SHA256SUMS." 2 }
}
Write-Host "  files checked: $($files.Count) match SHA256SUMS"

# 2. Copy to versions\<version>\. Files that are already there and equal are kept, so running
#    the installer again is harmless. A file in use (an open window of this same version) is
#    reported instead of half-copied.
$dest = Join-Path (Join-Path $DataRoot 'versions') $version
New-Item -ItemType Directory -Force $dest | Out-Null
$copy = @($files + 'SHA256SUMS' + 'VERSION' + 'install.ps1' + 'install.cmd' + 'uninstall.cmd' |
    Select-Object -Unique |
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
Write-Host "  codex shim:   $(Join-Path $bin 'codex.exe') (off; turn it on in Settings or with aq shim enable)"
Write-Host "  uninstall:    $(Join-Path $bin 'uninstall.cmd')"
if (-not $NoLaunch) {
    Start-Process -FilePath $gui -WorkingDirectory $bin
}
exit 0
