# Gates V4 (Codex) and V5 (Antigravity) of PLAN §3: one wake request against the real CLI.
# Run by the Owner. See docs/review/evidence/V4-V5-checklist.md.
#
#   Read-only (default): confirms idle, checks login and model, prints what it would send.
#     pwsh -NoProfile -File scripts/m6b/wake-gate.ps1 -Gate V4 -Folder <CODEX_HOME> -Model <model>
#   One real request, which USES QUOTA AND STARTS THE 5-HOUR WINDOW of that account:
#     … -OwnerApproved
#   The killed run (another idle account, or after the window ended): also starts a window, maybe.
#     … -OwnerApproved -KilledRun
#
# The result is one line without e-mail, id, folder or token, printed and kept in -OutDir.
param(
    [Parameter(Mandatory)][ValidateSet('V4', 'V5')][string]$Gate,
    [Parameter(Mandatory)][string]$Folder,
    [Parameter(Mandatory)][string]$Model,
    [string]$Binary,
    [switch]$KilledRun,
    [switch]$OwnerApproved,
    [string]$OutDir
)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
$cli = if ($Gate -eq 'V4') { 'codex' } else { 'agy' }
if (-not $Binary) {
    $Binary = Join-Path $env:LOCALAPPDATA $(if ($cli -eq 'codex') { 'Programs\OpenAI\Codex\bin\codex.exe' } else { 'agy\bin\agy.exe' })
}
if (-not (Test-Path -LiteralPath $Binary -PathType Leaf)) { throw "$cli not found; pass -Binary" }
if (-not (Test-Path -LiteralPath $Folder -PathType Container)) { throw 'the profile folder does not exist' }
cargo build -q -p aq-wake-gate; if ($LASTEXITCODE) { exit $LASTEXITCODE }
$a = @($cli, '--binary', $Binary, '--profile', $Folder, '--model', $Model)
if ($KilledRun) { $a += '--kill-after-ms', '1000' }
if ($OwnerApproved) { $a += '--owner-approved' }
$line = & target/debug/aq-wake-gate.exe @a
$code = $LASTEXITCODE
if ($line) { $line | ConvertFrom-Json | ConvertTo-Json -Depth 8 }
if ($code -eq 3) { 'Not idle: nothing was sent.' }
if ($code) { exit $code }
$r = $line | ConvertFrom-Json
if (-not $r.sent) { 'Read-only run: nothing was sent.'; exit 0 }
if (-not $OutDir) { $OutDir = Join-Path (Get-Location) 'target\m6b' }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$file = Join-Path $OutDir ("$Gate-{0}-{1:yyyyMMdd-HHmmss}.json" -f $(if ($KilledRun) { 'killed' } else { 'run' }), (Get-Date))
$line | Set-Content -LiteralPath $file
"Kept in $file"
if ($KilledRun) {
    $pass = $r.killed -and $r.outcome -eq 'Unknown'
} else {
    $pass = $r.outcome -like 'Done*' -and $r.windowActive -and $r.classifiedMs -le 60000
    if ($Gate -eq 'V4') { $pass = $pass -and ($r.after.fiveHourUsedPercent - $r.before.fiveHourUsedPercent) -le 1 }
    if ($Gate -eq 'V5') {
        $other = @($r.after | Where-Object { $_.group -ne 'Gemini Models' -and $_.fiveHour })
        $pass = $pass -and $r.sameLogin -and $other.Count -gt 0 -and
            -not ($other | Where-Object { $_.fiveHour.hasResetTime -or $_.fiveHour.remainingFraction -ne 1 })
    }
}
if ($pass) { "$Gate PASS for this run"; exit 0 } else { "$Gate FAIL for this run"; exit 1 }
