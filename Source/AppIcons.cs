using System.IO;
using System.Diagnostics;
using System.Windows.Media;
using System.Windows.Interop;
using System.Windows.Media.Imaging;
using System.Runtime.InteropServices;
using Microsoft.Win32;

namespace Optimize;
internal static class AppIcons {
    [DllImport("shell32.dll",CharSet=CharSet.Unicode)]
    static extern uint ExtractIconEx(string file,int index,IntPtr[]? large,IntPtr[]? small,uint count);
    [DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr icon);
    static readonly Dictionary<string,ImageSource?> cache=new(StringComparer.OrdinalIgnoreCase);
    static readonly string local=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    static readonly string pf=Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);
    static readonly string pf86=Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86);
    public static ImageSource? Get(string app){
        if(cache.TryGetValue(app,out var value))return value;
        string[] names=app switch {
            "Chrome"=>["chrome"],"Edge"=>["msedge"],"Opera GX"=>["opera","opera_gx"],"VS Code"=>["Code"],"Discord"=>["Discord"],"Discord PTB"=>["DiscordPTB"],"Discord Canary"=>["DiscordCanary"],"Obsidian"=>["Obsidian"],"GitHub Desktop"=>["GitHubDesktop"],"Spotify"=>["Spotify"],"Steam"=>["steam"],"Epic Games"=>["EpicGamesLauncher"],"Streamlabs"=>["Streamlabs Desktop","Streamlabs OBS"],"Cursor"=>["Cursor"],_=>[]
        };
        var paths=new List<string>();
        foreach(var name in names){
            try{foreach(var p in Process.GetProcessesByName(name))using(p){if(p.MainWindowHandle!=IntPtr.Zero&&p.MainModule?.FileName is string path)paths.Add(path);}}catch{}
            foreach(var hive in new[]{Registry.CurrentUser,Registry.LocalMachine}){
                try{using var key=hive.OpenSubKey(@"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\"+name+".exe");if(key?.GetValue(null) is string path)paths.Add(path.Trim('"'));}catch{}
            }
        }
        switch(app){
            case "Chrome":paths.AddRange([Path.Combine(pf,@"Google\Chrome\Application\chrome.exe"),Path.Combine(pf86,@"Google\Chrome\Application\chrome.exe"),Path.Combine(local,@"Google\Chrome\Application\chrome.exe")]);break;
            case "Edge":paths.Add(Path.Combine(pf86,@"Microsoft\Edge\Application\msedge.exe"));break;
            case "Opera GX":paths.AddRange([Path.Combine(local,@"Programs\Opera GX\launcher.exe"),Path.Combine(pf,@"Opera GX\launcher.exe"),Path.Combine(pf86,@"Opera GX\launcher.exe")]);break;
            case "VS Code":paths.AddRange([Path.Combine(local,@"Programs\Microsoft VS Code\Code.exe"),Path.Combine(pf,@"Microsoft VS Code\Code.exe")]);break;
            case "Obsidian":paths.Add(Path.Combine(local,@"Obsidian\Obsidian.exe"));break;
            case "Steam":paths.Add(Path.Combine(pf86,@"Steam\steam.exe"));break;
        }
        foreach(var path in paths.Distinct(StringComparer.OrdinalIgnoreCase)){
            try{
                if(!Path.IsPathFullyQualified(path)||path.StartsWith(@"\\")||!path.EndsWith(".exe",StringComparison.OrdinalIgnoreCase)||!File.Exists(path)||!Cleaner.SafePath(path))continue;
                var handles=new IntPtr[1];
                try{if(ExtractIconEx(path,0,null,handles,1)>0&&handles[0]!=IntPtr.Zero){var bmp=Imaging.CreateBitmapSourceFromHIcon(handles[0],System.Windows.Int32Rect.Empty,BitmapSizeOptions.FromWidthAndHeight(20,20));bmp.Freeze();cache[app]=bmp;return bmp;}}
                finally{if(handles[0]!=IntPtr.Zero)DestroyIcon(handles[0]);}
            }catch{}
        }
        cache[app]=null;return null;
    }
}