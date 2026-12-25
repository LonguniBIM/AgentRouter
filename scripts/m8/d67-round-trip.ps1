# D67 — release-build round trip on the real User PATH (PLAN 5.11 §2 M8, A10).
#
# CHANGES THE REAL USER PATH for the length of the run. Run it only after the Owner has said yes
# in the session, with the Owner present, and pass -OwnerApproved.
#
# What it does, with the release package (default dist\ai-quota-<version>):
#   1. Saves HKCU\Environment with `reg export` (kept in the evidence folder under %TEMP%), and
#      the raw User PATH value with its type.
#   2. Installs the package into a temporary data root with its own install.cmd (-DataRoot,
#      no shortcut, no window). Checks the User PATH is unchanged (install never adds the entry).
#   3. `aq shim enable` from the installed bin\ with AQ_DATA_ROOT = that root. Checks the entry
#      <root>\bin is now in the User PATH, and `aq shim status` says so.
#   4. Runs the installed bin\uninstall.cmd -DataRoot <root> -Yes.
#   5. Compares the User PATH with the saved value, byte for byte and by type. If it differs (or
#      any step fails), restores the saved value; the .reg file stays as a second copy.
# Never prints the PATH itself (it holds the user name): only lengths, entry counts and hashes.
# Writes nothing outside the temporary folder and HKCU\Environment\Path. No `codex` is run.
#
# Usage (from the repo root, after scripts\package.ps1):
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\m8\d67-round-trip.ps1 -OwnerApproved
param(
    [switch]$OwnerApproved,
    [string]$Package
)
$ErrorActionPreference = 'Stop'
if (-not $OwnerApproved) {
    Write-Error 'D67 changes the real User PATH. Run it only after the Owner said yes, with -OwnerApproved.'
    exit 2
}
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
if (-not $Package) {
    $version = (Get-Content (Join-Path $repo 'Cargo.toml') | Select-String '^version = "(.+)"' |
        Select-Object -First 1).Matches[0].Groups[1].Value
    $Package = Join-Path $repo "dist\ai-quota-$version"
}
$Package = (Resolve-Path $Package).Path
$version = (Get-Content (Join-Path $Package 'VERSION') -Raw).Trim()

function Get-UserPath {
    $k = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment')
    try {
        if (-not ($k.GetValueNames() -icontains 'Path')) { return $null }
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
function Describe($v) {
    if ($null -eq $v) { return 'absent' }
    $bytes = [Text.Encoding]::Unicode.GetBytes($v.Text)
    $sha = [BitConverter]::ToString([Security.Cryptography.SHA256]::Create().ComputeHash($bytes)).Replace('-', '')
    '{0}, {1} chars, {2} entries, sha256 {3}' -f $v.Kind, $v.Text.Length, ($v.Text -split ';').Count, $sha.Substring(0, 16)
}
function Has-Entry($v, $dir) {
    if ($null -eq $v) { return $false }
    @($v.Text -split ';' | Where-Object { $_ -ieq $dir }).Count -gt 0
}

$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$work = Join-Path $env:TEMP "aq-d67-$stamp"
$root = Join-Path $work 'root'
New-Item -ItemType Directory -Force $work | Out-Null
$reg = Join-Path $work 'Environment.reg'
& reg.exe export 'HKCU\Environment' $reg /y | Out-Null
if ($LASTEXITCODE) { Write-Error 'reg export failed; nothing changed.'; exit 2 }
$saved = Get-UserPath
$log = [Collections.Generic.List[string]]::new()
function Note($s) { $log.Add($s); Write-Host $s }
Note "D67 round trip, package $version, $(Get-Date -Format 's')"
Note "saved: $(Describe $saved); reg export: $reg"

$ok = $false
try {
    $o = & cmd.exe /c "`"$Package\install.cmd`" -DataRoot `"$root`" -NoShortcut -NoLaunch" 2>&1
    if ($LASTEXITCODE) { throw "install.cmd exited $LASTEXITCODE`: $($o -join ' ')" }
    Note "1 install: exit 0; bin\codex.exe present: $(Test-Path "$root\bin\codex.exe")"
    if (-not (Same $saved (Get-UserPath))) { throw 'install changed the User PATH' }
    Note '  User PATH unchanged after install: yes'

    $env:AQ_DATA_ROOT = $root
    try {
        $o = & "$root\bin\aq.exe" shim enable 2>&1
        if ($LASTEXITCODE) { throw "aq shim enable exited $LASTEXITCODE`: $($o -join ' ')" }
        $now = Get-UserPath
        if (-not (Has-Entry $now "$root\bin")) { throw 'aq shim enable did not add the entry' }
        Note "2 aq shim enable: exit 0; entry <root>\bin in the User PATH: yes; now $(Describe $now)"
        $st = (& "$root\bin\aq.exe" shim status 2>&1) -join ' | '
        Note "  aq shim status: $($st.Replace($root, '<root>'))"
    } finally { Remove-Item Env:AQ_DATA_ROOT -ErrorAction SilentlyContinue }

    $o = & cmd.exe /c "`"$root\bin\uninstall.cmd`" -DataRoot `"$root`" -Yes" 2>&1
    $code = $LASTEXITCODE
    Note "3 uninstall.cmd: exit $code; $((($o | Where-Object { "$_" -match 'Uninstalled|Not uninstalled|User PATH' }) -join ' ').Replace($root, '<root>'))"
    if ($code) { throw "uninstall.cmd exited $code" }
    Note "  bin\ gone: $(-not (Test-Path "$root\bin")); versions\ gone: $(-not (Test-Path "$root\versions")); state.db kept: $(Test-Path "$root\state.db")"

    $after = Get-UserPath
    Note "after: $(Describe $after)"
    $ok = Same $saved $after
    Note "4 User PATH byte-identical to the saved copy: $(if ($ok) { 'yes' } else { 'NO' })"
} catch {
    Note "error: $_"
} finally {
    if (-not (Same $saved (Get-UserPath))) {
        Set-UserPath $saved
        Note "restored the User PATH from the saved copy; now identical: $(Same $saved (Get-UserPath))"
    }
}
Note "D67: $(if ($ok) { 'PASS' } else { 'FAIL' })"
$log | Set-Content (Join-Path $work 'd67-result.txt') -Encoding utf8
Remove-Item -Recurse -Force $root -ErrorAction SilentlyContinue
Note "kept: $work (Environment.reg, d67-result.txt)"
if ($ok) { exit 0 } else { exit 1 }
