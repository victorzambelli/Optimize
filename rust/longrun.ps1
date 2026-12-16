[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Exe,[switch]$Short)
$ErrorActionPreference = 'Stop'
$bin = (Get-Item -LiteralPath $Exe).FullName
$hash = (Get-FileHash -LiteralPath $bin -Algorithm SHA256).Hash
$seconds = if($Short){5}else{900}
$count = if($Short){3}else{97}
$root = Join-Path ([IO.Path]::GetTempPath()) ("OptimizeFixture-"+[guid]::NewGuid().ToString('N'))
$log = "$root.csv"
$null = New-Item -ItemType Directory -Path $root
$null = New-Item -ItemType Directory -Path "$root\input"
$null = New-Item -ItemType File -Path "$root\.optimize-fixture"
$data = "$root\input\sample.bin"
[IO.File]::WriteAllBytes($data,[byte[]]::new(1024))
$result = "$root\result.txt"
"fixture=$root"
"log=$log"
"sha256=$hash"
$last = $null
$active = @()
$issues = 0
$clock = [Diagnostics.Stopwatch]::StartNew()
$due = 0
for($i=1; $i -le $count; $i++){
    while($clock.Elapsed.TotalSeconds -lt $due){
        Start-Sleep -Milliseconds ([int][Math]::Max(1,[Math]::Min(1000,1000*($due-$clock.Elapsed.TotalSeconds))))
    }
    $now = [DateTime]::UtcNow
    $due = $clock.Elapsed.TotalSeconds + $seconds
    $delta = if($last){[Math]::Round(($now-$last).TotalSeconds,2)}else{0}
    $last = $now
    $timing = if($i -eq 1){'start'}elseif($delta -le 0){'clock-back'}elseif($delta -gt $seconds*1.5){'gap'}elseif($delta -lt $seconds*0.5){'early'}else{'ok'}
    if($Short -and $i -gt 1){
        $stream=[IO.File]::Open("$root\input\increment-$i.bin",[IO.FileMode]::CreateNew)
        try{$stream.WriteByte(1)}finally{$stream.Dispose()}
    }
    $new = @()
    $state = 'failed'
    $stop = $false
    try {
        if((Get-FileHash -LiteralPath $bin -Algorithm SHA256).Hash -ne $hash){$stop=$true; throw 'binary changed'}
        $p = Start-Process -WindowStyle Hidden -FilePath $bin -ArgumentList '--monitor-fixture',('"' + $root + '"') -PassThru
        if(!$p.WaitForExit(30000)){$stop=$true;throw 'fixture timeout'}
        if($p.ExitCode -ne 0){throw "exit $($p.ExitCode)"}
        $f = Get-Item -LiteralPath $result
        if($f.Length -gt 65536 -or $f.Length -lt 1 -or $f.LastWriteTimeUtc -lt $now.AddSeconds(-1)){throw 'invalid result'}
        $report = [IO.File]::ReadAllText($result)
        if($report -match 'Hist.rico n.o salvo|cancelada|Datas fora de ordem|An.lise parcial'){throw 'incomplete history'}
        if($i -gt 1 -and $report -notmatch 'Intervalo desde a'){throw 'history not resumed'}
        if($Short -and $i -gt 1 -and $report -notmatch 'Tamanho total da pasta: \+1\.0 B'){throw 'delta missing'}
        $alerts = @()
        if($report -match '(?m)^ALERTA.*10%'){$alerts+='low'}
        if($report -match '(?m)^ALERTA.*caiu'){$alerts+='drop'}
        $new = @($alerts | Where-Object {$_ -notin $active})
        $active = $alerts
        $state = 'ok'
    }catch{Write-Warning $_.Exception.Message}
    if($state -ne 'ok' -or $timing -notin 'start','ok'){$issues++}
    $row=[pscustomobject]@{sample=$i;utc=$now.ToString('o');elapsedSeconds=$delta;timing=$timing;state=$state;active=($active -join '+');newAlerts=($new -join '+');sha256=$hash}
    if($i -eq 1){$row | Export-Csv -LiteralPath $log -NoClobber -NoTypeInformation -Encoding UTF8}
    else{$row | Export-Csv -LiteralPath $log -Append -NoTypeInformation -Encoding UTF8}
    if($stop){break}
}
if($issues){throw "$issues sample(s) require review: $log"}
"OK: $count samples"
