using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Input;

namespace Optimize;
internal static class OptimizeDialog {
    static Brush B(string value)=>new SolidColorBrush((Color)ColorConverter.ConvertFromString(value));
    public static bool Confirm(string title,string message,string action="Confirmar")=>Show(title,message,action,true);
    public static void Notice(string title,string message)=>Show(title,message,"Entendi",false);
    static bool Show(string title,string message,string action,bool confirmation) {
        var owner=Application.Current?.MainWindow;
        var w=new Window{Title=title,Width=560,MinHeight=210,MaxHeight=720,SizeToContent=SizeToContent.Height,ResizeMode=ResizeMode.NoResize,ShowInTaskbar=false,WindowStartupLocation=WindowStartupLocation.CenterOwner,Background=B("#191D1B"),Foreground=B("#E8ECE9"),FontFamily=new FontFamily("Segoe UI"),FontSize=14};
        if(owner!=null&&owner.IsVisible)w.Owner=owner;else w.WindowStartupLocation=WindowStartupLocation.CenterScreen;
        ModernTheme.Apply(w);
        var panel=new StackPanel{Margin=new Thickness(26)};
        panel.Children.Add(new TextBlock{Text=confirmation?"CONFIRMAÇÃO":"INFORMAÇÃO",Foreground=B(confirmation?"#D5B578":"#61D997"),FontSize=11,FontWeight=FontWeights.SemiBold,Margin=new Thickness(0,0,0,10)});
        panel.Children.Add(new TextBlock{Text=title,FontSize=23,FontWeight=FontWeights.SemiBold,TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,0,0,14)});
        var body=new TextBlock{Text=message,TextWrapping=TextWrapping.Wrap,LineHeight=21,Foreground=B("#C2CEC5")};
        panel.Children.Add(new ScrollViewer{Content=body,MaxHeight=390,VerticalScrollBarVisibility=ScrollBarVisibility.Auto});
        var footer=new StackPanel{Orientation=Orientation.Horizontal,HorizontalAlignment=HorizontalAlignment.Right,Margin=new Thickness(0,24,0,0)};
        Button Make(string label,bool primary)=>new(){Content=label,Background=B(primary?"#61D997":"#252B28"),Foreground=B(primary?"#10251A":"#E8ECE9"),BorderBrush=B(primary?"#61D997":"#465149"),Padding=new Thickness(19,9,19,9),Margin=new Thickness(8,0,0,0),FontWeight=FontWeights.SemiBold,Cursor=Cursors.Hand};
        if(confirmation){var cancel=Make("Cancelar",false);cancel.IsCancel=true;cancel.IsDefault=true;cancel.Click+=(_,_)=>w.DialogResult=false;footer.Children.Add(cancel);w.Loaded+=(_,_)=>cancel.Focus();}
        var ok=Make(action,true);ok.IsDefault=!confirmation;ok.Click+=(_,_)=>w.DialogResult=true;footer.Children.Add(ok);
        panel.Children.Add(footer);w.Content=panel;
        return w.ShowDialog()==true;
    }
}