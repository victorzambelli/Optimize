//! Optional local WMI providers. No driver, service or remote connection.
use std::{collections::BTreeMap, fmt::Write};

const READ: &str = r#"
function field($s) { ([string]$s) -replace '[\p{Cc}\p{Cf}|]', ' ' }
function sample($source,$kind,$name,$value) {
    if ($null -ne $value -and ![string]::IsNullOrWhiteSpace([string]$value)) {
        $v = ([double]$value).ToString('R',[Globalization.CultureInfo]::InvariantCulture)
        "$source|$(field $kind)|$(field $name)|$v"
    }
}
function failure($source,$err) {
    $code = switch ([string]$err.Exception.NativeErrorCode) {
        'InvalidNamespace' { 'missing' }
        'InvalidClass' { 'unsupported' }
        'NotSupported' { 'unsupported' }
        'AccessDenied' { 'denied' }
        default { if ($err.CategoryInfo.Category -eq 'PermissionDenied') {'denied'} else {'failed'} }
    }
    "STATUS|$source|$code"
}
'OPTIMIZE-SENSORS-1'
foreach ($provider in 'LibreHardwareMonitor','OpenHardwareMonitor') {
    try {
        $items = @(Get-CimInstance -Namespace "root\$provider" -ClassName Sensor -OperationTimeoutSec 3 -ErrorAction Stop |
            Where-Object { $_.SensorType -in 'Temperature','Voltage','Power','Fan','Clock','Load' })
        $readings = @()
        $bad = $false
        foreach ($s in $items) {
            if ($null -eq $s.Value -or [string]::IsNullOrWhiteSpace([string]$s.Value)) {continue}
            if ($s.SensorType -eq 'Temperature') {
                try { $v = [double]$s.Value } catch { $bad=$true;continue }
                if ([double]::IsNaN($v) -or $v -lt -100 -or $v -gt 200) {$bad=$true;continue}
                $readings += $s
            }
        }
        if ($readings.Count) {"STATUS|$provider|ok"}
        elseif ($bad) {"STATUS|$provider|invalid"}
        else {"STATUS|$provider|empty"}
        $others = @($items | Where-Object { $_.SensorType -ne 'Temperature' -and $null -ne $_.Value })
        foreach ($s in @(($readings + $others) | Select-Object -First 160)) {
            sample $provider $s.SensorType "$($s.Identifier) · $($s.Name)" $s.Value
        }
        if ($readings.Count) { break }
    } catch { failure $provider $_ }
}
try {
    $memoryRows = @(Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory -OperationTimeoutSec 3 |
        ForEach-Object {
            if ([string]::IsNullOrWhiteSpace($_.Name)) {return}
            sample 'GPU' 'Dedicated' $_.Name $_.DedicatedUsage
            sample 'GPU' 'Shared' $_.Name $_.SharedUsage
        })
    if ($memoryRows.Count) { $memoryRows } else { 'STATUS|VRAM|empty' }
} catch { failure 'VRAM' $_ }
try {
    $peaks = @{}
    $engines = @{}
    Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -OperationTimeoutSec 4 |
        ForEach-Object {
            if (![string]::IsNullOrWhiteSpace([string]$_.UtilizationPercentage) -and $_.Name -match '^pid_(\d+)_(luid_.+_phys_\d+_eng_\d+_engtype_.+)$') {
                $key = $Matches[2]
                $owner = $Matches[1]
                $percent = [double]$_.UtilizationPercentage
                if ($percent -ge 0 -and $percent -le 100 -and (!$peaks.ContainsKey($owner) -or $percent -gt $peaks[$owner])) { $peaks[$owner]=$percent }
                $engines[$key] = [double]$engines[$key] + [double]$_.UtilizationPercentage
            }
        }
    foreach ($k in $engines.Keys) { sample 'GPU' 'Engine' $k $engines[$k] }
    foreach ($owner in $peaks.Keys) {sample 'PID' 'Engine' $owner $peaks[$owner]}
    if (!$engines.Count) { 'STATUS|GPU|empty' }
} catch { failure 'GPU' $_ }
try {
    $processMemory = @(Get-CimInstance -ClassName Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory -OperationTimeoutSec 4 -ErrorAction Stop |
        ForEach-Object {
            if ($_.Name -match '^pid_(\d+)_(luid_0x[0-9a-f]+_0x[0-9a-f]+_phys_\d+)$') {
                "PM|$($Matches[1])|$($Matches[2])|$($_.DedicatedUsage)|$($_.SharedUsage)"
            }
        })
    if ($processMemory.Count) { $processMemory } else { 'STATUS|VRAM por PID|empty' }
} catch { failure 'VRAM por PID' $_ }
# A missing provider is a handled condition, not a script failure.
exit 0
"#;

