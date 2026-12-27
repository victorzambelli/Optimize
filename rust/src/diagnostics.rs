use std::{
    io::Read,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

// Use a fixed program and fixed query strings. No input from files or UI.
const INIT: &str = r#"
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
$ProgressPreference = 'SilentlyContinue'
$WarningPreference = 'SilentlyContinue'
$ErrorActionPreference = 'Stop'
$env:PSModulePath = "$PSHOME\Modules"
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
function line($label,$value) {
    if ([string]::IsNullOrWhiteSpace($value)) { $value = 'indisponível' }
    $value = ([string]$value) -replace '[\p{Cc}\p{Cf}]',' '
    "$label   $value"
}
"#;

const DISK: &str = r#"
'SAÚDE DAS UNIDADES  •  Dados fornecidos pelo Windows'
try {
    $disks = @(Get-PhysicalDisk)
    if (!$disks.Count) { throw 'empty' }
    $diskCount = $disks.Count
    $diskAlerts = @($disks | Where-Object { $_.HealthStatus -in 'Warning','Unhealthy' }).Count
    $diskKnown = @($disks | Where-Object { $_.HealthStatus -in 'Healthy','Warning','Unhealthy' }).Count
    foreach ($d in $disks) {
        ''
        line "Disco $($d.DeviceId)" $d.FriendlyName
        line 'Interface' $d.BusType
        line 'Tipo' $d.MediaType
        line 'Firmware' $d.FirmwareVersion
        line 'Estado' (state $d.HealthStatus)
        if ($d.HealthStatus -in 'Warning','Unhealthy') { 'ALERTA  •  Verifique seus backups e a unidade.' }
        try {
            $r = Get-StorageReliabilityCounter -PhysicalDisk $d
            if (!$r) { throw 'empty' }
            line 'Temperatura (°C)' $r.Temperature
            line 'Desgaste informado (%)' $r.Wear
            line 'Horas de operação' $r.PowerOnHours
            line 'Erros de leitura não corrigidos' $r.ReadErrorsUncorrected
            line 'Erros de escrita não corrigidos' $r.WriteErrorsUncorrected
        } catch { 'Contadores de confiabilidade indisponíveis para esta unidade.' }
    }
} catch {
    'Contadores indisponíveis. Inventário alternativo via WMI'
    try {
        Get-CimInstance Win32_DiskDrive | ForEach-Object {
            line "Disco $($_.Index)" $_.Model
            line 'Firmware' $_.FirmwareRevision
            line 'Estado WMI' $_.Status
        }
    } catch { 'O Windows não disponibilizou o inventário de discos.' }
}
''
'PREVISÃO SMART  •  Dependente do driver'
try {
    $smart = @(Get-CimInstance -Namespace root\wmi -ClassName MSStorageDriver_FailurePredictStatus)
    if (!$smart.Count) { throw 'empty' }
    foreach ($s in $smart) {
        $name = ($s.InstanceName -split '\\')[1]
        if (!$s.Active -or $null -eq $s.PredictFailure) { line $name 'previsão indisponível' }
        elseif ($s.PredictFailure) { line $name 'ALERTA DE FALHA • Verifique seus backups.' }
        else { line $name 'sem alerta do driver' }
    }
} catch { 'Previsão indisponível. O driver ou as permissões podem limitar a leitura.' }
'Valores ausentes ou zerados podem indicar sensores sem suporte.'
"OPT4|$diskCount|$diskKnown|$diskAlerts"
"#;

const SYSTEM: &str = r#"
'SISTEMA'
try {
    $os = Get-CimInstance Win32_OperatingSystem
    $build = $os.BuildNumber
    line 'Windows' "$($os.Caption) • $($os.OSArchitecture) • build $($os.BuildNumber)"
} catch {
    try {
        $os = Get-ItemProperty 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion'
        $build = $os.CurrentBuild
        line 'Windows' "$($os.EditionID) • $($os.DisplayVersion) • build $($os.CurrentBuild).$($os.UBR)"
    } catch { 'Versão do Windows indisponível.' }
}
function brief($v) {
    $t = ([string]$v).Trim()
    if ($t.Length -gt 100) { return $t.Substring(0,99) + '…' }
    return $t
}
try {
    $chips = @(Get-CimInstance Win32_Processor -Property Name,NumberOfCores,NumberOfLogicalProcessors -OperationTimeoutSec 2 | Select-Object -First 4)
    if (!$chips.Count) { throw 'empty' }
    $cores = ($chips | Measure-Object NumberOfCores -Sum).Sum
    foreach ($chip in $chips) {
        line 'Processador' (brief $chip.Name)
        line 'Núcleos físicos / lógicos' "$($chip.NumberOfCores) / $($chip.NumberOfLogicalProcessors)"
    }
} catch {
    try { line 'Processador' (Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0').ProcessorNameString }
    catch { 'Processador indisponível.' }
}
try {
    $board = Get-ItemProperty 'HKLM:\HARDWARE\DESCRIPTION\System\BIOS'
    line 'Placa-mãe' "$($board.BaseBoardManufacturer) $($board.BaseBoardProduct) $($board.BaseBoardVersion)"
    line 'BIOS' "$($board.BIOSVendor) $($board.BIOSVersion) $($board.BIOSReleaseDate)"
} catch { 'Placa-mãe e BIOS indisponíveis.' }
try {
    $fw = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control').PEFirmwareType
    switch ($fw) { 1 { 'Inicialização BIOS' } 2 { 'Inicialização UEFI' } default { 'Tipo de firmware indisponível.' } }
} catch { 'Tipo de firmware indisponível.' }
''
'VÍDEO E DRIVERS'
try {
    $cards = @(Get-CimInstance Win32_VideoController -Property Name,DriverVersion,DriverDate,CurrentHorizontalResolution,CurrentVerticalResolution,CurrentRefreshRate -OperationTimeoutSec 2 | Select-Object -First 8)
    if (!$cards.Count) { throw 'empty' }
    $gpus = $cards.Count
    foreach ($card in $cards) {
        line 'GPU' (brief $card.Name)
        line 'Driver' "$($card.DriverVersion) $($card.DriverDate)"
        if ($card.CurrentHorizontalResolution -and $card.CurrentVerticalResolution) {
            line 'Modo de vídeo' "$($card.CurrentHorizontalResolution) × $($card.CurrentVerticalResolution)"
            if ($card.CurrentRefreshRate -gt 1) { line 'Atualização (Hz)' $card.CurrentRefreshRate }
        }
    }
} catch { 'Dados de vídeo indisponíveis.' }
''
'MONITORES ATIVOS'
try {
    $screens = @(Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID -Property UserFriendlyName,ManufacturerName -Filter 'Active = TRUE' -OperationTimeoutSec 2 | Select-Object -First 12)
    if (!$screens.Count) { throw 'empty' }
    foreach ($m in $screens) {
        $brand = -join ($m.ManufacturerName | Where-Object { $_ } | ForEach-Object { [char]$_ })
        $model = -join ($m.UserFriendlyName | Where-Object { $_ } | ForEach-Object { [char]$_ })
        line 'Monitor' (brief "$brand $model")
    }
} catch { 'Modelos dos monitores indisponíveis.' }
''
'MEMÓRIA INSTALADA'
try {
    $sticks = @(Get-CimInstance Win32_PhysicalMemory -Property DeviceLocator,Manufacturer,Capacity,PartNumber,ConfiguredClockSpeed,SMBIOSMemoryType -OperationTimeoutSec 2 | Select-Object -First 32)
    if (!$sticks.Count) { throw 'empty' }
    foreach ($stick in $sticks) {
        $type = switch ($stick.SMBIOSMemoryType) { 24 {'DDR3'} 26 {'DDR4'} 30 {'LPDDR4'} 34 {'DDR5'} 35 {'LPDDR5'} default {'tipo não identificado'} }
        line (brief $stick.DeviceLocator) (brief "$($stick.Manufacturer) • $($stick.Capacity / 1GB) GiB • $type • $($stick.PartNumber)")
        if ($stick.ConfiguredClockSpeed) { line 'Velocidade configurada (MHz segundo WMI)' $stick.ConfiguredClockSpeed }
    }
} catch { 'Módulos indisponíveis.' }
foreach ($bus in 'PCI','USB') {
    ''
    "DISPOSITIVOS $bus  •  Até 40 entradas presentes"
    try {
        $devices = @(Get-CimInstance Win32_PnPEntity -Property Description,Status -Filter "Present = TRUE AND PNPDeviceID LIKE '$bus\\%'" -OperationTimeoutSec 3 | Select-Object -First 40)
        if (!$devices.Count) { 'Nenhuma entrada retornada.' }
        foreach ($dev in $devices) { line (brief $dev.Status) (brief $dev.Description) }
    } catch { 'Consulta de dispositivos indisponível.' }
}
''
'PROGRAMAS  •  Registro de desinstalação'
$paths = @('HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*',
'HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*',
'HKCU:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\*')
$apps = @(Get-ItemProperty -Path $paths -ErrorAction SilentlyContinue |
    Where-Object { $_.DisplayName -and $_.SystemComponent -ne 1 } |
    Sort-Object DisplayName,DisplayVersion -Unique)
if (!$apps.Count) { 'Nenhum programa visível nesta consulta.' }
$apps | Select-Object -First 250 | ForEach-Object { line '•' (brief "$($_.DisplayName) $($_.DisplayVersion)") }
if ($apps.Count -gt 250) { "Exibindo 250 de $($apps.Count)." }
"OPT4|$build|$cores|$gpus"
"#;

const MAINTENANCE: &str = r#"
'WINDOWS UPDATE  •  Somente leitura'
foreach ($name in 'wuauserv','BITS','TrustedInstaller') {
    try {
        $svc = Get-Service -Name $name
        line $name "$(state $svc.Status) • $(state $svc.StartType)"
    } catch { line $name $null }
}
'Serviços sob demanda podem ficar parados normalmente.'
$signals = 0
$checks = 0
foreach ($marker in @(
    @('Componentes','HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending'),
    @('Windows Update','HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired')
)) {
    try {
        if (Test-Path -LiteralPath $marker[1]) { $signals += 1; line $marker[0] 'reinicialização pendente' }
        else { line $marker[0] 'sem sinal de reinicialização pendente' }
        $checks += 1
    } catch { line $marker[0] $null }
}
''
try {
    $sm = Get-ItemProperty -LiteralPath 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager'
    if ($sm.PendingFileRenameOperations) { 'Há operações de arquivo agendadas para a próxima inicialização.' }
    else { 'Nenhuma operação de arquivo pendente no Session Manager.' }
} catch { 'Fila de operações de arquivo indisponível.' }
function events($filter,$updates=$false) {
    try {
        $records = @(Get-WinEvent -FilterHashtable $filter -MaxEvents 12 -ErrorAction Stop)
        if ($updates) { $script:eventsCount = $records.Count }
        if ($updates -and $records.Count) { "OPT-WU|" + ($records.Id -join ',') }
        foreach ($record in $records) {
            line ($record.TimeCreated.ToString('dd/MM HH:mm')) "$($record.ProviderName) • ID $($record.Id)"
        }
    } catch {
        if ($_.FullyQualifiedErrorId -like 'NoMatchingEventsFound*') { if ($updates) { $script:eventsCount = 0 }; 'Nenhuma ocorrência encontrada.' }
        else { 'Não foi possível consultar o registro de eventos.' }
    }
}
'EVENTOS DO WINDOWS UPDATE  •  Últimos 30 dias'
events @{LogName='System'; ProviderName='Microsoft-Windows-WindowsUpdateClient'; Id=19,20; StartTime=(Get-Date).AddDays(-30)} $true
'Amostra de até 12 eventos de instalação. ID 19 indica instalação concluída e ID 20 indica falha de instalação.'
''
'ERROS E EVENTOS CRÍTICOS  •  Sistema, últimos 7 dias'
events @{LogName='System'; Level=1,2; StartTime=(Get-Date).AddDays(-7)}
''
'DESLIGAMENTOS INESPERADOS  •  Últimos 30 dias'
events @{LogName='System'; ProviderName='Microsoft-Windows-Kernel-Power','EventLog'; Id=41,6008; StartTime=(Get-Date).AddDays(-30)}
'Os registros 41 e 6008 podem corresponder ao mesmo incidente.'
'O registro mais recente aparece primeiro. A hora é a de registro do evento.'
''
'ARQUIVOS DE FALHA  •  Metadados dos locais padrão'
function dumpInfo($f) {
    line ($f.LastWriteTime.ToString('dd/MM/yyyy HH:mm')) "$($f.Name) • $([math]::Round($f.Length / 1MB, 2)) MiB"
}
try {
    $dump = "$env:SystemRoot\MEMORY.DMP"
    if (Test-Path -LiteralPath $dump -PathType Leaf) { dumpInfo (Get-Item -LiteralPath $dump -Force) }
    else { 'MEMORY.DMP ausente.' }
} catch { 'MEMORY.DMP inacessível.' }
try {
    $mini = "$env:SystemRoot\Minidump"
    if (Test-Path -LiteralPath $mini -PathType Container) {
        if ((Get-Item -LiteralPath $mini -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'link' }
        $files = @(Get-ChildItem -LiteralPath $mini -Filter '*.dmp' -File -Force | Select-Object -First 12)
        if (!$files.Count) { 'Nenhum minidump encontrado.' }
        foreach ($file in $files) { dumpInfo $file }
        if ($files.Count -eq 12) { 'Listagem limitada a 12 minidumps.' }
    } else { 'Pasta Minidump ausente.' }
} catch { 'Pasta Minidump inacessível ou redirecionada.' }
''
'SISTEMAS DE ARQUIVOS  ·  Somente leitura'
try {
    $volumes=@(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' -OperationTimeoutSec 3 -ErrorAction Stop)
    if (!$volumes.Count) { 'Nenhuma unidade fixa retornada.' }
    foreach($d in $volumes) {
        $status=if ($null -eq $d.VolumeDirty) {'indicador indisponível'} elseif ($d.VolumeDirty) {'verificação indicada pelo Windows'} else {'sem sinalização de verificação'}
        line "$($d.DeviceID) $($d.FileSystem)" $status
    }
} catch { 'Falha ao consultar volumes.' }
'O indicador não comprova integridade. Nenhuma verificação ou correção foi iniciada.'
'PLANO DE ENERGIA'
'OPT-PLAN'
''
'PONTOS DE RESTAURAÇÃO  •  Até 5 recentes'
try {
    $points = @(Get-CimInstance -Namespace root\default -ClassName SystemRestore -OperationTimeoutSec 3 |
        Sort-Object SequenceNumber -Descending | Select-Object -First 5)
    $pointCount = $points.Count
    if (!$points.Count) { 'Nenhum ponto retornado pelo Windows.' }
    foreach ($point in $points) { line "Ponto $($point.SequenceNumber)" $point.CreationTime }
} catch {
    'A lista completa exige administrador. Abra Restaurar sistema para vê-la.'
    try {
        $made = Get-WinEvent -FilterHashtable @{LogName='Application'; ProviderName='System Restore'; Id=8194} -MaxEvents 1 -ErrorAction Stop
        line 'Última criação registrada' "$($made.TimeCreated.ToString('dd/MM/yyyy HH:mm')) • $($made.Properties[1].Value)"
        'O Windows pode ter removido esse ponto depois.'
    } catch { 'Nenhuma criação encontrada no registro de eventos.' }
}
try {
    $on = (Get-ItemProperty -LiteralPath 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore' -ErrorAction Stop).RPSessionInterval
    if ($on -eq 0) { 'Proteção do Sistema   parece desligada' }
    elseif ($on -eq 1) { 'Proteção do Sistema   ligada em pelo menos uma unidade' }
} catch { }
''
'TRIM  •  Política do sistema de arquivos'
try {
    $result = & "$env:SystemRoot\System32\fsutil.exe" behavior query DisableDeleteNotify 2>$null
    if ($LASTEXITCODE -ne 0) { throw 'fsutil' }
    $found = $false
    foreach ($row in $result) {
        if ($row -match '(NTFS|ReFS).*?=\s*([01])\b') {
            $found = $true
            if ($Matches[2] -eq '0') { line $Matches[1] 'notificações habilitadas' }
            else { line $Matches[1] 'notificações desabilitadas' }
        }
    }
    if (!$found) { throw 'unknown' }
    'A política não confirma suporte físico da unidade.'
} catch { 'Política de TRIM indisponível.' }
if ($checks -ne 2) { $signals = $null }
"OPT4|$signals|$eventsCount|$pointCount"
exit 0
"#;

pub(super) fn run(script: &str, timeout: Duration) -> Result<String, &'static str> {
    let base =
        std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows não localizado.")?)
            .join("System32");
    let mut child = Command::new(base.join(r"WindowsPowerShell\v1.0\powershell.exe"))
        .current_dir(&base)
        .creation_flags(0x08000000)
        .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
        .arg(format!("{INIT}\n{script}"))
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| "Windows PowerShell indisponível.")?;
    let start = Instant::now();
    let stdout = child.stdout.take().expect("piped stdout");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(131073).read_to_end(&mut bytes).map(|_| bytes)
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(_)) => return Err("O Windows não concluiu a consulta."),
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(40)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Tempo limite da consulta atingido.");
            }
        }
    }
    let bytes = reader
        .join()
        .ok()
        .and_then(Result::ok)
        .ok_or("Falha ao ler resposta.")?;
    if bytes.len() > 131072 {
        return Err("Relatório muito extenso.");
    }
    if bytes.is_empty() {
        return Err("Sem resposta do Windows.");
    }
    Ok(String::from_utf8_lossy(&bytes).replace('\0', " "))
}

