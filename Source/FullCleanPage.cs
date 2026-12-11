using System.IO;
using System.Diagnostics;
using System.Text;
using System.Windows;
using System.Windows.Controls;

namespace Optimize;

internal sealed partial class Dashboard {
    readonly Dictionary<string, CheckBox> fullChecks = new();
    CheckBox? fullCloseApps;
    readonly TextBlock fullStatus = new() { TextWrapping = TextWrapping.Wrap };
    readonly TextBox fullLog = new() { IsReadOnly = true, TextWrapping = TextWrapping.Wrap, MinHeight = 160, MaxHeight = 360, VerticalScrollBarVisibility = ScrollBarVisibility.Auto, FontFamily = new System.Windows.Media.FontFamily("Consolas"), FontSize = 12 };
    readonly ProgressBar fullBar = new() { Height = 8, Maximum = 1, Margin = new Thickness(0, 6, 0, 10), Visibility = Visibility.Collapsed };
    Button? fullStart;

    void ShowFullClean() {
        Clear();
        Head("LIMPEZA / COMPLETA", "Limpeza Completa", "Limpa de verdade: temporários, caches, Windows Update, Lixeira e Limpeza de Disco automática. Pede administrador só agora.");
        var box = new StackPanel();
        box.Children.Add(T("O QUE SERÁ LIMPO", 11, Muted, true));
        foreach (var step in FullClean.Steps) {
            if (!fullChecks.TryGetValue(step.Key, out var cb)) { cb = new CheckBox { IsChecked = step.DefaultOn }; fullChecks[step.Key] = cb; }
            var label = new StackPanel();
            label.Children.Add(new TextBlock { Text = step.Label, Foreground = Text, FontWeight = FontWeights.SemiBold });
            label.Children.Add(new TextBlock { Text = step.Description, Foreground = Muted, FontSize = 12, TextWrapping = TextWrapping.Wrap });
            box.Children.Add(Row(cb, label, step.Label));
        }
        box.Children.Add(Space(8));
        fullCloseApps ??= new CheckBox { IsChecked = true };
        box.Children.Add(Row(fullCloseApps, new TextBlock { Text = "Fechar navegadores e apps abertos para limpar o cache deles (desmarcado: apps abertos são pulados)", Foreground = Text, TextWrapping = TextWrapping.Wrap }, "Fechar apps abertos"));
        page.Children.Add(Card(box));

        var run = new StackPanel();
        fullStart ??= Action("Iniciar Limpeza Completa", true, async () => await RunFullClean());
        foreach (var el in new FrameworkElement[] { fullStart, fullBar, fullStatus, fullLog }) if (el.Parent is Panel p) p.Children.Remove(el);
        run.Children.Add(fullStart); run.Children.Add(fullBar); run.Children.Add(fullStatus); run.Children.Add(fullLog);
        fullStatus.Foreground = Muted; fullLog.Background = Panel; fullLog.Foreground = Text; fullLog.BorderBrush = BorderColor;
        if (string.IsNullOrEmpty(fullStatus.Text)) fullStatus.Text = "Salve o que estiver fazendo no navegador antes de começar.";
        page.Children.Add(Card(run));
    }

