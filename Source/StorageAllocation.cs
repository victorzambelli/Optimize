using System.IO;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using System.Diagnostics;

namespace Optimize;
internal record AllocationResult(long Entries,long Logical,long Allocated,long SharedExcluded,long Aliases,long Skipped,long TotalIndexed,bool Cancelled,TimeSpan Elapsed);
internal static class StorageAllocation {
    [StructLayout(LayoutKind.Sequential)]
    struct Standard {public long AllocationSize,EndOfFile;public uint NumberOfLinks;public byte DeletePending,Directory;}
    [StructLayout(LayoutKind.Sequential)]
    struct Identity {public ulong Volume,Low,High;}
    [StructLayout(LayoutKind.Sequential)]
    struct Basic {public long Creation,Access,Write,Change;public uint Attributes;}
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern SafeFileHandle CreateFileW(string path,uint access,uint share,IntPtr security,uint disposition,uint flags,IntPtr template);
    [DllImport("kernel32.dll",EntryPoint="GetFileInformationByHandleEx",SetLastError=true)]
    static extern bool StandardInfo(SafeFileHandle h,int kind,out Standard value,uint size);
    [DllImport("kernel32.dll",EntryPoint="GetFileInformationByHandleEx",SetLastError=true)]
    static extern bool IdInfo(SafeFileHandle h,int kind,out Identity value,uint size);
    [DllImport("kernel32.dll",EntryPoint="GetFileInformationByHandleEx",SetLastError=true)]
    static extern bool BasicInfo(SafeFileHandle h,int kind,out Basic value,uint size);
    public static AllocationResult Run(StorageNode root,CancellationToken token,IProgress<string>? progress=null){
        var sw=Stopwatch.StartNew();var seen=new HashSet<(ulong,ulong,ulong)>();
        var stack=new Stack<StorageNode>();stack.Push(root);
        long entries=0,logical=0,allocated=0,excluded=0,aliases=0,skipped=0,indexed=0,last=0;
        // Metadata-only handle; no read/write content rights, no following final reparse point.
        while(stack.Count>0&&!token.IsCancellationRequested){
            var node=stack.Pop();
            foreach(var c in node.Children)stack.Push(c);
            if(node.Entries==null)continue;
            indexed+=node.Entries.Count;
            if(!Cleaner.SafePath(node.Path)){skipped+=node.Entries.Count;continue;}
            foreach(var f in node.Entries){
                if(token.IsCancellationRequested)break;
                try{
                    string path=Path.Combine(node.Path,f.Name);
                    using var h=CreateFileW(path,0x80,7,IntPtr.Zero,3,0x00200000,IntPtr.Zero);
                    if(h.IsInvalid||!BasicInfo(h,0,out var b,(uint)Marshal.SizeOf<Basic>())||
                       (b.Attributes&((uint)FileAttributes.ReparsePoint|(uint)FileAttributes.Offline|(uint)FileAttributes.Directory))!=0||
                       !StandardInfo(h,1,out var s,(uint)Marshal.SizeOf<Standard>())||s.Directory!=0||s.DeletePending!=0||
                       s.EndOfFile!=f.Bytes||b.Write!=f.Modified.ToFileTimeUtc()||s.AllocationSize<0||
                       !IdInfo(h,18,out var id,(uint)Marshal.SizeOf<Identity>())){skipped++;continue;}
                    entries++;logical+=s.EndOfFile;
                    if(!seen.Add((id.Volume,id.Low,id.High))){aliases++;excluded+=s.AllocationSize;}
                    else allocated+=s.AllocationSize;
                }catch{skipped++;}
                if(sw.ElapsedMilliseconds-last>=250){last=sw.ElapsedMilliseconds;progress?.Report($"Metadados NTFS · {entries:N0} verificados · {skipped:N0} ignorados");}
            }
        }
        return new(entries,logical,allocated,excluded,aliases,skipped,indexed,token.IsCancellationRequested,sw.Elapsed);
    }
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
    static extern bool CreateHardLinkW(string name,string existing,IntPtr security);
    public static void Test(string output){
        string root=Path.Combine(AppContext.BaseDirectory,"AllocationFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var file=Path.Combine(root,"a.bin");File.WriteAllBytes(file,new byte[8193]);
        bool link=CreateHardLinkW(Path.Combine(root,"alias.bin"),file,IntPtr.Zero);
        var scan=StorageScan.Run(root,CancellationToken.None);var result=Run(scan.Root,CancellationToken.None);
        using var stop=new CancellationTokenSource();stop.Cancel();var cancelled=Run(scan.Root,stop.Token);
        bool ok=link&&result.Entries==2&&result.Aliases==1&&result.Logical==16386&&result.Allocated>=8193&&result.SharedExcluded==result.Allocated&&result.Skipped==0&&cancelled.Cancelled;
        File.WriteAllText(output,$"PASS={ok}; Link={link}; Entries={result.Entries}; Logical={result.Logical}; Allocated={result.Allocated}; Aliases={result.Aliases}; Excluded={result.SharedExcluded}; Skipped={result.Skipped}; Cancelled={cancelled.Cancelled}; Fixture={root}");
    }
}