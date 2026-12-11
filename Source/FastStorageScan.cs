using System.IO;
using System.IO.Enumeration;
using System.Collections.Concurrent;
using System.Diagnostics;

namespace Optimize;
internal static class FastStorageScan {
    const int MaxFolders=250000,MaxLargest=1000;
    sealed record Entry(string Name,FileAttributes Attributes,long Length,DateTime Modified);
    sealed class Worker {
        public long Bytes,Files;
        public int Skipped;
        public readonly Dictionary<string,(long Bytes,long Count)> Types=new(StringComparer.OrdinalIgnoreCase);
        public readonly PriorityQueue<StorageFile,long> Largest=new();
        public void Add(StorageNode node,Entry entry,StorageIndex index){
            long size=entry.Length;node.DirectBytes+=size;node.DirectFiles++;Bytes+=size;Files++;index.Add(node,entry.Name,size,entry.Modified);
            string ext=Path.GetExtension(entry.Name).ToLowerInvariant();
            if(ext.Length==0)ext="(sem extensão)";
            if(!Types.ContainsKey(ext)&&Types.Count>=4096)ext="(outras extensões)";
            Types.TryGetValue(ext,out var stat);Types[ext]=(stat.Bytes+size,stat.Count+1);
            if(Largest.Count<MaxLargest||Largest.TryPeek(out _,out long min)&&size>min){
                Largest.Enqueue(new(Path.Combine(node.Path,entry.Name),size,entry.Modified),size);
                if(Largest.Count>MaxLargest)Largest.Dequeue();
            }
        }
    }
    public static StorageResult Run(string path,CancellationToken token,IProgress<StorageProgress>? progress=null,int workers=0){
        path=Path.GetFullPath(path);
        if(!Directory.Exists(path)||!Cleaner.SafePath(path))throw new IOException("Caminho indisponível ou contém link/reparse point.");
        var sw=Stopwatch.StartNew();var root=new StorageNode(path,null);var index=new StorageIndex();
        int count=workers==0?Math.Clamp(Environment.ProcessorCount/4,2,4):Math.Clamp(workers,1,4);
        var states=Enumerable.Range(0,count).Select(_=>new Worker()).ToArray();
        var pending=new ConcurrentQueue<StorageNode>();pending.Enqueue(root);
        using var ready=new SemaphoreSlim(1);
        int unfinished=1,dirs=1,limited=0;long reportedBytes=0,reportedFiles=0,last=0;int reportedSkipped=0;
        var opts=new EnumerationOptions{IgnoreInaccessible=false,AttributesToSkip=0,RecurseSubdirectories=false,ReturnSpecialDirectories=false,BufferSize=16384};
        void Work(Worker state){
            while(!token.IsCancellationRequested){
                if(!ready.Wait(30)) {if(Volatile.Read(ref unfinished)==0)break;continue;}
                if(!pending.TryDequeue(out var node))continue;
                long b0=state.Bytes,f0=state.Files;int s0=state.Skipped;
                try{
                    // Retain the original ancestor/reparse validation at every directory.
                    if(!Cleaner.SafePath(node.Path)){state.Skipped++;continue;}
                    var entries=new FileSystemEnumerable<Entry>(node.Path,(ref FileSystemEntry e)=>new(e.FileName.ToString(),e.Attributes,e.IsDirectory?0:e.Length,e.LastWriteTimeUtc.UtcDateTime),opts);
                    foreach(var entry in entries){
                        if(token.IsCancellationRequested)break;
                        if((entry.Attributes&FileAttributes.ReparsePoint)!=0){state.Skipped++;continue;}
                        if((entry.Attributes&FileAttributes.Directory)!=0){
                            int next=Interlocked.Increment(ref dirs);
                            if(next>MaxFolders){Interlocked.Decrement(ref dirs);Interlocked.Exchange(ref limited,1);state.Skipped++;continue;}
                            var child=new StorageNode(Path.Combine(node.Path,entry.Name),node);
                            node.Children.Add(child);
                            Interlocked.Increment(ref unfinished);pending.Enqueue(child);ready.Release();
                        }else state.Add(node,entry,index);
                    }
                }catch{state.Skipped++;}
                finally{
                    Interlocked.Add(ref reportedBytes,state.Bytes-b0);Interlocked.Add(ref reportedFiles,state.Files-f0);Interlocked.Add(ref reportedSkipped,state.Skipped-s0);
                    Interlocked.Decrement(ref unfinished);
                    long now=sw.ElapsedMilliseconds,prev=Volatile.Read(ref last);
                    if(now-prev>=150&&Interlocked.CompareExchange(ref last,now,prev)==prev)
                        progress?.Report(new(Interlocked.Read(ref reportedFiles),Volatile.Read(ref dirs),Interlocked.Read(ref reportedBytes),Volatile.Read(ref reportedSkipped),node.Path));
                }
            }
        }
        Parallel.ForEach(states,new ParallelOptions{MaxDegreeOfParallelism=count},Work);
        var order=new List<StorageNode>(dirs);var walk=new Stack<StorageNode>();walk.Push(root);
        while(walk.Count>0){var n=walk.Pop();order.Add(n);foreach(var c in n.Children)walk.Push(c);}
        for(int i=order.Count-1;i>=0;i--){var n=order[i];n.Bytes=n.DirectBytes;n.Files=n.DirectFiles;foreach(var c in n.Children){n.Bytes+=c.Bytes;n.Files+=c.Files;}}
        var largest=states.SelectMany(x=>x.Largest.UnorderedItems.Select(y=>y.Element)).OrderByDescending(x=>x.Bytes).ThenBy(x=>x.Path,StringComparer.OrdinalIgnoreCase).Take(MaxLargest).ToList();
        var types=states.SelectMany(x=>x.Types).GroupBy(x=>x.Key,StringComparer.OrdinalIgnoreCase).Select(g=>new StorageType(g.Key,g.Sum(x=>x.Value.Bytes),g.Sum(x=>x.Value.Count))).OrderByDescending(x=>x.Bytes).ToList();
        int skipped=states.Sum(s=>s.Skipped);bool cancelled=token.IsCancellationRequested;
        progress?.Report(new(root.Files,dirs,root.Bytes,skipped,path));
        return new(root,largest,types,dirs,skipped,limited!=0||cancelled||skipped>0,cancelled,sw.Elapsed){IndexedFiles=index.Count};
    }
    public static void Test(string output){
        string root=Path.Combine(AppContext.BaseDirectory,"FastStorageFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        for(int i=0;i<8;i++){var dir=Directory.CreateDirectory(Path.Combine(root,"d"+i)).FullName;for(int j=0;j<20;j++)File.WriteAllBytes(Path.Combine(dir,$"f{j}.bin"),new byte[100+i*20+j]);}
        File.WriteAllBytes(Path.Combine(root,"base.txt"),new byte[100]);
        var outside=Directory.CreateDirectory(root+"-outside").FullName;File.WriteAllBytes(Path.Combine(outside,"not-counted.bin"),new byte[7777]);
        bool linkMade=false;try{Directory.CreateSymbolicLink(Path.Combine(root,"link"),outside);linkMade=true;}catch{}
        var slow=StorageScan.Run(root,CancellationToken.None);var fast=Run(root,CancellationToken.None,null,4);
        using var stop=new CancellationTokenSource();stop.Cancel();var cancelled=Run(root,stop.Token,null,4);
        bool totals=slow.Root.Bytes==fast.Root.Bytes&&slow.Root.Files==fast.Root.Files&&slow.Folders==fast.Folders&&slow.Skipped==fast.Skipped;
        bool tree=slow.Root.Children.OrderBy(n=>n.Name).Select(n=>(n.Name,n.Bytes,n.Files)).SequenceEqual(fast.Root.Children.OrderBy(n=>n.Name).Select(n=>(n.Name,n.Bytes,n.Files)));
        bool types=slow.Types.OrderBy(t=>t.Extension).SequenceEqual(fast.Types.OrderBy(t=>t.Extension));
        bool ranks=slow.Largest.Select(f=>f.Bytes).SequenceEqual(fast.Largest.Select(f=>f.Bytes));
        bool ok=totals&&tree&&types&&ranks&&cancelled.Cancelled&&(!linkMade||fast.Skipped>0);
        File.WriteAllText(output,$"PASS={ok}; Totals={totals}; Tree={tree}; Types={types}; Ranking={ranks}; Cancelled={cancelled.Cancelled}; LinkCreated={linkMade}; Skipped={fast.Skipped}; Bytes={fast.Root.Bytes}; Files={fast.Root.Files}; Fixture={root}");
    }
}