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
    Err("Histórico cheio (200 registros). Nenhum registro removido.".into())
}

pub fn record(action: &str, summary: &str) -> Result<(), String> {
    append(&root()?, action, summary)
}

fn read(dir: &Path) -> Result<String, String> {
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
    let mut text=format!("Histórico local • {} de {LIMIT} registros\r\nSem caminhos ou conteúdo dos relatórios. Horários UTC.\r\n",events.len());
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
}
