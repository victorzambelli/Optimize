use super::*;
use std::path::{Component, Prefix};

fn valid_name(name: &str) -> bool {
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    let device = stem.split('.').next().unwrap().trim().to_ascii_uppercase();
    !stem.trim().is_empty()
        && !name.starts_with('.')
        && name.len() <= 78
        && name.is_ascii()
        && name.trim() == name
        && ext.eq_ignore_ascii_case("lnk")
        && !name.to_ascii_lowercase().contains(".optimize-")
        && !name
            .chars()
            .any(|c| c.is_control() || r#"\/:*?"<>|"#.contains(c))
        && !matches!(device.as_str(), "AUX" | "CON" | "NUL" | "PRN")
        && !((device.starts_with("COM") || device.starts_with("LPT")) && device.len() == 4)
}
fn source() -> Result<PathBuf> {
    let mut buf = [0u16; 260];
    if unsafe { SHGetFolderPathW(0, 7, 0, 0, buf.as_mut_ptr()) } != 0 {
        return Err("Inicializar indisponível".into());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(
        &buf[..buf.iter().position(|&c| c == 0).unwrap_or(260)],
    )))
}
fn pin(dir: &Path, name: &str, base: &Path, create: bool, lock_from: &Path) -> Result<Target> {
    let Some(Component::Prefix(p)) = dir.components().next() else {
        return Err("Caminho inválido".into());
    };
    let Prefix::Disk(letter) = p.kind() else {
        return Err("Pasta de rede não suportada".into());
    };
    if !dir.is_absolute() || unsafe { GetDriveTypeW([letter as u16, 58, 92, 0].as_ptr()) } != 3 {
        return Err("Apenas disco local fixo".into());
    }
    let mut locks = Vec::new();
    for d in dir
        .ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .filter(|d| d.parent().is_some() && d.starts_with(lock_from))
    {
        if create && d != base && d.starts_with(base) {
            match fs::create_dir(d) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(error(e)),
            }
        }
        let f = OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(REPARSE | 0x02000000)
            .open(d)
            .map_err(error)?;
        if info(&f)?.attrs & (0x400 | 0x10) != 0x10 {
            return Err("Pasta redirecionada".into());
        }
        locks.push(f);
    }
    Ok(Target {
        dir: dir.into(),
        name: name.into(),
        _locks: locks,
    })
}
fn saved(base: &Path) -> PathBuf {
    base.join("Optimize4").join("Startup")
}
fn list(dir: &Target, paused: bool) -> Result<Vec<String>> {
    let mut names = vec![];
    for e in fs::read_dir(&dir.dir).map_err(error)?.take(512) {
        let e = e.map_err(error)?;
        let Ok(leaf) = e.file_name().into_string() else {
            continue;
        };
        let name = if paused {
            let Some((name, tag)) = leaf.rsplit_once(".optimize-") else {
                continue;
            };
            if tag.len() != 72 || !tag.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            name
        } else {
            &leaf
        };
        if valid_name(name) {
            names.push(name.to_owned())
        }
    }
    names.sort();
    Ok(names)
}
pub fn inventory() -> String {
    let show = |paused| -> Result<String> {
        let base = local()?;
        let dir = if paused { saved(&base) } else { source()? };
        let t = pin(&dir, "", &base, false, Path::new(""))?;
        let v = list(&t, paused)?;
        Ok(if v.is_empty() {
            "Nenhum atalho compatível.".into()
        } else {
            v.join("\n")
        })
    };
    format!("ATALHOS DA CONTA ATUAL\nCole o nome completo com .lnk e clique em Revisar. O Optimize não executa o atalho.\n\nNa pasta Inicializar\n{}\n\nPausados pelo Optimize\n{}\n\n",show(false).unwrap_or_else(|e|e),show(true).unwrap_or_else(|_|"Sem pasta acessível de atalhos pausados.".into()))
}
struct Plan {
    name: String,
    tag: String,
    restore: bool,
    at: Instant,
}
static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
fn change(
    src: &Path,
    base: &Path,
    name: &str,
    from: &Path,
    plan: &mut Option<Plan>,
    commit: bool,
) -> Result<String> {
    let old = plan.take();
    if !valid_name(name) {
        return Err("Use somente o nome do atalho listado, incluindo .lnk.".into());
    }
    let active = pin(src, name, base, false, from)?;
    let target = saved(base);
    if target.starts_with(src) || src.starts_with(&target) {
        return Err("Pastas incompatíveis".into());
    }
    let present = list(&active, false)?.iter().any(|s| s == name);
    let paused = pin(&target, name, base, commit && present, from);
    let paused = match paused {
        Ok(p) => Some(p),
        Err(_) if !commit && present => None,
        Err(e) => return Err(e),
    };
    let exists = if let Some(v) = &paused {
        list(v, true)?.iter().any(|n| n.eq_ignore_ascii_case(name))
    } else {
        false
    };
    if exists == present {
        return Err(
            "Nome ausente ou em conflito. Atualize a lista. Nenhuma alteração realizada.".into(),
        );
    }
    let (file, tag, len) = if present {
        active.open(name, false)?
    } else {
        let v = paused.as_ref().ok_or("Pasta ausente")?;
        let leaf = v.isolated_leaf()?;
        let data = v.open(&leaf, false)?;
        if data.1 != leaf {
            return Err("Atalho alterado durante a pausa".into());
        }
        data
    };
    single_stream(&file)?;
    if len == 0 || len > 1024 * 1024 {
        return Err("Tamanho de atalho não suportado".into());
    }
    let action = if present { "Pausar" } else { "Restaurar" };
    if !commit {
        *plan = Some(Plan {
            name: name.to_owned(),
            tag,
            restore: !present,
            at: Instant::now(),
        });
        return Ok(format!("PRÉVIA    •    {action} {name}\n\nPasta Inicializar    {}\nPasta de pausa    {}\n\nAplica-se ao próximo login. Não encerra programas. Não afeta outros mecanismos de inicialização.\nConfirme em até 120 segundos.",src.display(),target.display()));
    }
    if !old.is_some_and(|p| {
        p.name == name && p.restore != present && p.tag == tag && p.at.elapsed().as_secs() < 120
    }) {
        return Err("Prévia ausente, vencida ou divergente".into());
    }
    if present {
        rename(&file, &target, &tag)?
    } else {
        rename(&file, src, name)?
    }
    Ok(format!(
        "{action}    •    {name}\nOperação concluída. Volte a Inicialização para conferir."
    ))
}
fn shortcut(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".lnk")
}
pub fn confirm(name: &str) -> Option<String> {
    if !shortcut(name) {
        return crate::startreg::confirm(name);
    }
    let lock = PLAN.lock().ok()?;
    let p = lock.as_ref()?;
    if p.name != name || p.at.elapsed().as_secs() >= 120 {
        return None;
    }
    Some(format!(
        "{} o atalho {} para o próximo login?",
        if p.restore { "Restaurar" } else { "Pausar" },
        name
    ))
}
pub fn operation(name: &str, commit: bool) -> String {
    if !shortcut(name) {
        return crate::startreg::operation(name, commit);
    }
    let mut plan = PLAN.lock().unwrap();
    let result = (|| {
        change(
            &source()?,
            &local()?,
            name,
            Path::new(""),
            &mut plan,
            commit,
        )
    })();
    result.unwrap_or_else(|e| format!("Recusado    •    {e}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(valid_name("My App.lnk"));
        for name in [
            "..\\bad.lnk",
            "C:\\test.lnk",
            "file.exe",
            "NUL.lnk",
            "x:ads.lnk",
            "file.lnk.optimize-123.lnk",
        ] {
            assert!(!valid_name(name))
        }
    }
    #[test]
    fn synthetic_login() {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = PathBuf::from(base.to_str().unwrap().trim_start_matches(r"\\?\")).join(format!(
            "login-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let src = root.join("fake-startup");
        fs::create_dir(&src).unwrap();
        let name = "Demo.lnk";
        let path = src.join(name);
        let mut plan = None;
        let act = |p: &mut Option<Plan>, c| change(&src, &root, name, &root, p, c);
        fs::write(&path, b"dummy").unwrap();
        act(&mut plan, false).unwrap();
        fs::write(&path, b"changed").unwrap();
        assert!(act(&mut plan, true).is_err());
        act(&mut plan, false).unwrap();
        act(&mut plan, true).unwrap();
        assert!(!path.exists());
        act(&mut plan, false).unwrap();
        fs::write(&path, b"new").unwrap();
        assert!(act(&mut plan, true).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::remove_file(&path).unwrap();
        act(&mut plan, false).unwrap();
        act(&mut plan, true).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"changed");
        fs::remove_dir_all(root).unwrap();
    }
}
