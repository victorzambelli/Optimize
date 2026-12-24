//! Local activity journal. Never persist output, queries or command lines.
use std::{
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf, Prefix},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 200;
const FLAGS: u32 = 0x00200000 | 0x00100000;
const BAD: u32 = 0x400 | 0x1000 | 0x40000 | 0x400000;
const INVALID: &str = "Histórico indisponível ou pasta insegura.";
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

fn root() -> Result<PathBuf, String> {
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or(INVALID)?);
    if !base.is_absolute() {
        return Err(INVALID.into());
    }
    Ok(base.join("Optimize4").join("Audit"))
}

fn check(dir: &Path, create: bool) -> Result<(), String> {
    let Some(Component::Prefix(p)) = dir.components().next() else {
        return Err(INVALID.into());
    };
    let Prefix::Disk(d) = p.kind() else {
        return Err(INVALID.into());
    };
    let root = [d as u16, 58, 92, 0];
    // SAFETY: root points to a nul-terminated drive root.
    if !dir.is_absolute()
        || dir.components().any(|x| matches!(x, Component::ParentDir))
        || unsafe { GetDriveTypeW(root.as_ptr()) } != 3
    {
        return Err(INVALID.into());
    }
    for folder in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if matches!(fs::symlink_metadata(folder),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
            if !create {
                return Err("Nenhuma operação registrada.".into());
            }
            fs::create_dir(folder).map_err(|_| INVALID)?;
        }
        if !fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir() && m.file_attributes() & BAD == 0)
        {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

fn label(s: &str) -> bool {
    !s.trim().is_empty()
        && s.len() <= 80
        && s.chars()
            .all(|c| c.is_alphanumeric() || " -_()".contains(c))
}

fn append(dir: &Path, action: &str, summary: &str) -> Result<(), String> {
    if !label(action) {
        return Err("Nome de operação inválido.".into());
    }
    check(dir, true)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| INVALID)?
        .as_secs();
    let status = if summary.starts_with("Recusado") {
        "recusada"
    } else if summary.contains("Ignorado    ") {
        "com ressalvas"
    } else if summary.contains("código não zero")
        || summary.contains("Histórico não salvo")
        || summary.starts_with("Não iniciado")
        || summary.starts_with("Cópia não concluída")
        || summary.starts_with("Erro")
        || summary.starts_with("Falha")
    {
        "erro"
    } else if summary.starts_with("Cancel")
        || summary
            .lines()
            .next()
            .is_some_and(|s| s.contains("cancelad"))
    {
        "cancelada"
    } else {
        "registrada"
    };
    // A second pass runs only after one old record made room for this one.
    for attempt in 0..2 {
        for slot in 0..LIMIT {
            let path = dir.join(format!("event-{slot:03}.txt"));
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .share_mode(0)
                .custom_flags(FLAGS)
                .open(path)
            {
                Ok(mut f) => {
                    return writeln!(f, "{now}\t{action}\t{status}")
                        .and_then(|_| f.sync_all())
                        .map_err(|_| "Falha de gravação.".into())
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(INVALID.into()),
            }
        }
        if attempt == 0 {
            let slot = expendable(&events(dir)?).ok_or(INVALID)?;
            fs::remove_file(dir.join(format!("event-{slot:03}.txt")))
                .map_err(|_| "Histórico cheio e o registro mais antigo não pôde ser removido.")?;
        }
    }
    Err(INVALID.into())
}

const SNAPSHOT: &str = "Registrar snapshot";
/// Periodic snapshots leave first, so monitoring never pushes out the record of
/// a removal, repair or restoration. Without snapshots, the oldest record leaves.
fn expendable(events: &[(u64, usize, String)]) -> Option<usize> {
    let oldest = |snapshots: bool| {
        events
            .iter()
            .filter(|(_, _, line)| !snapshots || line.starts_with(SNAPSHOT))
            .min_by_key(|(t, slot, _)| (*t, *slot))
            .map(|(_, slot, _)| *slot)
    };
    oldest(true).or_else(|| oldest(false))
}

pub fn record(action: &str, summary: &str) -> Result<(), String> {
    append(&root()?, action, summary)
}

fn events(dir: &Path) -> Result<Vec<(u64, usize, String)>, String> {
    check(dir, false)?;
    let mut events = vec![];
    for slot in 0..LIMIT {
        let path = dir.join(format!("event-{slot:03}.txt"));
        let m = match fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Ok(m) => m,
            _ => return Err(INVALID.into()),
        };
        if !m.is_file() || m.file_attributes() & BAD != 0 || m.len() > 128 {
            return Err(INVALID.into());
        }
        let mut data = String::new();
        OpenOptions::new()
            .read(true)
            .custom_flags(FLAGS)
            .open(path)
            .and_then(|f| f.take(129).read_to_string(&mut data))
            .map_err(|_| INVALID)?;
        let mut parts = data.trim_end().split('\t');
        let t = parts
            .next()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or(INVALID)?;
        let action = parts.next().filter(|s| label(s)).ok_or(INVALID)?;
        let status = parts
            .next()
            .filter(|s| {
                matches!(
                    *s,
                    "registrada" | "erro" | "cancelada" | "recusada" | "com ressalvas"
                )
            })
            .ok_or(INVALID)?;
        if parts.next().is_some() {
            return Err(INVALID.into());
        }
        events.push((t, slot, format!("{action}   •   {status}")));
    }
    events.sort_unstable();
    Ok(events)
}

