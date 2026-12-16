//! Local inventory. Read display metadata only, never installer commands.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

const INVENTORY: &str = r#"
function clean($value, $length) {
    $s = ([string]$value).Trim() -replace '[\p{Cc}\p{Cf}|]', ' '
    if ($s.Length -gt $length) { return $s.Substring(0,$length - 1) + '…' }
    return $s
}
'OPTIMIZE-INVENTORY-1'
$bytes = 0
function emitLine($row, $limit) {
    $script:bytes += [Text.Encoding]::UTF8.GetByteCount($row) + 2
    if ($script:bytes -le $limit) { $row }
}
foreach ($view in @(
    @('PC64','LocalMachine','Registry64','SOFTWARE'),
    @('PC32','LocalMachine','Registry32','SOFTWARE'),
    @('USER','CurrentUser','Registry64','SOFTWARE'),
    @('USER32','CurrentUser','Registry64','SOFTWARE\WOW6432Node')
)) {
    $base = $null
    $key = $null
    $partial = $false
    try {
        $base = [Microsoft.Win32.RegistryKey]::OpenBaseKey($view[1],$view[2])
        $key = $base.OpenSubKey("$($view[3])\Microsoft\Windows\CurrentVersion\Uninstall",$false)
        if (!$key) { continue }
        $names = $key.GetSubKeyNames()
        if ($names.Count -gt 1500) { $partial = $true }
        foreach ($name in ($names | Select-Object -First 1500)) {
            if ($bytes -gt 82000) { $partial = $true; break }
            $entry = $null
            try {
                $entry = $key.OpenSubKey($name,$false)
                if (!$entry) { $partial = $true; continue }
                if ($entry.GetValue('SystemComponent',0,1) -eq 1) { continue }
                $app = clean $entry.GetValue('DisplayName','',1) 120
                if (!$app) { continue }
                $publisher = clean $entry.GetValue('Publisher','',1) 80
                $version = clean $entry.GetValue('DisplayVersion','',1) 48
                emitLine "A|$($view[0])|$app|$publisher|$version" 82000
                if ($bytes -gt 82000) { $partial = $true }
            } catch { $partial = $true }
            finally { if ($entry) { $entry.Close() } }
        }
    } catch { $partial = $true }
    finally {
        if ($key) { $key.Close() }
        if ($base) { $base.Close() }
        if ($partial) { 'PARTIAL' }
    }
}
$bytes = 0
try {
    $drivers = @(Get-CimInstance -ClassName Win32_PnPSignedDriver -Property DeviceName,DriverProviderName,DriverVersion -OperationTimeoutSec 5 |
        Where-Object { $_.DeviceName } |
        Sort-Object DeviceName,DriverProviderName,DriverVersion -Unique |
        Select-Object -First 201)
    if (!$drivers.Count) { 'DRIVERS_EMPTY' }
    if ($drivers.Count -gt 200) { 'DRIVERS_PARTIAL' }
    foreach ($d in ($drivers | Select-Object -First 200)) {
        $device = clean $d.DeviceName 100
        $provider = clean $d.DriverProviderName 64
        $version = clean $d.DriverVersion 48
        emitLine "D|$device|$provider|$version" 42000
        if ($bytes -gt 42000) { 'DRIVERS_PARTIAL'; break }
    }
} catch { 'DRIVERS_ERROR' }
exit 0
"#;

fn display(s: &str) -> &str {
    if s.is_empty() {
        "não informado"
    } else {
        s
    }
}