#[derive(Default)]
struct Stats {
    streak: u32,
    n: u64,
    low: f64,
    high: f64,
    mean: f64,
}
type Session = BTreeMap<String, Stats>;
static SESSION: std::sync::Mutex<Session> = std::sync::Mutex::new(Session::new());

pub fn reset() {
    crate::process::clear_gpu();
    SESSION.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

fn summary(session: &mut Session, key: String, v: f64) -> String {
    if key.len() > 512 || (session.len() >= 512 && !session.contains_key(&key)) {
        return " • sem histórico".into();
    }
    let s = session.entry(key).or_default();
    if s.n == 0 {
        s.low = v;
        s.high = v;
    }
    s.low = s.low.min(v);
    s.high = s.high.max(v);
    s.n = s.n.saturating_add(1);
    s.mean += (v - s.mean) / s.n as f64;
    format!(
        " • mín {:.2} • máx {:.2} • média {:.2} (n={})",
        s.low, s.high, s.mean, s.n
    )
}

fn render_session(raw: &str, session: &mut Session) -> String {
    let mut lines = raw.lines();
    if lines.next() != Some("OPTIMIZE-SENSORS-1") {
        for stat in session.values_mut() {
            stat.streak = 0;
        }
        return format!("Sensores indisponíveis. Falha de leitura. {}", raw.trim());
    }
    let mut status = String::new();
    let mut graphics = String::new();
    let mut sensors = Vec::new();
    let mut hot = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut invalid = 0;
    let mut memory = Vec::new();
    let mut busiest: BTreeMap<&str, (&str, f64)> = BTreeMap::new();
    for line in lines {
        if let Some((name, code)) = line.strip_prefix("STATUS|").and_then(|v| v.split_once('|')) {
            if matches!(
                name,
                "LibreHardwareMonitor" | "OpenHardwareMonitor" | "VRAM" | "GPU" | "VRAM por PID"
            ) {
                let message = match code {
                    "missing" => "provedor WMI ausente ou inativo",
                    "unsupported" => "classe ou recurso sem suporte neste provedor",
                    "denied" => "acesso negado à leitura",
                    "empty" => "consulta concluída sem amostras",
                    "invalid" => "falha de leitura · valores inválidos",
                    "ok" => "amostras recebidas",
                    _ => "falha de leitura",
                };
                let target = if matches!(name, "VRAM" | "GPU" | "VRAM por PID") {
                    &mut graphics
                } else {
                    &mut status
                };
                let _ = writeln!(target, "{name} · {message}");
            }
            continue;
        }
        let mut fields = line.split('|');
        let (Some(source), Some(kind), Some(name), Some(number), None) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        let Ok(v) = number.parse::<f64>() else {
            continue;
        };
        if !v.is_finite()
            || v.abs() > 1e30
            || name.trim().is_empty()
            || name.chars().any(char::is_control)
        {
            continue;
        }
        if source == "GPU" {
            match kind {
                "Engine" if v >= 0.0 => {
                    if let Some((adapter, engine)) = name.split_once("_eng_") {
                        // Each GPU can run several engines concurrently.
                        // Keep the busiest one, never add across engines.
                        let entry = busiest.entry(adapter).or_insert((engine, v));
                        if v > entry.1 {
                            *entry = (engine, v);
                        }
                    }
                }
                "Dedicated" | "Shared" if v >= 0.0 => {
                    let label = if kind == "Dedicated" {
                        "dedicada"
                    } else {
                        "compartilhada"
                    };
                    let mib = v / 1048576.0;
                    let stats = summary(session, format!("GPU|{kind}|{name}"), mib);
                    memory.push(format!(
                        "{name} • Memória {label} em uso   {mib:.1} MiB{stats}"
                    ));
                }
                _ => {}
            }
        } else if matches!(source, "LibreHardwareMonitor" | "OpenHardwareMonitor") {
            let (title, unit) = match kind {
                "Temperature" => ("Temperatura", "°C"),
                "Clock" => ("Frequência", "MHz"),
                "Fan" => ("Ventoinha", "RPM"),
                "Voltage" => ("Tensão", "V"),
                "Power" => ("Potência", "W"),
                "Load" => ("Uso", "%"),
                _ => continue,
            };
            let key = format!("{source}|{kind}|{name}");
            if kind == "Temperature" {
                if !(-100.0..=200.0).contains(&v) {
                    invalid += 1;
                    continue;
                }
                if !seen.insert(key.clone()) {
                    continue;
                }
            }
            let stats = summary(session, key.clone(), v);
            let mut alert = "";
            if kind == "Temperature" && v > 90.0 {
                let mut streak = 1;
                if let Some(st) = session.get_mut(&key) {
                    st.streak = st.streak.saturating_add(1);
                    streak = st.streak;
                }
                hot.push((v, name, source, streak));
                alert = if streak >= 2 {
                    "ALERTA persistente · "
                } else {
                    "ALERTA · "
                };
            } else if let Some(st) = session.get_mut(&key) {
                st.streak = 0;
            }
            sensors.push((source, title, name, format!("{alert}{v:.2} {unit}{stats}")));
        }
    }
    crate::facts::stage([
        ("Sensores", sensors.len().to_string()),
        ("Temperaturas", seen.len().to_string()),
        (
            "Acima de 90 °C",
            if seen.is_empty() {
                "—".into()
            } else {
                hot.len().to_string()
            },
        ),
    ]);
    let mut out = String::from("Estatísticas da sessão • Somente amostras coletadas\n");
    for (key, stat) in session.iter_mut() {
        if !seen.contains(key) {
            stat.streak = 0;
        }
    }
    if invalid > 0 {
        let _ = writeln!(
            out,
            "Temperaturas fora da faixa de leitura ignoradas: {invalid}"
        );
    }
    if seen.is_empty() {
        out.push_str("Temperatura indisponível. Sem avaliação térmica.\n");
    }
    if !status.is_empty() {
        out.push_str("Diagnóstico de temperatura WMI\n");
        out.push_str(&status);
    }
    if !hot.is_empty() {
        hot.sort_by(|a, b| b.0.total_cmp(&a.0));
        let _=writeln!(out,"ALERTA · {} leituras acima de 90 °C. Referência indicativa por componente, sem ação automática.",hot.len());
        for (v, name, source, n) in hot.iter().take(3) {
            let _ = writeln!(
                out,
                "{v:.2} °C · {name} ({source}) · amostras consecutivas acima do limite: {n}"
            );
        }
    }
    out.push_str("GPU  •  Contadores do Windows\n");
    out.push_str(&graphics);
    if busiest.is_empty() {
        out.push_str("Uso dos motores indisponível.\n");
    }
    for (adapter, (engine, v)) in busiest {
        let engine = engine.replace("_engtype_", " • ");
        if v > 100.0 {
            let _ = writeln!(out, "{adapter} • Amostra de uso inconsistente.");
        } else {
            let stats = summary(session, format!("GPU|Busiest|{adapter}"), v);
            let _ = writeln!(
                out,
                "{adapter} • Motor mais ocupado {engine}   {v:.0}%{stats}"
            );
        }
    }
    if memory.is_empty() {
        out.push_str("Memória de vídeo indisponível.\n");
    }
    memory.sort();
    for item in memory {
        let _ = writeln!(out, "{item}");
    }
    out.push_str("\nSENSORES  •  Leitura pontual\n");
    if sensors.is_empty() {
        out.push_str("Sem leituras do LibreHardwareMonitor ou OpenHardwareMonitor.\nO provedor WMI precisa estar ativo e acessível.\n");
    }
    sensors.sort();
    let mut previous = ("", "");
    for (src, title, name, value) in sensors {
        if previous != (src, title) {
            let _ = writeln!(out, "\n{title} • {src}");
            previous = (src, title);
        }
        let _ = writeln!(out, "{name}   {value}");
    }
    out
}

pub fn report() -> String {
    let identities = crate::process::gpu_identities();
    let raw = crate::diagnostics::query(READ);
    crate::process::store_gpu(identities, &raw);
    render_session(&raw, &mut SESSION.lock().unwrap_or_else(|e| e.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn render(raw: &str) -> String {
        render_session(raw, &mut Session::new())
    }
    #[test]
    fn session_alert_and_mean() {
        let mut s = Session::new();
        let a = render_session(
            "OPTIMIZE-SENSORS-1\nLibreHardwareMonitor|Temperature|CPU|90",
            &mut s,
        );
        assert!(!a.contains("ALERTA"));
        let b = render_session(
            "OPTIMIZE-SENSORS-1\nLibreHardwareMonitor|Temperature|CPU|94",
            &mut s,
        );
        assert!(b.contains("ALERTA") && b.contains("mín 90.00 • máx 94.00 • média 92.00 (n=2)"));
        reset();
    }
    #[test]
    fn bounded_session() {
        let mut s = Session::new();
        for i in 0..600 {
            summary(&mut s, i.to_string(), 1.0);
        }
        assert_eq!(s.len(), 512);
        assert!(summary(&mut s, "0".into(), 3.0).contains("média 2.00"));
    }
    #[test]
    fn separate_adapters_and_parallel_engines() {
        let text = render("OPTIMIZE-SENSORS-1\nGPU|Engine|a_eng_0|40\nGPU|Engine|a_eng_1|50\nGPU|Engine|b_eng_1|60\nGPU|Shared|a|1048576");
        assert!(text.contains("50%") && text.contains("60%") && text.contains("1.0 MiB"));
        assert!(!text.contains("90%"));
    }
    #[test]
    fn no_missing_or_invalid_reading_becomes_zero() {
        let text = render(
            "OPTIMIZE-SENSORS-1\nLibreHardwareMonitor|Temperature|CPU|NaN\nGPU|Dedicated|a|-1",
        );
        assert!(text.contains("Sem leituras") && text.contains("Memória de vídeo indisponível"));
        assert!(!text.contains("°C"));
        assert!(render("Tempo limite").contains("Tempo limite"));
    }
    #[test]
    fn units_and_utf8() {
        let text = render("OPTIMIZE-SENSORS-1\r\nOpenHardwareMonitor|Temperature|Núcleo|42.5\r\nLibreHardwareMonitor|Fan|CPU|0");
        assert!(text.contains("Núcleo   42.50 °C") && text.contains("0.00 RPM"));
    }
    #[test]
    #[ignore = "Requer Windows PowerShell local"]
    fn local_query() {
        let result = report();
        assert!(result.contains("GPU  •  Contadores"), "{result}");
        println!("{result}");
    }
}

#[test]
fn thermal_consecutive_and_gap() {
    let mut session = Session::new();
    let hot="OPTIMIZE-SENSORS-1\nLibreHardwareMonitor|Temperature|CPU|94\nLibreHardwareMonitor|Temperature|CPU|94";
    assert!(!render_session(hot, &mut session).contains("persistente"));
    assert!(render_session(hot, &mut session).contains("persistente"));
    for gap in [
        "offline",
        "OPTIMIZE-SENSORS-1",
        "OPTIMIZE-SENSORS-1\nLibreHardwareMonitor|Temperature|CPU|90",
    ] {
        render_session(gap, &mut session);
        assert!(!render_session(hot, &mut session).contains("persistente"));
    }
}
#[test]
fn thermal_highest_and_invalid() {
    let out=render_session("OPTIMIZE-SENSORS-1\nOpenHardwareMonitor|Temperature|A|91\nOpenHardwareMonitor|Temperature|B|99\nOpenHardwareMonitor|Temperature|C|999",&mut Session::new());
    assert!(
        out.contains("2 leituras")
            && out.find("99.00").unwrap() < out.find("91.00").unwrap()
            && !out.contains("999.00")
    );
}

#[test]
fn missing_temperature_has_no_fallback_number() {
    for (code, reason) in [
        ("missing", "ausente"),
        ("unsupported", "sem suporte"),
        ("denied", "acesso negado"),
        ("empty", "sem amostras"),
        ("failed", "falha de leitura"),
        ("invalid", "inválidos"),
        ("unknown", "falha de leitura"),
    ] {
        let raw=format!("OPTIMIZE-SENSORS-1\nSTATUS|LibreHardwareMonitor|{code}\nLibreHardwareMonitor|Fan|A|1000");
        let result = render_session(&raw, &mut Session::new());
        assert!(
            result.contains(reason)
                && result.contains("Sem avaliação")
                && !result.contains("°C")
                && !result.contains("ALERTA")
        );
    }
}
#[test]
fn second_provider_and_failure_after_valid_sample() {
    let mut session = Session::new();
    let raw="OPTIMIZE-SENSORS-1\nSTATUS|LibreHardwareMonitor|empty\nSTATUS|OpenHardwareMonitor|ok\nOpenHardwareMonitor|Temperature|A|72";
    let result = render_session(raw, &mut session);
    assert!(result.contains("72.00 °C") && !result.contains("Sem avaliação"));
    let next = render_session(
        "OPTIMIZE-SENSORS-1\nSTATUS|LibreHardwareMonitor|denied\nSTATUS|OpenHardwareMonitor|failed",
        &mut session,
    );
    assert!(!next.contains("72.00") && next.contains("Sem avaliação"));
}

#[cfg(test)]
fn simulated_cim(body: &str) -> String {
    let script = format!(
        r#"
function Get-CimInstance {{
param($Namespace,$ClassName,$OperationTimeoutSec,$ErrorAction)
{body}
}}
{READ}"#
    );
    let raw = crate::diagnostics::run(&script, std::time::Duration::from_secs(12)).unwrap();
    render_session(&raw, &mut Session::new())
}
#[test]
#[ignore = "Windows PowerShell with local mocked CIM"]
fn cim_fan_fallback_and_gpu_error() {
    let s = simulated_cim(
        r#"
if($Namespace -like '*LibreHardwareMonitor'){[pscustomobject]@{SensorType='Fan';Name='Fan';Value=1020}}
elseif($Namespace){[pscustomobject]@{SensorType='Temperature';Name='CPU';Value=56.25}}
elseif($ClassName -like '*GPUEngine'){throw 'fixture'}
"#,
    );
    assert!(
        s.contains("56.25 °C")
            && s.contains("1020.00 RPM")
            && s.contains("VRAM · consulta concluída sem amostras")
            && s.contains("GPU · falha de leitura"),
        "{s}"
    );
}
#[test]
#[ignore = "Windows PowerShell with local mocked CIM"]
fn cim_invalid_and_missing_temperature_with_real_zero_counter() {
    let s = simulated_cim(
        r#"
if($Namespace -like '*LibreHardwareMonitor'){[pscustomobject]@{SensorType='Temperature';Name='CPU';Value='NaN'}}
elseif($Namespace){[pscustomobject]@{SensorType='Temperature';Name='CPU';Value=$null}}
elseif($ClassName -like '*AdapterMemory'){[pscustomobject]@{Name='fixture';DedicatedUsage=0;SharedUsage=$null}}
"#,
    );
    assert!(
        s.contains("valores inválidos")
            && s.contains("Sem avaliação")
            && !s.contains("°C")
            && s.contains("0.0 MiB")
            && s.contains("GPU · consulta concluída sem amostras"),
        "{s}"
    );
}
