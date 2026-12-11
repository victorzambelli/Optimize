using System.IO;
using System.Diagnostics;

namespace Optimize;
internal sealed class StorageNode {
    public string Path {get;}
    public string Name {get;}
    public StorageNode? Parent {get;}
    public List<StorageNode> Children {get;}=[];
    public long Bytes, DirectBytes, Files, DirectFiles;
    public List<IndexedFile>? Entries;
    public StorageNode(string path,StorageNode? parent){Path=path;Parent=parent;Name=System.IO.Path.GetFileName(System.IO.Path.TrimEndingDirectorySeparator(path));if(Name.Length==0)Name=path;}
}
internal readonly record struct IndexedFile(string Name,long Bytes,DateTime Modified);
internal record StorageFile(string Path,long Bytes,DateTime Modified);
internal record StorageType(string Extension,long Bytes,long Files);
internal record StorageProgress(long Files,int Folders,long Bytes,int Skipped,string Path);
internal record StorageResult(StorageNode Root,List<StorageFile> Largest,List<StorageType> Types,int Folders,int Skipped,bool Partial,bool Cancelled,TimeSpan Elapsed) { public long IndexedFiles {get;init;} public bool IndexLimited => IndexedFiles<Root.Files; }
internal static class StorageScan {
    const int MaxFolders=250000, MaxLargest=1000;
    public static StorageResult Run(string path,CancellationToken token,IProgress<StorageProgress>? progress=null){
        path=Path.GetFullPath(path);
        if(!Directory.Exists(path)||!Cleaner.SafePath(path))throw new IOException("Caminho indisponível ou contém link/reparse point.");
        var root=new StorageNode(path,null);var index=new StorageIndex();
        var stack=new Stack<StorageNode>();stack.Push(root);
        var queue=new PriorityQueue<StorageFile,long>();
        var types=new Dictionary<string,(long Bytes,long Count)>(StringComparer.OrdinalIgnoreCase);
        var sw=Stopwatch.StartNew();long last=0,bytes=0,files=0;int dirs=1,skipped=0;bool limited=false,cancelled=false;
        while(stack.Count>0){
            if(token.IsCancellationRequested){cancelled=true;break;}
            var node=stack.Pop();
            try{
                if(!Cleaner.SafePath(node.Path)){skipped++;continue;}
                foreach(var entry in new DirectoryInfo(node.Path).EnumerateFileSystemInfos("*",new EnumerationOptions{IgnoreInaccessible=false,AttributesToSkip=0,RecurseSubdirectories=false,ReturnSpecialDirectories=false})){
                    if(token.IsCancellationRequested){cancelled=true;break;}
                    try{
                        var attr=entry.Attributes;
                        if((attr&FileAttributes.ReparsePoint)!=0){skipped++;continue;}
                        if((attr&FileAttributes.Directory)!=0){
                            if(dirs>=MaxFolders){limited=true;skipped++;continue;}
                            var child=new StorageNode(entry.FullName,node);node.Children.Add(child);stack.Push(child);dirs++;continue;
                        }
                        if(entry is not FileInfo file)continue;
                        long size=file.Length;node.DirectBytes+=size;node.DirectFiles++;bytes+=size;files++;index.Add(node,file.Name,size,file.LastWriteTimeUtc);
                        string ext=file.Extension.ToLowerInvariant();if(ext.Length==0)ext="(sem extensão)";
                        if(!types.ContainsKey(ext)&&types.Count>=4096)ext="(outras extensões)";
                        types.TryGetValue(ext,out var stat);types[ext]=(stat.Bytes+size,stat.Count+1);
                        if(queue.Count<MaxLargest||queue.TryPeek(out _,out long min)&&size>min){
                            queue.Enqueue(new(file.FullName,size,file.LastWriteTimeUtc),size);if(queue.Count>MaxLargest)queue.Dequeue();
                        }
                    }catch{skipped++;}
                    if(sw.ElapsedMilliseconds-last>=150){last=sw.ElapsedMilliseconds;progress?.Report(new(files,dirs,bytes,skipped,node.Path));}
                }
            }catch{skipped++;}
            if(cancelled)break;
        }
        // Children are aggregated bottom-up without recursion.
        var order=new List<StorageNode>(dirs);var walk=new Stack<StorageNode>();walk.Push(root);
        while(walk.Count>0){var n=walk.Pop();order.Add(n);foreach(var c in n.Children)walk.Push(c);}
        for(int i=order.Count-1;i>=0;i--){var n=order[i];n.Bytes=n.DirectBytes;n.Files=n.DirectFiles;foreach(var c in n.Children){n.Bytes+=c.Bytes;n.Files+=c.Files;}}
        var largest=queue.UnorderedItems.Select(x=>x.Element).OrderByDescending(x=>x.Bytes).ToList();
        progress?.Report(new(files,dirs,bytes,skipped,path));
        return new(root,largest,types.Select(x=>new StorageType(x.Key,x.Value.Bytes,x.Value.Count)).OrderByDescending(x=>x.Bytes).ToList(),dirs,skipped,limited||cancelled||skipped>0,cancelled,sw.Elapsed){IndexedFiles=index.Count};
    }
    public static void Test(string output){
        string root=Path.Combine(AppContext.BaseDirectory,"StorageFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var a=Directory.CreateDirectory(Path.Combine(root,"A")).FullName;var b=Directory.CreateDirectory(Path.Combine(a,"B")).FullName;
        File.WriteAllBytes(Path.Combine(root,"base.txt"),new byte[100]);File.WriteAllBytes(Path.Combine(a,"large.bin"),new byte[900]);File.WriteAllBytes(Path.Combine(b,"small.txt"),new byte[200]);
        var result=Run(root,CancellationToken.None);
        using var cancel=new CancellationTokenSource();cancel.Cancel();var stopped=Run(root,cancel.Token);
        bool ok=result.Root.Bytes==1200&&result.Root.Files==3&&result.Root.Children[0].Bytes==1100&&result.Largest[0].Bytes==900&&result.Types.Sum(x=>x.Bytes)==1200&&stopped.Cancelled;
        File.WriteAllText(output,$"PASS={ok}; Bytes={result.Root.Bytes}; Files={result.Root.Files}; Folders={result.Folders}; Cancelled={stopped.Cancelled}; Fixture={root}");
    }
}