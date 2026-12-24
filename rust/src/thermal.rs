//! Signs of thermal or power limitation reported by Windows counters.
use std::fmt::Write;

const READ: &str = r#"
'OPTIMIZE-THERMAL-1'
try {
    Get-CimInstance Win32_PerfFormattedData_Counters_ThermalZoneInformation -OperationTimeoutSec 4 -ErrorAction Stop | ForEach-Object {
        "ZONE|$(([string]$_.Name) -replace '[\p{Cc}|]',' ')|$($_.HighPrecisionTemperature)|$($_.PercentPassiveLimit)|$($_.ThrottleReasons)"
    }
} catch {}
try {
    $p = Get-CimInstance Win32_PerfFormattedData_Counters_ProcessorInformation -Filter "Name='_Total'" -OperationTimeoutSec 4 -ErrorAction Stop
    if ($p) { "CPU|$($p.PercentProcessorPerformance)|$($p.PercentPerformanceLimit)|$($p.PerformanceLimitFlags)|$($p.PercentProcessorTime)" }
} catch {}
exit 0
"#;
/// Above this reading, or with a passive limit active, benchmarks do not start.
const HOT: f64 = 90.0;

#[derive(Default, Debug, PartialEq)]
struct Reading {
    /// Name, Celsius, passive limit in percent, reasons.
    zones: Vec<(String, f64, u32, u32)>,
    /// Performance, limit, flags, load.
    cpu: Option<[u32; 4]>,
}
fn parse(raw: &str) -> Reading {
    let mut r = Reading::default();
    if raw.lines().next() != Some("OPTIMIZE-THERMAL-1") {
        return r;
    }
    for line in raw.lines() {
        let v: Vec<&str> = line.trim().split('|').collect();
        let n = |i: usize| v[i].trim().parse::<u32>().ok();
        match v[..] {
            ["ZONE", name, ..] if v.len() == 5 => {
                // Tenths of a kelvin. Zero and fixed low values mean no sensor.
                if let (Some(t), Some(limit), Some(why)) = (n(2), n(3), n(4)) {
                    let c = f64::from(t) / 10.0 - 273.15;
                    if (1.0..150.0).contains(&c) {
                        r.zones.push((name.trim().into(), c, limit, why));
                    }
                }
            }
            ["CPU", ..] if v.len() == 5 => {
                r.cpu = (|| Some([n(1)?, n(2)?, n(3)?, n(4)?]))();
            }
            _ => (),
        }
    }
    r
}
fn limited(r: &Reading) -> Vec<String> {
    let mut out = Vec::new();
    for (name, c, limit, why) in &r.zones {
        if *limit < 100 || *why != 0 {
            out.push(format!(
                "{name}: limitação ativa, {limit}% permitido, {c:.0} °C"
            ));
        } else if *c >= HOT {
            out.push(format!("{name}: {c:.0} °C"));
        }
    }
    if let Some([_, limit, flags, _]) = r.cpu {
        if flags != 0 || (1..100).contains(&limit) {
            out.push(format!(
                "Processador limitado a {limit}% (indicador 0x{flags:X})"
            ));
        }
    }
    out
}
fn render(r: &Reading) -> String {
    let mut out = String::from("LIMITES TÉRMICOS E DE DESEMPENHO   •   leitura pontual\n\n");
    let now = limited(r);
    if r.zones.is_empty() && r.cpu.is_none() {
        out.push_str("O Windows não forneceu estes contadores. Sem avaliação.\n");
        return out;
    }
    if now.is_empty() {
        out.push_str("Nenhuma limitação sinalizada agora.\n\n");
    } else {
        for line in &now {
            let _ = writeln!(out, "ALERTA   {line}");
        }
        out.push_str("Confira ventilação, poeira, modo de energia e a fonte do notebook.\n\n");
    }
    if let Some([speed, limit, _, load]) = r.cpu {
        let _ = writeln!(out, "PROCESSADOR\nDesempenho em relação à frequência nominal   {speed}%   (acima de 100% indica turbo)\nLimite informado   {limit}%\nUso no momento   {load}%\n");
    }
    out.push_str("ZONAS TÉRMICAS DO FIRMWARE\n");
    for (name, c, limit, _) in &r.zones {
        let _ = writeln!(out, "{name}   {c:.1} °C   •   {limit}% permitido");
    }
    if r.zones.is_empty() {
        out.push_str("Nenhuma zona com leitura válida.\n");
    }
    out.push_str("\nAs zonas vêm da placa-mãe e podem não ser a temperatura da CPU ou da GPU. Use Sensores para leituras por componente.\n");
    out
}
pub fn report() -> String {
    render(&parse(&crate::diagnostics::query(READ)))
}
/// Refusal reason before a benchmark, or a note about the check.
pub fn guard() -> Result<&'static str, String> {
    decide(&parse(&crate::diagnostics::query(READ)))
}
fn decide(r: &Reading) -> Result<&'static str, String> {
    let now = limited(r);
    if !now.is_empty() {
        return Err(format!("Teste não iniciado para proteger o computador e o resultado.\n\n{}\n\nAguarde esfriar ou confira o modo de energia e repita.", now.join("\n")));
    }
    Ok(if r.zones.is_empty() {
        "Proteção térmica: sem leitura de temperatura disponível. O teste é curto e tem tempo limitado."
    } else {
        "Proteção térmica: nenhuma limitação sinalizada antes do teste."
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limits() {
        let r = parse("OPTIMIZE-THERMAL-1\r\nZONE|\\_TZ.A|3131|100|0\r\nZONE|\\_TZ.B|0|100|0\r\nZONE|x|a|1|1\r\nCPU|128|100|0|7");
        assert_eq!((r.zones.len(), r.cpu), (1, Some([128, 100, 0, 7])));
        assert!(limited(&r).is_empty() && decide(&r).unwrap().contains("nenhuma limitação"));
        assert!(render(&r).contains("40.0 °C") || render(&r).contains("39.9 °C"));
        for bad in [
            "ZONE|A|3131|80|0",
            "ZONE|A|3131|100|2",
            "ZONE|A|3701|100|0",
            "CPU|90|70|0|9",
            "CPU|90|100|1|9",
        ] {
            let r = parse(&format!("OPTIMIZE-THERMAL-1\n{bad}"));
            assert_eq!(limited(&r).len(), 1, "{bad}");
            assert!(decide(&r).is_err());
        }
        let none = parse("Tempo limite da consulta atingido.");
        assert_eq!(none, Reading::default());
        assert!(decide(&none).unwrap().contains("sem leitura"));
        assert!(render(&none).contains("Sem avaliação"));
    }
}
