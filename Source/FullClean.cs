using System.IO;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32;

namespace Optimize;

// Limpeza Completa: equivalente ao optimize.bat, executada num processo elevado separado
// (Optimize.exe --full-clean ...). A janela principal continua sem admin e só acompanha o progresso.
internal record FullCleanStep(string Key, string Label, string Description, bool DefaultOn);

internal sealed class FullCleanStats { public long Bytes; public int Files; public int Skipped; }

internal static class FullClean {
    public static readonly FullCleanStep[] Steps = [
        new("temp",     "Temporários (%TEMP% e Windows\\Temp)", "Todos os arquivos e subpastas que não estão em uso.", true),
        new("browsers", "Cache dos navegadores", "Chrome, Edge, Opera GX e Brave: Cache, Code Cache, GPU e shaders. Cookies, logins e abas ficam.", true),
        new("apps",     "Cache de apps", "Spotify, Discord, Steam, Epic, VS Code, Obsidian, Streamlabs e afins.", true),
        new("update",   "Cache do Windows Update", "Para o serviço, limpa SoftwareDistribution\\Download e religa.", true),
        new("delivery", "Cache de Otimização de Entrega", "Arquivos de atualização compartilhados (Delivery Optimization).", true),
        new("reports",  "Relatórios de erro e dumps", "WER, CrashDumps e LiveKernelReports.", true),
        new("cleanmgr", "Limpeza de Disco automática (cleanmgr)", "Todas as categorias de sistema, exceto Downloads, Windows.old e arquivos de reset.", true),
        new("recycle",  "Esvaziar Lixeira", "Irreversível.", true),
        new("dns",      "Flush DNS", "Limpa o cache DNS.", true),
        new("defrag",   "Otimizar disco C: (TRIM/Defrag)", "O Windows escolhe: TRIM no SSD, desfragmentação no HDD. Roda por último.", true),
        new("shaders",  "Cache de shaders (NVIDIA/DirectX)", "Jogos podem engasgar um pouco até recompilar.", false),
        new("dism",     "Componentes antigos (DISM)", "StartComponentCleanup. Demorado (5–15 min).", false),
        new("prefetch", "Prefetch", "Não recomendado: programas abrem mais devagar nos primeiros dias.", false),
    ];

    // Processos fechados antes de limpar caches. Se "fechar apps" estiver desligado, apps abertos são pulados.
    internal record AppCache(string Label, string[] Processes, Func<Paths, IEnumerable<string>> Dirs);
    internal record Paths(string Local, string Roaming, string Temp);

    static readonly string[] Chromium = ["Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", "Service Worker\\CacheStorage", "Service Worker\\ScriptCache"];
    static readonly string[] ChromiumRoot = ["ShaderCache", "GrShaderCache", "GraphiteDawnCache", "component_crx_cache"];

    static IEnumerable<string> Profiles(string userData) {
        foreach (var c in ChromiumRoot) yield return Path.Combine(userData, c);
        foreach (var c in Chromium) yield return Path.Combine(userData, c);
        if (!Directory.Exists(userData)) yield break;
        string[] dirs; try { dirs = Directory.GetDirectories(userData); } catch { yield break; }
        foreach (var d in dirs) {
            var n = Path.GetFileName(d);
            if (n == "Default" || n == "Guest Profile" || n.StartsWith("Profile ", StringComparison.Ordinal))
                foreach (var c in Chromium) yield return Path.Combine(d, c);
        }
    }

    public static readonly AppCache[] Browsers = [
        new("Chrome", ["chrome"], p => Profiles(Path.Combine(p.Local, @"Google\Chrome\User Data"))),
        new("Edge", ["msedge"], p => Profiles(Path.Combine(p.Local, @"Microsoft\Edge\User Data"))),
        new("Brave", ["brave"], p => Profiles(Path.Combine(p.Local, @"BraveSoftware\Brave-Browser\User Data"))),
        new("Opera GX", ["opera", "opera_gx"], p => Profiles(Path.Combine(p.Roaming, @"Opera Software\Opera GX Stable"))
            .Concat(Profiles(Path.Combine(p.Local, @"Opera Software\Opera GX Stable")))),
        new("Opera", ["opera"], p => Profiles(Path.Combine(p.Roaming, @"Opera Software\Opera Stable"))
            .Concat(Profiles(Path.Combine(p.Local, @"Opera Software\Opera Stable")))),
    ];

