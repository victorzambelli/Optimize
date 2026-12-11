using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
namespace Optimize;
internal readonly record struct FileIdentity(ulong Volume,ulong Low,ulong High,long Created,long Changed);
internal static class SafeDeletion {
    [StructLayout(LayoutKind.Sequential)]
    struct NativeId {public ulong Volume,Low,High;}
    [DllImport("kernel32.dll",EntryPoint="GetFileInformationByHandleEx",SetLastError=true)]
    static extern bool IdInfo(SafeFileHandle h,int kind,out NativeId value,uint size);
    static bool TryIdentity(SafeFileHandle h,out FileIdentity identity){
        identity=default;
        if(!IdInfo(h,18,out var id,(uint)Marshal.SizeOf<NativeId>())||!BasicInfo(h,0,out var b,(uint)Marshal.SizeOf<Basic>()))return false;
        identity=new(id.Volume,id.Low,id.High,b.Creation,b.Change);return true;
    }
    public static bool Snapshot(Rule rule,FileInfo f,out Candidate? candidate){
        candidate=null;
        using var h=CreateFileW(f.FullName,0x80,7,IntPtr.Zero,3,0x00200000,IntPtr.Zero);
        if(h.IsInvalid||!StandardInfo(h,1,out var s,(uint)Marshal.SizeOf<Standard>())||s.Directory!=0||s.DeletePending!=0||s.NumberOfLinks!=1||s.EndOfFile!=f.Length||
           !BasicInfo(h,0,out var b,(uint)Marshal.SizeOf<Basic>())||b.Write!=f.LastWriteTimeUtc.ToFileTimeUtc()||!TryIdentity(h,out var id))return false;
        if((b.Attributes&(uint)(FileAttributes.ReparsePoint|FileAttributes.Directory|FileAttributes.ReadOnly|FileAttributes.System|FileAttributes.Offline|FileAttributes.Encrypted))!=0)return false;
        candidate=new(rule,f.FullName,s.EndOfFile,f.LastWriteTimeUtc,id);return true;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct Standard {public long AllocationSize,EndOfFile;public uint NumberOfLinks;public byte DeletePending,Directory;}
    [StructLayout(LayoutKind.Sequential)]
    struct Basic {public long Creation,Access,Write,Change;public uint Attributes;}
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateFileW(string path,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [DllImport("kernel32.dll",EntryPoint="GetFileInformationByHandleEx",SetLastError=true)]
    static extern bool StandardInfo(SafeFileHandle h,int kind,out Standard value,uint size);
    [DllImport("kernel32.dll",EntryPoint="GetFileInformationByHandleEx",SetLastError=true)]
    static extern bool BasicInfo(SafeFileHandle h,int kind,out Basic value,uint size);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern uint GetFinalPathNameByHandleW(SafeFileHandle h,StringBuilder path,uint capacity,uint flags);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern bool SetFileInformationByHandle(SafeFileHandle h,int kind,ref int value,uint size);
    public static bool TryDelete(Rule rule,Candidate candidate,CancellationToken token){
        if(token.IsCancellationRequested||!Cleaner.SafePath(candidate.Path))return false;
        // Exclusive handle, metadata and DELETE access only. No deletion flag during opening.
        using var h=CreateFileW(candidate.Path,0x10080,0,IntPtr.Zero,3,0x00200000,IntPtr.Zero);
        if(h.IsInvalid||!TryIdentity(h,out var id)||id!=candidate.Identity)return false;
        var final=new StringBuilder(32768);
        uint count=GetFinalPathNameByHandleW(h,final,(uint)final.Capacity,0);
        if(count==0||count>=final.Capacity)return false;
        string resolved=final.ToString(),expected=@"\\?\"+Path.GetFullPath(candidate.Path);
        if(!string.Equals(resolved,expected,StringComparison.OrdinalIgnoreCase))return false;
        if(!StandardInfo(h,1,out var s,(uint)Marshal.SizeOf<Standard>())||s.Directory!=0||s.DeletePending!=0||s.NumberOfLinks!=1||s.EndOfFile!=candidate.Bytes)return false;
        if(!BasicInfo(h,0,out var b,(uint)Marshal.SizeOf<Basic>())||b.Write!=candidate.Written.ToFileTimeUtc())return false;
        var forbidden=FileAttributes.Directory|FileAttributes.ReparsePoint|FileAttributes.ReadOnly|FileAttributes.System|FileAttributes.Offline|FileAttributes.Encrypted;
        if((b.Attributes&(uint)forbidden)!=0)return false;
        long cutoff=DateTime.UtcNow.AddDays(-rule.Days).ToFileTimeUtc();
        if(b.Creation>cutoff||b.Write>cutoff||(rule.Temp&&(b.Access>cutoff||(b.Attributes&(uint)FileAttributes.Hidden)!=0)))return false;
        if(token.IsCancellationRequested||Cleaner.Busy(rule)||!Cleaner.SafePath(candidate.Path))return false;
        // Mark the validated handle for deletion, not a newly resolved path.
        int delete=1;
        return SetFileInformationByHandle(h,4,ref delete,4);
    }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CreateHardLinkW(string name,string existing,IntPtr security);
    public static void Test(string output){
        string root=Path.Combine(AppContext.BaseDirectory,"DeletionFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var rule=new Rule("fixture",root,[],2);var old=DateTime.UtcNow.AddDays(-10);
        string Make(string name){var path=Path.Combine(root,name);File.WriteAllText(path,"synthetic");File.SetCreationTimeUtc(path,old);File.SetLastWriteTimeUtc(path,old);return path;}
        var valid=Make("data_0");var shared=Make("data_1");var alias=Path.Combine(root,"protected.txt");
        bool link=CreateHardLinkW(alias,shared,IntPtr.Zero);
        var changed=Make("data_2");var replaced=Make("data_3");var g=Cleaner.Scan(rule);
        File.Move(replaced,Path.Combine(root,"original.txt"));Make("data_3");
        File.AppendAllText(changed," modified");
        var result=Cleaner.Clean([g]);
        bool ok=link&&result.Removed==1&&!File.Exists(valid)&&File.Exists(shared)&&File.Exists(alias)&&File.Exists(changed)&&File.Exists(replaced)&&File.Exists(Path.Combine(root,"original.txt"))&&File.ReadAllText(alias)=="synthetic";
        File.WriteAllText(output,$"PASS={ok}; Removed={result.Removed}; Skipped={result.Skipped}; HardlinkPreserved={File.Exists(shared)&&File.Exists(alias)}; ChangedPreserved={File.Exists(changed)}; ReplacementPreserved={File.Exists(replaced)}; Fixture={root}");
    }
}