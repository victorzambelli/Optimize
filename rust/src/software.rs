//! Local inventory. Read display metadata only, never installer commands.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

const INVENTORY: &str = r#"
function clean($value, $length) {
    $s = ([string]$value).Trim() -replace '[\p{Cc}\p{Cf}|]', ' '
    if ($s.Length -gt $length) { return $s.Substring(0,$length - 1) + '…' }
    return $s
}
# Assign an ephemeral number per reported path. Do not touch paths or include
# them in the report. A zero means missing, ambiguous or unsupported metadata.
$paths = [System.Collections.Generic.Dictionary[string,int]]::new([StringComparer]::OrdinalIgnoreCase)
function locationId($value) {
    if ($value -isnot [string] -or $value.Length -gt 1024) { return 0 }
    $path = $value.Replace('/','\').TrimEnd('\')
    if ($path -notmatch '^[A-Za-z]:\\[^\\]' -or $path.Substring(3) -match '[\p{Cc}\p{Cf}:"*?<>|%~]') { return 0 }
    foreach ($part in $path.Substring(3).Split('\')) {
        if (!$part -or $part -match '[. ]$|^(CON|PRN|AUX|NUL|COM\d|LPT\d)(\.|$)') { return 0 }
    }
    if (!$paths.ContainsKey($path)) { $paths.Add($path,($paths.Count+1)) }
    return $paths[$path]
}
'OPTIMIZE-INVENTORY-2'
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
                $nameRaw = $entry.GetValue('DisplayName','',1)
                $app = clean $nameRaw 120
                if (!$app) { continue }
                $pubRaw = $entry.GetValue('Publisher','',1)
                $verRaw = $entry.GetValue('DisplayVersion','',1)
                $publisher = clean $pubRaw 80
                $version = clean $verRaw 48
                $id = 0
                if ($nameRaw -is [string] -and $pubRaw -is [string] -and $verRaw -is [string] -and
                    $app -ceq $nameRaw.Trim() -and $publisher -ceq $pubRaw.Trim() -and $version -ceq $verRaw.Trim()) {
                    try { $id = locationId ($entry.GetValue('InstallLocation','',1)) }
                    catch { $partial = $true }
                }
                emitLine "A|$($view[0])|$app|$publisher|$version|$id" 82000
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
    if lines.next() != Some("OPTIMIZE-INVENTORY-2") {
        return format!("Inventário indisponível. {}", raw.trim());
    }
    let mut apps = BTreeMap::new();
    let mut locations = BTreeMap::new();
    let mut unknown = 0;
    let mut drivers = BTreeSet::new();
    let mut incomplete = false;
    let mut driver_status = "";
    for row in lines {
        if row.chars().any(char::is_control) {
            continue;
        }
        let fields: Vec<_> = row.split('|').collect();
        match fields.as_slice() {
            ["A", scope, name, publisher, version, id] if !name.is_empty() => {
                let Ok(location) = id.parse::<u32>() else {
                    incomplete = true;
                    continue;
                };
                let label = match *scope {
                    "PC64" => "PC 64",
                    "PC32" => "PC 32",
                    "USER" => "Usuário",
                    "USER32" => "Usuário 32",
                    _ => continue,
                };
                let key = (name.to_lowercase(), publisher.to_lowercase());
                if location == 0 || publisher.is_empty() || version.is_empty() {
                    unknown += 1;
                } else {
                    locations
                        .entry((key.clone(), *version))
                        .or_insert_with(BTreeSet::new)
                        .insert(location);
                }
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
    out.push_str("\nPOSSÍVEIS INSTALAÇÕES DUPLICADAS\nMesmo nome, fabricante e versão em pastas declaradas distintas. Registros não confirmam a existência dos arquivos. Arquiteturas diferentes podem coexistir.\n");
    if unknown > 0 {
        let _ = writeln!(
            out,
            "Registros sem dados suficientes para comparar: {unknown}."
        );
    }
    let mut count = 0;
    for ((key, version), folders) in locations {
        if folders.len() < 2 {
            continue;
        }
        count += 1;
        if count <= 20 {
            let (name, publisher, _) = &apps[&key];
            let _ = writeln!(
                out,
                "• {name} • {publisher} • versão {version} • {} pastas declaradas",
                folders.len()
            );
        }
    }
    if count == 0 {
        out.push_str("Sem indícios nos registros comparáveis desta coleta.\n");
    } else if count > 20 {
        let _ = writeln!(out, "Exibindo 20 de {count} grupos.");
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
    fn only_same_release_in_distinct_locations_is_a_hint() {
        let base="OPTIMIZE-INVENTORY-2\nA|PC64|Editor|A|1|1\nA|USER|editor|a|1|1\nA|PC32|Editor|B|1|2\nA|USER|Editor|A|2|3";
        assert!(render(base).contains("Sem indícios"));
        let result = render(&format!("{base}\nA|PC64|Editor|A|1|2\nA|PC32|Editor|A|1|2"));
        assert_eq!(result.matches("versão 1 • 2 pastas declaradas").count(), 1);
        assert!(!result.contains("versão 2 •"));
    }
    #[test]
    fn missing_version_publisher_or_path_never_creates_a_hint() {
        let result=render("OPTIMIZE-INVENTORY-2\nA|USER|A|B|1|0\nA|PC64|A|B|1|1\nA|PC64|A|B||1\nA|PC64|A|B||2\nA|USER|A||1|1\nA|USER|A||1|2");
        assert!(result.contains("Sem indícios"));
        assert!(result.contains("sem dados suficientes para comparar: 5."));
    }
    #[test]
    fn duplicate_hints_are_bounded() {
        let mut raw = String::from("OPTIMIZE-INVENTORY-2\n");
        for i in 0..22 {
            writeln!(raw, "A|PC64|Programa {i}|A|1|1\nA|PC64|Programa {i}|A|1|2").unwrap();
        }
        let result = render(&raw);
        assert_eq!(result.matches(" • 2 pastas declaradas").count(), 20);
        assert!(result.contains("20 de 22 grupos"));
    }
    #[test]
    fn handles_unavailable_drivers_and_partial_access() {
        let result =
            render("OPTIMIZE-INVENTORY-2\nPARTIAL\nA|PC32|Áudio|Desenvolvedor|3|0\nDRIVERS_ERROR");
        assert!(result.contains("Áudio • Desenvolvedor • PC 32 (3)"));
        assert!(result.contains("Inventário parcial") && result.contains("drivers indisponível"));
    }
    #[test]
    fn ignores_malformed_records_and_groups_driver_versions() {
        let result = render("OPTIMIZE-INVENTORY-2\nA|PC32|leak|A|2|extra\nD|GPU|Vendor|1\nD|GPU|Vendor|1\nD|GPU|Vendor|2");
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
