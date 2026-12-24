# V6a — shim placement on the real User PATH (PLAN 5.7 §3 V6a, SPEC 5.7 §6.7 "Shim PATH entry").
#
# CHANGES THE REAL USER PATH for the length of the run. Run it only after the Owner has said yes
# in the session, and pass -OwnerApproved. The User PATH is backed up (raw text and value type)
# before the change and restored in `finally`; the script then checks the restored value is
# byte-identical to the backup.
#
# What it does:
#   1. Builds a test data root (default D:\aq-test\m6a-v6a) with <root>\bin\codex.exe = the shim,
#      and a real binary that is fake-codex in echo mode (FAKE_CODEX_ECHO=args): it prints one
#      JSON line with its argv and reads no stdin. The real `codex` is never run with any
#      argument but `--version` (only if `aq shim enable` probes the desktop bundle).
#   2. `aq shim enable` with AQ_DATA_ROOT = the test root: puts <root>\bin first in the User PATH
#      (registry, REG_EXPAND_SZ kept, WM_SETTINGCHANGE broadcast). The real path is then pinned to
#      the fake in the test root's settings.json.
#   3. For each host, starts it with the PATH a new terminal would get (Machine + User, from the
#      registry) and runs `codex --version`: PowerShell 7, Windows PowerShell 5.1 (each with and
#      without profile), cmd, Git Bash (login shell), Python shutil.which and subprocess.
#      PASS for a host = `codex` resolves to <root>\bin\codex.exe and the fake's JSON line comes
#      back with argv ["--version"].
#   4. `aq shim disable`, then checks the User PATH is byte-identical to the backup; restores it
#      from the backup if not (and in any error case).
#   5. Writes the results to -Evidence (Markdown). A failing host is reported as
#      "use `aq run codex`" (SPEC §5.7).
#
# Usage (from the repo root, after `cargo build -p aq-cli -p aq-shim -p fake-codex`):
#   pwsh -NoProfile -File scripts\m6a\v6a-placement.ps1 -OwnerApproved
param(
    [switch]$OwnerApproved,
    [string]$TestRoot = 'D:\aq-test\m6a-v6a',
    [string]$Target = (Join-Path $PSScriptRoot '..\..\target\debug'),
    [string]$Evidence = (Join-Path $PSScriptRoot '..\..\docs\review\evidence\V6a-result.md')
)
$ErrorActionPreference = 'Stop'

