using System.IO;
using System.Diagnostics;

namespace Optimize;
internal record Rule(string Name, string Root, string[] Processes, int Days, bool Shader = false, bool Logs = false, bool Temp = false) { public bool Optional => Shader || Logs || Temp; }
internal record Candidate(Rule Rule, string Path, long Bytes, DateTime Written, FileIdentity Identity);
internal record Group(Rule Rule, List<Candidate> Files, bool Busy, int Errors) {
    public long Bytes => Files.Sum(f => f.Bytes);
}
internal record Outcome(int Removed, int Skipped, long Bytes);
internal static class Cleaner {
    static readonly string Local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    static readonly string Roaming = Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData);
    static string P(string root, string child) => Path.Combine(root, child);
    static readonly string[] CacheNames = ["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache"];
    public static List<Rule> Rules() {
        var rules = new List<Rule>();
        void Add(string name,string path,string[] procs,int days=2,bool shader=false,bool logs=false,bool temp=false) {
            if (!string.IsNullOrWhiteSpace(path) && Path.GetPathRoot(path)?.Equals(@"C:\",StringComparison.OrdinalIgnoreCase)==true)
                rules.Add(new(name,path,procs,days,shader,logs,temp));
        }
        void Cache(string name,string root,string[] procs) {
            foreach(var cache in CacheNames) Add(name+" / "+cache,P(root,cache),procs);
        }
        void Browser(string name,string root,string[] procs) {
            if(!SafePath(root) || !Directory.Exists(root)) return;
            try { foreach(var d in Directory.EnumerateDirectories(root)) {
                var n=Path.GetFileName(d);
                if(n=="Default" || n=="Guest Profile" || (n.StartsWith("Profile ") && int.TryParse(n[8..],out _)))
                    Cache(name+" / "+n,d,procs);
            }} catch {}
        }
        if(string.IsNullOrWhiteSpace(Local)||string.IsNullOrWhiteSpace(Roaming)) return rules;
        Browser("Chrome",P(Local,@"Google\Chrome\User Data"),["chrome"]);
        Browser("Edge",P(Local,@"Microsoft\Edge\User Data"),["msedge"]);
        var operaLocal=P(Local,@"Opera Software\Opera GX Stable");
        var operaRoam=P(Roaming,@"Opera Software\Opera GX Stable");
        Cache("Opera GX",operaLocal,["opera","opera_gx"]);
        Cache("Opera GX / Default",P(operaLocal,"Default"),["opera","opera_gx"]);
        Cache("Opera GX / Roaming",operaRoam,["opera","opera_gx"]);
        Cache("Opera GX / perfil",P(operaRoam,"Default"),["opera","opera_gx"]);
        Cache("Discord",P(Roaming,"discord"),["Discord","DiscordCanary","DiscordPTB"]);
        Cache("VS Code",P(Roaming,"Code"),["Code","Code - Insiders"]);
        Cache("GitHub Desktop",P(Roaming,"GitHub Desktop"),["GitHubDesktop"]);
        Cache("Obsidian",P(Roaming,"obsidian"),["Obsidian"]);
        Cache("Spotify / Browser",P(Local,@"Spotify\Browser"),["Spotify"]);
        Cache("Spotify / Default",P(Local,@"Spotify\Default"),["Spotify"]);
        Cache("Spotify",P(Local,"Spotify"),["Spotify"]);
        Add("Roblox / logs antigos",P(Local,@"Roblox\logs"),["RobloxPlayerBeta","RobloxStudioBeta"],30,false,true);
        Add("NVIDIA / DXCache",P(Local,@"NVIDIA\DXCache"),[],7,true);
        Add("NVIDIA / GLCache",P(Local,@"NVIDIA\GLCache"),[],7,true);
        Add("DirectX / shaders",P(Local,"D3DSCache"),[],7,true);
        // Explicit Chromium shader locations; optional and never automatically selected.
        foreach(var name in new[]{"ShaderCache","GrShaderCache","GraphiteDawnCache"}) {
            Add("Chrome / "+name,P(Local,@"Google\Chrome\User Data\"+name),["chrome"],7,true);
            Add("Opera GX / "+name,P(operaRoam,name),["opera","opera_gx"],7,true);
            Add("Discord / "+name,P(Roaming,@"discord\"+name),["Discord","DiscordCanary","DiscordPTB"],7,true);
            Add("Steam / "+name,P(Local,@"Steam\htmlcache\"+name),["steam","steamwebhelper"],7,true);
        }
        Cache("Cursor",P(Roaming,"Cursor"),["Cursor"]);
        Cache("Discord PTB",P(Roaming,"discordptb"),["DiscordPTB"]);
        Cache("Discord Canary",P(Roaming,"discordcanary"),["DiscordCanary"]);
        // Additional app caches: only exact known Chromium cache directories.
        Browser("Steam",P(Local,@"Steam\htmlcache"),["steam","steamwebhelper"]);
        var epic=P(Local,@"EpicGamesLauncher\Saved");
        if(Directory.Exists(epic)&&SafePath(epic)) {
            try { foreach(var d in Directory.EnumerateDirectories(epic)) {
                if(System.Text.RegularExpressions.Regex.IsMatch(Path.GetFileName(d),@"^webcache(_\d+)?$",System.Text.RegularExpressions.RegexOptions.IgnoreCase)){
                    Cache("Epic Games",d,["EpicGamesLauncher","EpicWebHelper"]);
                    Cache("Epic Games / Default",P(d,"Default"),["EpicGamesLauncher","EpicWebHelper"]);
                }
            }}catch{}
        }
        Add("Epic Games / logs antigos",P(epic,"Logs"),["EpicGamesLauncher","EpicWebHelper"],30,false,true);
        Add("Streamlabs / Code Cache",P(Roaming,@"slobs-client\Code Cache"),["Streamlabs OBS","Streamlabs Desktop","slobs-client"]);
        // Only aged, top-level temporary filenames; arbitrary temp subfolders can contain autosaves and projects.
        var installers=new[]{"msiexec","TrustedInstaller","TiWorker","setuphost","setup","WindowsUpdateBox"};
        var userTemp=P(Local,"Temp");
        var windowsTemp=P(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"Temp");
        Add("Temporários / usuário",userTemp,installers,30,false,false,true);
        Add("Temporários / Windows",windowsTemp,installers,30,false,false,true);
        // TEMP and TMP may point to either of the above; never follow custom paths automatically.
        return rules.DistinctBy(r=>r.Root,StringComparer.OrdinalIgnoreCase).ToList();
    }
    public static bool SafePath(string path) {
        try {
            string? p=Path.GetFullPath(path);
            while(p!=null) {
                var a=File.GetAttributes(p);
                if((a & FileAttributes.ReparsePoint)!=0) return false;
                p=Path.GetDirectoryName(p);
            }
            return true;
        } catch { return false; }
    }
    static bool Within(string root,string path) => Path.GetFullPath(path).StartsWith(Path.TrimEndingDirectorySeparator(Path.GetFullPath(root))+Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);
    public static bool Busy(Rule rule) {
        try {
            foreach(var name in rule.Processes.Distinct(StringComparer.OrdinalIgnoreCase)) {
                var found=Process.GetProcessesByName(name);
                try {if(found.Length>0)return true;}finally{foreach(var p in found)p.Dispose();}
            }
            return false;
        }
        catch { return true; }
    }
    static bool Eligible(Rule r,FileInfo f,DateTime now) {
        if(!Within(r.Root,f.FullName) || !SafePath(f.FullName)) return false;
        if((f.Attributes & (FileAttributes.Directory|FileAttributes.ReparsePoint|FileAttributes.ReadOnly|FileAttributes.System|FileAttributes.Offline|FileAttributes.Encrypted))!=0) return false;
        if(f.LastWriteTimeUtc>now.AddDays(-r.Days) || f.CreationTimeUtc>now.AddDays(-r.Days)) return false;
        if(r.Logs) return f.Extension.Equals(".log",StringComparison.OrdinalIgnoreCase);
        // Cache roots are explicitly known; exclude common persistent-data filenames even within them.
        var n=f.Name.ToLowerInvariant();
        if(n.Contains("cookie")||n.Contains("session")||n.Contains("password")||n.Contains("login")||n.Contains("credential")||n.Contains("preferences")||n.Contains("history")||n.Contains("token")||n.Contains("bookmark")) return false;
        if(new[]{".db",".sqlite",".sqlite3",".ldb",".json",".xml",".ini",".exe",".dll",".bat",".ps1",".zip",".7z",".msi"}.Contains(f.Extension,StringComparer.OrdinalIgnoreCase)) return false;
        var parts=Path.GetRelativePath(r.Root,f.FullName).Split(Path.DirectorySeparatorChar);
        if(parts.Any(s=>new[]{"Local Storage","Session Storage","IndexedDB","Network","Service Worker","User Data","Backups","Settings","LocalState"}.Contains(s,StringComparer.OrdinalIgnoreCase))) return false;
        // Only known binary cache layouts, not arbitrary files with a cache-like parent.
        if(r.Temp) {
            if(!Path.GetDirectoryName(f.FullName)!.Equals(Path.TrimEndingDirectorySeparator(r.Root),StringComparison.OrdinalIgnoreCase))return false;
            if((f.Attributes & FileAttributes.Hidden)!=0 || f.LastAccessTimeUtc>now.AddDays(-r.Days))return false;
            return System.Text.RegularExpressions.Regex.IsMatch(n,@"^(tmp[0-9a-f]{4,32}|[0-9a-f]{8,32}|~[0-9a-f]{4,32})\.tmp$");
        }
        if(r.Shader) return System.Text.RegularExpressions.Regex.IsMatch(n, @"^[0-9a-f]{8,}([._-][0-9a-f]+)*(\.(bin|cache|toc))?$") || System.Text.RegularExpressions.Regex.IsMatch(n, @"^[0-9a-f]{8,}\.(nvcache|nvph|nvs|nvshader)$");
        return System.Text.RegularExpressions.Regex.IsMatch(n, @"^(index|the-real-index|data_[0-9]+|f_[0-9a-f]+|[0-9a-f]{16,}_[0-9]+|[0-9a-f]{16,}_s)$");
    }
    public static Group Scan(Rule r) => Scan(r,CancellationToken.None);
    public static Group Scan(Rule r,CancellationToken token) {
        var files=new List<Candidate>(); int errors=0; var stack=new Stack<string>(); var now=DateTime.UtcNow;
        if(!Directory.Exists(r.Root)) return new(r,files,false,0);
        if(!SafePath(r.Root)) return new(r,files,false,1);
        stack.Push(r.Root);
        while(stack.Count>0) {
            token.ThrowIfCancellationRequested();
            var d=stack.Pop();
            if(!SafePath(d)) {errors++;continue;}
            try {
                if(!r.Temp)foreach(var sub in Directory.EnumerateDirectories(d)) if(Within(r.Root,sub)&&SafePath(sub)) stack.Push(sub);
                foreach(var path in Directory.EnumerateFiles(d)) {
                    token.ThrowIfCancellationRequested();
                    try {var f=new FileInfo(path); if(Eligible(r,f,now)&&SafeDeletion.Snapshot(r,f,out var candidate)&&candidate!=null) files.Add(candidate);} catch {errors++;}
                }
            } catch(OperationCanceledException){throw;} catch {errors++;}
        }
        return new(r,files,Busy(r),errors);
    }
    public static Outcome Clean(IEnumerable<Group> groups) => Clean(groups,CancellationToken.None,null);
    public static Outcome Clean(IEnumerable<Group> groups,CancellationToken token,Action<int,int,long,string>? progress) {
        int removed=0,skipped=0;long bytes=0;int done=0;
        foreach(var g in groups) {
            // No automatic shader deletion: optional only, selected explicitly in UI.
            if(token.IsCancellationRequested||Busy(g.Rule)) {skipped+=g.Files.Count;done+=g.Files.Count;progress?.Invoke(done,removed,bytes,g.Rule.Name);continue;}
            foreach(var c in g.Files) {
                if(token.IsCancellationRequested){skipped++;done++;continue;}
                try {
                    var f=new FileInfo(c.Path);
                    if(!f.Exists||!Eligible(g.Rule,f,DateTime.UtcNow)||f.Length!=c.Bytes||f.LastWriteTimeUtc!=c.Written||Busy(g.Rule)) {skipped++;continue;}
                    // Exclusive handle: fail closed if in use; delete only the opened file.
                    if(!SafeDeletion.TryDelete(g.Rule,c,token)){skipped++;continue;}
                    if(File.Exists(c.Path)) {skipped++;continue;}
                    removed++;bytes+=c.Bytes;
                } catch {skipped++;} finally {done++;if(done%64==0)progress?.Invoke(done,removed,bytes,g.Rule.Name);}
            }
        }
        progress?.Invoke(done,removed,bytes,"Finalizando");
        return new(removed,skipped,bytes);
    }
}