//! On-demand, local startup inventory. Never return command lines to the UI.
use crate::diagnostics::measured;

const INVENTORY: &str = r#"
function filename([string]$command) {
    # Ambiguous unquoted paths with spaces are deliberately omitted.
    if ($command -match '^\s*(?:"([^"]+\.exe)"|([^\s"]+\.exe))(?=\s|$)') {
        try { return [IO.Path]::GetFileName($Matches[1] + $Matches[2]) } catch {}
    }
    return '—'
}
function field([string]$value) {
    $value = $value -replace '[\p{Cc}\p{Cf}]',' '
    if ($value.Length -gt 80) { return $value.Substring(0,79) + '…' }
    return $value
}
function state($s) {
    switch ([string]$s) {
        'Running' { 'em execução' }
        'Stopped' { 'parado' }
        'Paused' { 'pausado' }
        { $_ -in 'Start Pending','StartPending' } { 'iniciando' }
        { $_ -in 'Stop Pending','StopPending' } { 'parando' }
        'Ready' { 'pronta' }
        'Queued' { 'na fila' }
        'Disabled' { 'desativado' }
        'Manual' { 'manual' }
        'Automatic' { 'automático' }
        'Healthy' { 'íntegro' }
        'Warning' { 'atenção' }
        'Unhealthy' { 'com falha' }
        default { $_ }
    }
}
function entry($name,$exe,$state) {
    $script:entries += 1
    $row = "$(field $name)  ·  $(field $exe)  ·  $state"
    $size = [Text.Encoding]::UTF8.GetByteCount($row) + 2
    if (($script:budget - $size) -ge 0) {
        $script:budget -= $size
        $script:shown += 1
        $row
    }
}
'SERVIÇOS  ·  Nome, executável, inicialização e estado'
$budget = 62000
$entries = $shown = 0
try {
    Get-CimInstance -ClassName Win32_Service -Property Name,StartMode,State,PathName |
        Sort-Object Name | ForEach-Object {
            $mode = switch ($_.StartMode) {
                'Disabled' { 'desativado' }
                'Manual' { 'manual' }
                'Auto' { 'automático' }
                default { 'outro' }
            }
            entry $_.Name (filename $_.PathName) "$mode / $(state $_.State)"
        }
    $servicesCount = $entries
    $serviceRows = $shown
    "Exibidos $shown de $entries serviços visíveis."
} catch { 'Consulta de serviços indisponível ou parcial.' }
''
'TAREFAS AGENDADAS  ·  Nome, executável e estado'
$budget = 62000
$entries = $shown = 0
try {
    Get-ScheduledTask | Sort-Object TaskName | ForEach-Object {
        $task = $_
        $mode = if ($task.State -eq 'Disabled' -or $task.Settings.Enabled -eq $false) {
            'desativada'
        } elseif ($task.Settings.Enabled -eq $true) { 'ativada' } else { 'indefinida' }
        $names = foreach ($action in $task.Actions) {
            $path = ([string]$action.Execute).Trim().Trim('"')
            if ($path -match '^(?:[A-Za-z]:\\|%[\w()]+%\\)?(?:[^\\/:*?"<>|]+\\)*[^\\/:*?"<>|]+\.exe$') {
                try { [IO.Path]::GetFileName($path) } catch {}
            }
        }
        if (!$names) { $names = '—' }
        entry $task.TaskName ($names -join ', ') "$mode / $(state $task.State)"
    }
    $tasksCount = $entries
    if ($null -ne $serviceRows) { $shownCount = $serviceRows + $shown }
    "Exibidas $shown de $entries tarefas visíveis."
} catch { 'Consulta de tarefas indisponível ou parcial.' }
"OPT4|$servicesCount|$tasksCount|$shownCount"
"#;

fn classify(raw: &str) -> String {
    let mut text = String::from(
        "Possíveis atualizadores são identificados pelo nome, sem verificar atividade.\n— indica executável indisponível ou ação indireta.\n\n",
    );
    for line in raw.lines() {
        if let Some((names, _)) = line.rsplit_once("  ·  ") {
            let lower = names.to_lowercase();
            if ["update", "atualiza", "upgrade", "wuauserv", "usosvc"]
                .iter()
                .any(|word| lower.contains(word))
            {
                text.push_str("[Possível atualizador] ");
            }
        }
        text.push_str(line);
        text.push('\n');
    }
    text
}

pub fn report() -> String {
    classify(&measured(
        INVENTORY,
        ["Serviços visíveis", "Tarefas visíveis", "Linhas exibidas"],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_by_service_or_executable() {
        let rows = classify("wuauserv  ·  svchost.exe  ·  manual\nApp  ·  Updater.exe  ·  automático\nDemo  ·  demo.exe  ·  manual");
        assert_eq!(rows.matches("[Possível atualizador]").count(), 2);
    }

    #[test]
    fn does_not_print_command_lines() {
        assert!(!INVENTORY.contains(".Arguments"));
        assert_eq!(INVENTORY.matches(".PathName").count(), 1);
        assert!(INVENTORY.contains("(filename $_.PathName)"));
    }

    #[test]
    #[ignore = "Requer PowerShell local"]
    fn local_inventory() {
        let output = report();
        assert!(output.contains("SERVIÇOS") && output.contains("TAREFAS AGENDADAS"));
    }
}
