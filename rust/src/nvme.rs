//! Read-only STORAGE_QUERY_PROPERTY requests. No sector access or device commands.
//! https://learn.microsoft.com/windows/win32/fileio/working-with-nvme-devices
//! https://learn.microsoft.com/windows/win32/api/nvme/ns-nvme-nvme_health_info_log
use std::{
    fmt::Write,
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
};
use windows_sys::Win32::System::{Ioctl::*, IO::DeviceIoControl};

fn query(f: &File, property: i32) -> Option<Vec<u8>> {
    let mut buf = [0u32; 1024];
    buf[0] = property as u32;
    if property == StorageAdapterProtocolSpecificProperty
        || property == StorageDeviceProtocolSpecificProperty
    {
        buf[2] = ProtocolTypeNvme as u32;
        buf[3] = NVMeDataTypeLogPage as u32;
        buf[4] = 2; // SMART health page
        buf[6] = 40;
        buf[7] = 512;
    }
    let mut used = 0;
    let p = buf.as_mut_ptr().cast();
    let len = std::mem::size_of_val(&buf) as u32;
    // Same aligned input/output allocation, synchronous call; validate returned length.
    if unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            p,
            len,
            p,
            len,
            &mut used,
            std::ptr::null_mut(),
        )
    } == 0
        || used > len
    {
        return None;
    }
    Some(
        buf.into_iter()
            .flat_map(u32::to_le_bytes)
            .take(used as usize)
            .collect(),
    )
}
fn word(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn page(b: &[u8]) -> Option<&[u8; 512]> {
    if word(b, 0)? != 48
        || word(b, 4)? != 48
        || word(b, 8)? != 3
        || word(b, 12)? != 2
        || word(b, 24)? < 40
        || word(b, 28)? != 512
    {
        return None;
    }
    let start = 8usize.checked_add(word(b, 24)? as usize)?;
    let data = &b.get(start..start.checked_add(512)?)?;
    if data.iter().all(|x| *x == 0) || data.iter().all(|x| *x == 255) {
        return None;
    }
    (*data).try_into().ok()
}
fn health(d: &[u8; 512]) -> String {
    let mut s = String::new();
    let temp = u16::from_le_bytes([d[1], d[2]]);
    if (200..=500).contains(&temp) {
        let _ = writeln!(s, "Temperatura composta   {:.1} °C", temp as f64 - 273.15);
    }
    if d[3] <= 100 && d[4] <= 100 && d[4] > 0 {
        let _ = writeln!(s, "Reserva   {}%   •   limite {}%", d[3], d[4]);
        if d[3] < d[4] {
            s.push_str("ALERTA   Reserva abaixo do limite.\n")
        }
    }
    let _ = writeln!(s, "Desgaste estimado pelo controlador   {}%", d[5]);
    if d[5] >= 100 {
        s.push_str(
            "ALERTA   Resistência nominal atingida. Confira o backup e consulte o fabricante.\n",
        )
    }
    if d[0] != 0 {
        let _ = writeln!(
            s,
            "ALERTA   Aviso crítico NVMe 0x{:02X}. Verifique o backup.",
            d[0]
        );
    }
    // NVME_HEALTH_INFO_LOG (nvme.h), SMART log page 02h.
    for (bit, reason) in [
        (1, "Reserva disponível abaixo do limite"),
        (2, "Temperatura fora do limite informado pelo controlador"),
        (4, "Confiabilidade degradada"),
        (8, "Unidade em modo somente leitura"),
        (16, "Falha na proteção da memória volátil"),
        (0xe0, "Sinal adicional sem interpretação nesta versão"),
    ] {
        if d[0] & bit != 0 {
            let _ = writeln!(s, "    • {reason}");
        }
    }
    for (offset, label) in [(192, "advertência"), (196, "crítica")] {
        let minutes = word(d, offset).unwrap();
        if minutes != 0 {
            let _ = writeln!(
                s,
                "Histórico térmico · faixa {label}   {minutes} min acumulados"
            );
        }
    }
    for (index, pair) in d[200..216].chunks_exact(2).enumerate() {
        let k = u16::from_le_bytes([pair[0], pair[1]]);
        if (200..=500).contains(&k) {
            let _ = writeln!(s, "Sensor NVMe {}   {:.1} °C", index + 1, k as f64 - 273.15);
        }
    }
    let counter = |offset| u128::from_le_bytes(d[offset..offset + 16].try_into().unwrap());
    for (label, off) in [("Leitura", 32), ("Gravação", 48)] {
        let n = counter(off);
        if n > 0 {
            let _ = writeln!(s, "{label} acumulada   {:.2} TB", n as f64 * 512000. / 1e12);
        }
    }
    for (label, off) in [
        ("Ciclos de energia", 112),
        ("Horas ligado", 128),
        ("Desligamentos inseguros", 144),
        ("Erros de mídia e integridade", 160),
        ("Entradas no log de erros", 176),
    ] {
        let _ = writeln!(s, "{label}   {}", counter(off));
    }
    if counter(160) > 0 {
        s.push_str("ALERTA   Há erros de mídia registrados. Verifique o backup.\n")
    }
    s
}
/// STORAGE_BUS_TYPE of an open physical drive.
pub fn bus(f: &File) -> Option<u32> {
    word(&query(f, StorageDeviceProperty)?, 28)
}
fn trim_status(b: &[u8]) -> Option<bool> {
    let min = std::mem::size_of::<DEVICE_TRIM_DESCRIPTOR>() as u32;
    let version = word(b, 0)?;
    let size = word(b, 4)?;
    if version < min || size < version || size as usize > b.len() {
        return None;
    }
    match b[8] {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

#[test]
fn trim_descriptor_requires_valid_data() {
    let mut b = [0u8; 12];
    assert_eq!(trim_status(&b), None);
    b[0] = 12;
    b[4] = 12;
    assert_eq!(trim_status(&b), Some(false));
    b[8] = 1;
    assert_eq!(trim_status(&b), Some(true));
    assert_eq!(trim_status(&b[..9]), None);
    b[8] = 2;
    assert_eq!(trim_status(&b), None);
    b[8] = 1;
    b[4] = 13;
    assert_eq!(trim_status(&b), None);
    b[4] = 12;
    b[0] = 16;
    assert_eq!(trim_status(&b), None);
}

pub fn report() -> String {
    let mut s = String::from("SMART NVMe   •   Consulta local ao driver\n");
    let mut trim=String::from("\nTRIM por dispositivo • estado informado pelo driver, sem enviar comandos de descarte. Não comprova execução recente.\n");
    let mut any = false;
    let mut found = false;
    for i in 0..32 {
        let Ok(f) = OpenOptions::new()
            .access_mode(0)
            .share_mode(3)
            .open(format!(r"\\.\PhysicalDrive{i}"))
        else {
            continue;
        };
        let Some(desc) = query(&f, StorageDeviceProperty) else {
            continue;
        };
        if let Some(bus @ (17 | 11 | 3)) = word(&desc, 28) {
            let label = match bus {
                17 => "NVMe",
                11 => "SATA",
                _ => "ATA",
            };
            let status = match query(&f, StorageDeviceTrimProperty)
                .as_deref()
                .and_then(trim_status)
            {
                Some(true) => "habilitado",
                Some(false) => "não habilitado",
                None => "indisponível",
            };
            let _ = writeln!(trim, "Disco físico {i} ({label})   TRIM: {status}");
            any = true;
        }
        if word(&desc, 28) != Some(17) {
            continue;
        }
        found = true;
        let _ = writeln!(s, "\nDisco físico {i}");
        let data = [
            StorageAdapterProtocolSpecificProperty,
            StorageDeviceProtocolSpecificProperty,
        ]
        .into_iter()
        .find_map(|property| {
            let buf = query(&f, property)?;
            page(&buf).map(health)
        });
        s.push_str(&data.unwrap_or_else(|| {
            "Página de saúde indisponível pelo driver ou pelas permissões atuais.\n".into()
        }));
    }
    if !found {
        s.push_str("Nenhuma unidade NVMe acessível pela consulta direta.\n")
    }
    if !any {
        trim.push_str("Nenhum dispositivo ATA, SATA ou NVMe identificado com acesso local.\n");
    }
    s.push_str(&trim);
    s
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_invalid_buffers() {
        let mut b = [0u8; 560];
        for (i, v) in [(0, 48), (4, 48), (8, 3), (12, 2), (24, 40), (29, 2)] {
            b[i] = v;
        }
        assert!(page(&b).is_none());
        b[51] = 100;
        assert!(page(&b).is_some());
        assert!(page(&b[..559]).is_none());
        b[24] = 39;
        assert!(page(&b).is_none());
        b[24..28].fill(255);
        assert!(page(&b).is_none());
    }
    #[test]
    fn units_and_alerts() {
        let mut d = [0u8; 512];
        d[1..3].copy_from_slice(&313u16.to_le_bytes());
        d[32..48].copy_from_slice(&1953125u128.to_le_bytes());
        d[128..144].copy_from_slice(&2345u128.to_le_bytes());
        let s = health(&d);
        assert!(s.contains("39.9 °C") || s.contains("39.8 °C"));
        assert!(s.contains("1.00 TB") && s.contains("2345"));
        assert!(!s.contains("ALERTA"));
        d[0] = 1;
        d[5] = 101;
        d[160] = 1;
        assert_eq!(health(&d).matches("ALERTA").count(), 3);
    }
    #[test]
    #[ignore]
    fn local_driver() {
        let s = report();
        assert!(s.contains("NVMe") && s.contains("TRIM por dispositivo"));
        println!("{s}");
    }
}

#[test]
fn combined_status_bits() {
    let mut d = [0u8; 512];
    d[0] = 0x8e;
    let out = health(&d);
    for value in [
        "0x8E",
        "somente leitura",
        "Confiabilidade",
        "Temperatura fora",
        "Sinal adicional",
    ] {
        assert!(out.contains(value));
    }
    assert!(!out.contains("memória volátil"));
    d[0] = 17;
    let out = health(&d);
    assert!(out.contains("Reserva disponível") && out.contains("memória volátil"));
}
#[test]
fn thermal_history_is_not_an_active_fault() {
    let mut d = [0u8; 512];
    d[192..196].copy_from_slice(&300u32.to_le_bytes());
    d[196] = 1;
    d[214..216].copy_from_slice(&310u16.to_le_bytes());
    d[216] = 99;
    let out = health(&d);
    assert!(
        out.contains("300 min")
            && out.contains("crítica   1 min")
            && out.contains("Sensor NVMe 8   36.9")
    );
    assert_eq!(out.matches("Sensor NVMe").count(), 1);
    assert!(!out.contains("ALERTA"));
}
