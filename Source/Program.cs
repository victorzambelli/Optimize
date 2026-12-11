using System.IO;
using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using System.Text;

namespace Optimize;
internal static class Program {
    static void CancelFixture(string output) {
        var root=Path.Combine(AppContext.BaseDirectory,"CancelFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var r=new Rule("fixture",root,[],2);
        var f=Path.Combine(root,"data_0");File.WriteAllText(f,"synthetic");
        var old=DateTime.UtcNow.AddDays(-10);File.SetCreationTimeUtc(f,old);File.SetLastWriteTimeUtc(f,old);
        var g=Cleaner.Scan(r);
        using var cts=new CancellationTokenSource();cts.Cancel();
        bool scanStopped=false;try{Cleaner.Scan(r,cts.Token);}catch(OperationCanceledException){scanStopped=true;}
        var outcome=Cleaner.Clean([g],cts.Token,null);
        File.AppendAllText(f," changed after preview");
        var changed=Cleaner.Clean([g]);
        bool ok=scanStopped&&g.Files.Count==1&&outcome.Removed==0&&changed.Removed==0&&File.Exists(f);
        File.WriteAllText(output,$"PASS={ok}; Scan cancelled={scanStopped}; Cancelled removed={outcome.Removed}; Changed removed={changed.Removed}; fixture={root}");
    }
    static void TempFixture(string output) {
        var root=Path.Combine(AppContext.BaseDirectory,"TempFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var sub=Directory.CreateDirectory(Path.Combine(root,"project")).FullName;
        string Make(string path,bool old=true){File.WriteAllText(path,"synthetic");if(old){var t=DateTime.UtcNow.AddDays(-45);File.SetCreationTimeUtc(path,t);File.SetLastWriteTimeUtc(path,t);File.SetLastAccessTimeUtc(path,t);}return path;}
        var allowed=Make(Path.Combine(root,"tmpabcd.tmp"));var recent=Make(Path.Combine(root,"tmp1234.tmp"),false);var autosave=Make(Path.Combine(root,"autosave.blend"));var custom=Make(Path.Combine(root,"important.tmp"));var nested=Make(Path.Combine(sub,"tmpffff.tmp"));var locked=Make(Path.Combine(root,"tmpbbbb.tmp"));
        var rule=new Rule("Temp fixture",root,[],30,false,false,true);
        using var h=new FileStream(locked,FileMode.Open,FileAccess.ReadWrite,FileShare.None);
        var g=Cleaner.Scan(rule);var result=Cleaner.Clean([g]);
        bool ok=!File.Exists(allowed)&&File.Exists(recent)&&File.Exists(autosave)&&File.Exists(custom)&&File.Exists(nested)&&File.Exists(locked)&&result.Removed==1;
        File.WriteAllText(output,$"PASS={ok}; removed={result.Removed}; skipped={result.Skipped}; fixture={root}");
    }
    [STAThread] public static void Main(string[] args) {
        if(args.Length==7&&args[0]=="--full-clean"){FullClean.RunWorker(args[1],args[2],new(args[4],args[5],args[6]),args[3]=="close");return;}
        if(args.Length==2&&args[0]=="--full-clean-test"){FullClean.Test(args[1]);return;}
        if(args.Length==2&&args[0]=="--safe-delete-test"){SafeDeletion.Test(args[1]);return;}
        if(args.Length==2 && args[0]=="--self-test") { SelfTest.Run(args[1]); return; }
        if(args.Length==2 && args[0]=="--audit") {
            var groups=Cleaner.Rules().Select(Cleaner.Scan).Where(g=>g.Files.Count>0||g.Errors>0).OrderByDescending(g=>g.Bytes).ToList();
            File.WriteAllLines(args[1],groups.Select(g=>$"{g.Rule.Name} | {g.Files.Count} files | {g.Bytes} bytes | Busy={g.Busy} | Optional={g.Rule.Optional} | Errors={g.Errors}").Append($"TOTAL: {groups.Sum(g=>g.Files.Count)} files; {groups.Sum(g=>g.Bytes)} bytes; NO DELETION"),Encoding.UTF8);
            return;
        }
        if(args.Length==2 && args[0]=="--restart-audit") {
            var rules=Cleaner.Rules().Where(Cleaner.Busy).DistinctBy(r=>r.Processes.FirstOrDefault()).ToList();
            File.WriteAllLines(args[1],rules.Select(r=>{var p=AppRestart.Plan(r);return r.Name+" | "+(p==null?"manual":p.Label+" | eligible for normal close and relaunch");}).Append("READ ONLY: no close, no launch, no deletion."));return;
        }
        if(args.Length==2 && args[0]=="--temp-test"){TempFixture(args[1]);return;}
        if(args.Length==2 && args[0]=="--cancel-test"){CancelFixture(args[1]);return;}
        if(args.Length==3&&args[0]=="--storage-audit"){using var stop=new CancellationTokenSource(TimeSpan.FromSeconds(25));var result=StorageScan.Run(args[1],stop.Token);File.WriteAllText(args[2],$"Bytes={result.Root.Bytes}; Files={result.Root.Files}; Folders={result.Folders}; Skipped={result.Skipped}; Partial={result.Partial}; Cancelled={result.Cancelled}; Elapsed={result.Elapsed.TotalSeconds:F2}s; Largest={result.Largest.Count}; Types={result.Types.Count}; READ ONLY");return;}
        if(args.Length==3&&args[0]=="--mft-probe"){var probe=NtfsProbe.Run(args[1]);File.WriteAllText(args[2],$"Volume={probe.Volume}; Available={probe.Available}; {probe.Message}");return;}
        if(args.Length==2&&args[0]=="--allocation-test"){StorageAllocation.Test(args[1]);return;}
        if(args.Length==3&&args[0]=="--allocation-audit"){using var stop=new CancellationTokenSource(TimeSpan.FromSeconds(30));var scan=FastStorageScan.Run(args[1],stop.Token);var alloc=StorageAllocation.Run(scan.Root,stop.Token);File.WriteAllText(args[2],$"Entries={alloc.Entries}; Logical={alloc.Logical}; Allocated={alloc.Allocated}; Aliases={alloc.Aliases}; Skipped={alloc.Skipped}; Scanned={scan.Root.Files}; Cancelled={alloc.Cancelled}; Elapsed={alloc.Elapsed.TotalSeconds:F2}s; READ ONLY");return;}
        if(args.Length==2&&args[0]=="--index-test"){StorageIndex.Test(args[1]);return;}
        if(args.Length==2&&args[0]=="--fast-storage-test"){FastStorageScan.Test(args[1]);return;}
        if(args.Length==3&&args[0]=="--storage-fast-audit"){using var stop=new CancellationTokenSource(TimeSpan.FromSeconds(25));var result=FastStorageScan.Run(args[1],stop.Token);File.WriteAllText(args[2],$"Bytes={result.Root.Bytes}; Files={result.Root.Files}; Folders={result.Folders}; Skipped={result.Skipped}; Partial={result.Partial}; Cancelled={result.Cancelled}; Elapsed={result.Elapsed.TotalSeconds:F2}s; Largest={result.Largest.Count}; Types={result.Types.Count}; READ ONLY");return;}
        if(args.Length==2&&args[0]=="--storage-test"){StorageScan.Test(args[1]);return;}
        if(args.Length==2&&args[0]=="--duplicate-test"){StorageExtras.Test(args[1]);return;}
        using var single=new Mutex(true,@"Local\Optimize.ByKing.GUI",out bool first); if(!first)return;
        var app=new Application(); app.Run(new Dashboard());
    }
}
internal sealed partial class Dashboard : Window {
    static readonly Brush Bg=B("#141615"), Panel=B("#1E2220"), BorderColor=B("#303733"), Green=B("#61D997"), Text=B("#E8ECE9"), Muted=B("#A0ACA5");
    static Brush B(string hex)=>new SolidColorBrush((Color)ColorConverter.ConvertFromString(hex));
    readonly StackPanel page=new(){Margin=new Thickness(28)};
    readonly TextBlock disk=new(), status=new(), summary=new();
    readonly ProgressBar capacity=new(){Height=10,Maximum=100};
    readonly StackPanel rows=new();
    readonly List<(Group Group, CheckBox Check)> selected=new();
    readonly Button scan, clean;
    readonly Dictionary<Group,RestartPlan> restartPlans=new();
    bool working; bool hasScan;
    StorageView? storage; bool StorageWorking=>storage?.Working==true;
    readonly string logDir=Path.Combine(AppContext.BaseDirectory,"Logs");
    public Dashboard() {
        Title="Optimize 3.1 — By King"; Width=1210;Height=820;MinWidth=960;MinHeight=620;
        Background=Bg;Foreground=Text;FontFamily=new FontFamily("Segoe UI");FontSize=14;
        WindowStartupLocation=WindowStartupLocation.CenterScreen; ModernTheme.Apply(this);
        var root=new Grid();root.ColumnDefinitions.Add(new(){Width=new GridLength(246)});root.ColumnDefinitions.Add(new(){Width=new GridLength(1,GridUnitType.Star)});
        var nav=new StackPanel{Margin=new Thickness(20,30,16,20)};
        nav.Children.Add(T("◈  OPTIMIZE",25,Green,true));nav.Children.Add(T("STORAGE & OPTIMIZATION SUITE",10,Muted));
        nav.Children.Add(Space(30));
        nav.Children.Add(Nav("01   Visão geral",()=>{if(!working&&!StorageWorking)ShowMain();}));
        nav.Children.Add(Nav("★    Limpeza Completa",()=>{if(!working&&!StorageWorking)ShowFullClean();}));
        nav.Children.Add(Nav("02   Analisar limpeza",()=>{if(!working&&!StorageWorking){ShowMain();_ = Analyze();}}));
        nav.Children.Add(Nav("03   Manutenção Windows",()=>{if(!working&&!StorageWorking)ShowMaintenance();}));
        nav.Children.Add(Nav("04   Histórico",()=>{if(!working&&!StorageWorking)ShowHistory();}));
        nav.Children.Add(Nav("05   Sobre e segurança",()=>{if(!working&&!StorageWorking)ShowAbout();}));
        nav.Children.Add(Nav("06   Configurações",()=>{if(!working&&!StorageWorking)ShowSettings();}));
        nav.Children.Add(Nav("07   Storage Explorer",()=>{if(!working&&!StorageWorking)ShowStorage();}));
        nav.Children.Add(Space(32));nav.Children.Add(T("MODO CONSERVADOR",11,Green,true));nav.Children.Add(T("Sem tarefas em segundo plano",11,Muted));
        var left=new Border{Background=B("#1B1E1C"),BorderBrush=BorderColor,BorderThickness=new Thickness(0,0,1,0),Child=nav};root.Children.Add(left);
        var scroll=new ScrollViewer{Content=page,VerticalScrollBarVisibility=ScrollBarVisibility.Auto};Grid.SetColumn(scroll,1);root.Children.Add(scroll);Content=root;
        scan=Action("Analisar armazenamento",false,async()=>await Analyze());
        clean=Action("Executar otimização",true,async()=>await Apply());clean.IsEnabled=false;
        status.Foreground=Muted;status.TextWrapping=TextWrapping.Wrap;
        summary.Foreground=Text;summary.TextWrapping=TextWrapping.Wrap;
        disk.Foreground=Green;disk.FontSize=34;disk.FontWeight=FontWeights.SemiBold;
        capacity.Foreground=Green;capacity.Background=B("#304137");
        InitializePolish();ShowMain();RefreshDisk();
        Closing+=(_,e)=>{if(working||StorageWorking){e.Cancel=true;OptimizeDialog.Notice("Operação em andamento","Aguarde a conclusão da operação antes de fechar o Optimize.");}};
    }
    static TextBlock T(string s,double size=14,Brush? color=null,bool bold=false)=>new(){Text=s,FontSize=size,Foreground=color??Text,FontWeight=bold?FontWeights.SemiBold:FontWeights.Normal,TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,0,0,7)};
    static Border Space(double h)=>new(){Height=h};
    static Border Card(UIElement child)=>new(){Background=Panel,BorderBrush=BorderColor,BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(14),Padding=new Thickness(20),Margin=new Thickness(0,0,0,14),Child=child};
    static Button Action(string name,bool primary,Action act) {
        var b=new Button{Content=name,Background=primary?Green:Panel,Foreground=primary?B("#10251A"):Text,BorderBrush=primary?Green:BorderColor,Padding=new Thickness(14,10,14,10),Margin=new Thickness(0,0,10,8),Cursor=System.Windows.Input.Cursors.Hand,FontWeight=FontWeights.SemiBold};
        b.Click+=(_,_)=>act();return b;
    }
    static Button Nav(string name,Action act) {var b=Action(name,false,act);b.HorizontalContentAlignment=HorizontalAlignment.Left;b.Background=B("#222724");b.Margin=new Thickness(0,0,0,8);return b;}
    void Clear() {
        // Elements are reused across pages. Detach them from their previous panels.
        foreach(var el in new FrameworkElement[]{disk,capacity,scan,clean,status,summary,rows,operationBar,cancelButton,maintenanceChoices}) if(el.Parent is System.Windows.Controls.Panel p)p.Children.Remove(el);
        page.Children.Clear();
    }
    void Head(string label,string title,string sub) {page.Children.Add(T(label,11,Green,true));page.Children.Add(T(title,30,Text,true));page.Children.Add(T(sub,14,Muted));page.Children.Add(Space(14));}
    void ShowStorage(){Clear();storage??=new StorageView{OpenCleaner=()=>{if(!working&&!StorageWorking){ShowMain();_ = Analyze();}}};page.Children.Add(storage);}
    void ShowMain() {
        Clear();Head("PAINEL / ARMAZENAMENTO","Visão geral","Recupere espaço no C: com regras específicas e uma prévia antes de excluir.");
        var d=new StackPanel();d.Children.Add(T("DISCO LOCAL C:",12,Muted,true));d.Children.Add(disk);d.Children.Add(capacity);d.Children.Add(Space(8));d.Children.Add(T("Barra de ocupação do disco",11,Muted));page.Children.Add(Card(d));
        var s=new StackPanel();s.Children.Add(T("Otimização completa inteligente",21,Text,true));s.Children.Add(T("Etapa 1: analise e limpe caches e temporários selecionados. Etapa 2: abra a limpeza oficial e a manutenção do Windows. Apps abertos ficam desmarcados.",13,Muted));
        var buttons=new WrapPanel();buttons.Children.Add(scan);buttons.Children.Add(clean);buttons.Children.Add(cancelButton);s.Children.Add(buttons);s.Children.Add(operationBar);s.Children.Add(status);s.Children.Add(maintenanceChoices);s.Children.Add(Space(10));s.Children.Add(Action("★ Limpeza Completa (admin)",true,()=>{if(!working&&!StorageWorking)ShowFullClean();}));s.Children.Add(Action("Etapa 2 · Limpeza e manutenção Windows",false,()=>{if(!working&&!StorageWorking)ShowMaintenance();}));page.Children.Add(Card(s));
        var results=new StackPanel();results.Children.Add(T("Resultados da análise",18,Text,true));results.Children.Add(summary);results.Children.Add(Space(8));results.Children.Add(rows);page.Children.Add(Card(results));
        var safety=new StackPanel();safety.Children.Add(T("◈  Proteção de dados",18,Green,true));safety.Children.Add(T("Aplicativos abertos ficam desmarcados. Somente apps compatíveis, selecionados e confirmados podem ser encerrados normalmente e reabertos. Não percorre links, não remove diretórios, não limpa cookies, sessões, configurações ou pastas de projetos. NVIDIA instaladores, Claude LocalCache, atualizadores e dependências ficam fora.",13,Muted));page.Children.Add(Card(safety));
        if(!hasScan&&!working)status.Text="Pronto para analisar (sem excluir arquivos).";
        RefreshDisk();
    }
    void RefreshDisk() {try{var d=new DriveInfo("C");disk.Text=$"{Format(d.AvailableFreeSpace)} livres de {Format(d.TotalSize)}";capacity.Value=100.0*(d.TotalSize-d.AvailableFreeSpace)/d.TotalSize;}catch{disk.Text="Disco indisponível";}}
    static string Format(long b)=>b>=1L<<30?$"{b/(double)(1L<<30):N2} GB":$"{b/(double)(1L<<20):N1} MB";
    async Task Analyze() {
        if(working)return;BeginOperation();hasScan=false;rows.Children.Clear();selected.Clear();restartPlans.Clear();summary.Text="";status.Text="Analisando os caminhos autorizados, somente leitura...";
        try {
                        var token=operation!.Token;
            var progress=new Progress<(int Done,int Total,string Label)>(v=>{if(working&&!token.IsCancellationRequested){operationBar.Maximum=Math.Max(1,v.Total);operationBar.Value=v.Done;status.Text=$"Analisando {v.Done}/{v.Total} · {v.Label}";}});
            var groups=await Task.Run(()=>{
                var rules=Cleaner.Rules();var result=new List<Group>();int done=0;
                foreach(var rule in rules){token.ThrowIfCancellationRequested();var g=Cleaner.Scan(rule,token);if(g.Files.Count>0||g.Errors>0)result.Add(g);((IProgress<(int,int,string)>)progress).Report((++done,rules.Count,rule.Name));}
                return result.OrderByDescending(g=>g.Bytes).ToList();
            });
            token.ThrowIfCancellationRequested();
            var planCache=await Task.Run(()=>groups.Where(g=>g.Busy&&g.Files.Count>0).GroupBy(g=>g.Rule.Processes.FirstOrDefault()??"").ToDictionary(g=>g.Key,g=>AppRestart.Plan(g.First().Rule)));
            token.ThrowIfCancellationRequested();
            foreach(var g in groups) {
                var plan=g.Busy&&planCache.TryGetValue(g.Rule.Processes.FirstOrDefault()??"",out var cachedPlan)?cachedPlan:null; if(plan!=null)restartPlans[g]=plan;
                var cb=new CheckBox{Foreground=Text,IsEnabled=(!g.Busy||plan!=null)&&g.Files.Count>0,IsChecked=!g.Busy&&!g.Rule.Optional&&g.Files.Count>0&&DefaultChecked(g.Rule),Margin=new Thickness(0,5,0,5),Content=$"{g.Rule.Name}  ·  {Format(g.Bytes)}  ·  {g.Files.Count} arquivos"+(g.Busy?"  [app aberto — ignorado]":g.Rule.Shader?"  [opcional — pode recompilar shaders]":g.Rule.Logs?"  [opcional — diagnóstico antigo]":"")+(g.Errors>0?$"  [acessos ignorados: {g.Errors}]":"")};
                cb.ToolTip=g.Rule.Root;cb.Checked+=(_,_)=>UpdateSelection();cb.Unchecked+=(_,_)=>UpdateSelection();
                selected.Add((g,cb));
            }
            BuildCategories();hasScan=true;status.Text="Análise concluída. Nenhum arquivo foi excluído.";
        }catch(OperationCanceledException){status.Text="Análise cancelada. Nenhum arquivo excluído.";}catch(Exception ex){status.Text="Falha na análise: "+ex.Message;}
        finally{EndOperation();UpdateSelection();RefreshDisk();}
    }
    void BuildCategories() {
        var apps=selected.GroupBy(x=>x.Group.Rule.Name.Split(" / ")[0],StringComparer.OrdinalIgnoreCase).OrderByDescending(x=>x.Sum(y=>y.Group.Bytes)).ToList();
        if(apps.Count==0){rows.Children.Add(T("Nenhum cache elegível encontrado.",13,Muted));return;}
        var cards=new List<(string Name,Border Card)>();
        var actions=new WrapPanel{Margin=new Thickness(0,0,0,8)};
        actions.Children.Add(Action("Marcar todos (seguros)",false,()=>{foreach(var x in selected)if(x.Check.IsEnabled&&!x.Group.Busy&&!x.Group.Rule.Optional)x.Check.IsChecked=true;}));
        actions.Children.Add(Action("Desmarcar todos",false,()=>{foreach(var x in selected)x.Check.IsChecked=false;}));
        rows.Children.Add(actions);
        var filter=new TextBox{Background=B("#171C19"),Foreground=Text,BorderBrush=BorderColor,Padding=new Thickness(10,7,10,7),Margin=new Thickness(0,0,0,10)};
        System.Windows.Automation.AutomationProperties.SetName(filter,"Pesquisar aplicativos");
        rows.Children.Add(T("Pesquisar aplicativos ou categorias",12,Muted));rows.Children.Add(filter);
        filter.TextChanged+=(_,_)=>{foreach(var item in cards)item.Card.Visibility=item.Name.Contains(filter.Text.Trim(),StringComparison.OrdinalIgnoreCase)?Visibility.Visible:Visibility.Collapsed;};
        foreach(var app in apps) {
            var entries=app.ToList();var enabled=entries.Where(x=>x.Check.IsEnabled).ToList();
            var body=new StackPanel{Margin=new Thickness(0,9,0,0),Visibility=Visibility.Collapsed};
            var root=new StackPanel();
            var header=new Grid();
            header.ColumnDefinitions.Add(new(){Width=new GridLength(34)});
            header.ColumnDefinitions.Add(new(){Width=new GridLength(1,GridUnitType.Star)});
            header.ColumnDefinitions.Add(new(){Width=new GridLength(110)});
            header.ColumnDefinitions.Add(new(){Width=new GridLength(44)});
            var all=new CheckBox{IsEnabled=enabled.Count>0,IsThreeState=false,VerticalAlignment=VerticalAlignment.Center,HorizontalAlignment=HorizontalAlignment.Left,ToolTip="Marcar ou desmarcar todos os itens disponíveis deste aplicativo. Pode incluir itens opcionais e apps abertos."};
            System.Windows.Automation.AutomationProperties.SetName(all,"Selecionar todos de "+app.Key);
            header.Children.Add(all);
            var info=new StackPanel{VerticalAlignment=VerticalAlignment.Center};var title=T(app.Key,16,Text,true);title.Margin=new Thickness(0,0,0,3);var titleRow=new StackPanel{Orientation=Orientation.Horizontal};titleRow.Children.Add(AppBadge(app.Key));titleRow.Children.Add(title);info.Children.Add(titleRow);
            var sub=T("",12,Muted);sub.Margin=new Thickness(0);info.Children.Add(sub);Grid.SetColumn(info,1);header.Children.Add(info);
            var size=T(Format(entries.Sum(x=>x.Group.Bytes)),14,Green,true);size.Margin=new Thickness(0,0,12,0);size.TextAlignment=TextAlignment.Right;size.VerticalAlignment=VerticalAlignment.Center;Grid.SetColumn(size,2);header.Children.Add(size);
            bool expanded=false;
            var toggle=Action("⌄",false,()=>{});toggle.Margin=new Thickness(0);toggle.Padding=new Thickness(8,4,8,4);toggle.ToolTip="Expandir ou recolher "+app.Key;toggle.Click+=(_,_)=>{expanded=!expanded;body.Visibility=expanded?Visibility.Visible:Visibility.Collapsed;toggle.Content=expanded?"⌃":"⌄";if(expanded)body.BeginAnimation(OpacityProperty,new System.Windows.Media.Animation.DoubleAnimation(0,1,TimeSpan.FromMilliseconds(140)));};
            Grid.SetColumn(toggle,3);header.Children.Add(toggle);
            void Sync(){
                int count=enabled.Count(x=>x.Check.IsChecked==true);
                all.IsChecked=count==0?false:count==enabled.Count?true:null;
                int locked=entries.Count-enabled.Count;
                string state=$"{count}/{enabled.Count} selecionados · {entries.Count} categorias"+(locked>0?$" · {locked} indisponíveis":"");
                if(entries.Any(x=>x.Group.Busy&&restartPlans.ContainsKey(x.Group)))state+=" · app aberto: fechamento opcional";
                if(entries.Any(x=>x.Group.Rule.Optional))state+=" · itens opcionais";
                sub.Text=state;
            }
            all.Click+=(_,_)=>{
                bool target=enabled.Any(x=>x.Check.IsChecked!=true);
                if(enabled.All(x=>x.Check.IsChecked==true))target=false;
                foreach(var x in enabled)x.Check.IsChecked=target;
                Sync();
            };
            foreach(var x in entries){body.Children.Add(ResultRow(x.Group,x.Check));x.Check.Checked+=(_,_)=>Sync();x.Check.Unchecked+=(_,_)=>Sync();}
            root.Children.Add(header);root.Children.Add(body);Sync();
            var category=new Border{Child=root,Background=B("#242926"),BorderBrush=BorderColor,BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(10),Padding=new Thickness(12),Margin=new Thickness(0,0,0,8)};cards.Add((string.Join(" ",entries.Select(x=>x.Group.Rule.Name)),category));rows.Children.Add(category);
        }
    }
    UIElement ResultRow(Group g,CheckBox cb) {
        var grid=new Grid();
        grid.ColumnDefinitions.Add(new(){Width=new GridLength(32)});
        grid.ColumnDefinitions.Add(new(){Width=new GridLength(1,GridUnitType.Star)});
        grid.ColumnDefinitions.Add(new(){Width=new GridLength(96)});
        grid.ColumnDefinitions.Add(new(){Width=new GridLength(82)});
        cb.Content=null;cb.Margin=new Thickness(0,0,8,0);cb.VerticalAlignment=VerticalAlignment.Center;
        System.Windows.Automation.AutomationProperties.SetName(cb,g.Rule.Name);
        grid.Children.Add(cb);
        var info=new StackPanel();
        var title=T(g.Rule.Name,13,g.Busy?Muted:Text,true);title.Margin=new Thickness(0,0,0,3);info.Children.Add(title);
        string state=g.Busy?(restartPlans.ContainsKey(g)?"Aberto · se marcado, fecha e reabre":"Aberto · feche manualmente para limpar"):g.Rule.Shader?"Opcional · recompilação de shaders":g.Rule.Logs?"Opcional · diagnóstico antigo":g.Rule.Temp?"Opcional · temporário antigo (30+ dias)":"Cache elegível";
        if(g.Errors>0)state+=" · acessos ignorados: "+g.Errors;
        var sub=T(state,11,g.Busy?(restartPlans.ContainsKey(g)?B("#D5B578"):Muted):g.Rule.Optional?B("#D5B578"):Muted);sub.Margin=new Thickness(0);info.Children.Add(sub);
        Grid.SetColumn(info,1);grid.Children.Add(info);
        var size=T(Format(g.Bytes),13,g.Busy?Muted:Green,true);size.TextAlignment=TextAlignment.Right;size.VerticalAlignment=VerticalAlignment.Center;size.Margin=new Thickness(0,0,10,0);Grid.SetColumn(size,2);grid.Children.Add(size);
        var count=T(g.Files.Count.ToString("N0")+" arq.",11,Muted);count.TextAlignment=TextAlignment.Right;count.VerticalAlignment=VerticalAlignment.Center;count.Margin=new Thickness(0);Grid.SetColumn(count,3);grid.Children.Add(count);
        return new Border{Child=grid,Background=B("#242926"),BorderBrush=BorderColor,BorderThickness=new Thickness(1),CornerRadius=new CornerRadius(8),Padding=new Thickness(12,9,12,9),Margin=new Thickness(0,0,0,6),ToolTip=g.Rule.Root};
    }
    void UpdateSelection() {
        var picks=selected.Where(x=>x.Check.IsChecked==true&&x.Check.IsEnabled).ToList();
        summary.Text=hasScan?$"{selected.Sum(x=>x.Group.Files.Count)} arquivos candidatos · {Format(selected.Sum(x=>x.Group.Bytes))} analisados\nSelecionado: {picks.Sum(x=>x.Group.Files.Count)} arquivos · {Format(picks.Sum(x=>x.Group.Bytes))} (estimativa; arquivos em uso serão ignorados).":"";
        if(hasScan){var apps=picks.Where(x=>restartPlans.ContainsKey(x.Group)).Select(x=>restartPlans[x.Group].Label).Distinct().ToList();if(apps.Count>0)summary.Text+="\nFechar e reabrir: "+string.Join(", ",apps);}
        clean.IsEnabled=!working&&hasScan&&(picks.Count>0||SelectedMaintenance().Count>0);
        if(!working&&hasScan)QueuePreferences();
    }
    async Task Apply() {
        if(working||!hasScan)return;
        var picks=selected.Where(x=>x.Check.IsEnabled&&x.Check.IsChecked==true).Select(x=>x.Group).ToList();
        if(picks.Count==0&&SelectedMaintenance().Count==0)return;
        var plans=picks.Where(g=>restartPlans.ContainsKey(g)).Select(g=>restartPlans[g]).DistinctBy(p=>p.Key).ToList();
        var windowsSteps=SelectedMaintenance();
        var restartText=plans.Count==0?"":"\n\nAplicativos a fechar normalmente e reabrir: "+string.Join(", ",plans.Select(p=>p.Label))+".\nSalve o trabalho e encerre chamadas/downloads antes. Abas e janelas podem não ser restauradas; a reabertura depende das configurações do aplicativo. Se não encerrar normalmente, a limpeza dele será ignorada.";
        if(!OptimizeDialog.Confirm("Confirmar limpeza",$"Excluir permanentemente até {picks.Sum(x=>x.Files.Count)} arquivos de cache, logs e temporários selecionados ({Format(picks.Sum(x=>x.Bytes))})? Arquivos bloqueados ou alterados serão ignorados. Nenhum encerramento forçado será usado."+restartText+(windowsSteps.Count>0?"\n\nEtapas Windows selecionadas: "+string.Join(", ",windowsSteps.Select(x=>x.Label))+". Cada ferramenta pode pedir elevação e confirmação própria.":""),"Executar otimização"))return;
        SavePreferences();BeginOperation();status.Text="Encerrando apenas apps autorizados e limpando a seleção...";
        long before=0;
        try {
            before=new DriveInfo("C").AvailableFreeSpace;
            var token=operation!.Token;
            operationBar.Maximum=Math.Max(1,picks.Sum(g=>g.Files.Count));operationBar.Value=0;
            var progress=new Progress<(int Done,int Removed,long Bytes,string Label)>(v=>{if(working&&!token.IsCancellationRequested){operationBar.Value=Math.Min(v.Done,operationBar.Maximum);status.Text=$"{v.Label} · {v.Done}/{picks.Sum(g=>g.Files.Count)} verificados · {v.Removed} removidos · {Format(v.Bytes)}";}});
            var result=await Task.Run(()=>AppRestart.Run(picks,plans,token,(d,n,b,l)=>((IProgress<(int,int,long,string)>)progress).Report((d,n,b,l))));
            var outcome=result.Outcome;
            string windowsReport=token.IsCancellationRequested?"Etapas Windows não iniciadas: cancelamento solicitado.":await ExecuteMaintenance(windowsSteps,token);
            long after=new DriveInfo("C").AvailableFreeSpace;
            status.Text=$"{(token.IsCancellationRequested?"Operação cancelada; resultado parcial":"Limpeza finalizada")}: {outcome.Removed} removidos, {outcome.Skipped} ignorados. Tamanho dos arquivos removidos: {Format(outcome.Bytes)}. Variação real no C: {(after>=before?"+":"−")}{Format(Math.Abs(after-before))}.";
            if(!string.IsNullOrWhiteSpace(result.Report))status.Text+="\n"+result.Report;
            if(!string.IsNullOrWhiteSpace(windowsReport))status.Text+="\n"+windowsReport;
            try{Directory.CreateDirectory(logDir);File.AppendAllText(Path.Combine(logDir,"historico.txt"),DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss")+" | "+status.Text+Environment.NewLine,Encoding.UTF8);}catch{status.Text+=" Histórico não pôde ser gravado.";}
        }catch(Exception ex){status.Text="Operação interrompida: "+ex.Message;}
        finally{hasScan=false;EndOperation();foreach(var step in maintenance)step.Check.IsChecked=false;selected.Clear();restartPlans.Clear();rows.Children.Clear();summary.Text="Faça uma nova análise antes de outra limpeza.";clean.IsEnabled=false;RefreshDisk();}
    }
    void ShowMaintenance() {
        Clear();Head("SISTEMA / FERRAMENTAS","Manutenção Windows","Use os controles oficiais. Nenhuma tarefa de sistema roda automaticamente.");
        void Item(string title,string desc,Action action){var p=new StackPanel();p.Children.Add(T(title,19,Text,true));p.Children.Add(T(desc,13,Muted));p.Children.Add(Action("Abrir ferramenta",false,action));page.Children.Add(Card(p));}
        Item("Limpeza de Disco (cleanmgr)","Abre a ferramenta oficial para C:. Selecione as categorias após revisar; não utiliza presets antigos nem apaga arquivos automaticamente.",()=>RunCommand("cleanmgr.exe /d C:"));
        Item("Arquivos temporários e Windows Update","O Windows identifica temporários e atualizações substituídas. Revise as categorias e mantenha Downloads e instalações anteriores se ainda precisar delas.",()=>Launch("ms-settings:storagesense"));
        Item("Lixeira","Abre a lixeira para revisar e restaurar arquivos antes de esvaziar. Nunca é esvaziada pela limpeza automática.",()=>Launch("shell:RecycleBinFolder"));
        Item("Otimização completa do Windows (guiada)","Abre cleanmgr para sua seleção; depois executa DISM StartComponentCleanup, otimização C: conforme a mídia e Flush DNS. Confirme somente se deseja todas as etapas. Não usa ResetBase.",()=>RunCommand("start /wait cleanmgr.exe /d C: && DISM /Online /Cleanup-Image /StartComponentCleanup && defrag C: /O /V && ipconfig /flushdns"));
        Item("Analisar componentes do Windows","Relatório oficial do DISM para verificar se a limpeza do WinSxS é recomendada.",()=>RunCommand("DISM /Online /Cleanup-Image /AnalyzeComponentStore"));
        Item("Armazenamento do Windows","Temporários, recomendações de limpeza e sensor de armazenamento. Revise as categorias antes de confirmar.",()=>Launch("ms-settings:storagesense"));
        Item("Otimizar unidades","Interface oficial de desfragmentação/TRIM.",()=>Launch("dfrgui.exe"));
        Item("Verificar integridade","DISM CheckHealth e SFC verifyonly; somente verificação, sem reparo.",()=>RunCommand("DISM /Online /Cleanup-Image /CheckHealth && sfc /verifyonly"));
        Item("Reparar integridade","DISM RestoreHealth e SFC scannow. Execute apenas se houver necessidade.",()=>RunCommand("DISM /Online /Cleanup-Image /RestoreHealth && sfc /scannow"));
        Item("Componentes antigos","DISM StartComponentCleanup, sem ResetBase. O Windows decide o que pode remover.",()=>RunCommand("DISM /Online /Cleanup-Image /StartComponentCleanup"));
        Item("Flush DNS","Limpa somente o cache DNS, sem fechar aplicativos.",()=>RunCommand("ipconfig /flushdns"));
        Item("Otimizar C: diretamente","Executa o método adequado ao tipo de unidade, por meio do Windows.",()=>RunCommand("defrag C: /O /V"));
        Item("NuGet · cache HTTP","Limpa apenas downloads HTTP, sem remover pacotes instalados/global-packages. Encerre builds antes; futuras restaurações podem precisar de rede.",()=>RunDevCommand("dotnet nuget locals http-cache --clear",new[]{"dotnet","MSBuild","devenv","NuGet"}));
        Item("Python · cache pip","Limpa apenas os caches de HTTP e wheels. Não desinstala pacotes. Encerre builds antes; poderá precisar baixar pacotes novamente.",()=>RunDevCommand("python -m pip cache purge",new[]{"python","pythonw","py","pip","uv"}));
        Item("NVIDIA · revisar armazenamento","Abre o diretório de downloads e preparação de atualizações para inspeção. O Optimize não remove instaladores, arquivos de status ou drivers automaticamente.",()=>OpenReview(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),@"NVIDIA Corporation\NVIDIA App\UpdateFramework")));
        Item("Claude · revisar armazenamento","Abre LocalCache para inspeção. Pode conter ambientes, ferramentas e dependências de projetos; não é um alvo de exclusão automática.",()=>OpenReview(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Packages\Claude_pzs8sxrjxfjjc\LocalCache")));
        Item("Hardware","Informações oficiais do sistema.",()=>Launch("msinfo32.exe"));
    }
    static void OpenReview(string folder) {
        if(!Directory.Exists(folder)||!Cleaner.SafePath(folder)){OptimizeDialog.Notice("Pasta indisponível","O caminho não existe ou não passou na verificação.");return;}
        try {Process.Start(new ProcessStartInfo("explorer.exe"){UseShellExecute=true,Arguments="\""+folder+"\""});}catch(Exception e){OptimizeDialog.Notice("Não foi possível abrir a pasta",e.Message);}
    }
    static void RunDevCommand(string command,string[] names) {
        bool Busy(){try{foreach(var p in Process.GetProcesses())using(p){if(names.Contains(p.ProcessName,StringComparer.OrdinalIgnoreCase))return true;}return false;}catch{return true;}}
        if(Busy()){OptimizeDialog.Notice("Ferramentas em uso","Encerre os processos de desenvolvimento correspondentes antes de limpar este cache.");return;}
        if(!OptimizeDialog.Confirm("Limpeza de desenvolvimento","Executar somente este comando oficial?\n\n"+command+"\n\nO cache poderá precisar ser baixado novamente. Não execute durante builds ou instalações.","Limpar cache"))return;
        if(Busy()){OptimizeDialog.Notice("Ferramentas em uso","A limpeza foi cancelada porque uma ferramenta de desenvolvimento iniciou.");return;}
        try{Process.Start(new ProcessStartInfo("cmd.exe","/d /k "+command){UseShellExecute=true,WorkingDirectory=Environment.GetFolderPath(Environment.SpecialFolder.System)});}catch(Exception e){OptimizeDialog.Notice("Falha ao executar",e.Message);}
    }
    static void RunCommand(string command) {
        if(!OptimizeDialog.Confirm("Confirmar manutenção","Executar o seguinte comando oficial do Windows?\n\n"+command,"Executar"))return;
        try{Process.Start(new ProcessStartInfo("cmd.exe","/k "+command){UseShellExecute=true,Verb="runas"});}catch(Exception e){OptimizeDialog.Notice("Não foi possível abrir a ferramenta",e.Message);}
    }
    static void Launch(string file,bool admin=false){try{Process.Start(new ProcessStartInfo(file){UseShellExecute=true,Verb=admin?"runas":""});}catch(Exception e){OptimizeDialog.Notice("Não foi possível abrir a ferramenta",e.Message);}}
    void ShowHistory(){Clear();Head("RELATÓRIOS","Histórico","Registro local de limpezas executadas pelo aplicativo.");var f=Path.Combine(logDir,"historico.txt");try{page.Children.Add(Card(T(File.Exists(f)?File.ReadAllText(f):"Nenhuma limpeza registrada.",13,Muted)));}catch(Exception e){page.Children.Add(T(e.Message));}}
    void ShowAbout(){Clear();Head("OPTIMIZE 3.0","Segurança e escopo","Aplicativo local, sem telemetria, sem inicialização automática e sem elevação para limpeza.");page.Children.Add(Card(T("Regras explícitas de cache por aplicativo; idade mínima de dois dias (shaders: sete; logs: trinta). Verificação de caminhos e links, rejeição de hardlinks e arquivos criptografados, identidade do arquivo conferida entre análise e exclusão, validação do handle exclusivo antes de excluir, arquivo em uso, alterações após a análise e confirmação obrigatória. Apps abertos compatíveis podem ser selecionados mediante confirmação. Não há encerramento forçado. Temporários: apenas nomes conhecidos, antigos e fora de uso; pastas e autosaves são preservados. Lixeira, Windows Update e componentes são tratados pelas ferramentas oficiais. Instaladores NVIDIA, Claude e dependências permanecem protegidos. Não existe risco zero. O BAT original permanece intacto.",14,Muted)));}
}
internal static class SelfTest {
    public static void Run(string output) {
        var root=Path.Combine(AppContext.BaseDirectory,"TestFixture-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
        var cache=Directory.CreateDirectory(Path.Combine(root,"Cache")).FullName;
        var outside=Directory.CreateDirectory(Path.Combine(root,"Outside")).FullName;
        var old=DateTime.UtcNow.AddDays(-10);
        string Make(string d,string n,bool age=true){var p=Path.Combine(d,n);File.WriteAllText(p,"fixture");if(age){File.SetCreationTimeUtc(p,old);File.SetLastWriteTimeUtc(p,old);}return p;}
        var allowed=Make(cache,"data_0");var locked=Make(cache,"data_1");var fresh=Make(cache,"data_2",false);var sensitive=Make(cache,"Cookies");var db=Make(cache,"data.sqlite");var other=Make(outside,"data_0");var unknown=Make(cache,"notes.txt");
        var rule=new Rule("fixture",cache,[],2);
        using(var h=new FileStream(locked,FileMode.Open,FileAccess.ReadWrite,FileShare.None)) {
            var g=Cleaner.Scan(rule);var result=Cleaner.Clean([g]);
            bool ok=!File.Exists(allowed)&&File.Exists(locked)&&File.Exists(fresh)&&File.Exists(sensitive)&&File.Exists(db)&&File.Exists(other)&&File.Exists(unknown)&&result.Removed==1;
            File.WriteAllText(output,$"PASS={ok}; Removed={result.Removed}; Skipped={result.Skipped}; Fixture={root}");
        }
    }
}