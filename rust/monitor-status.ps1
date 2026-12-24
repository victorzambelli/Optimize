# Read-only progress check for a native --monitor-24h run.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Csv,
    [Parameter(Mandatory)][int]$CollectorId,
    [Parameter(Mandatory)][DateTimeOffset]$Started,
    [Parameter(Mandatory)][string]$Exe
)
$ErrorActionPreference = 'Stop'
$log = Get-Item -LiteralPath $Csv
if ($log.PSIsContainer -or $log.Attributes -band [IO.FileAttributes]::ReparsePoint -or
    $log.DirectoryName -ne [IO.Path]::GetFullPath($env:TEMP).TrimEnd('\') -or
    $log.Name -notmatch '^OptimizeFixture-[0-9a-f]{32}\.csv$' -or $log.Length -gt 65536) {
    throw 'Expected a small native CSV in TEMP'
}
$stream = [IO.File]::Open($log.FullName,'Open','Read','ReadWrite')
try {
    $bytes = [byte[]]::new(65537)
    $n = 0
    do {
        $got = $stream.Read($bytes,$n,$bytes.Length-$n)
        $n += $got
    } while ($got -gt 0 -and $n -lt $bytes.Length)
} finally { $stream.Dispose() }
if ($n -gt 65536 -or !$n -or $bytes[$n-1] -ne 10) { throw 'Incomplete or oversized CSV. Retry later.' }
$lines = [Text.Encoding]::UTF8.GetString($bytes,0,$n).TrimEnd([char]10) -split '\r?\n'
if ($lines[0] -cne 'sample,unix_ms,delta_ms,timing,state,active,newAlerts' -or
    $lines.Count -lt 2 -or $lines.Count -gt 98) { throw 'Invalid header or sample count' }
$rows = @($lines | ConvertFrom-Csv)
$issues = 0
$prior = 0
$alerts = 0
for ($i=0; $i -lt $rows.Count; $i++) {
    $row = $rows[$i]
    if ($lines[$i+1] -cnotmatch '^\d{1,2},\d{13},-?\d{1,14},(start|ok|gap|early|clock-back),(ok|failed),[0-3],[0-3]$' -or
        [int]$row.sample -ne $i+1) { throw "Malformed sample $($i+1)" }
    $stamp = [long]$row.unix_ms
    if (!$i) {
        $first = $stamp
        $last = $stamp
        if ([Math]::Abs($stamp-$Started.ToUnixTimeMilliseconds()) -gt 10000) { throw 'Log / start mismatch' }
    }
    $delta = $stamp-$last
    $expected = [int]$row.active -band (-bnot $prior)
    if ($row.state -ne 'ok' -or $delta -ne [long]$row.delta_ms -or $expected -ne [int]$row.newAlerts -or
        (!$i -and $row.timing -ne 'start') -or
        ($i -and ($row.timing -ne 'ok' -or $delta -lt 450000 -or $delta -gt 1350000))) { $issues++ }
    if ([int]$row.newAlerts) { $alerts++ }
    $prior = [int]$row.active
    $last = $stamp
}
$p = Get-Process -Id $CollectorId -ErrorAction SilentlyContinue
$live = $null -ne $p -and $p.Path -eq [IO.Path]::GetFullPath($Exe) -and
    $p.StartTime.ToUniversalTime().Ticks -eq $Started.UtcDateTime.Ticks
$age = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()-$last
$status = if ($issues -or $age -lt 0) { 'review' }
    elseif ($rows.Count -eq 97) { if ($last-$first -ge 86400000) {'await-native-validation'} else {'review'} }
    elseif (!$live) { 'collector-unconfirmed' }
    elseif ($age -gt 1350000) { 'overdue' }
    else { 'in-progress' }
[pscustomobject]@{
    Status=$status; SameProcess=$live; Samples=$rows.Count; SpanMs=$last-$first
    LastLocal=[DateTimeOffset]::FromUnixTimeMilliseconds($last).ToLocalTime().ToString('o')
    AgeSeconds=[math]::Floor($age/1000); Issues=$issues; NewAlertSamples=$alerts
}