pub(crate) fn query(script: &'static str) -> String {
    run(script, Duration::from_secs(20)).unwrap_or_else(String::from)
}

// A fixed three-column machine record follows the human report. Never derive
// card values from translated prose, device names or service names.
fn split_record(raw: &str) -> Option<(&str, [String; 3])> {
    let (body, fields) = raw.trim_end_matches(['\r', '\n']).rsplit_once("\nOPT4|")?;
    let parts: [&str; 3] = fields.split('|').collect::<Vec<_>>().try_into().ok()?;
    if parts
        .iter()
        .any(|s| s.len() > 10 || !s.bytes().all(|c| c.is_ascii_digit()))
    {
        return None;
    }
    Some((
        body.trim_end_matches('\r'),
        parts.map(|v| if v.is_empty() { "—".into() } else { v.into() }),
    ))
}
pub(crate) fn measured(script: &'static str, names: [&'static str; 3]) -> String {
    let raw = query(script);
    let (body, values) =
        split_record(&raw).unwrap_or_else(|| (&raw, std::array::from_fn(|_| "—".into())));
    crate::facts::stage(std::array::from_fn(|i| (names[i], values[i].clone())));
    body.into()
}

#[test]
fn metrics_require_a_final_machine_record() {
    assert_eq!(
        split_record("OK\r\nOPT4|0||3\r\n"),
        Some(("OK", ["0".into(), "—".into(), "3".into()]))
    );
    for bad in [
        "OPT4|1|2|3",
        "OK\nOPT4|1|x|3",
        "OK\nOPT4|1|2|3\nout",
        "OK\nOPT4|4|5",
    ] {
        assert!(split_record(bad).is_none());
    }
}
pub fn disk() -> String {
    measured(
        DISK,
        ["Discos físicos", "Com diagnóstico", "Alertas de saúde"],
    )
}
pub fn system() -> String {
    measured(
        SYSTEM,
        ["Build do Windows", "Núcleos físicos", "GPUs detectadas"],
    )
}
pub fn maintenance() -> String {
    let mut raw = measured(
        MAINTENANCE,
        [
            "Sinais de reinício",
            "Eventos de atualização",
            "Pontos listados",
        ],
    );
    let plan = crate::power::active_name().map_or_else(
        || "Plano ativo indisponível.".into(),
        |n| format!("Plano ativo   {n}"),
    );
    raw = raw.replacen("OPT-PLAN", &plan, 1);
    raw.push_str(&previews());
    let Some(marker) = raw.lines().find(|line| line.starts_with("OPT-WU|")) else {
        return raw;
    };
    raw.replacen(marker, &update_summary(&marker[7..]), 1)
}

