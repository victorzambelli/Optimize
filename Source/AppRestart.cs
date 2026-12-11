using System.Diagnostics;
using System.IO;
using System.Text.RegularExpressions;

namespace Optimize;
internal record RestartPlan(string Key,string Label,int Pid,DateTime Started,string Exe,string[] Names);
internal static class AppRestart {
    static readonly string Local=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    static readonly string PF=Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
    static readonly string PF86=Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
    static readonly int Session=Process.GetCurrentProcess().SessionId;
    static string Key(Rule r)=>r.Processes.FirstOrDefault()?.ToLowerInvariant()??"";
    static bool Eq(string a,string b)=>a.Equals(b,StringComparison.OrdinalIgnoreCase);
    static bool KnownExe(string key,string exe) {
        if(!File.Exists(exe)||!Cleaner.SafePath(exe))return false;
        string p=Path.GetFullPath(exe);
        bool UnderVersion(string root,string name,string pattern) {
            string? dir=Path.GetDirectoryName(p);
            return dir!=null&&Eq(Path.GetFileName(p),name)&&Eq(Path.GetDirectoryName(dir)??"",root)&&Regex.IsMatch(Path.GetFileName(dir),pattern,RegexOptions.IgnoreCase);
        }
        bool Exact(string root,string tail)=>!string.IsNullOrWhiteSpace(root)&&Eq(p,Path.Combine(root,tail));
        return key switch {
            "chrome"=>Exact(PF,@"Google\Chrome\Application\chrome.exe")||Exact(PF86,@"Google\Chrome\Application\chrome.exe")||Exact(Local,@"Google\Chrome\Application\chrome.exe"),
            "msedge"=>Exact(PF,@"Microsoft\Edge\Application\msedge.exe")||Exact(PF86,@"Microsoft\Edge\Application\msedge.exe"),
            "opera"=>UnderVersion(Path.Combine(Local,@"Programs\Opera GX"),"opera.exe",@"^\d+(\.\d+){2,4}$")||UnderVersion(Path.Combine(PF,"Opera GX"),"opera.exe",@"^\d+(\.\d+){2,4}$")||UnderVersion(Path.Combine(PF86,"Opera GX"),"opera.exe",@"^\d+(\.\d+){2,4}$"),
            "discord"=>UnderVersion(Path.Combine(Local,"Discord"),"Discord.exe",@"^app-\d+(\.\d+){2,4}$"),
            "githubdesktop"=>UnderVersion(Path.Combine(Local,"GitHubDesktop"),"GitHubDesktop.exe",@"^app-\d+(\.\d+){2,4}$"),
            _=>false
        };
    }
    public static RestartPlan? Plan(Rule r) {
        string key=Key(r);
        if(key is not ("chrome" or "msedge" or "opera" or "discord" or "githubdesktop"))return null;
        try {
            var matches=new List<RestartPlan>();
            foreach(var name in r.Processes)foreach(var p in Process.GetProcessesByName(name))using(p) {
                if(p.SessionId!=Session||p.MainWindowHandle==IntPtr.Zero)continue;
                var exe=p.MainModule?.FileName;
                if(exe==null||!KnownExe(key,exe))return null;
                matches.Add(new(key,r.Name.Split(" / ")[0],p.Id,p.StartTime,exe,r.Processes));
            }
            return matches.Count==1?matches[0]:null;
        }catch{return null;}
    }
    static bool Visible(RestartPlan plan) {
        try {foreach(var name in plan.Names)foreach(var p in Process.GetProcessesByName(name))using(p){if(p.SessionId==Session&&p.MainWindowHandle!=IntPtr.Zero)return true;}return false;}
        catch{return true;}
    }
    public static (Outcome Outcome,string Report) Run(List<Group> picks,List<RestartPlan> plans,CancellationToken token=default,Action<int,int,long,string>? progress=null) {
        var requested=new List<RestartPlan>();var allowed=new List<Group>();var report=new List<string>();
        var chosen=plans.ToDictionary(p=>p.Key,StringComparer.OrdinalIgnoreCase);
        Outcome outcome=new(0,0,0);
        try {
            foreach(var entry in picks.GroupBy(g=>Key(g.Rule))) {
                if(token.IsCancellationRequested)break;
                var group=entry.ToList();
                if(!group.Any(g=>Cleaner.Busy(g.Rule))){allowed.AddRange(group);continue;}
                if(!chosen.TryGetValue(entry.Key,out var plan)){report.Add(group[0].Rule.Name.Split(" / ")[0]+": aberto, ignorado.");continue;}
                var current=Plan(group[0].Rule);
                if(current==null||current.Pid!=plan.Pid||current.Started!=plan.Started||!Eq(current.Exe,plan.Exe)){report.Add(plan.Label+": estado mudou, ignorado.");continue;}
                try {
                    using var p=Process.GetProcessById(plan.Pid);
                    if(p.StartTime!=plan.Started||!Eq(p.MainModule?.FileName??"",plan.Exe)||!p.CloseMainWindow()){report.Add(plan.Label+": fechamento não aceito, ignorado.");continue;}
                    requested.Add(plan);
                    var deadline=Stopwatch.StartNew();while(!p.WaitForExit(200)&&deadline.ElapsedMilliseconds<12000&&!token.IsCancellationRequested){} if(!p.HasExited){report.Add(plan.Label+": não encerrou normalmente, ignorado.");continue;}
                    if(group.Any(g=>Cleaner.Busy(g.Rule))){report.Add(plan.Label+": processos restantes, ignorado.");continue;}
                    allowed.AddRange(group);report.Add(plan.Label+": encerrado normalmente.");
                }catch{report.Add(plan.Label+": fechamento não confirmado, ignorado.");}
            }
            int done=0,removed=0,skipped=0;long bytes=0;
            foreach(var g in allowed) {
                var current=Cleaner.Clean([g],token,(d,n,b,l)=>progress?.Invoke(done+d,removed+n,bytes+b,g.Rule.Name));
                done+=g.Files.Count;removed+=current.Removed;skipped+=current.Skipped;bytes+=current.Bytes;
                report.Add($"{g.Rule.Name}: {current.Removed} removidos, {current.Skipped} ignorados, {current.Bytes:N0} bytes.");
            }
            outcome=new(removed,skipped,bytes);
            outcome=new(outcome.Removed,outcome.Skipped+picks.Except(allowed).Sum(g=>g.Files.Count),outcome.Bytes);
        }finally {
            foreach(var plan in requested) {
                try {
                    if(Visible(plan)){report.Add(plan.Label+": janela já aberta.");continue;}
                    // If the original process survived (including tray or modal dialogs), do not start another instance.
                    bool stillOriginal=false;
                    try { using var original=Process.GetProcessById(plan.Pid); stillOriginal=!original.HasExited&&original.StartTime==plan.Started; }
                    catch(ArgumentException) {} catch(InvalidOperationException) {} catch { stillOriginal=true; }
                    if(stillOriginal){report.Add(plan.Label+": ainda ativo; restaure a janela manualmente se necessário.");continue;}
                    if(!KnownExe(plan.Key,plan.Exe)){report.Add(plan.Label+": executável indisponível; abra manualmente.");continue;}
                    using var launched=Process.Start(new ProcessStartInfo(plan.Exe){UseShellExecute=true,WorkingDirectory=Path.GetDirectoryName(plan.Exe)!});
                    report.Add(plan.Label+": reabertura solicitada; confira a janela.");
                }catch{report.Add(plan.Label+": não foi possível reabrir; abra manualmente.");}
            }
        }
        return (outcome,string.Join("\n",report));
    }
}