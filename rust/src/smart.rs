//! ATA/SATA SMART attributes. Read-only commands D0h (data) and D1h (thresholds).
//! Runs in the elevated helper. SMART is never enabled or disabled here.
use std::{
    fmt::Write,
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
};
use windows_sys::Win32::System::{Ioctl::SMART_RCV_DRIVE_DATA, IO::DeviceIoControl};

fn command(f: &File, feature: u8) -> Option<[u8; 512]> {
    // SENDCMDINPARAMS: buffer size, IDEREGS, drive number and reserved fields.
    let mut input = [0u8; 33];
    input[..4].copy_from_slice(&512u32.to_le_bytes());
    input[4..12].copy_from_slice(&[feature, 1, 1, 0x4F, 0xC2, 0xA0, 0xB0, 0]);
    let mut out = [0u8; 16 + 512];
    let mut used = 0;
    // SAFETY: fixed buffers with their exact sizes, synchronous call.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            SMART_RCV_DRIVE_DATA,
            input.as_ptr().cast(),
            33,
            out.as_mut_ptr().cast(),
            out.len() as u32,
            &mut used,
            std::ptr::null_mut(),
        )
    };
    let page: [u8; 512] = out[16..].try_into().ok()?;
    // The last byte makes the sum of a valid page zero.
    let valid = page.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0;
    (ok != 0 && used as usize == out.len() && out[4] == 0 && valid && page.iter().any(|b| *b != 0))
        .then_some(page)
}

fn label(id: u8) -> &'static str {
    match id {
        1 => "Taxa de erros de leitura",
        3 => "Tempo de aceleração do motor",
        4 => "Partidas do motor",
        5 => "Setores realocados",
        7 => "Taxa de erros de posicionamento",
        9 => "Horas ligado",
        10 => "Novas tentativas de partida",
        12 => "Ciclos de energia",
        170 | 180 => "Reserva de blocos",
        171 | 181 => "Falhas de programação",
        172 | 182 => "Falhas de apagamento",
        173 | 177 => "Desgaste das células",
        174 | 192 => "Desligamentos inesperados",
        184 => "Erros de ponta a ponta",
        187 => "Erros não corrigíveis relatados",
        188 => "Comandos com tempo esgotado",
        190 | 194 => "Temperatura",
        193 => "Ciclos de estacionamento",
        196 => "Eventos de realocação",
        197 => "Setores pendentes",
        198 => "Setores não corrigíveis",
        199 => "Erros de cabo ou interface (CRC)",
        231 | 233 => "Vida útil restante ou desgaste",
        241 => "Total gravado",
        242 => "Total lido",
        _ => "Atributo do fabricante",
    }
}

fn render(data: &[u8; 512], limits: Option<&[u8; 512]>) -> String {
    let mut out = String::new();
    let mut alerts = String::new();
    for row in data[2..362].chunks_exact(12).filter(|r| r[0] != 0) {
        let (id, value, worst) = (row[0], row[3], row[4]);
        let raw = row[5..11]
            .iter()
            .rev()
            .fold(0u64, |n, b| n << 8 | u64::from(*b));
        let limit = limits
            .and_then(|l| l[2..362].chunks_exact(12).find(|t| t[0] == id))
            .map(|t| t[1]);
        let shown = match id {
            // Upper bytes of the temperature carry minimum and maximum.
            190 | 194 => format!("{} °C", raw & 0xFF),
            9 => format!("{} h", raw & 0xFFFF_FFFF),
            _ => raw.to_string(),
        };
        let limit_text = limit.map_or("—".into(), |l| l.to_string());
        let _ = writeln!(
            out,
            "{id:3}   {}   valor {value}   pior {worst}   limite {limit_text}   bruto {shown}",
            label(id)
        );
        // Bit 0: the attribute predicts failure instead of normal wear.
        if limit.is_some_and(|l| l > 0 && value > 0 && value <= l) {
            let kind = if row[1] & 1 != 0 {
                "falha prevista"
            } else {
                "limite de uso atingido"
            };
            let _ = writeln!(
                alerts,
                "ALERTA   {}: {kind}. Faça backup e consulte o fabricante.",
                label(id)
            );
        }
        if matches!(id, 5 | 187 | 197 | 198) && raw & 0xFFFF_FFFF > 0 {
            let _ = writeln!(
                alerts,
                "ATENÇÃO   {}: {}. Confira o backup e acompanhe se o número aumenta.",
                label(id),
                raw & 0xFFFF_FFFF
            );
        }
        if id == 199 && raw & 0xFFFF_FFFF > 0 {
            let _ = writeln!(alerts, "ATENÇÃO   Erros de interface: {}. Em geral indicam cabo ou conector. O contador não volta a zero.", raw & 0xFFFF_FFFF);
        }
    }
    if out.is_empty() {
        return "Nenhum atributo informado.\n".into();
    }
    if alerts.is_empty() {
        alerts.push_str("Nenhum atributo abaixo do limite do fabricante. Isso não garante ausência de falhas.\n");
    }
    format!("{alerts}\n{out}")
}