fn read(dir: &Path) -> Result<String, String> {
    let events = events(dir)?;
    let mut text=format!("Histórico local • {} de {LIMIT} registros\r\nAo atingir o limite, os snapshots mais antigos saem primeiro.\r\nSem caminhos ou conteúdo dos relatórios. Horários UTC.\r\n",events.len());
    for (t, _, line) in events.into_iter().rev() {
        let epoch = (t as i64)
            .checked_mul(10_000_000)
            .and_then(|v| v.checked_add(116444736000000000))
            .ok_or(INVALID)?;
        let mut date = [0u16; 8];
        // SAFETY: epoch contains FILETIME ticks, date has the eight SYSTEMTIME fields.
        if unsafe { FileTimeToSystemTime(&epoch, &mut date) } == 0 {
            return Err(INVALID.into());
        }
        let [y, m, _, d, h, min, s, _] = date;
        text.push_str(&format!(
            "\r\n{d:02}/{m:02}/{y} {h:02}:{min:02}:{s:02}   {line}"
        ));
    }
    Ok(text)
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn FileTimeToSystemTime(t: *const i64, date: *mut [u16; 8]) -> i32;
}

pub fn report() -> String {
    root().and_then(|p| read(&p)).unwrap_or_else(|e| e)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_immutable_events() {
        let dir = std::env::temp_dir().join(format!(
            "audit-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        assert!(append(&dir, r"C:\private", "").is_err());
        append(&dir, "Monitor", r"C:\private").unwrap();
        let first = fs::read(dir.join("event-000.txt")).unwrap();
        append(&dir, "Pesquisa", "Pesquisa cancelada.").unwrap();
        let log = read(&dir).unwrap();
        assert!(log.contains("Monitor") && log.contains("cancelada") && !log.contains("private"));
        assert_eq!(first, fs::read(dir.join("event-000.txt")).unwrap());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn full_history_keeps_removals_and_drops_old_snapshots() {
        let line = |t, slot, action: &str| (t, slot, format!("{action}   •   registrada"));
        let list = [
            line(5, 0, "Limpar selecionados"),
            line(9, 1, SNAPSHOT),
            line(7, 2, SNAPSHOT),
        ];
        assert_eq!(expendable(&list), Some(2));
        assert_eq!(expendable(&list[..1]), Some(0));
        assert_eq!(expendable(&[]), None);
        let dir = std::env::temp_dir().join(format!(
            "audit-full-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        for slot in 0..LIMIT {
            let action = if slot == 0 { "Excluir item" } else { SNAPSHOT };
            fs::write(
                dir.join(format!("event-{slot:03}.txt")),
                format!("{}\t{action}\tregistrada\n", 1000 + slot),
            )
            .unwrap();
        }
        append(&dir, "Limpar selecionados", "Limpeza concluída").unwrap();
        append(&dir, SNAPSHOT, "").unwrap();
        let all = events(&dir).unwrap();
        assert_eq!(all.len(), LIMIT);
        assert_eq!(all[0].0, 1000, "the removal record must survive");
        assert_eq!(all[1].0, 1003);
        assert!(all.iter().any(|e| e.2.starts_with("Limpar selecionados")));
        fs::remove_dir_all(dir).unwrap();
    }
}
