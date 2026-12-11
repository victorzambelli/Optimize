using System.IO;
using System.Security.Cryptography;
namespace Optimize;
internal record StorageDuplicate(string Digest,List<StorageFile> Files);
internal record DuplicateResult(List<StorageDuplicate> Groups,int Checked,int Skipped,long ReadBytes,bool Limited,bool Cancelled);
internal static class StorageExtras {
    // Bounded opt-in content verification across the entire retained index.
    const long Budget=2L*1024*1024*1024;
    const int MaxFiles=2000;
    public static DuplicateResult Duplicates(StorageResult source,CancellationToken token,IProgress<string>? progress=null){
        IEnumerable<(StorageNode Node,IndexedFile File)> Entries(){
            var stack=new Stack<StorageNode>();stack.Push(source.Root);
            while(stack.Count>0){
                if(token.IsCancellationRequested)yield break;
                var node=stack.Pop();
                if(node.Entries!=null)foreach(var f in node.Entries){if(token.IsCancellationRequested)yield break;yield return (node,f);}
                foreach(var child in node.Children)stack.Push(child);
            }
        }
        var counts=new Dictionary<long,int>();
        foreach(var entry in Entries()){
            long size=entry.File.Bytes;if(size<=0)continue;
            counts.TryGetValue(size,out var count);counts[size]=count+1;
        }
        var quotas=new Dictionary<long,int>();long reserved=0,totalCandidates=0;int slots=MaxFiles;
        foreach(var pair in counts.Where(x=>x.Value>1).OrderByDescending(x=>x.Key)){
            totalCandidates+=pair.Value;
            if(slots<2||pair.Key>Budget/2)continue;
            int take=(int)Math.Min(Math.Min(pair.Value,slots),(Budget-reserved)/pair.Key);
            if(take<2)continue;
            quotas[pair.Key]=take;slots-=take;reserved+=pair.Key*take;
        }
        var candidates=new List<StorageFile>();
        foreach(var entry in Entries()){
            var f=entry.File;
            if(!quotas.TryGetValue(f.Bytes,out int left)||left<=0)continue;
            quotas[f.Bytes]=left-1;candidates.Add(new(Path.Combine(entry.Node.Path,f.Name),f.Bytes,f.Modified));
        }
        var hits=new Dictionary<(long,string),List<StorageFile>>();int checkedCount=0,skipped=0,attempted=0;long read=0;bool limited=source.IndexLimited||source.Partial||totalCandidates>candidates.Count;
        var buffer=new byte[128*1024];
        foreach(var f in candidates){
            if(token.IsCancellationRequested)break;
            if(attempted>=MaxFiles||f.Bytes>Budget-read){limited=true;skipped++;continue;}
            attempted++;
            try{
                var info=new FileInfo(f.Path);
                if(!info.Exists||info.Length!=f.Bytes||info.LastWriteTimeUtc!=f.Modified||!Cleaner.SafePath(f.Path)||(info.Attributes&(FileAttributes.Offline|FileAttributes.ReparsePoint|FileAttributes.Encrypted))!=0){skipped++;continue;}
                using var input=new FileStream(f.Path,FileMode.Open,FileAccess.Read,FileShare.Read,buffer.Length,FileOptions.SequentialScan);
                using var hash=IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
                int n;long size=0;
                while((n=input.Read(buffer,0,(int)Math.Min(buffer.Length,Budget-read)))>0){token.ThrowIfCancellationRequested();hash.AppendData(buffer,0,n);read+=n;size+=n;}
                info.Refresh();if(size!=f.Bytes||info.LastWriteTimeUtc!=f.Modified){skipped++;continue;}
                var key=(size,Convert.ToHexString(hash.GetHashAndReset()));if(!hits.TryGetValue(key,out var group))hits[key]=group=[];group.Add(f);checkedCount++;
            }catch(OperationCanceledException){break;}catch{skipped++;}
            if(attempted%16==0||attempted==candidates.Count)progress?.Report($"Duplicatas · {checkedCount} arquivos verificados · {skipped} ignorados");
        }
        return new(hits.Where(x=>x.Value.Count>1).Select(x=>new StorageDuplicate(x.Key.Item2,x.Value)).OrderByDescending(g=>g.Files[0].Bytes).ToList(),checkedCount,skipped,read,limited,token.IsCancellationRequested);
    }
    public static List<StorageFile> KnownCaches(StorageResult source,CancellationToken token){
        string root=System.IO.Path.TrimEndingDirectorySeparator(source.Root.Path)+System.IO.Path.DirectorySeparatorChar;
        var matches=new Dictionary<string,StorageFile>(StringComparer.OrdinalIgnoreCase);
        foreach(var r in Cleaner.Rules()){
            token.ThrowIfCancellationRequested();
            // Only scan related existing whitelisted roots; never expand the deletion whitelist.
            string ruleRoot=System.IO.Path.TrimEndingDirectorySeparator(r.Root)+System.IO.Path.DirectorySeparatorChar;
            if(!ruleRoot.StartsWith(root,StringComparison.OrdinalIgnoreCase)&&!root.StartsWith(ruleRoot,StringComparison.OrdinalIgnoreCase))continue;
            var group=Cleaner.Scan(r,token);
            foreach(var f in group.Files){
                if(!f.Path.StartsWith(root,StringComparison.OrdinalIgnoreCase))continue;
                matches.TryAdd(f.Path,new(f.Path,f.Bytes,f.Written));
            }
        }
        return matches.Values.OrderByDescending(x=>x.Bytes).ToList();
    }
    public static void Test(string output){
        string root=Path.Combine(AppContext.BaseDirectory,"DuplicateFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        File.WriteAllText(Path.Combine(root,"same-a.txt"),"identical");File.WriteAllText(Path.Combine(root,"same-b.txt"),"identical");File.WriteAllText(Path.Combine(root,"different.txt"),"different");
        for(int i=0;i<1001;i++)File.WriteAllBytes(Path.Combine(root,$"large-{i:D4}.bin"),new byte[32+i]);
        var scan=StorageScan.Run(root,CancellationToken.None);var duplicates=Duplicates(scan,CancellationToken.None);
        bool ok=duplicates.Groups.Count==1&&duplicates.Groups[0].Files.Count==2&&Directory.GetFiles(root).Length==1004&&!scan.Largest.Any(f=>Path.GetFileName(f.Path)=="same-a.txt");
        File.WriteAllText(output,$"PASS={ok}; Groups={duplicates.Groups.Count}; Verified={duplicates.Checked}; Fixture={root}");
    }
}