if (-not $OwnerApproved) {
    Write-Error 'V6a changes the real User PATH. Run it only after the Owner said yes, with -OwnerApproved.'
    exit 2
}
foreach ($forbidden in @("$env:LOCALAPPDATA\AI-Quota", 'D:\aq-test\v10-iso', 'D:\aq-test\v10-164', 'D:\aq-accounts\agy-3')) {
    if ([IO.Path]::GetFullPath($TestRoot).TrimEnd('\') -ieq [IO.Path]::GetFullPath($forbidden).TrimEnd('\')) {
        Write-Error "Refused: $TestRoot is in real use."
        exit 2
    }
}
$Target = (Resolve-Path $Target).Path
$aq = Join-Path $Target 'aq.exe'
$shimExe = Join-Path $Target 'aq-shim.exe'
$fake = Join-Path $Target 'fake-codex.exe'
foreach ($f in @($aq, $shimExe, $fake)) {
    if (-not (Test-Path $f)) { Write-Error "Missing $f; build first."; exit 2 }
}

# --- The User PATH backup (raw, unexpanded, with its type) -------------------------------------
function Get-UserPath {
    $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    try {
        $names = $k.GetValueNames()
        if (-not ($names -icontains 'Path')) { return $null }
        [pscustomobject]@{
            Text = [string]$k.GetValue('Path', $null, [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            Kind = [string]$k.GetValueKind('Path')
        }
    } finally { $k.Close() }
}
function Set-UserPath($v) {
    $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
    try {
        if ($null -eq $v) { $k.DeleteValue('Path', $false) }
        else { $k.SetValue('Path', $v.Text, [Microsoft.Win32.RegistryValueKind]$v.Kind) }
    } finally { $k.Close() }
}
function Same($a, $b) {
    if ($null -eq $a -or $null -eq $b) { return ($null -eq $a) -and ($null -eq $b) }
    return ($a.Text -ceq $b.Text) -and ($a.Kind -eq $b.Kind)
}

$backup = Get-UserPath
New-Item -ItemType Directory -Force $TestRoot | Out-Null
$backupFile = Join-Path $TestRoot 'user-path-backup.json'
$backup | ConvertTo-Json | Set-Content -Encoding utf8 $backupFile
Write-Host "User PATH backed up to $backupFile ($($backup.Kind), $($backup.Text.Length) chars)."

# --- The test data root ------------------------------------------------------------------------
$root = Join-Path $TestRoot 'AI-Quota'
$bin = Join-Path $root 'bin'
$realDir = Join-Path $TestRoot 'real'
New-Item -ItemType Directory -Force $bin, $realDir | Out-Null
Copy-Item -Force $shimExe (Join-Path $bin 'codex.exe')
$real = Join-Path $realDir 'codex.exe'
Copy-Item -Force $fake $real
Set-Content -NoNewline -Encoding ascii (Join-Path $realDir 'codex.version') 'codex-cli 0.179.0'
$shimPath = Join-Path $bin 'codex.exe'

$results = [System.Collections.Generic.List[object]]::new()
$enableOut = ''
$disableOut = ''
$restored = $false
$identical = $false
try {
    # --- Enable ---------------------------------------------------------------------------------
    $env:AQ_DATA_ROOT = $root
    $env:AQ_CODEX_BIN = $real
    $enableOut = (& $aq shim enable 2>&1 | Out-String).Trim()
    if ($LASTEXITCODE) { throw "aq shim enable failed: $enableOut" }
    # Pin the real binary to the fake (the desktop bundle, if installed, is preferred by enable).
    $sf = Join-Path $root 'settings.json'
    $s = Get-Content -Raw $sf | ConvertFrom-Json
    $s.realCodexPath = $real
    $s | ConvertTo-Json -Depth 10 | Set-Content -Encoding utf8 $sf
    $statusOut = (& $aq shim status 2>&1 | Out-String).Trim()
    Remove-Item Env:AQ_DATA_ROOT, Env:AQ_CODEX_BIN

    # --- What a new terminal gets ---------------------------------------------------------------
    $fresh = [Environment]::GetEnvironmentVariable('Path', 'Machine') + ';' + [Environment]::GetEnvironmentVariable('Path', 'User')
    $saved = $env:Path
    $env:Path = $fresh
    $env:FAKE_CODEX_ECHO = 'args'
    Remove-Item Env:CODEX_HOME, Env:AQ_BYPASS, Env:AQ_DATA_ROOT -ErrorAction SilentlyContinue

    $gitBash = @("$env:ProgramFiles\Git\bin\bash.exe", "${env:ProgramFiles(x86)}\Git\bin\bash.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
    $py = (Get-Command py.exe, python.exe -ErrorAction SilentlyContinue | Select-Object -First 1).Source
    $pyCode = 'import shutil,subprocess,sys; w=shutil.which("codex"); print(w); r=subprocess.run(["codex","--version"],capture_output=True,text=True); sys.stdout.write(r.stdout)'
    $hosts = @(
        @{ Name = 'PowerShell 7 (-NoProfile)'; Exe = 'pwsh.exe'; Args = @('-NoProfile', '-Command', '(Get-Command codex).Source; codex --version') },
        @{ Name = 'PowerShell 7 (profile)'; Exe = 'pwsh.exe'; Args = @('-Command', '(Get-Command codex).Source; codex --version') },
        @{ Name = 'Windows PowerShell 5.1 (-NoProfile)'; Exe = 'powershell.exe'; Args = @('-NoProfile', '-Command', '(Get-Command codex).Source; codex --version') },
        @{ Name = 'Windows PowerShell 5.1 (profile)'; Exe = 'powershell.exe'; Args = @('-Command', '(Get-Command codex).Source; codex --version') },
        @{ Name = 'cmd'; Exe = 'cmd.exe'; Args = @('/d', '/c', 'where codex & codex --version') },
        @{ Name = 'Git Bash (login)'; Exe = $gitBash; Args = @('-lc', 'cygpath -w "$(command -v codex)"; codex --version') },
        @{ Name = 'Python shutil.which + subprocess'; Exe = $py; Args = @('-I', '-c', $pyCode) }
    )
    foreach ($h in $hosts) {
        if (-not $h.Exe) { $results.Add([pscustomobject]@{ Host = $h.Name; Resolved = 'host not installed'; Ran = '-'; Pass = $false }); continue }
        $out = (& $h.Exe @($h.Args) 2>&1 | Out-String)
        $lines = $out -split "`r?`n" | Where-Object { $_.Trim() }
        $resolved = ($lines | Where-Object { $_ -match 'codex' -and $_ -notmatch 'fakeCodexEcho' } | Select-Object -First 1)
        $json = $lines | Where-Object { $_ -match '"fakeCodexEcho"' } | Select-Object -First 1
        $argvOk = $false
        if ($json) { try { $argvOk = ((($json | ConvertFrom-Json).argv) -join ' ') -ceq '--version' } catch {} }
        $first = ($resolved -and ([IO.Path]::GetFullPath($resolved.Trim()) -ieq $shimPath))
        $results.Add([pscustomobject]@{
                Host = $h.Name
                Resolved = if ($resolved) { $resolved.Trim() } else { '(nothing)' }
                Ran = if ($argvOk) { 'shim → fake, argv ["--version"]' } elseif ($json) { 'fake, other argv' } else { 'not the shim' }
                Pass = [bool]($first -and $argvOk)
            })
    }
    $env:Path = $saved
    Remove-Item Env:FAKE_CODEX_ECHO

    # --- Disable --------------------------------------------------------------------------------
    $env:AQ_DATA_ROOT = $root
    $disableOut = (& $aq shim disable 2>&1 | Out-String).Trim()
    Remove-Item Env:AQ_DATA_ROOT
    $identical = Same (Get-UserPath) $backup
} finally {
    if (-not (Same (Get-UserPath) $backup)) {
        Set-UserPath $backup
        $restored = $true
    }
    $final = Same (Get-UserPath) $backup
    Write-Host "User PATH identical to the backup: $final (restored from backup: $restored)"
}

# --- Evidence ----------------------------------------------------------------------------------
$pass = ($results | Where-Object { -not $_.Pass }).Count -eq 0 -and $identical
$rows = $results | ForEach-Object {
    $v = if ($_.Pass) { 'PASS' } else { 'FAIL — use `aq run codex`' }
    "| $($_.Host) | ``$($_.Resolved)`` | $($_.Ran) | $v |"
}
$md = @"
# V6a — shim placement on the real User PATH

**Date** $(Get-Date -Format 'yyyy-MM-dd HH:mm') · **Run by** the coordinator session, with the Owner's yes · **Result: $(if ($pass) { 'PASS' } else { 'FAIL' })**

- Script: ``scripts/m6a/v6a-placement.ps1``. Test data root: ``$root``; the real binary is fake-codex
  (``$real``, echo mode ``args``). No real ``codex`` ran except, possibly, ``--version``.
- Each host started with the PATH a new terminal gets (Machine + User from the registry).

## Enable

``````
$enableOut
$statusOut
``````

## Hosts

| Host | ``codex`` resolves to | What ran | Result |
|---|---|---|---|
$($rows -join "`n")

## Disable and restore

``````
$disableOut
``````

- User PATH after ``aq shim disable`` byte-identical to the backup (text and $($backup.Kind)): **$identical**
- Restored from the backup by the script: **$restored**
"@
Set-Content -Encoding utf8 $Evidence $md
Write-Host "Evidence written to $Evidence"
if ($pass) { exit 0 } else { exit 1 }