    public static readonly AppCache[] Apps = [
        new("Spotify", ["Spotify"], p => Profiles(Path.Combine(p.Local, "Spotify")).Concat(Profiles(Path.Combine(p.Local, @"Spotify\Browser")))
            .Append(Path.Combine(p.Local, @"Spotify\BrowserMetrics")).Append(Path.Combine(p.Local, @"Spotify\Data"))),
        new("Discord", ["Discord", "DiscordPTB", "DiscordCanary"], p => new[] { "discord", "discordptb", "discordcanary" }.SelectMany(d => Profiles(Path.Combine(p.Roaming, d)))),
        new("Steam", ["steam", "steamwebhelper"], p => Profiles(Path.Combine(p.Local, @"Steam\htmlcache"))),
        new("Epic Games", ["EpicGamesLauncher", "EpicWebHelper"], p => EpicDirs(p)),
        new("VS Code", ["Code"], p => Profiles(Path.Combine(p.Roaming, "Code")).Append(Path.Combine(p.Roaming, @"Code\CachedData"))),
        new("Cursor", ["Cursor"], p => Profiles(Path.Combine(p.Roaming, "Cursor")).Append(Path.Combine(p.Roaming, @"Cursor\CachedData"))),
        new("GitHub Desktop", ["GitHubDesktop"], p => Profiles(Path.Combine(p.Roaming, "GitHub Desktop"))),
        new("Obsidian", ["Obsidian"], p => Profiles(Path.Combine(p.Roaming, "obsidian"))),
        new("Streamlabs", ["Streamlabs OBS", "Streamlabs Desktop", "slobs-client"], p => Profiles(Path.Combine(p.Roaming, "slobs-client"))),
        new("Microsoft Teams", ["ms-teams", "Teams"], p => Profiles(Path.Combine(p.Roaming, @"Microsoft\Teams"))),
    ];

    static IEnumerable<string> EpicDirs(Paths p) {
        var saved = Path.Combine(p.Local, @"EpicGamesLauncher\Saved");
        yield return Path.Combine(saved, "Logs");
        if (!Directory.Exists(saved)) yield break;
        string[] dirs; try { dirs = Directory.GetDirectories(saved, "webcache*"); } catch { yield break; }
        foreach (var d in dirs) yield return d;
    }

    // ---------------------------------------------------------------- worker (processo elevado)

