Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class UiCheck {
[DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr w,int id);
[DllImport("user32",CharSet=CharSet.Unicode)] public static extern int SendMessage(IntPtr w,int m,int n,StringBuilder s);
[DllImport("user32",CharSet=CharSet.Unicode)] public static extern bool SetWindowText(IntPtr w,string s);
}
"@
$oldLocal=$env:LOCALAPPDATA
$env:LOCALAPPDATA=Join-Path $env:TEMP ("OptimizeTest-"+[guid]::NewGuid())
$timer=[Diagnostics.Stopwatch]::StartNew()
$p=Start-Process -PassThru -WindowStyle Hidden -FilePath "$PSScriptRoot\target\release\optimize.exe"
try {
Add-Type @"
using System;
using System.Runtime.InteropServices;
public class WindowProbe{
[DllImport("user32", CharSet=CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr parent,IntPtr after,string cls,string title);
[DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr w,out int pid);
public static IntPtr Find(int pid,string cls){ IntPtr h=IntPtr.Zero; int id; while((h=FindWindowEx(IntPtr.Zero,h,cls,null))!=IntPtr.Zero){GetWindowThreadProcessId(h,out id);if(id==pid)return h;}return IntPtr.Zero;}
}
"@
for($i=0;$i -lt 100;$i++){ $h=[WindowProbe]::Find($p.Id,"OptimizeAlpha"); if($h -ne 0){break}; Start-Sleep -Milliseconds 30 }
if(!$h){throw "No window $($p.ExitCode)"}
$out=[UiCheck]::GetDlgItem($h,12)
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,11),12,0,[Text.StringBuilder]::new("$PSScriptRoot\src"))
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,24),12,0,[Text.StringBuilder]::new("vault.rs"))
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,29),12,0,[Text.StringBuilder]::new("$PSScriptRoot\src"))
$snap=0
$afterSensors=$false
foreach($id in 1,2,3,3,4,5,6,7,8,9,10,11,12,13,14,17,5,18,20,21,22,23,24,25,26,27,28,6,29,30,31,32,33,44,70){
if($id -eq 3 -and $snap -eq 1){
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,23),245,0,$null)
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,43),334,0,$null)
[void][UiCheck]::SendMessage($h,273,65579,$null)
$tip=New-Object Text.StringBuilder 250
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,19),13,250,$tip)
if($tip.ToString() -notmatch "15 min"){throw "Timer failed $tip"}
"Timer 15 min OK"
[void][UiCheck]::SendMessage($h,275,2,$null)
}elseif($id -eq 29){
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,66),12,0,[Text.StringBuilder]::new("..\invalid.lnk"))
[void][UiCheck]::SendMessage($h,273,67,$null)
}elseif($id -eq 33){
foreach($field in 11,29){
$d=New-Item -ItemType Directory -Path "$env:LOCALAPPDATA\bench$field"
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,$field),12,0,[Text.StringBuilder]::new($d.FullName))
}
[void][UiCheck]::SendMessage($h,273,76,$null)
}elseif($id -in 44,70){
[void][UiCheck]::SendMessage($h,273,($id+100),$null)
}elseif($id -ge 30){
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,62),12,0,[Text.StringBuilder]::new([string]$p.Id))
$cmd=@(74,75,77)[$id-30]
[void][UiCheck]::SendMessage($h,273,$cmd,$null)
}elseif($id -ge 26){
$value=if($id -eq 28){"$env:SystemRoot\System32\cmd.exe"}else{[string]$p.Id}
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,62),12,0,[Text.StringBuilder]::new($value))
$command=if($id -eq 27){64}else{63}
[void][UiCheck]::SendMessage($h,273,$command,$null)
}elseif($id -eq 25){[void][UiCheck]::SendMessage($h,273,33,$null)}elseif($id -eq 24){[void][UiCheck]::SendMessage($h,273,31,$null)}elseif($id -eq 23){[void][UiCheck]::SendMessage($h,273,26,$null)}elseif($id -gt 1){[void][UiCheck]::SendMessage($h,273,($id+100),$null)}
if($id -eq 7){
for($i=0;$i -lt 120;$i++){ $map=[WindowProbe]::Find($p.Id,"Optimize4Tree");if($map -ne 0){break};Start-Sleep -Milliseconds 50 }
if(!$map){throw "Map not found"}
Start-Sleep -Milliseconds 350
[void][UiCheck]::SendMessage($map,16,0,$null)
}
$s=New-Object Text.StringBuilder 500
for($i=0;$i -lt 600;$i++){Start-Sleep -Milliseconds 50;[void][UiCheck]::SendMessage($out,13,500,$s); if($s.Length -gt 10){break}}
if($s.Length -le 10){throw "No response for $id"}
if($id -eq 5 -and $s.ToString() -notmatch "RAM alta.*10%"){throw "RAM summary missing"}
if($id -eq 5 -and $afterSensors){
$all=New-Object Text.StringBuilder 200000
[void][UiCheck]::SendMessage($out,13,200000,$all)
if($all.ToString() -notmatch "GPU .*Sensores"){throw "GPU summary missing"}
if($all.ToString() -notmatch "VRAM por"){throw "VRAM summary missing"}
if($all.ToString() -notmatch "E/S por segundo"){throw "IO summary missing"}
"IO summary OK. Matched rows " + ([regex]::Matches($all.ToString(),"E/S +Leitura .+Escrita ")).Count
$filterField=[UiCheck]::GetDlgItem($h,39)
foreach($query in "ram>=0 ordem:ram","gpu=0","gpu=?","ram>=0 escrita>=0 ordem:escrita","gpu=101",""){
[void][UiCheck]::SendMessage($filterField,12,0,[Text.StringBuilder]::new($query))
$check=New-Object Text.StringBuilder 100000
[void][UiCheck]::SendMessage($out,13,100000,$check)
$pattern=if(!$query){"RAM alta"}elseif($query -eq "gpu=101"){"Filtros de Processos"}else{"Resultados: \d+"}
if($check.ToString() -notmatch $pattern){throw "Filter mismatch $query"}
"Filter $query OK"
}
# Advisory comparison only: counters change between samples.
function Format-VideoBytes($v){
if($null -eq $v){return [string][char]8212}
if($v -eq 0){return "0 MiB"}
if($v -lt 104858){return "$v B"}
return ([double]$v / 1MB).ToString("F1",[Globalization.CultureInfo]::InvariantCulture)+" MiB"
}
try{
$readings=@(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -OperationTimeoutSec 4 -ErrorAction Stop)
$byId=@{}
foreach($line in $all.ToString().Split([char]10)){
if($line -match 'PID (\d+) +Pai '){$procId=$Matches[1]}
if($line -match 'VRAM \[(luid_\w+)\] +Dedicada (.*?) +Compartilhada (.+)$'){
$byId["pid_$($procId)_$($Matches[1])"]=$Matches[2]+"|"+$Matches[3].Trim()
}
}
$paired=0;$same=0;$positive=0
foreach($v in $readings){
if($byId.ContainsKey($v.Name)){
$paired++
if($byId[$v.Name] -eq "$(Format-VideoBytes $v.DedicatedUsage)|$(Format-VideoBytes $v.SharedUsage)"){
$same++
if($v.DedicatedUsage -gt 0 -or $v.SharedUsage -gt 0){$positive++}
}
}
}
"VRAM comparison paired=$paired same=$same positive=$positive"
}catch{"VRAM comparison unavailable"}
"VRAM summary OK. Matched rows " + ([regex]::Matches($all.ToString(),"VRAM \[luid_\w+\] +Dedicada .+Compartilhada ")).Count
"GPU summary OK. Matched rows " + ([regex]::Matches($all.ToString(),"GPU [0-9]+\.[0-9]%")).Count
}
if($id -eq 17){$afterSensors=$true}
if($id -eq 17 -and $s.ToString() -notmatch "Diagn.stico de temperatura WMI"){throw "Sensor report missing"}
if($id -eq 3){
$s=New-Object Text.StringBuilder 20000
[void][UiCheck]::SendMessage($out,13,20000,$s)
$snap++
if(($snap -eq 1 -and $s.ToString() -notmatch "Primeira") -or ($snap -eq 2 -and $s.ToString() -notmatch "CRESCIMENTO")){throw "Snapshot $snap failed"}
}
if($id -eq 14 -and $s.ToString() -notmatch "Recusado"){throw "Vault safety failed"}
if($id -eq 20 -and $s.ToString() -notmatch "vault.rs"){throw "Search failed"}
if($id -eq 22 -and $s.ToString() -notmatch "COMPARA"){throw "Compare failed"}
if($id -eq 23 -and $s.ToString() -notmatch "Nenhum|VIA"){throw "Plan failed"}
if($id -eq 24 -and $s.ToString() -notmatch "Recusado"){throw "Unexpected deletion preview"}
if($id -eq 25 -and ($s.ToString() -notmatch "Registrar snapshot" -or $s.ToString().Contains($PSScriptRoot))){throw "History failed"}
if($id -eq 12){
$combo=[UiCheck]::GetDlgItem($h,40)
if([UiCheck]::SendMessage($combo,326,0,$null) -ne 4){throw "Interval list failed"}
[void][UiCheck]::SendMessage($combo,334,0,$null)
[void][UiCheck]::SendMessage($h,273,65576,$null)
$filter=[UiCheck]::GetDlgItem($h,39)
[void][UiCheck]::SendMessage($filter,12,0,[Text.StringBuilder]::new("TCP IPv4"))
$live=[UiCheck]::GetDlgItem($h,15)
[void][UiCheck]::SendMessage($live,245,0,$null)
Start-Sleep -Milliseconds 3000
[void][UiCheck]::SendMessage($live,245,0,$null)
[void][UiCheck]::SendMessage($out,13,500,$s)
if($s.ToString() -notmatch "TCP IPv4" -or $s.ToString() -notmatch "linhas encontradas"){throw "Live filter failed"}
[void][UiCheck]::SendMessage($filter,12,0,[Text.StringBuilder]::new(""))
[void][UiCheck]::SendMessage($h,273,41,$null)
Start-Sleep -Milliseconds 1200
[void][UiCheck]::SendMessage($out,13,500,$s)
if($s.ToString() -notmatch "Rede"){throw "Reset failed"}
"Live filter, interval and reset OK"
}
if($id -eq 44 -and $s.ToString() -notmatch "Nenhuma limpeza foi preparada|nada foi removido"){throw "Cleaning preview failed"}
if($id -eq 70 -and $s.ToString() -notmatch "Idioma"){throw "Preferences failed"}
if($id -in 30..33 -and $s.ToString() -notmatch (@("PROGRAMAS","Regras personalizadas","Indispon","MiB/s")[$id-30])){throw "Screen $id failed"}
if($id -eq 26 -and $s.ToString() -notmatch "AUTHENTICODE"){throw "Signature failed"}
if($id -eq 27 -and $s.ToString() -notmatch "PID $($p.Id)\b"){throw "Current process missing"}
if($id -eq 28 -and $s.ToString() -notmatch "0x"){throw "Windows trust code missing"}
if($id -eq 6 -and $s.ToString() -notmatch "ATALHOS DA CONTA"){throw "Startup inventory failed"}
if($id -eq 29 -and $s.ToString() -notmatch "Recusado"){throw "Unsafe shortcut path accepted"}
if($id -eq 33){
foreach($field in 11,29){if(Get-ChildItem "$env:LOCALAPPDATA\bench$field" -Force){throw "Leftover scratch file"}}
foreach($cmd in 71,72,71){[void][UiCheck]::SendMessage($h,273,$cmd,$null)}
if($p.HasExited){throw "Theme switch failed"}
"Scratch cleanup and theme OK"
}
"Screen $id OK"
if($id -eq 18){
$large=New-Object Text.StringBuilder 200000
[void][UiCheck]::SendMessage($out,13,200000,$large)
$large.ToString().Split([char]10) | Where-Object {$_ -match "^Exibid"}
}
if($id -eq 9 -and $s.ToString() -notmatch "SMART NVMe"){throw "Disk panel failed"}
if($id -eq 10){
$inventory=New-Object Text.StringBuilder 100000
[void][UiCheck]::SendMessage($out,13,100000,$inventory)
foreach($section in "MONITORES ATIVOS","DISPOSITIVOS PCI","DISPOSITIVOS USB"){if(!$inventory.ToString().Contains($section)){throw "Missing $section"}}
"Inventory verified"
}
if($id -in 9,17){$s.ToString()}
if($id -eq 14){foreach($action in 115,116,119,27,28,32,36,37,68,78){
[void][UiCheck]::SendMessage($h,273,$action,$null)
$status=New-Object Text.StringBuilder 250
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,19),13,250,$status)
if($status.ToString() -notmatch "ativa"){throw "Safety lock failed $action"}
"Locked $action OK"
}}
$p.Refresh(); "$($p.WorkingSet64) bytes"
}
}finally{$env:LOCALAPPDATA=$oldLocal; if(!$p.HasExited -and $h -ne 0){[void][UiCheck]::SendMessage($h,16,0,$null)}}