    // O tema deste app desenha só a caixa do CheckBox (ignora Content), então o texto fica ao lado, num Grid.
    // Clicar no texto também marca/desmarca.
    static Grid Row(CheckBox cb, FrameworkElement label, string name) {
        if (cb.Parent is Panel old) old.Children.Remove(cb);
        cb.Content = null; cb.VerticalAlignment = VerticalAlignment.Top; cb.HorizontalAlignment = HorizontalAlignment.Left; cb.Margin = new Thickness(0, 2, 12, 0);
        System.Windows.Automation.AutomationProperties.SetName(cb, name);
        var g = new Grid { Margin = new Thickness(0, 4, 0, 6), Background = System.Windows.Media.Brushes.Transparent, Cursor = System.Windows.Input.Cursors.Hand };
        g.ColumnDefinitions.Add(new() { Width = GridLength.Auto }); g.ColumnDefinitions.Add(new() { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(label, 1); g.Children.Add(cb); g.Children.Add(label);
        label.MouseLeftButtonUp += (_, _) => { if (cb.IsEnabled) cb.IsChecked = cb.IsChecked != true; };
        return g;
    }

    async Task RunFullClean() {
        if (working || StorageWorking) return;
        var keys = fullChecks.Where(x => x.Value.IsChecked == true).Select(x => x.Key).ToList();
        if (keys.Count == 0) { OptimizeDialog.Notice("Nada selecionado", "Marque pelo menos uma etapa."); return; }
        bool close = fullCloseApps?.IsChecked == true;
        var open = FullClean.Browsers.Concat(FullClean.Apps)
            .Where(a => (keys.Contains("browsers") && FullClean.Browsers.Contains(a)) || (keys.Contains("apps") && FullClean.Apps.Contains(a)))
            .Where(a => FullClean.Running(a.Processes)).Select(a => a.Label).Distinct().ToList();
        var msg = new StringBuilder("Etapas:\n");
        foreach (var s in FullClean.Steps.Where(s => keys.Contains(s.Key))) msg.Append("• ").Append(s.Label).Append('\n');
        if (open.Count > 0) msg.Append(close ? "\nSerão FECHADOS: " : "\nAbertos (serão pulados): ").Append(string.Join(", ", open)).Append('\n');
        if (keys.Contains("recycle")) msg.Append("\nA Lixeira será esvaziada. Não dá para desfazer.\n");
        msg.Append("\nO Windows vai pedir permissão de administrador.");
        if (!OptimizeDialog.Confirm("Limpeza Completa", msg.ToString(), "Limpar agora")) return;

        Directory.CreateDirectory(logDir);
        var progressFile = Path.Combine(logDir, "limpeza-completa.txt");
        try { File.Delete(progressFile); } catch { }
        string Q(string s) => "\"" + Path.TrimEndingDirectorySeparator(s) + "\"";
        var args = string.Join(" ", "--full-clean", Q(progressFile), string.Join(",", keys), close ? "close" : "keep",
            Q(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)),
            Q(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData)),
            Q(Path.GetTempPath()));

        Process? proc;
        try { proc = Process.Start(new ProcessStartInfo(Environment.ProcessPath!, args) { UseShellExecute = true, Verb = "runas", WindowStyle = ProcessWindowStyle.Hidden }); }
        catch (System.ComponentModel.Win32Exception) { fullStatus.Text = "Permissão de administrador negada. Nada foi limpo."; return; }
        catch (Exception e) { fullStatus.Text = "Não foi possível iniciar: " + e.Message; return; }
        if (proc == null) return;

        working = true; fullStart!.IsEnabled = false; fullBar.Visibility = Visibility.Visible; fullBar.Value = 0; fullLog.Text = "";
        fullStatus.Text = "Limpando...";
        long pos = 0; string? done = null; var sb = new StringBuilder();
        void Pump() {
            try {
                if (!File.Exists(progressFile)) return;
                using var fs = new FileStream(progressFile, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
                fs.Seek(pos, SeekOrigin.Begin);
                using var r = new StreamReader(fs, Encoding.UTF8);
                var chunk = r.ReadToEnd();
                int cut = chunk.LastIndexOf('\n');
                if (cut < 0) return;
                pos += Encoding.UTF8.GetByteCount(chunk[..(cut + 1)]);
                foreach (var line in chunk[..cut].Split('\n')) {
                    var l = line.TrimEnd('\r'); var parts = l.Split('|');
                    if (parts[0] == "STEP" && parts.Length >= 4) { fullBar.Maximum = int.Parse(parts[2]); fullBar.Value = int.Parse(parts[1]) - 1; fullStatus.Text = $"[{parts[1]}/{parts[2]}] {parts[3]}..."; sb.AppendLine("▸ " + parts[3]); }
                    else if (parts[0] == "LOG") sb.AppendLine(l[4..]);
                    else if (parts[0] == "DONE") done = l;
                }
                fullLog.Text = sb.ToString(); fullLog.ScrollToEnd();
            } catch { }
        }
        try {
            while (!proc.HasExited) { Pump(); await Task.Delay(400); }
            Pump();
        } finally { proc.Dispose(); working = false; fullStart.IsEnabled = true; fullBar.Visibility = Visibility.Collapsed; RefreshDisk(); }

        string summaryText;
        if (done != null) {
            var d = done.Split('|');
            long freed = long.Parse(d[1]), bytes = long.Parse(d[2]);
            summaryText = $"Limpeza Completa finalizada: {d[3]} arquivos apagados ({FullClean.Fmt(bytes)}), {d[4]} em uso/pulados. Espaço liberado no C: {FullClean.Fmt(freed)}.";
        } else summaryText = "A Limpeza Completa terminou sem relatório (processo interrompido?).";
        fullStatus.Text = summaryText; fullStatus.Foreground = Green;
        try { File.AppendAllText(Path.Combine(logDir, "historico.txt"), DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss") + " | " + summaryText + Environment.NewLine + sb, Encoding.UTF8); } catch { }
    }
}