fn render(raw: &str) -> String {
    let mut lines = raw.lines();
    if lines.next() != Some("OPTIMIZE-INVENTORY-1") {
        return format!("Inventário indisponível. {}", raw.trim());
    }
    let mut apps = BTreeMap::new();
    let mut drivers = BTreeSet::new();
    let mut incomplete = false;
    let mut driver_status = "";
    for row in lines {
        if row.chars().any(char::is_control) {
            continue;
        }
        let fields: Vec<_> = row.split('|').collect();
        match fields.as_slice() {
            ["A", scope, name, publisher, version] if !name.is_empty() => {
                let label = match *scope {
                    "PC64" => "PC 64",
                    "PC32" => "PC 32",
                    "USER" => "Usuário",
                    "USER32" => "Usuário 32",
                    _ => continue,
                };
                let key = (name.to_lowercase(), publisher.to_lowercase());
                let (_, _, entries) =
                    apps.entry(key)
                        .or_insert((*name, *publisher, BTreeSet::new()));
                entries.insert((label, *version));
            }
            ["PARTIAL"] => incomplete = true,
            ["D", name, publisher, version] if !name.is_empty() => {
                drivers.insert((*name, *publisher, *version));
            }
            ["DRIVERS_ERROR"] => driver_status = "Consulta de drivers indisponível.",
            ["DRIVERS_EMPTY"] => driver_status = "Nenhum driver retornado.",
            ["DRIVERS_PARTIAL"] => driver_status = "Lista parcial por limite de exibição.",
            _ => {}
        }
    }
    let mut out = String::from("PROGRAMAS • Registros de desinstalação do PC e do usuário\n");
    if incomplete {
        out.push_str("Inventário parcial por limite de coleta ou permissão.\n");
    }
    let _ = writeln!(
        out,
        "{} grupos por nome e fabricante. Registros idênticos na mesma visão foram agrupados.",
        apps.len()
    );
    out.push_str("\nPOSSÍVEIS DUPLICATAS\nVersões ou registros de 32 e 64 bits podem coexistir. Confirme antes de remover qualquer item.\n");
    let mut count = 0;
    for (name, publisher, entries) in apps.values() {
        if entries.len() < 2
            || publisher.is_empty()
            || name.contains('…')
            || publisher.contains('…')
        {
            continue;
        }
        count += 1;
        if count <= 20 {
            let _ = writeln!(
                out,
                "• {name} • {publisher} • {} registros distintos",
                entries.len()
            );
        }
    }
    if count == 0 {
        out.push_str("Sem indícios entre os registros identificados com fabricante.\n");
    }
    if count > 20 {
        let _ = writeln!(out, "Exibindo 20 de {count} possíveis duplicatas.");
    }
    out.push_str("\nPROGRAMAS • Nome, fabricante, visão do registro e versão\n");
    for (name, publisher, entries) in apps.values() {
        let _ = write!(out, "{name} • {}", display(publisher));
        for (scope, version) in entries {
            let _ = write!(out, " • {scope} ({})", display(version));
        }
        out.push('\n');
    }
    let _ = writeln!(
        out,
        "\nDRIVERS PNP • {} combinações de dispositivo, fornecedor e versão",
        drivers.len()
    );
    if !driver_status.is_empty() {
        let _ = writeln!(out, "{driver_status}");
    }
    for (device, provider, version) in drivers {
        let _ = writeln!(
            out,
            "{device} • {} • {}",
            display(provider),
            display(version)
        );
    }
    out
}

pub fn report() -> String {
    render(&crate::diagnostics::query(INVENTORY))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hints_need_distinct_records_with_matching_publisher() {
        let base = "OPTIMIZE-INVENTORY-1\nA|PC64|Editor|A|1\nA|PC64|Editor|A|1\nA|PC32|Editor|B|1\nA|USER|Unknown||1\nA|USER|Unknown||2";
        assert!(render(base).contains("Sem indícios"));
        assert!(render(&format!("{base}\nA|USER|editor|a|2")).contains("2 registros distintos"));
    }
    #[test]
    fn handles_unavailable_drivers_and_partial_access() {
        let result =
            render("OPTIMIZE-INVENTORY-1\nPARTIAL\nA|PC32|Áudio|Desenvolvedor|3\nDRIVERS_ERROR");
        assert!(result.contains("Áudio • Desenvolvedor • PC 32 (3)"));
        assert!(result.contains("Inventário parcial") && result.contains("drivers indisponível"));
    }
    #[test]
    fn ignores_malformed_records_and_groups_driver_versions() {
        let result = render("OPTIMIZE-INVENTORY-1\nA|PC32|leak|A|2|extra\nD|GPU|Vendor|1\nD|GPU|Vendor|1\nD|GPU|Vendor|2");
        assert!(!result.contains("leak"));
        assert!(result.contains("2 combinações"));
    }
    #[test]
    #[ignore = "Requer Windows PowerShell local"]
    fn local_inventory() {
        let r = report();
        assert!(r.contains("DRIVERS PNP") && r.contains("PROGRAMAS"));
        assert!(!r.contains("\n0 grupos por nome"));
        println!(
            "{} bytes, partial={}",
            r.len(),
            r.contains("Inventário parcial")
        );
    }
}
