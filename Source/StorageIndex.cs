using System.IO;
namespace Optimize;
internal sealed class StorageIndex {
    const int MaxFiles=1000000;
    const long MaxNameChars=32000000;
    readonly object gate=new();
    long names;
    int count;
    public int Count=>Volatile.Read(ref count);
    public void Add(StorageNode node,string name,long bytes,DateTime modified){
        if(Volatile.Read(ref count)>=MaxFiles)return;
        lock(gate){
            if(count>=MaxFiles||names+name.Length>MaxNameChars)return;
            names+=name.Length;count++;
        }
        (node.Entries??=[]).Add(new(name,bytes,modified));
    }
    internal record Page(List<StorageFile> Items,long Matches,long Bytes);
    public static Page Find(StorageNode root,string term,bool recursive,int offset,int limit,CancellationToken token){
        var result=new List<StorageFile>(limit);
        long matches=0,bytes=0;
        var stack=new Stack<StorageNode>();stack.Push(root);
        while(stack.Count>0){
            token.ThrowIfCancellationRequested();
            var node=stack.Pop();
            foreach(var f in node.Entries??Enumerable.Empty<IndexedFile>()){
                token.ThrowIfCancellationRequested();
                if(!f.Name.Contains(term,StringComparison.OrdinalIgnoreCase)&&!node.Path.Contains(term,StringComparison.OrdinalIgnoreCase))continue;
                if(matches>=offset&&result.Count<limit)result.Add(new(Path.Combine(node.Path,f.Name),f.Bytes,f.Modified));
                matches++;bytes+=f.Bytes;
            }
            if(recursive)for(int i=node.Children.Count-1;i>=0;i--)stack.Push(node.Children[i]);
        }
        return new(result,matches,bytes);
    }
    public static void Test(string output){
        string root=Path.Combine(AppContext.BaseDirectory,"IndexFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var a=Directory.CreateDirectory(Path.Combine(root,"a")).FullName;
        for(int i=0;i<1100;i++)File.WriteAllBytes(Path.Combine(a,$"large-{i:D4}.bin"),new byte[8]);
        File.WriteAllText(Path.Combine(root,"needle.txt"),"x");File.WriteAllText(Path.Combine(a,"needle.txt"),"xx");
        var slow=StorageScan.Run(root,CancellationToken.None);var fast=FastStorageScan.Run(root,CancellationToken.None);
        var hits=Find(fast.Root,"needle",true,0,1,CancellationToken.None);var next=Find(fast.Root,"needle",true,1,1,CancellationToken.None);
        var direct=Find(fast.Root,"needle",false,0,200,CancellationToken.None);
        bool ok=slow.IndexedFiles==1102&&fast.IndexedFiles==1102&&!fast.IndexLimited&&hits.Matches==2&&hits.Bytes==3&&hits.Items.Count==1&&next.Items.Count==1&&hits.Items[0].Path!=next.Items[0].Path&&direct.Matches==1&&fast.Root.Bytes==8803;
        File.WriteAllText(output,$"PASS={ok}; Indexed={fast.IndexedFiles}; Matches={hits.Matches}; Direct={direct.Matches}; Pagination={next.Items.Count}; Bytes={fast.Root.Bytes}; Fixture={root}");
    }
}