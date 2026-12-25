# Gate V3 (PLAN §3): the two-read idle rule on real Codex accounts. READ-ONLY: it sends no request
# that uses quota. PASS needs at least 3 idle windows recognized as Idle and at least 3 active ones
# with none of them called Idle. You say which is which, from what you know of each account.
#
#   ./scripts/m6b/v3-idle.ps1 -Idle <CODEX_HOME>,<CODEX_HOME>,… -Active <CODEX_HOME>,…
#
# Each profile takes about 20 s. Fixtures go to a new temporary folder and are removed at the end.
param(
    [string[]]$Idle = @(),
    [string[]]$Active = @(),
    [string]$Codex = (Join-Path $env:LOCALAPPDATA 'Programs\OpenAI\Codex\bin\codex.exe')
)
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..\..')
if (-not (Test-Path -LiteralPath $Codex -PathType Leaf)) { throw 'codex.exe not found; pass -Codex' }
cargo build -q -p aq-capture; if ($LASTEXITCODE) { exit $LASTEXITCODE }
$tmp = Join-Path ([IO.Path]::GetTempPath()) "aq-v3-$PID"
New-Item -ItemType Directory $tmp | Out-Null
$rows = @()
try {
    $i = 0
    foreach ($set in @(@{ want = 'Idle'; dirs = $Idle }, @{ want = 'Active'; dirs = $Active })) {
        foreach ($d in $set.dirs) {
            $i++
            $out = & target/debug/aq-capture.exe codex --binary $Codex --codex-home $d --fixtures $tmp --name "v3-$i" --two-read
            $got = try { ($out | ConvertFrom-Json).twoRead } catch { $null }
            if (-not $got) { $got = 'ReadFailed' }
            $ok = if ($set.want -eq 'Idle') { $got -eq 'Idle' } else { $got -notin 'Idle', 'ReadFailed' }
            $rows += [pscustomobject]@{ Account = "#$i"; Expected = $set.want; TwoRead = $got; Ok = $ok }
        }
    }
} finally { Remove-Item -Recurse -Force -LiteralPath $tmp }
$rows | Format-Table | Out-Host
$pass = $Idle.Count -ge 3 -and $Active.Count -ge 3 -and -not ($rows | Where-Object { -not $_.Ok })
if ($pass) { 'V3 PASS'; exit 0 }
if ($Idle.Count -lt 3 -or $Active.Count -lt 3) { 'V3 INCOMPLETE: at least 3 idle and 3 active windows are needed'; exit 1 }
'V3 FAIL'; exit 1
