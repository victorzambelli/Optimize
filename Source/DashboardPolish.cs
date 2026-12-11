using System.IO;
using System.Diagnostics;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;

namespace Optimize;
internal sealed partial class Dashboard {
    CancellationTokenSource? operation;
    readonly ProgressBar operationBar=new(){Height=9,Margin=new Thickness(0,6,0,10),Visibility=Visibility.Collapsed};
    Button cancelButton=null!;
    readonly StackPanel maintenanceChoices=new(){Margin=new Thickness(0,8,0,0)};
    readonly List<(string Label,string Exe,string Args,CheckBox Check)> maintenance=new();
    readonly DispatcherTimer diskTimer=new(){Interval=TimeSpan.FromSeconds(5)};
    readonly DispatcherTimer preferenceTimer=new(){Interval=TimeSpan.FromMilliseconds(400)};
    readonly HashSet<string> unselected=new(StringComparer.OrdinalIgnoreCase);
    bool remember;
    string PrefPath=>Path.Combine(AppContext.BaseDirectory,"Config","selection.txt");
    FrameworkElement AppBadge(string name){
        if(AppIcons.Get(name) is ImageSource icon)return new Image{Source=icon,Width=20,Height=20,Margin=new Thickness(0,0,10,2),VerticalAlignment=VerticalAlignment.Center};
        var chars=string.Concat(name.Split(' ',StringSplitOptions.RemoveEmptyEntries).Take(2).Select(x=>char.ToUpperInvariant(x[0])));
        if(chars.Length==1&&name.Length>=2)chars=name[..2].ToUpperInvariant();
        var label=new TextBlock{Text=chars,Foreground=Green,FontSize=10,FontWeight=FontWeights.Bold,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
        return new Border{Width=24,Height=24,CornerRadius=new CornerRadius(6),Background=B("#293D31"),Child=label,Margin=new Thickness(0,0,9,2),VerticalAlignment=VerticalAlignment.Center};
    }
    void InitializePolish() {
        cancelButton=Action("Cancelar operação",false,()=>{operation?.Cancel();cancelButton.IsEnabled=false;status.Text="Cancelamento solicitado. A etapa oficial do Windows, se iniciada, deve terminar normalmente.";});
        cancelButton.Visibility=Visibility.Collapsed;
        operationBar.Foreground=Green;operationBar.Background=B("#304137");
        diskTimer.Tick+=(_,_)=>{if(IsVisible&&!working)RefreshDisk();};diskTimer.Start();
        preferenceTimer.Tick+=(_,_)=>{preferenceTimer.Stop();SavePreferences();};
        Closed+=(_,_)=>{diskTimer.Stop();preferenceTimer.Stop();};
        try{if(File.Exists(PrefPath)){var lines=File.ReadAllLines(PrefPath);remember=lines.FirstOrDefault()=="remember=true";if(remember)foreach(var line in lines.Skip(1))unselected.Add(line);}}catch{}
        maintenanceChoices.Children.Add(T("ETAPAS OPCIONAIS DO WINDOWS",11,Muted,true));
        maintenanceChoices.Children.Add(T("Escolha antes de iniciar a limpeza. Nenhuma etapa de sistema vem marcada.",12,Muted));
        void Add(string label,string exe,string args){
            var cb=new CheckBox{VerticalAlignment=VerticalAlignment.Center,Margin=new Thickness(0,0,9,0)};
            System.Windows.Automation.AutomationProperties.SetName(cb,label);
            var row=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(0,3,0,5)};
            row.Children.Add(cb);var caption=T(label,13,Text);caption.Margin=new Thickness(0);row.Children.Add(caption);
            maintenanceChoices.Children.Add(row);maintenance.Add((label,exe,args,cb));cb.Checked+=(_,_)=>UpdateSelection();cb.Unchecked+=(_,_)=>UpdateSelection();
        }
        Add("Limpeza de Disco · revisar categorias","cleanmgr.exe","/d C:");
        Add("DISM · limpar componentes substituídos","dism.exe","/Online /Cleanup-Image /StartComponentCleanup");
        Add("Otimizar SSD/HDD C:","defrag.exe","C: /O /V");
        Add("Flush DNS","ipconfig.exe","/flushdns");
    }
    void BeginOperation(){
        operation=new CancellationTokenSource();working=true;scan.IsEnabled=false;clean.IsEnabled=false;
        cancelButton.IsEnabled=true;cancelButton.Visibility=Visibility.Visible;operationBar.Visibility=Visibility.Visible;operationBar.IsIndeterminate=false;operationBar.Maximum=100;operationBar.Value=0;rows.IsEnabled=false;maintenanceChoices.IsEnabled=false;
    }
    void EndOperation(){
        working=false;operation?.Dispose();operation=null;scan.IsEnabled=true;
        cancelButton.Visibility=Visibility.Collapsed;operationBar.Visibility=Visibility.Collapsed;operationBar.IsIndeterminate=false;rows.IsEnabled=true;maintenanceChoices.IsEnabled=true;
    }
    bool DefaultChecked(Rule r)=>!remember||!unselected.Contains(r.Name);
    void QueuePreferences(){if(!remember)return;preferenceTimer.Stop();preferenceTimer.Start();}
    void SavePreferences(){
        try{
            if(remember&&hasScan)foreach(var x in selected.Where(x=>!x.Group.Busy&&!x.Group.Rule.Optional&&x.Check.IsEnabled)){
                if(x.Check.IsChecked==true)unselected.Remove(x.Group.Rule.Name);else unselected.Add(x.Group.Rule.Name);
            }
            Directory.CreateDirectory(Path.GetDirectoryName(PrefPath)!);
            File.WriteAllLines(PrefPath,new[]{remember?"remember=true":"remember=false"}.Concat(remember?unselected:Array.Empty<string>().AsEnumerable()));
        }catch{}
    }
    void ShowSettings(){
        Clear();Head("PREFERÊNCIAS","Configurações","Controle a experiência sem reduzir a proteção dos dados.");
        var box=new StackPanel();var row=new StackPanel{Orientation=Orientation.Horizontal};
        var cb=new CheckBox{IsChecked=remember,Margin=new Thickness(0,0,10,0),VerticalAlignment=VerticalAlignment.Center};
        System.Windows.Automation.AutomationProperties.SetName(cb,"Lembrar seleção segura");
        row.Children.Add(cb);row.Children.Add(T("Lembrar seleção de caches seguros",15,Text,true));box.Children.Add(row);
        box.Children.Add(T("Aplicativos abertos, shaders, logs e temporários opcionais nunca são pré-selecionados por esta preferência.",13,Muted));
        cb.Checked+=(_,_)=>{remember=true;SavePreferences();};cb.Unchecked+=(_,_)=>{remember=false;unselected.Clear();SavePreferences();};
        box.Children.Add(Action("Restaurar seleção padrão",false,()=>{unselected.Clear();if(hasScan)foreach(var x in selected)x.Check.IsChecked=x.Check.IsEnabled&&!x.Group.Busy&&!x.Group.Rule.Optional;SavePreferences();}));
        page.Children.Add(Card(box));var safety=new StackPanel();safety.Children.Add(T("Proteções permanentes",18,Green,true));safety.Children.Add(T("Não há opção para desativar os limites de caminho, verificação de arquivos em uso ou confirmação de exclusão.",13,Muted));page.Children.Add(Card(safety));
    }
    List<(string Label,string Exe,string Args)> SelectedMaintenance()=>maintenance.Where(x=>x.Check.IsChecked==true).Select(x=>(x.Label,x.Exe,x.Args)).ToList();
    async Task<string> ExecuteMaintenance(List<(string Label,string Exe,string Args)> steps,CancellationToken token){
        if(steps.Count==0)return "";
        var report=new List<string>();operationBar.IsIndeterminate=true;
        try{
            foreach(var step in steps){
                if(token.IsCancellationRequested){report.Add("Etapas restantes não iniciadas.");break;}
                status.Text="Windows · "+step.Label+" (aguardando a ferramenta oficial)";
                try{
                    using var proc=Process.Start(new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System),step.Exe),step.Args){UseShellExecute=true,Verb="runas"});
                    if(proc==null){report.Add(step.Label+": início não confirmado.");break;}
                    await proc.WaitForExitAsync();
                    report.Add(step.Label+": ferramenta encerrada, código "+proc.ExitCode+(step.Exe=="cleanmgr.exe"?" (não confirma exclusão de arquivos)":""));
                    if(proc.ExitCode!=0)break;
                }catch(Exception e){report.Add(step.Label+": não concluído ("+e.Message+").");break;}
            }
        }finally{operationBar.IsIndeterminate=false;}
        return string.Join("\n",report);
    }
}