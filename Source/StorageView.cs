using System.IO;
using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Input;
using System.Windows.Threading;

namespace Optimize;
internal sealed class StorageView : StackPanel {
    static Brush B(string hex)=>new SolidColorBrush((Color)ColorConverter.ConvertFromString(hex));
    static readonly Brush Text=B("#E8ECE9"),Muted=B("#A0ACA5"),Green=B("#61D997"),Panel=B("#1E2220"),BorderColor=B("#303733");
    static readonly string[] Colors=["#345D73","#386B52","#675385","#806C3E","#4D667D","#844B57","#426C6B","#6A6546"];
    readonly ComboBox drives=new(){Width=300,MinHeight=40,HorizontalAlignment=HorizontalAlignment.Left};
    readonly ComboBox engine=new(){Width=300,MinHeight=40,HorizontalAlignment=HorizontalAlignment.Left,Margin=new Thickness(0,0,0,8)};
    bool syncingPath;
    readonly TextBox path=new(){MinHeight=38,Padding=new Thickness(10,7,10,7),Background=B("#171C19"),Foreground=Text,BorderBrush=BorderColor};
    readonly TextBox search=new(){Padding=new Thickness(10,7,10,7),Background=B("#171C19"),Foreground=Text,BorderBrush=BorderColor};
    readonly TextBlock status=T("Selecione uma unidade ou pasta para analisar.",13,Muted),location=T("",15,Text,true), totals=T("",18,Green,true),details=T("",12,Muted);
    readonly ProgressBar progress=new(){Height=8,Foreground=Green,Background=B("#304137"),Visibility=Visibility.Collapsed};
    readonly Grid map=new(){Height=260,ClipToBounds=true,Background=B("#171C19")};
    readonly StackPanel results=new(),list=new();
    readonly Button start,stop,up,open;
    readonly ComboBox mode=new(){Width=300,MinHeight=40,HorizontalAlignment=HorizontalAlignment.Left,Margin=new Thickness(0,0,0,10)};
    StorageResult? data;
    StorageNode? current;
    readonly WrapPanel breadcrumbs=new();
    readonly TreeView tree=new(){Height=180,Background=B("#171C19"),Foreground=Text,BorderBrush=BorderColor,BorderThickness=new Thickness(1)};
    readonly TextBlock selectionInfo=T("",12,Muted);
    readonly TextBlock indexInfo=T("",12,Muted);
    readonly TextBlock allocationInfo=T("",12,Muted);
    readonly TextBlock volumeInfo=T("",12,Muted);
    readonly DispatcherTimer searchDelay=new(){Interval=TimeSpan.FromMilliseconds(300)};
    CancellationTokenSource? searchCts;
    int fileOffset;
    bool updatingTree;
    const int PageSize=100;
    DuplicateResult? duplicates; List<StorageFile>? caches;
    CancellationTokenSource? cts;
    public bool Working=>cts!=null;
    public Action? OpenCleaner {get;set;}
    public StorageView(){
        Children.Add(T("STORAGE EXPLORER",11,Green,true));Children.Add(T("Análise de armazenamento",30,Text,true));
        Children.Add(T("Descubra o que ocupa espaço no computador. Este módulo é somente leitura: não exclui arquivos.",14,Muted));
        var config=new StackPanel();
        foreach(var drive in DriveInfo.GetDrives().Where(d=>d.DriveType is DriveType.Fixed or DriveType.Removable)){
            try{if(drive.IsReady)drives.Items.Add(new ComboBoxItem{Content=$"{drive.Name} · {Format(drive.AvailableFreeSpace)} livres",Tag=drive.Name});}catch{}
        }
                drives.SelectionChanged+=(_,_)=>{if(!syncingPath&&drives.SelectedItem is ComboBoxItem item)path.Text=(string)item.Tag;};
        path.TextChanged+=(_,_)=>{
            if(syncingPath)return;
            syncingPath=true;
            try{
                var root=Path.IsPathFullyQualified(path.Text.Trim())?Path.GetPathRoot(path.Text.Trim()):null;
                drives.SelectedItem=drives.Items.OfType<ComboBoxItem>().FirstOrDefault(i=>string.Equals((string)i.Tag,root,StringComparison.OrdinalIgnoreCase));
            }catch{}finally{syncingPath=false;}
        };
        if(drives.Items.Count>0)drives.SelectedIndex=0;
        config.Children.Add(T("UNIDADE OU PASTA",11,Muted,true));config.Children.Add(drives);
        path.Margin=new Thickness(0,9,0,8);config.Children.Add(path);
        engine.Items.Add(new ComboBoxItem{Content="Rápida · análise paralela"});
        engine.Items.Add(new ComboBoxItem{Content="Compatibilidade · sequencial"});
        engine.SelectedIndex=0;
        System.Windows.Automation.AutomationProperties.SetName(engine,"Modo de análise");
        config.Children.Add(T("MODO DE ANÁLISE",11,Muted,true));config.Children.Add(engine);
        System.Windows.Automation.AutomationProperties.SetName(path,"Caminho de armazenamento");
        var actions=new WrapPanel();
        start=Btn("Analisar armazenamento",true,async()=>await Scan());
        stop=Btn("Cancelar análise",false,()=>cts?.Cancel());stop.IsEnabled=false;
        actions.Children.Add(start);actions.Children.Add(Btn("Escolher pasta",false,ChooseFolder));actions.Children.Add(stop);actions.Children.Add(Btn("Diagnóstico NTFS/MFT (experimental)",false,async()=>await DiagnoseNtfs()));config.Children.Add(actions);config.Children.Add(progress);config.Children.Add(status);Children.Add(Card(config));
        var head=new StackPanel();head.Children.Add(totals);head.Children.Add(volumeInfo);head.Children.Add(details);
        var nav=new WrapPanel();up=Btn("↑ Pasta anterior",false,()=>{if(current?.Parent!=null)Navigate(current.Parent);});
        open=Btn("Abrir no Explorer",false,()=>{if(current!=null)Open(current.Path,false);});
        nav.Children.Add(up);nav.Children.Add(open);nav.Children.Add(Btn("Raiz",false,()=>{if(data!=null)Navigate(data.Root);}));
        head.Children.Add(nav);head.Children.Add(location);head.Children.Add(breadcrumbs);head.Children.Add(indexInfo);head.Children.Add(T("Mapa proporcional · pastas e arquivos individuais da pasta atual",12,Muted));
                head.Children.Add(map);head.Children.Add(selectionInfo);
        var treePanel=new Expander{Header="Árvore de diretórios",Foreground=Text,Margin=new Thickness(0,10,0,4),Content=tree};
        head.Children.Add(treePanel);
        tree.SelectedItemChanged+=(_,_)=>{if(!updatingTree&&tree.SelectedItem is TreeViewItem item&&item.Tag is StorageNode n)Navigate(n);};
        searchDelay.Tick+=(_,_)=>{searchDelay.Stop();RenderList();};
        Unloaded+=(_,_)=>{searchDelay.Stop();searchCts?.Cancel();};
        Loaded+=(_,_)=>{if(data!=null&&mode.SelectedIndex>=5)RenderList();};
        var extra=new WrapPanel{Margin=new Thickness(0,10,0,0)};
        extra.Children.Add(Btn("Identificar caches conhecidos",false,async()=>await Extras(false)));
        extra.Children.Add(Btn("Abrir Cleaner",false,()=>{if(!Working)OpenCleaner?.Invoke();}));
        extra.Children.Add(Btn("Verificar duplicatas",false,async()=>await Extras(true)));
        extra.Children.Add(Btn("Medir espaço alocado",false,async()=>await MeasureAllocation()));
        head.Children.Add(extra);head.Children.Add(allocationInfo);
        head.Children.Add(T("Duplicatas: SHA-256 de até 2.000 candidatos de tamanho igual no índice inteiro, com limite de leitura de 2 GB. Não remove arquivos.",11,Muted));
        results.Children.Add(Card(head));
        var lower=new StackPanel();lower.Children.Add(T("Explorar resultados",19,Text,true));
        foreach(var label in new[]{"Pastas","Maiores arquivos (até 1.000)","Extensões","Caches conhecidos","Duplicatas verificadas","Arquivos desta pasta","Pesquisar todos os arquivos"})mode.Items.Add(new ComboBoxItem{Content=label});
        mode.SelectedIndex=0;mode.SelectionChanged+=(_,_)=>{fileOffset=0;RenderList();};
        lower.Children.Add(mode);lower.Children.Add(T("Filtrar a lista exibida",12,Muted));lower.Children.Add(search);search.TextChanged+=(_,_)=>{fileOffset=0;searchCts?.Cancel();searchDelay.Stop();searchDelay.Start();};lower.Children.Add(list);
        results.Children.Add(Card(lower));results.Visibility=Visibility.Collapsed;Children.Add(results);
    }
    static TextBlock T(string s,double size=14,Brush? color=null,bool bold=false)=>new(){Text=s,FontSize=size,Foreground=color??Text,FontWeight=bold?FontWeights.SemiBold:FontWeights.Normal,TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,0,0,7)};
    static Border Card(UIElement child)=>new(){Child=child,Background=Panel,BorderBrush=BorderColor,BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(14),Padding=new Thickness(18),Margin=new Thickness(0,8,0,8)};
    static Button Btn(string label,bool primary,Action action){
        var b=new Button{Content=label,Background=primary?Green:Panel,Foreground=primary?B("#10251A"):Text,BorderBrush=primary?Green:BorderColor,Padding=new Thickness(12,8,12,8),Margin=new Thickness(0,0,8,8),Cursor=Cursors.Hand,FontWeight=FontWeights.SemiBold};
        b.Click+=(_,_)=>action();return b;
    }
    static string Format(long n)=>n>=1L<<30?$"{n/(double)(1L<<30):N2} GB":n>=1L<<20?$"{n/(double)(1L<<20):N1} MB":n>=1024?$"{n/1024.0:N1} KB":$"{n} B";
    void ChooseFolder(){
        if(Working)return;
        var dialog=new Microsoft.Win32.OpenFolderDialog{Title="Escolher pasta para analisar"};
        if(dialog.ShowDialog()==true)path.Text=dialog.FolderName;
    }
    async Task Scan(){
        if(Working)return;
        string target=path.Text.Trim();
        if(!Path.IsPathFullyQualified(target)||target.StartsWith(@"\\")||target.StartsWith(@"\\?\")){status.Text="Escolha um caminho local absoluto.";return;}
        bool fast=engine.SelectedIndex!=1;cts=new();var token=cts.Token;start.IsEnabled=false;stop.IsEnabled=true;drives.IsEnabled=false;path.IsEnabled=false;engine.IsEnabled=false;progress.Visibility=Visibility.Visible;progress.IsIndeterminate=true;
        searchDelay.Stop();searchCts?.Cancel();tree.Items.Clear();results.Visibility=Visibility.Collapsed;data=null;current=null;allocationInfo.Text="";duplicates=null;caches=null;mode.SelectedIndex=0;map.Children.Clear();list.Children.Clear();
        status.Text="Analisando metadados do sistema de arquivos...";
        try{
            var reporter=new Progress<StorageProgress>(p=>{if(Working&&!token.IsCancellationRequested)status.Text=$"{p.Files:N0} arquivos · {p.Folders:N0} pastas · {Format(p.Bytes)} · {p.Skipped} ignorados\n{p.Path}";});
            data=await Task.Run(()=>fast?FastStorageScan.Run(target,token,reporter):StorageScan.Run(target,token,reporter));
            totals.Text=$"{Format(data.Root.Bytes)} · {data.Root.Files:N0} arquivos · {data.Folders:N0} pastas";
            try{var drive=new DriveInfo(Path.GetPathRoot(data.Root.Path)!);volumeInfo.Text=$"Unidade {drive.Name} · {Format(drive.TotalSize-drive.TotalFreeSpace)} ocupados de {Format(drive.TotalSize)} · {Format(drive.TotalFreeSpace)} livres (volume inteiro, dados do Windows).";}catch{volumeInfo.Text="";}
            details.Text=$"{(fast?"Análise rápida":"Análise sequencial")} · {data.Elapsed.TotalSeconds:N2} s · {data.Skipped:N0} entradas/acessos ignorados · {(data.Partial?"Resultado parcial":"Varredura concluída")}. Tamanhos lógicos, não espaço físico: hardlinks podem ser contados mais de uma vez. Links e pastas inacessíveis não são seguidos.";
            status.Text=data.Cancelled?"Análise cancelada; exibindo resultado parcial.":data.Partial?"Análise encerrada com entradas ignoradas; consulte os limites.":"Análise concluída.";
            indexInfo.Text=$"{data.IndexedFiles:N0}/{data.Root.Files:N0} arquivos indexados"+(data.IndexLimited?" · limite de memória atingido; pesquisa e mapa podem omitir arquivos.":" · pesquisa disponível em todo o índice.");BuildTree(data.Root);results.Visibility=Visibility.Visible;Navigate(data.Root);
        }catch(Exception e){status.Text="Não foi possível analisar: "+e.Message;}
        finally{cts.Dispose();cts=null;start.IsEnabled=true;stop.IsEnabled=false;drives.IsEnabled=true;path.IsEnabled=true;engine.IsEnabled=true;progress.IsIndeterminate=false;progress.Visibility=Visibility.Collapsed;}
    }
    async Task DiagnoseNtfs(){
        if(Working)return;
        string target=path.Text.Trim();
        if(!Path.IsPathFullyQualified(target)||target.StartsWith(@"\\")){status.Text="Escolha uma unidade local.";return;}
        if(!OptimizeDialog.Confirm("Diagnóstico NTFS/MFT","Verificar se o Windows permite consultar um registro da MFT em modo somente leitura? O teste não eleva privilégios, não altera o volume e não substitui a análise de armazenamento.","Verificar"))return;
        cts=new();start.IsEnabled=false;stop.IsEnabled=false;drives.IsEnabled=false;path.IsEnabled=false;engine.IsEnabled=false;progress.Visibility=Visibility.Visible;progress.IsIndeterminate=true;
        try{var result=await Task.Run(()=>NtfsProbe.Run(target));status.Text=$"NTFS/MFT · {result.Volume} · {result.Message}";}
        catch(Exception e){status.Text="Diagnóstico não concluído: "+e.Message;}
        finally{cts.Dispose();cts=null;start.IsEnabled=true;stop.IsEnabled=false;drives.IsEnabled=true;path.IsEnabled=true;engine.IsEnabled=true;progress.IsIndeterminate=false;progress.Visibility=Visibility.Collapsed;}
    }
    async Task MeasureAllocation(){
        if(Working||data==null||current==null)return;
        var node=current;var source=data;
        if(!OptimizeDialog.Confirm("Medir espaço alocado","Consultar metadados do Windows dos arquivos indexados nesta pasta e subpastas? Pode demorar em discos grandes. Não lê conteúdo nem exclui arquivos. Hardlinks serão contabilizados uma vez por identidade.","Medir"))return;
        cts=new();var token=cts.Token;start.IsEnabled=false;stop.IsEnabled=true;path.IsEnabled=false;drives.IsEnabled=false;engine.IsEnabled=false;progress.Visibility=Visibility.Visible;progress.IsIndeterminate=true;
        try{
            allocationInfo.Text="Consultando metadados de alocação...";
            var reporter=new Progress<string>(message=>{if(Working&&!token.IsCancellationRequested)status.Text=message;});
            var result=await Task.Run(()=>StorageAllocation.Run(node,token,reporter));
            allocationInfo.Text=$"Escopo: {node.Path}\n{Format(result.Allocated)} alocados únicos · {Format(result.Logical)} lógicos verificados · {result.Aliases:N0} referências repetidas excluídas ({Format(result.SharedExcluded)}).\n{result.Entries:N0}/{node.Files:N0} arquivos verificados · {result.Skipped:N0} ignorados · {result.Elapsed.TotalSeconds:N2} s. "+(result.Cancelled?"Cancelado; resultado parcial.":result.Entries!=node.Files?"Cobertura parcial.":"Cobertura dos arquivos enumerados.")+" Não inclui metadados do volume, fluxos alternativos ou alocações fora do escopo.";
            status.Text=result.Cancelled?"Medição cancelada.":"Medição de alocação concluída.";
        }catch(Exception e){allocationInfo.Text="Falha na medição: "+e.Message;}
        finally{cts.Dispose();cts=null;start.IsEnabled=true;stop.IsEnabled=false;path.IsEnabled=true;drives.IsEnabled=true;engine.IsEnabled=true;progress.IsIndeterminate=false;progress.Visibility=Visibility.Collapsed;}
    }
    async Task Extras(bool hash){
        if(Working||data==null)return;
        if(hash&&!OptimizeDialog.Confirm("Verificar duplicatas","Ler o conteúdo de até 2.000 candidatos de tamanho igual no índice inteiro (até 2 GB no total) para calcular SHA-256? Nenhum arquivo será excluído. Hardlinks podem apontar para os mesmos dados.","Verificar"))return;
        var source=data;cts=new();var token=cts.Token;start.IsEnabled=false;stop.IsEnabled=true;path.IsEnabled=false;drives.IsEnabled=false;engine.IsEnabled=false;progress.Visibility=Visibility.Visible;progress.IsIndeterminate=true;
        try{
            if(hash){
                var reporter=new Progress<string>(message=>{if(Working&&!token.IsCancellationRequested)status.Text=message;});
                status.Text="Verificando conteúdo dos candidatos...";
                duplicates=await Task.Run(()=>StorageExtras.Duplicates(source,token,reporter));
                mode.SelectedIndex=4;
                status.Text=$"{duplicates.Groups.Count} grupos com hash igual · {duplicates.Checked} verificados · {duplicates.Skipped} ignorados · {(duplicates.Cancelled?"cancelado":duplicates.Limited?"cobertura limitada pelo índice, acessos ou orçamento":"verificação limitada concluída")}.";
            }else{
                status.Text="Conferindo somente regras de cache autorizadas...";
                caches=await Task.Run(()=>StorageExtras.KnownCaches(source,token));mode.SelectedIndex=3;
                status.Text=$"{caches.Count:N0} candidatos · {Format(caches.Sum(f=>f.Bytes))}. A elegibilidade final depende de nova análise no Cleaner.";
            }
            RenderList();
        }catch(OperationCanceledException){status.Text="Verificação cancelada.";}catch(Exception e){status.Text="Falha na verificação: "+e.Message;}
        finally{cts.Dispose();cts=null;start.IsEnabled=true;stop.IsEnabled=false;path.IsEnabled=true;drives.IsEnabled=true;engine.IsEnabled=true;progress.IsIndeterminate=false;progress.Visibility=Visibility.Collapsed;}
    }
    void BuildTree(StorageNode root){
        updatingTree=true;
        try{tree.Items.Clear();var item=TreeItem(root);tree.Items.Add(item);item.IsExpanded=true;}finally{updatingTree=false;}
    }
    TreeViewItem TreeItem(StorageNode n){
        var item=new TreeViewItem{Header=$"{n.Name} · {Format(n.Bytes)}",Tag=n,Foreground=Text};
        if(n.Children.Count>0)item.Items.Add("…");
        item.Expanded+=(_,e)=>{
            if(!ReferenceEquals(e.OriginalSource,item)||item.Items.Count!=1||item.Items[0] is not string)return;
            item.Items.Clear();
            foreach(var c in n.Children.OrderByDescending(c=>c.Bytes).Take(500))item.Items.Add(TreeItem(c));
            if(n.Children.Count>500)item.Items.Add(new TreeViewItem{Header="Mais pastas: utilize a lista/filtro",IsEnabled=false,Foreground=Muted});
        };
        return item;
    }
    void Navigate(StorageNode node){
        current=node;location.Text=node.Path;up.IsEnabled=node.Parent!=null;open.IsEnabled=true;fileOffset=0;
        selectionInfo.Text=$"{Format(node.Bytes)} nesta pasta e subpastas · {node.Files:N0} arquivos";
        breadcrumbs.Children.Clear();var ancestors=new Stack<StorageNode>();for(var n=node;n!=null;n=n.Parent)ancestors.Push(n);
        foreach(var n in ancestors){var target=n;breadcrumbs.Children.Add(Btn(n.Name,false,()=>Navigate(target)));}
        RenderMap();RenderList();
    }
    sealed record Tile(string Label,long Bytes,StorageNode? Node,string? File=null);
    void RenderMap(){
        map.Children.Clear();map.RowDefinitions.Clear();map.ColumnDefinitions.Clear();
        if(current==null)return;
        var children=current.Children.Where(c=>c.Bytes>0).OrderByDescending(c=>c.Bytes).ToList();
        var tiles=children.Take(30).Select(c=>new Tile(c.Name,c.Bytes,c)).ToList();
        if(children.Count>30)tiles.Add(new("Outras subpastas",children.Skip(30).Sum(c=>c.Bytes),null));
                var files=(current.Entries??[]).Where(f=>f.Bytes>0).OrderByDescending(f=>f.Bytes).Take(80).ToList();
        foreach(var f in files)tiles.Add(new(f.Name,f.Bytes,null,Path.Combine(current.Path,f.Name)));
        long rest=current.DirectBytes-files.Sum(f=>f.Bytes);
        if(rest>0)tiles.Add(new("Outros arquivos desta pasta",rest,null));
        if(tiles.Count==0){map.Children.Add(T("Nenhum arquivo com tamanho positivo.",13,Muted));return;}
        var canvas=new Canvas{ClipToBounds=true};map.Children.Add(canvas);
        void Draw(){
            canvas.Children.Clear();double w=map.ActualWidth,h=map.ActualHeight;if(w<=0||h<=0)return;
            int color=0;
            void Layout(List<Tile> items,double x,double y,double width,double height){
                if(items.Count==0||width<=0||height<=0)return;
                if(items.Count==1){
                    var item=items[0];var tile=new Border{Width=Math.Max(0,width-2),Height=Math.Max(0,height-2),Background=B(item.File==null?Colors[color++%Colors.Length]:ExtensionColor(Path.GetExtension(item.File))),CornerRadius=new CornerRadius(4),ClipToBounds=true,Padding=new Thickness(5),ToolTip=$"{item.Label}\n{Format(item.Bytes)}",Cursor=item.Node!=null||item.File!=null?Cursors.Hand:Cursors.Arrow};
                    var p=new StackPanel();if(width>66&&height>30){p.Children.Add(T(item.Label,12,Brushes.White,true));if(height>48)p.Children.Add(T(Format(item.Bytes),11,Brushes.White));}tile.Child=p;
                    if(item.Node!=null)tile.MouseLeftButtonUp+=(_,_)=>Navigate(item.Node);
                    else if(item.File!=null)tile.MouseLeftButtonDown+=(_,e)=>{selectionInfo.Text=$"{item.File} · {Format(item.Bytes)} (duplo clique: localização)";if(e.ClickCount==2)Open(item.File,true);};
                    Canvas.SetLeft(tile,x+1);Canvas.SetTop(tile,y+1);canvas.Children.Add(tile);return;
                }
                long sum=items.Sum(i=>i.Bytes),left=0;int split=0;
                while(split<items.Count-1&&(split==0||left<sum/2)){left+=items[split++].Bytes;}
                double ratio=(double)left/sum;
                if(width>=height){Layout(items.Take(split).ToList(),x,y,width*ratio,height);Layout(items.Skip(split).ToList(),x+width*ratio,y,width*(1-ratio),height);}
                else{Layout(items.Take(split).ToList(),x,y,width,height*ratio);Layout(items.Skip(split).ToList(),x,y+height*ratio,width,height*(1-ratio));}
            }
            Layout(tiles.OrderByDescending(t=>t.Bytes).ToList(),0,0,w,h);
        }
        canvas.SizeChanged+=(_,_)=>Draw();Draw();
    }
    static string ExtensionColor(string ext){uint h=2166136261;foreach(char c in ext.ToLowerInvariant())h=unchecked((h^c)*16777619);return Colors[(int)(h%(uint)Colors.Length)];}
    void RenderList(){
        searchCts?.Cancel();list.Children.Clear();if(data==null||current==null)return;
        if(mode.SelectedIndex>=5){_ = RenderFilePage();return;}
        string term=search.Text.Trim();bool Matches(string s)=>s.Contains(term,StringComparison.OrdinalIgnoreCase);
        // Cap rendered rows to protect WPF layout costs. Filter before applying the cap.
        if(mode.SelectedIndex==0){
            var items=current.Children.Where(n=>Matches(n.Name)).OrderByDescending(n=>n.Bytes).ToList();
            list.Children.Add(T($"{items.Count:N0} subpastas · mostrando até 200; use o filtro para localizar outras.",12,Muted));
            foreach(var n in items.Take(200))AddRow(n.Name,Format(n.Bytes),$"{n.Files:N0} arquivos",()=>Navigate(n),()=>Open(n.Path,false));
        }else if(mode.SelectedIndex==1){
            var items=data.Largest.Where(f=>Matches(f.Path)).ToList();list.Children.Add(T($"{items.Count:N0} dos maiores arquivos da análise inteira · mostrando até 200 por filtro.",12,Muted));
            foreach(var f in items.Take(200))AddRow(Path.GetFileName(f.Path),Format(f.Bytes),f.Path,null,()=>Open(f.Path,true));
        }else if(mode.SelectedIndex==2){
            var items=data.Types.Where(t=>Matches(t.Extension)).ToList();list.Children.Add(T("Estatísticas da análise inteira · mostrando até 200 extensões por filtro.",12,Muted));
            foreach(var t in items.Take(200))AddRow(t.Extension,Format(t.Bytes),$"{t.Files:N0} arquivos",null,null);
        }else if(mode.SelectedIndex==3){
            if(caches==null){list.Children.Add(T("Clique em Identificar caches conhecidos.",13,Muted));return;}
            var items=caches.Where(f=>Matches(f.Path)).ToList();
            list.Children.Add(T($"{items.Count:N0} candidatos · {Format(items.Sum(f=>f.Bytes))} · até 200 por filtro. Não significa autorização de exclusão. Faça uma nova análise no Cleaner.",12,Muted));
            foreach(var f in items.Take(200))AddRow(Path.GetFileName(f.Path),Format(f.Bytes),f.Path,null,()=>Open(f.Path,true));
        }else{
            if(duplicates==null){list.Children.Add(T("Clique em Verificar duplicatas para iniciar a leitura opcional.",13,Muted));return;}
            list.Children.Add(T($"SHA-256 igual · {duplicates.Groups.Count} grupos · {duplicates.Checked} arquivos verificados. Não prova espaço físico duplicado; hardlinks podem compartilhar dados.",12,Muted));
            foreach(var group in duplicates.Groups.Where(g=>g.Files.Any(f=>Matches(f.Path))).Take(50)){
                list.Children.Add(T($"{group.Files.Count} arquivos · {Format(group.Files[0].Bytes)} cada",13,Green,true));
                foreach(var f in group.Files.Take(20))AddRow(Path.GetFileName(f.Path),Format(f.Bytes),f.Path,null,()=>Open(f.Path,true));
            }
        }
    }
    async Task RenderFilePage(){
        if(data==null||current==null)return;
        var source=data;var node=mode.SelectedIndex==6?data.Root:current;bool recursive=mode.SelectedIndex==6;
        string term=search.Text.Trim();int offset=fileOffset;
        var local=new CancellationTokenSource();searchCts=local;
        list.Children.Add(T("Consultando índice de arquivos...",12,Muted));
        try{
            var page=await Task.Run(()=>StorageIndex.Find(node,term,recursive,offset,PageSize,local.Token));
            if(local.IsCancellationRequested||!ReferenceEquals(searchCts,local)||!ReferenceEquals(data,source))return;
            list.Children.Clear();
            list.Children.Add(T($"{page.Matches:N0} resultados · {Format(page.Bytes)} · {(page.Matches==0?0:offset+1)}–{Math.Min(offset+PageSize,page.Matches):N0} de {page.Matches:N0}"+(source.IndexLimited?" · índice parcial":""),12,Muted));
            var nav=new WrapPanel();
            var prev=Btn("Anterior",false,()=>{fileOffset=Math.Max(0,offset-PageSize);RenderList();});prev.IsEnabled=offset>0;
            var next=Btn("Próxima",false,()=>{fileOffset=offset+PageSize;RenderList();});next.IsEnabled=offset+PageSize<page.Matches;
            nav.Children.Add(prev);nav.Children.Add(next);list.Children.Add(nav);
            foreach(var f in page.Items)AddRow(Path.GetFileName(f.Path),Format(f.Bytes),f.Path,null,()=>Open(f.Path,true));
        }catch(OperationCanceledException){}catch(Exception ex){if(ReferenceEquals(searchCts,local)){list.Children.Clear();list.Children.Add(T("Erro na pesquisa: "+ex.Message,12,Muted));}}
        finally{if(ReferenceEquals(searchCts,local))searchCts=null;local.Dispose();}
    }
    void AddRow(string name,string size,string note,Action? enter,Action? reveal){
        var grid=new Grid();grid.ColumnDefinitions.Add(new(){Width=new GridLength(1,GridUnitType.Star)});grid.ColumnDefinitions.Add(new(){Width=new GridLength(110)});grid.ColumnDefinitions.Add(new(){Width=GridLength.Auto});
        var info=new StackPanel();var title=T(name,13,Text,true);title.Margin=new Thickness(0,0,0,3);info.Children.Add(title);info.Children.Add(T(note,11,Muted));grid.Children.Add(info);
        var value=T(size,13,Green,true);value.VerticalAlignment=VerticalAlignment.Center;value.TextAlignment=TextAlignment.Right;Grid.SetColumn(value,1);grid.Children.Add(value);
        var actions=new WrapPanel{VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(8,0,0,0)};
        if(enter!=null)actions.Children.Add(Btn("Explorar",false,enter));if(reveal!=null)actions.Children.Add(Btn("Local",false,reveal));Grid.SetColumn(actions,2);grid.Children.Add(actions);
        list.Children.Add(new Border{Child=grid,Background=B("#242926"),CornerRadius=new CornerRadius(7),Padding=new Thickness(9,6,9,6),Margin=new Thickness(0,4,0,0)});
    }
    static void Open(string target,bool select){
        try{if(!Cleaner.SafePath(target)||(!File.Exists(target)&&!Directory.Exists(target)))return;
            Process.Start(new ProcessStartInfo("explorer.exe"){UseShellExecute=true,Arguments=(select?"/select,":"")+"\""+target+"\""});
        }catch(Exception e){OptimizeDialog.Notice("Não foi possível abrir localização",e.Message);}
    }
}