fn update_summary(ids: &str) -> String {
    let mut total = 0;
    let mut failures = 0;
    let mut recent = 0;
    for id in ids.split(',') {
        if total >= 12 || !matches!(id, "19" | "20") {
            return "Resumo de instalações indisponível.".into();
        }
        if id == "20" {
            failures += 1;
            if total == recent {
                recent += 1;
            }
        }
        total += 1;
    }
    let mut message = format!(
        "Eventos na amostra · sucesso {} · falha {failures}",
        total - failures
    );
    if recent >= 2 {
        message.push_str(&format!("\nFalhas consecutivas mais recentes: {recent}. Confira o histórico do Windows Update. Os eventos podem envolver atualizações diferentes."));
    }
    message
}

#[test]
fn update_failure_streak_uses_newest_first() {
    assert!(update_summary("20,20,19,20").contains("recentes: 2"));
    let older = update_summary("19,20,20");
    assert!(older.contains("sucesso 1 · falha 2") && !older.contains("consecutivas"));
    for ids in ["", "19,41", "20,20,20,20,20,20,20,20,20,20,20,20,20"] {
        assert!(update_summary(ids).contains("indisponível"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn system_inventory_limits_and_privacy() {
        let s = SYSTEM.to_ascii_lowercase();
        for field in ["serialnumber", "uuid", "win32_product", "$dev.pnpdeviceid"] {
            assert!(!s.contains(field));
        }
        assert!(s.contains("select-object -first 40"));
        assert!(s.contains("select-object -first 250"));
    }
    #[test]
    #[ignore = "Requer Windows PowerShell local"]
    fn local_system_sections() {
        let result = system();
        for title in [
            "VÍDEO E DRIVERS",
            "MONITORES ATIVOS",
            "MEMÓRIA INSTALADA",
            "DISPOSITIVOS PCI",
            "DISPOSITIVOS USB",
            "PROGRAMAS",
        ] {
            assert!(result.contains(title), "Seção ausente {title}");
        }
    }
    #[test]
    fn maintenance_uses_metadata_and_query_only() {
        let s = MAINTENANCE.to_ascii_lowercase();
        assert!(s.contains("behavior query disabledeletenotify"));
        for forbidden in [
            "behavior set",
            "get-content",
            "remove-item",
            "set-item",
            "restart-computer",
            "restore-computer",
            "checkpoint-computer",
        ] {
            assert!(!s.contains(forbidden));
        }
    }
    #[test]
    #[ignore = "Requer Windows PowerShell local"]
    fn local_maintenance_sections() {
        let s = maintenance();
        for title in [
            "EVENTOS DO WINDOWS UPDATE",
            "DESLIGAMENTOS INESPERADOS",
            "ARQUIVOS DE FALHA",
            "PLANO DE ENERGIA",
            "PONTOS DE RESTAURAÇÃO",
            "TRIM",
        ] {
            assert!(s.contains(title), "{s}");
        }
        assert!(s.contains("Plano ativo") && !s.contains("OPT-PLAN"), "{s}");
    }
    #[test]
    #[ignore = "Requer Windows PowerShell local"]
    fn check_local_queries() {
        for (report, title) in [
            (disk(), "SAÚDE DAS UNIDADES"),
            (system(), "SISTEMA"),
            (maintenance(), "WINDOWS UPDATE"),
        ] {
            assert!(report.contains(title), "{report}");
            assert!(!report.contains('\u{fffd}'));
            println!("{}", report.lines().take(10).collect::<Vec<_>>().join("\n"));
        }
    }
    #[test]
    #[ignore = "Requer Windows PowerShell local"]
    fn timeout() {
        assert_eq!(
            run("Start-Sleep -Seconds 30", Duration::from_millis(100)),
            Err("Tempo limite da consulta atingido.")
        );
    }
}

fn previews() -> String {
    let mut out = String::from("\n\nPRÉVIAS · Nenhuma operação iniciada\n");
    for (label, command, effect) in [
        (
            "Componentes",
            "DISM /Online /Cleanup-Image /AnalyzeComponentStore",
            "Análise do repositório de componentes",
        ),
        (
            "Sistema de arquivos",
            "chkdsk C:",
            "Exemplo para C:, sem solicitação de reparo",
        ),
        (
            "Otimização",
            "defrag C: /A",
            "Exemplo de análise de fragmentação, sem otimização",
        ),
        ("Energia", "powercfg /list", "Lista de planos, sem ativação"),
    ] {
        out.push_str(&format!("{label}   {command}\n    {effect}\n"));
    }
    out
}
#[test]
fn preview_scope_27() {
    let p = previews().to_lowercase();
    assert!(
        p.contains("analyzecomponentstore")
            && p.contains("chkdsk c:")
            && p.contains("defrag c: /a")
    );
    for arg in [
        "/restorehealth",
        "/f ",
        "/setactive",
        "/startcomponentcleanup",
        "/resetbase",
    ] {
        assert!(!p.contains(arg));
    }
    assert!(MAINTENANCE.contains("$null -eq $d.VolumeDirty"));
}