    public static int RunWorker(string progressFile, string keys, Paths paths, bool closeApps) {
        var on = keys.Split(',', StringSplitOptions.RemoveEmptyEntries).ToHashSet(StringComparer.OrdinalIgnoreCase);
        using var log = new StreamWriter(new FileStream(progressFile, FileMode.Create, FileAccess.Write, FileShare.ReadWrite | FileShare.Delete), new UTF8Encoding(false)) { AutoFlush = true };
        void Log(string s) => log.WriteLine("LOG|" + s);
        var stats = new FullCleanStats();
        long before = Free();
        var win = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
        var programData = Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData);
        var selected = Steps.Where(s => on.Contains(s.Key)).ToList();
        int n = 0;
        void Step(string key, Action body) {
            if (!on.Contains(key)) return;
            var s = Steps.First(x => x.Key == key);
            n++; log.WriteLine($"STEP|{n}|{selected.Count}|{s.Label}");
            var b = stats.Bytes; var f = stats.Files;
            try { body(); } catch (Exception e) { Log("  falhou: " + e.Message); }
            Log($"  {s.Label}: {stats.Files - f} arquivos, {Fmt(stats.Bytes - b)}");
        }
        try {
            Step("temp", () => {
                // 1 hora de margem para não pegar instaladores que estão rodando agora.
                Wipe(paths.Temp, stats, TimeSpan.FromHours(1));
                Wipe(Path.Combine(win, "Temp"), stats, TimeSpan.FromHours(1));
            });
            Step("browsers", () => CleanApps(Browsers, paths, closeApps, stats, Log));
            Step("apps", () => CleanApps(Apps, paths, closeApps, stats, Log));
            Step("update", () => {
                var services = new[] { "wuauserv", "bits" };
                foreach (var s in services) Run("net.exe", "stop " + s + " /y");
                try { Wipe(Path.Combine(win, @"SoftwareDistribution\Download"), stats, TimeSpan.Zero); }
                finally { foreach (var s in services) Run("net.exe", "start " + s); }
            });
            Step("delivery", () => {
                Run("powershell.exe", "-NoProfile -ExecutionPolicy Bypass -Command \"Delete-DeliveryOptimizationCache -Force\"");
                Wipe(Path.Combine(win, @"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache"), stats, TimeSpan.Zero);
            });
            Step("reports", () => {
                foreach (var d in new[] { "ReportArchive", "ReportQueue", "Temp" }) Wipe(Path.Combine(programData, @"Microsoft\Windows\WER", d), stats, TimeSpan.Zero);
                Wipe(Path.Combine(paths.Local, "CrashDumps"), stats, TimeSpan.Zero);
                Wipe(Path.Combine(paths.Local, @"Microsoft\Windows\WER"), stats, TimeSpan.Zero);
                Wipe(Path.Combine(win, "LiveKernelReports"), stats, TimeSpan.Zero);
                Wipe(Path.Combine(win, "Minidump"), stats, TimeSpan.Zero);
            });
            Step("shaders", () => {
                foreach (var d in new[] { @"NVIDIA\DXCache", @"NVIDIA\GLCache", "D3DSCache", @"AMD\DxCache", @"AMD\GLCache" }) Wipe(Path.Combine(paths.Local, d), stats, TimeSpan.Zero);
            });
            Step("prefetch", () => Wipe(Path.Combine(win, "Prefetch"), stats, TimeSpan.Zero));
            Step("recycle", () => {
                var r = SHEmptyRecycleBin(IntPtr.Zero, null, 0x1 | 0x2 | 0x4);
                Log(r == 0 || r == unchecked((int)0x8000FFFF) ? "  Lixeira esvaziada." : $"  Lixeira: código 0x{r:X8}");
            });
            Step("cleanmgr", () => { var code = RunCleanmgr(Log); Log("  cleanmgr terminou (código " + code + ")."); });
            Step("dism", () => { var code = Run("dism.exe", "/Online /Cleanup-Image /StartComponentCleanup", 60 * 60_000); Log("  DISM código " + code + "."); });
            Step("dns", () => Run("ipconfig.exe", "/flushdns"));
            // Por último, depois de apagar tudo, para o TRIM/defrag pegar o espaço liberado.
            Step("defrag", () => { var code = Run("defrag.exe", "C: /O /U", 2 * 60 * 60_000); Log("  defrag código " + code + "."); });
        } catch (Exception e) { Log("Erro: " + e.Message); }
        long freed = Free() - before;
        log.WriteLine($"DONE|{freed}|{stats.Bytes}|{stats.Files}|{stats.Skipped}");
        return 0;
    }

    static void CleanApps(AppCache[] list, Paths paths, bool closeApps, FullCleanStats stats, Action<string> log) {
        foreach (var app in list) {
            var dirs = app.Dirs(paths).Distinct(StringComparer.OrdinalIgnoreCase).Where(Directory.Exists).ToList();
            if (dirs.Count == 0) continue;
            if (Running(app.Processes)) {
                if (!closeApps) { log("  " + app.Label + " está aberto: pulado."); continue; }
                Close(app.Processes);
                log("  " + app.Label + " fechado.");
            }
            foreach (var d in dirs) Wipe(d, stats, TimeSpan.Zero);
        }
    }

    public static bool Running(IEnumerable<string> names) {
        foreach (var name in names) {
            var found = Process.GetProcessesByName(name);
            try { if (found.Length > 0) return true; } finally { foreach (var p in found) p.Dispose(); }
        }
        return false;
    }

    static void Close(string[] names) {
        // Primeiro pede para fechar normalmente; depois força (igual ao taskkill /f do .bat).
        foreach (var name in names) foreach (var p in Process.GetProcessesByName(name)) using (p) { try { p.CloseMainWindow(); } catch { } }
        var until = DateTime.UtcNow.AddSeconds(5);
        while (DateTime.UtcNow < until && Running(names)) Thread.Sleep(250);
        foreach (var name in names) foreach (var p in Process.GetProcessesByName(name)) using (p) { try { p.Kill(true); p.WaitForExit(3000); } catch { } }
        Thread.Sleep(500);
    }

    // Apaga o conteúdo de uma pasta (não a pasta em si). Nunca segue junctions/symlinks;
    // arquivos em uso são pulados. minAge protege arquivos alterados há pouco.
    public static void Wipe(string root, FullCleanStats stats, TimeSpan minAge) {
        if (!Allowed(root) || !Directory.Exists(root)) return;
        var rootInfo = new DirectoryInfo(root);
        if ((rootInfo.Attributes & FileAttributes.ReparsePoint) != 0) return;
        var limit = DateTime.UtcNow - minAge;
        WipeDir(rootInfo, stats, limit);
    }

    static bool WipeDir(DirectoryInfo dir, FullCleanStats stats, DateTime limit) {
        bool empty = true;
        IEnumerable<FileSystemInfo> entries;
        try { entries = dir.EnumerateFileSystemInfos().ToList(); } catch { stats.Skipped++; return false; }
        foreach (var e in entries) {
            try {
                if ((e.Attributes & FileAttributes.ReparsePoint) != 0) {
                    // Remove só o link, nunca o destino.
                    if (e is DirectoryInfo) Directory.Delete(e.FullName, false); else File.Delete(e.FullName);
                    continue;
                }
                if (e is DirectoryInfo sub) {
                    var stamp = sub.LastWriteTimeUtc; // antes de mexer no conteúdo (apagar arquivos atualiza a data)
                    if (WipeDir(sub, stats, limit) && stamp <= limit) sub.Delete(false); else empty = false;
                    continue;
                }
                var f = (FileInfo)e;
                if (f.LastWriteTimeUtc > limit || f.CreationTimeUtc > limit) { empty = false; continue; }
                long len = f.Length;
                if ((f.Attributes & (FileAttributes.ReadOnly | FileAttributes.Hidden | FileAttributes.System)) != 0) f.Attributes = FileAttributes.Normal;
                f.Delete();
                stats.Files++; stats.Bytes += len;
            } catch { stats.Skipped++; empty = false; }
        }
        return empty;
    }

    // Trava de segurança: só pastas bem conhecidas, nunca raiz de disco, Windows, perfil ou Program Files.
    public static bool Allowed(string path) {
        string full;
        try { full = Path.TrimEndingDirectorySeparator(Path.GetFullPath(path)); } catch { return false; }
        if (full.Length < 8 || full.Split(Path.DirectorySeparatorChar).Length < 3) return false;
        var blocked = new[] {
            Environment.GetFolderPath(Environment.SpecialFolder.Windows),
            Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),
            Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),
            Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
            Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            Environment.GetFolderPath(Environment.SpecialFolder.System),
            Path.GetDirectoryName(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile)) ?? "",
        };
        if (blocked.Any(b => b.Length > 0 && full.Equals(Path.TrimEndingDirectorySeparator(b), StringComparison.OrdinalIgnoreCase))) return false;
        var leaf = Path.GetFileName(full);
        // Pasta final precisa ter "cara" de cache/temp/log.
        string[] ok = ["Temp", "Cache", "Code Cache", "GPUCache", "DawnGraphiteCache", "DawnWebGPUCache", "CacheStorage", "ScriptCache", "ShaderCache",
            "GrShaderCache", "GraphiteDawnCache", "component_crx_cache", "BrowserMetrics", "Data", "Logs", "CachedData", "Download", "ReportArchive", "ReportQueue",
            "CrashDumps", "WER", "LiveKernelReports", "Minidump", "DXCache", "GLCache", "D3DSCache", "DxCache", "Prefetch"];
        return ok.Contains(leaf, StringComparer.OrdinalIgnoreCase) || leaf.StartsWith("webcache", StringComparison.OrdinalIgnoreCase);
    }

    const string VolumeCaches = @"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VolumeCaches";
    const string Flag = "StateFlags0777";
    // Fora da limpeza automática: pasta Downloads do usuário, Windows.old (impede voltar versão) e arquivos de reset.
    static readonly string[] CleanmgrSkip = ["DownloadsFolder", "Previous Installations", "Windows ESD installation files", "Windows Upgrade Log Files"];

    static int RunCleanmgr(Action<string> log) {
        using (var key = Registry.LocalMachine.OpenSubKey(VolumeCaches, true)) {
            if (key == null) { log("  Registro do cleanmgr não encontrado."); return -1; }
            int count = 0;
            foreach (var name in key.GetSubKeyNames()) {
                using var sub = key.OpenSubKey(name, true);
                if (sub == null) continue;
                if (CleanmgrSkip.Contains(name, StringComparer.OrdinalIgnoreCase)) { sub.DeleteValue(Flag, false); continue; }
                sub.SetValue(Flag, 2, RegistryValueKind.DWord); count++;
            }
            log($"  {count} categorias marcadas.");
        }
        return Run("cleanmgr.exe", "/sagerun:777", 60 * 60_000);
    }

    static int Run(string exe, string args, int timeoutMs = 120_000) {
        try {
            var file = Path.IsPathRooted(exe) ? exe : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), exe);
            if (exe == "powershell.exe") file = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), @"WindowsPowerShell\v1.0\powershell.exe");
            using var p = Process.Start(new ProcessStartInfo(file, args) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true });
            if (p == null) return -1;
            p.OutputDataReceived += (_, _) => { }; p.ErrorDataReceived += (_, _) => { };
            p.BeginOutputReadLine(); p.BeginErrorReadLine();
            if (!p.WaitForExit(timeoutMs)) { try { p.Kill(true); } catch { } return -2; }
            return p.ExitCode;
        } catch { return -1; }
    }

    static long Free() { try { return new DriveInfo("C").AvailableFreeSpace; } catch { return 0; } }
    public static string Fmt(long b) => Math.Abs(b) >= 1L << 30 ? $"{b / (double)(1L << 30):N2} GB" : $"{b / (double)(1L << 20):N1} MB";

    [DllImport("shell32.dll", CharSet = CharSet.Unicode)]
    static extern int SHEmptyRecycleBin(IntPtr hwnd, string? root, uint flags);

    // ---------------------------------------------------------------- teste sintético

    public static void Test(string output) {
        var root = Path.Combine(AppContext.BaseDirectory, "FullCleanFixture-" + Guid.NewGuid().ToString("N"));
        var temp = Directory.CreateDirectory(Path.Combine(root, "Temp")).FullName;
        var outside = Directory.CreateDirectory(Path.Combine(root, "Keep")).FullName;
        string Make(string p, bool old = true) { Directory.CreateDirectory(Path.GetDirectoryName(p)!); File.WriteAllText(p, "x"); if (old) { var t = DateTime.UtcNow.AddDays(-2); File.SetCreationTimeUtc(p, t); File.SetLastWriteTimeUtc(p, t); } return p; }
        var a = Make(Path.Combine(temp, "a.tmp"));
        var nested = Make(Path.Combine(temp, @"sub\deep\b.log"));
        var fresh = Make(Path.Combine(temp, "fresh.tmp"), false);
        var locked = Make(Path.Combine(temp, "locked.tmp"));
        var keep = Make(Path.Combine(outside, "important.txt"));
        Directory.SetLastWriteTimeUtc(Path.Combine(temp, @"sub\deep"), DateTime.UtcNow.AddDays(-2));
        Directory.SetLastWriteTimeUtc(Path.Combine(temp, "sub"), DateTime.UtcNow.AddDays(-2));
        // Junction dentro do Temp apontando para fora: o destino não pode ser tocado.
        var link = Path.Combine(temp, "link");
        Process.Start(new ProcessStartInfo("cmd.exe", $"/c mklink /J \"{link}\" \"{outside}\"") { CreateNoWindow = true, UseShellExecute = false })!.WaitForExit();
        var stats = new FullCleanStats();
        bool blockedRoot = !Allowed(@"C:\") && !Allowed(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile)) && !Allowed(outside);
        using (new FileStream(locked, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) Wipe(temp, stats, TimeSpan.FromHours(1));
        Wipe(outside, stats, TimeSpan.Zero); // "Keep" não é pasta permitida: nada acontece.
        bool ok = !File.Exists(a) && !File.Exists(nested) && !Directory.Exists(Path.Combine(temp, "sub")) && File.Exists(fresh) && File.Exists(locked)
                  && File.Exists(keep) && !Directory.Exists(link) && Directory.Exists(temp) && blockedRoot && stats.Files == 2;
        File.WriteAllText(output, $"PASS={ok}; removed={stats.Files}; skipped={stats.Skipped}; blockedRoot={blockedRoot}; keep={File.Exists(keep)}; fresh={File.Exists(fresh)}; locked={File.Exists(locked)}; fixture={root}");
    }
}
