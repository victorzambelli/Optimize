param([string]$DistributionExe)
$ErrorActionPreference='Stop'
$release = ![string]::IsNullOrWhiteSpace($DistributionExe)
$binary = if($release){(Get-Item -LiteralPath $DistributionExe).FullName}else{"$PSScriptRoot\target\debug\optimize.exe"}
"$(Get-Date -Format o) sha256=$((Get-FileHash -LiteralPath $binary).Hash)"
Add-Type @"
using System;
using System.Runtime.InteropServices;
using System.Text;
public class UiCheck {
[StructLayout(LayoutKind.Sequential)] struct IconId{public uint size;public IntPtr hwnd;public uint id;public Guid guid;}
[StructLayout(LayoutKind.Sequential)] struct Bounds{public int left,top,right,bottom;}
[DllImport("shell32.dll")]static extern int Shell_NotifyIconGetRect(ref IconId i,out Bounds b);
public static int CheckIcon(IntPtr h){var i=new IconId{size=(uint)Marshal.SizeOf(typeof(IconId)),hwnd=h,id=1};Bounds b;return Shell_NotifyIconGetRect(ref i,out b);}
[DllImport("user32")] public static extern bool IsIconic(IntPtr h);
[DllImport("user32")] public static extern bool ShowWindow(IntPtr h,int cmd);
[DllImport("user32")] public static extern IntPtr GetDlgItem(IntPtr w,int id);
[DllImport("user32",CharSet=CharSet.Unicode)] public static extern int SendMessage(IntPtr w,int m,int n,StringBuilder s);
[DllImport("user32",CharSet=CharSet.Unicode)] public static extern bool SetWindowText(IntPtr w,string s);
}
"@
$oldLocal=$env:LOCALAPPDATA
$env:LOCALAPPDATA=Join-Path $env:TEMP ("OptimizeTest-"+[guid]::NewGuid())
$oldMode=$env:OPTIMIZE_TIMER_FIXTURE
if($release){$env:OPTIMIZE_TIMER_FIXTURE=$null}else{$env:OPTIMIZE_TIMER_FIXTURE="short-test"}
$root=Join-Path $env:LOCALAPPDATA "input"
$dir=New-Item -ItemType Directory "$root\dados" -Force
$file="$dir\sample.bin"
[IO.File]::WriteAllBytes($file,[byte[]]::new(1024))
$timer=[Diagnostics.Stopwatch]::StartNew()
$p=Start-Process -PassThru -WindowStyle Hidden -FilePath $binary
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

function Read-Panel([int]$id){
$buf=[Text.StringBuilder]::new(20000)
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,$id),13,20000,$buf)
$buf.ToString()
}
Start-Sleep -Milliseconds 900
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,11),12,0,[Text.StringBuilder]::new($root))
[void][UiCheck]::SendMessage($h,273,103,$null)
for($i=0;$i -lt 100;$i++){Start-Sleep -Milliseconds 100;if((Read-Panel 12) -match 'Primeira'){break}}
if($i -eq 100){throw 'baseline'}
[void][UiCheck]::ShowWindow($h,7)
if(![UiCheck]::IsIconic($h)){throw 'not minimized'}
if($release){
    # CB_SETCURSEL index 0 selects 15 min. The timer is set by the real checkbox handler.
    [void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,43),334,0,$null)
}
[void][UiCheck]::SendMessage([UiCheck]::GetDlgItem($h,23),245,0,$null)
$timer.Restart()
"$(Get-Date -Format o) armed PID=$($p.Id)"
Read-Panel 19
if($release -and (Read-Panel 19) -notmatch '15 min'){throw '15 min not armed'}
"Shell_NotifyIconGetRect HRESULT=$([UiCheck]::CheckIcon($h))"
$increments=if($release){4096}else{4096,8192}
$delay=if($release){1000}else{100}
$limit=if($release){960000}else{6500}
foreach($n in $increments){
$stream=[IO.File]::Open($file,[IO.FileMode]::Append)
try{$stream.Write([byte[]]::new($n),0,$n)}finally{$stream.Dispose()}
$expected=if($n -eq 4096){'4.0 KiB'}else{'8.0 KiB'}
$deadline=$timer.ElapsedMilliseconds+$limit
$found=$false
while($timer.ElapsedMilliseconds -lt $deadline){
Start-Sleep -Milliseconds $delay
if(![UiCheck]::IsIconic($h)){throw 'Window restored'}
$text=Read-Panel 12
if($text.Contains("+$expected   dados\sample.bin")){$found=$true;break}
}
if(!$found){throw "Snapshot timeout. $text"}
if($release -and $timer.ElapsedMilliseconds -lt 899000){throw 'Early snapshot'}
if(![UiCheck]::IsIconic($h) -or !$text.Contains("Processo n") -or !$text.Contains("Espa") -or !$text.Contains("+$expected   dados`n") -and !$text.Contains("+$expected   dados`r`n")){throw $text}
"$(Get-Date -Format o) minimized OK $expected elapsed_ms=$($timer.ElapsedMilliseconds)"
$text.Split([char]10)|Where-Object {$_ -match "intervalo de|Processo n|livre da unidade|sample.bin"}
}
}finally{
if($h -and !$p.HasExited){[void][UiCheck]::SendMessage($h,16,0,$null)}
$env:LOCALAPPDATA=$oldLocal
$env:OPTIMIZE_TIMER_FIXTURE=$oldMode
}