pub fn report(out: &crate::broker::Report) {
    out.text("SMART COMPLETO   •   Consulta somente de leitura\nOs valores normalizados e os limites são definidos por cada fabricante.\n ");
    let mut found = 0;
    for i in 0..32 {
        if out.stopped() {
            return;
        }
        let path = format!(r"\\.\PhysicalDrive{i}");
        let Ok(f) = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(3)
            .open(&path)
        else {
            continue;
        };
        out.status(&format!("Consultando o disco físico {i}"));
        let Some(bus) = crate::nvme::bus(&f) else {
            continue;
        };
        found += 1;
        let name = match bus {
            17 => "NVMe",
            11 => "SATA",
            3 => "ATA",
            7 => "USB",
            8 => "RAID",
            _ => "outro barramento",
        };
        out.text(&format!("DISCO FÍSICO {i}   •   {name}"));
        let body = match bus {
            17 => "Página de saúde NVMe no relatório abaixo.\n".into(),
            _ => match command(&f, 0xD0) {
                Some(data) => render(&data, command(&f, 0xD1).as_ref()),
                None => {
                    "Sem suporte ou bloqueado pelo controlador, comum em adaptadores USB e RAID.\n"
                        .into()
                }
            },
        };
        out.text(&body);
        out.text(" ");
    }
    if found == 0 {
        out.text("Nenhuma unidade física acessível.\n ");
    }
    out.text(&crate::nvme::report());
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(rows: &[(u8, u8, u8, u64)]) -> [u8; 512] {
        let mut p = [0u8; 512];
        for (i, (id, flags, value, raw)) in rows.iter().enumerate() {
            let at = 2 + i * 12;
            p[at] = *id;
            p[at + 1] = *flags;
            p[at + 3] = *value;
            p[at + 4] = *value;
            p[at + 5..at + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
        }
        p
    }
    #[test]
    fn interprets_attributes() {
        let data = page(&[
            (5, 1, 10, 12),
            (194, 0, 60, 0x0011_0022_0023),
            (9, 0, 90, 4321),
            (199, 0, 200, 0),
        ]);
        let mut limits = [0u8; 512];
        limits[2] = 5;
        limits[3] = 36;
        let s = render(&data, Some(&limits));
        assert!(s.contains("ALERTA   Setores realocados: falha prevista"));
        assert!(s.contains("ATENÇÃO   Setores realocados: 12"));
        assert!(s.contains("35 °C") && s.contains("4321 h") && s.contains("limite 36"));
        assert!(!s.contains("Erros de interface:"));
        let healthy = render(&page(&[(5, 1, 100, 0)]), None);
        assert!(healthy.contains("Nenhum atributo abaixo") && healthy.contains("limite —"));
        assert!(render(&[0; 512], None).starts_with("Nenhum atributo informado"));
    }
}
