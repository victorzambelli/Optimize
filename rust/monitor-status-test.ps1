$ErrorActionPreference = 'Stop'
$csv = Join-Path $env:TEMP ('OptimizeFixture-'+[guid]::NewGuid().ToString('N')+'.csv')
$first = [DateTimeOffset]::UtcNow.AddHours(-25)
function Check-Progress([string]$rows,[string]$expected) {
    [IO.File]::WriteAllText($csv,"sample,unix_ms,delta_ms,timing,state,active,newAlerts`n"+$rows)
    $result = & "$PSScriptRoot\monitor-status.ps1" -Csv $csv -CollectorId $PID -Started $first -Exe (Get-Process -Id $PID).Path
    if ($result.SameProcess -or $result.Status -ne $expected) {throw "Expected $expected, got $($result.Status)"}
    "OK $expected"
}
$start = $first.ToUnixTimeMilliseconds()
$line = "1,$start,0,start,ok,1,1`n"
[IO.File]::Open($csv,'CreateNew','Write').Dispose()
try {
    Check-Progress $line 'collector-unconfirmed'
    Check-Progress ($line+"2,$($start+900000),900000,ok,ok,1,1`n") 'review'
    Check-Progress ($line+"2,$($start+1350001),1350001,gap,ok,1,0`n") 'review'
    Check-Progress ($line+"2,$($start+900000),900000,ok,failed,1,0`n") 'review'
    for ($i=1; $i -le 96; $i++) {
        $line += "$($i+1),$($start+900000*$i),900000,ok,ok,1,0`n"
    }
    Check-Progress $line 'await-native-validation'
    $rejected=$false
    try { Check-Progress $line.TrimEnd() 'invalid' } catch {
        if ($_.Exception.Message -notlike 'Incomplete*') {throw}
        $rejected=$true
    }
    if (!$rejected) { throw 'Truncated CSV accepted' }
    'OK truncated'
} finally { Remove-Item -LiteralPath $csv }
