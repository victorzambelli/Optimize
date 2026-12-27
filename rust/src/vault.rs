//! Same-volume, no-replace isolation outside browser caches.
//! This does not free disk space or defend against an adversary running as this user.
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::{OsStrExt, OsStringExt},
        fs::OpenOptionsExt,
        io::{AsRawHandle, RawHandle},
    },
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

#[repr(C)]
#[derive(Default)]
struct Info {
    attrs: u32,
    created: [u32; 2],
    accessed: [u32; 2],
    modified: [u32; 2],
    volume: u32,
    high: u32,
    low: u32,
    links: u32,
    id_high: u32,
    id_low: u32,
}

#[repr(C)]
struct Rename {
    replace: u32,
    root: usize,
    length: u32,
    name: [u16; 1024],
}

#[link(name = "kernel32")]
extern "system" {
    fn GetFileInformationByHandle(h: RawHandle, out: *mut std::ffi::c_void) -> i32;
    fn SetFileInformationByHandle(
        h: RawHandle,
        class: i32,
        info: *const std::ffi::c_void,
        size: u32,
    ) -> i32;
    fn GetFinalPathNameByHandleW(h: RawHandle, out: *mut u16, len: u32, flags: u32) -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}
#[link(name = "shell32")]
extern "system" {
    fn SHGetFolderPathW(hwnd: isize, folder: i32, token: isize, flags: u32, out: *mut u16) -> i32;
}

const REPARSE: u32 = 0x00200000; // FILE_FLAG_OPEN_REPARSE_POINT
const AGE: u64 = 7 * 86400;
const VAULT_NAMES: [&str; 5] = ["Chrome", "Edge", "Brave", "OperaGX", "OperaGXDefault"];
const DIRS: [&str; 5] = [
    r"Google\Chrome\User Data\Default\Cache\Cache_Data",
    r"Microsoft\Edge\User Data\Default\Cache\Cache_Data",
    r"BraveSoftware\Brave-Browser\User Data\Default\Cache\Cache_Data",
    r"Opera Software\Opera GX Stable\Cache\Cache_Data",
    r"Opera Software\Opera GX Stable\Default\Cache\Cache_Data",
];

type Result<T> = std::result::Result<T, String>;
fn error(e: io::Error) -> String {
    e.to_string()
}
fn local() -> Result<PathBuf> {
    let mut buf = [0u16; 260];
    // CSIDL_LOCAL_APPDATA, current user, no directory creation.
    if unsafe { SHGetFolderPathW(0, 28, 0, 0, buf.as_mut_ptr()) } != 0 {
        return Err("AppData indisponível".into());
    }
    let len = buf.iter().position(|&v| v == 0).ok_or("AppData inválida")?;
    if len < 3
        || buf[1] != 58
        || buf[2] != 92
        || unsafe { GetDriveTypeW([buf[0], 58, 92, 0].as_ptr()) } != 3
    {
        return Err("Somente disco local fixo".into());
    }
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buf[..len])))
}
fn valid(name: &str) -> bool {
    let hex = |s: &str| {
        s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    name.strip_prefix("f_")
        .is_some_and(|s| s.len() == 6 && hex(s))
        || name
            .split_once('_')
            .is_some_and(|(a, b)| a.len() == 16 && hex(a) && matches!(b, "0" | "1" | "s"))
}

fn info(file: &File) -> Result<Info> {
    let mut i = Info::default();
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), std::ptr::addr_of_mut!(i).cast()) }
        == 0
    {
        return Err(error(io::Error::last_os_error()));
    }
    Ok(i)
}

struct Target {
    dir: PathBuf,
    name: String,
    _locks: Vec<File>,
}

impl Target {
    fn check(path: &Path, base: &Path, lock_from: &Path) -> Result<Self> {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| valid(n))
            .ok_or("Nome de cache não autorizado")?
            .to_owned();
        let dir=DIRS.iter().map(|r|base.join(r)).find(|d|d.join(&name).as_os_str()==path.as_os_str())
            .ok_or("Use o caminho exato de um arquivo Cache_Data local (Chrome, Edge, Brave ou Opera GX)")?;
        let mut locks = Vec::new();
        // Refuse junctions and hold all parent directories without delete sharing.
        for p in dir
            .ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .filter(|p| p.starts_with(lock_from) && p.parent().is_some())
        {
            let f = OpenOptions::new()
                .access_mode(0x80)
                .share_mode(3)
                .custom_flags(REPARSE | 0x02000000)
                .open(p)
                .map_err(|e| format!("{}: {e}", p.display()))?;
            if info(&f)?.attrs & (0x400 | 0x10) != 0x10 {
                return Err("Diretório redirecionado".into());
            }
            locks.push(f);
        }
        for marker in [
            ".git",
            "Cargo.toml",
            "package.json",
            "pyproject.toml",
            ".venv",
            ".env",
            "node_modules",
        ] {
            for p in dir.ancestors().take(2) {
                match fs::symlink_metadata(p.join(marker)) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    _ => return Err("Projeto ou diretório protegido".into()),
                }
            }
        }
        Ok(Self {
            dir,
            name,
            _locks: locks,
        })
    }

    fn open(&self, leaf: &str, age_check: bool) -> Result<(File, String, u64)> {
        let path = self.dir.join(leaf);
        let file = OpenOptions::new()
            .access_mode(0x10080)
            .share_mode(0)
            .custom_flags(REPARSE)
            .open(&path)
            .map_err(error)?;
        let i = info(&file)?;
        if i.links != 1
            || i.attrs & !(0x20 | 0x80 | 0x2000 | 0x800) != 0
            || (i.id_low == 0 && i.id_high == 0)
        {
            return Err("Atributos ou vínculos não permitidos".into());
        }
        let mut v = [0u16; 1024];
        let n = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), v.as_mut_ptr(), v.len() as u32, 0)
        } as usize;
        if n < 5
            || n >= v.len()
            || !v.starts_with(&[92, 92, 63, 92])
            || std::ffi::OsString::from_wide(&v[4..n]) != path.as_os_str()
        {
            return Err("Caminho físico divergente".into());
        }
        if age_check {
            let meta = file.metadata().map_err(error)?;
            for time in [meta.created(), meta.modified()] {
                if !time
                    .ok()
                    .and_then(|t| t.elapsed().ok())
                    .is_some_and(|age| age.as_secs() >= AGE)
                {
                    return Err("Cache com menos de 7 dias ou data inválida".into());
                }
            }
        }
        let mut tag = format!("{}.optimize-", self.name);
        for v in [
            i.volume,
            i.id_high,
            i.id_low,
            i.created[0],
            i.created[1],
            i.modified[0],
            i.modified[1],
            i.high,
            i.low,
        ] {
            tag.push_str(&format!("{v:08x}"));
        }
        Ok((file, tag, ((i.high as u64) << 32) | i.low as u64))
    }

    fn isolated_leaf(&self) -> Result<String> {
        let prefix = format!("{}.optimize-", self.name);
        let mut match_name = None;
        for entry in fs::read_dir(&self.dir).map_err(error)? {
            let n = entry.map_err(error)?.file_name();
            if let Some(s) = n.to_str().filter(|s| {
                s.starts_with(&prefix)
                    && s.len() == prefix.len() + 72
                    && s[prefix.len()..].bytes().all(|b| b.is_ascii_hexdigit())
            }) {
                if match_name.is_some() {
                    return Err("Mais de uma versão isolada".into());
                }
                match_name = Some(s.to_owned());
            }
        }
        match_name.ok_or("Nenhuma cópia isolada localizada".into())
    }
    fn restore_from(&self, destination: &Path) -> Result<String> {
        let leaf = self.isolated_leaf()?;
        let (file, tag, _) = self.open(&leaf, false)?;
        if tag != leaf {
            return Err("Identidade ou conteúdo alterado".into());
        }
        rename(&file, destination, &self.name)?;
        Ok("Nome original restaurado sem sobrescrever arquivos.".into())
    }
}

fn rename(file: &File, dir: &Path, leaf: &str) -> Result<()> {
    if !leaf.is_ascii()
        || leaf.len() > 160
        || leaf.contains(['/', '\\', ':'])
        || leaf.starts_with('.')
    {
        return Err("Destino inválido".into());
    }
    let wide: Vec<u16> = dir.join(leaf).as_os_str().encode_wide().collect();
    if !dir.is_absolute() || wide.len() >= 1024 {
        return Err("Destino inválido".into());
    }
    let mut data = Rename {
        replace: 0,
        root: 0,
        length: (wide.len() * 2) as u32,
        name: [0; 1024],
    };
    for (dest, src) in data.name.iter_mut().zip(wide) {
        *dest = src;
    }
    // FileRenameInfo, no replacement, absolute destination under the pinned directory.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            3,
            (&data as *const Rename).cast(),
            std::mem::size_of::<Rename>() as u32,
        )
    } == 0
    {
        return Err(error(io::Error::last_os_error()));
    }
    Ok(())
}

// Cache ancestors are locked by the caller. Pin each vault component before
// examining the next one, rejecting redirections and non-directory objects.
fn store(base: &Path, index: usize, name: &str, create: bool) -> Result<Option<Target>> {
    let mut dir = base.to_owned();
    let mut locks = Vec::new();
    for part in ["Optimize4", "Vault", VAULT_NAMES[index]] {
        dir.push(part);
        if create {
            match fs::create_dir(&dir) {
                Ok(()) => (),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
                Err(e) => return Err(error(e)),
            }
        }
        let f = match OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(REPARSE | 0x02000000)
            .open(&dir)
        {
            Ok(f) => f,
            Err(e) if !create && e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(error(e)),
        };
        if info(&f)?.attrs & (0x400 | 0x10) != 0x10 {
            return Err("Destino redirecionado".into());
        }
        locks.push(f);
    }
    Ok(Some(Target {
        dir,
        name: name.to_owned(),
        _locks: locks,
    }))
}
fn isolated_name(s: &str) -> Option<&str> {
    let (name, tag) = s.split_once(".optimize-")?;
    (valid(name) && tag.len() == 72 && tag.bytes().all(|b| b.is_ascii_hexdigit())).then_some(name)
}
fn inventory(base: &Path) -> Result<String> {
    let mut out=String::from("QUARENTENA    •    Arquivos fora do cache\nPara restaurar, cole o caminho original no campo superior, desmarque o bloqueio e clique em Restaurar cache.\n\n");
    let mut count = 0;
    let mut verified = 0;
    let mut bytes = 0u64;
    let inventory_summary = |count: usize, verified: usize, bytes: u64| {
        crate::facts::stage([
            ("Itens exibidos", count.to_string()),
            ("Identidade confirmada", verified.to_string()),
            ("Tamanho confirmado", crate::facts::size(bytes)),
        ])
    };
    for (i, rel) in DIRS.iter().enumerate() {
        let Some(t) = store(base, i, "", false)? else {
            continue;
        };
        for e in fs::read_dir(&t.dir).map_err(error)? {
            let e = e.map_err(error)?;
            let Some(leaf) = e.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Some(name) = isolated_name(&leaf) else {
                continue;
            };
            if count >= 200 {
                out.push_str("Exibindo os primeiros 200 itens.");
                inventory_summary(count, verified, bytes);
                return Ok(out);
            }
            let status = match t.open(&leaf, false) {
                Ok((_, tag, len)) if tag == leaf => {
                    verified += 1;
                    bytes = bytes.saturating_add(len);
                    format!("{} bytes", len)
                }
                _ => "Identidade não confirmada".into(),
            };
            out.push_str(&format!(
                "{status}\n{}\n\n",
                base.join(rel).join(name).display()
            ));
            count += 1;
        }
    }
    inventory_summary(count, verified, bytes);
    if count == 0 {
        out.push_str("Nenhum item na quarentena central.")
    }
    out.push_str("\nItens da Alpha 2 permanecem no cache original e podem ser restaurados pelo caminho antigo.");
    Ok(out)
}
pub fn list() -> String {
    local()
        .and_then(|base| inventory(&base))
        .unwrap_or_else(|e| format!("Quarentena indisponível: {e}"))
}
static PENDING: Mutex<Option<(PathBuf, String, Instant)>> = Mutex::new(None);
fn browser_gate(
    index: usize,
    images: Option<&std::collections::BTreeMap<u32, String>>,
) -> Result<()> {
    let image = match index {
        0 => "chrome.exe",
        1 => "msedge.exe",
        2 => "brave.exe",
        3 | 4 => "opera.exe",
        _ => return Err("Perfil desconhecido".into()),
    };
    let Some(names) = images.filter(|m| !m.is_empty()) else {
        return Err("Não foi possível verificar os aplicativos abertos. Tente novamente.".into());
    };
    if names.values().any(|name| name.eq_ignore_ascii_case(image)) {
        return Err(format!("{image} está ativo. Feche o navegador e tente novamente. Nenhum processo foi encerrado."));
    }
    Ok(())
}

fn require_idle(index: usize) -> Result<()> {
    browser_gate(index, crate::process::checked_names().as_ref())
}

#[test]
fn browser_guard_denies_busy_or_unknown() {
    let mut processes = std::collections::BTreeMap::new();
    for (id, image) in [
        "CHROME.EXE",
        "msedge.exe",
        "Brave.exe",
        "opera.exe",
        "Opera.EXE",
    ]
    .iter()
    .enumerate()
    {
        assert!(browser_gate(id, None).is_err());
        assert!(browser_gate(id, Some(&processes)).is_err());
        processes.insert(55, image.to_string());
        assert!(browser_gate(id, Some(&processes)).is_err());
        processes.insert(55, "notchrome.exe".into());
        assert!(browser_gate(id, Some(&processes)).is_ok());
        processes.clear();
    }
    assert!(browser_gate(5, Some(&processes)).is_err());
}

#[test]
fn windows_process_inventory_includes_self() {
    assert!(crate::process::checked_names()
        .unwrap()
        .contains_key(&std::process::id()));
}

fn run(path: &Path, operation: u8) -> Result<String> {
    let mut pending = PENDING.lock().map_err(|_| "Estado indisponível")?;
    let previous = pending.take();
    let base = local()?;
    let t = Target::check(path, &base, Path::new(""))?;
    let index = DIRS
        .iter()
        .position(|r| base.join(r) == t.dir)
        .ok_or("Perfil inválido")?;
    if operation != 0 {
        require_idle(index)?;
    }
    if operation == 2 {
        if let Some(v) = store(&base, index, &t.name, false)? {
            if fs::read_dir(&v.dir).map_err(error)?.any(|e| {
                e.is_ok_and(|e| {
                    e.file_name().to_str().and_then(isolated_name) == Some(t.name.as_str())
                })
            }) {
                return v.restore_from(&t.dir);
            }
        }
        return t.restore_from(&t.dir);
    }
    if crate::cleaner::protected_path(path) {
        return Err("Caminho protegido ou lista de exclusões inválida".into());
    }
    let (f, tag, len) = t.open(&t.name, true)?;
    if operation == 0 {
        crate::facts::stage([
            ("Arquivo verificado", crate::facts::size(len)),
            ("Validade inicial", "2 min".into()),
            ("Operação", "Somente leitura".into()),
        ]);
        *pending = Some((path.to_owned(), tag, Instant::now()));
        return Ok(format!("{} • {} bytes\nIsolamento local por renomeação. Não libera espaço. O navegador pode recriar o nome, impedindo a restauração. Confirme em até 2 minutos.",path.display(),len));
    }
    if !previous.is_some_and(|(p, id, time)| {
        p == path && id == tag && time.elapsed() < Duration::from_secs(120)
    }) {
        return Err("Refaça a prévia para este arquivo".into());
    }
    move_checked(&base, index, &t, &f, &tag)?;
    crate::facts::stage([
        ("Arquivo isolado", crate::facts::size(len)),
        ("Local", "Quarentena".into()),
        ("Espaço liberado", "0 B".into()),
    ]);
    Ok(format!(
        "Isolado como {tag}. Para restaurar, use o caminho original."
    ))
}
pub fn preview(path: &Path) -> String {
    run(path, 0).unwrap_or_else(|e| format!("Recusado: {e}"))
}
pub fn quarantine(path: &Path) -> String {
    run(path, 1).unwrap_or_else(|e| format!("Recusado: {e}"))
}
pub fn restore(path: &Path) -> String {
    match run(path, 2) {
        Ok(text) => {
            crate::facts::stage([
                ("Restauração", "Concluída".into()),
                ("Destino", "Pasta original".into()),
                ("Substituições", "0".into()),
            ]);
            text
        }
        Err(e) => format!("Recusado: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names() {
        assert!(valid("f_aabbcc"));
        assert!(valid("abcdaabb12345678_0"));
        for s in [
            "Cookies",
            "index",
            "f_123456.tmp",
            "f_123456:ads",
            "f_123456.",
            "session",
            "f_12345",
        ] {
            assert!(!valid(s));
        }
    }
    #[test]
    fn batch_identity_lock_conflict() {
        let base = env_temp();
        fs::create_dir(&base).unwrap();
        let dir = base.join(DIRS[1]);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f_112233");
        fs::write(&path, b"sample").unwrap();
        {
            let t = Target::check(&path, &base, &base).unwrap();
            let mut e = Entry {
                path: path.clone(),
                tag: t.open(&t.name, false).unwrap().1,
                index: 1,
            };
            fs::write(&path, b"changed data").unwrap();
            assert!(execute(&base, &e, false, &base, false).is_err());
            e.tag = t.open(&t.name, false).unwrap().1;
            let locked = File::open(&path).unwrap();
            assert!(execute(&base, &e, false, &base, false).is_err());
            drop(locked);
            execute(&base, &e, false, &base, false).unwrap();
            fs::write(&path, b"replacement").unwrap();
            assert!(execute(&base, &e, true, &base, false).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"replacement");
            fs::remove_file(&path).unwrap();
            execute(&base, &e, true, &base, false).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"changed data");
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn purge_is_exclusive_and_single_use() {
        let base = env_temp();
        fs::create_dir(&base).unwrap();
        let dir = base.join(DIRS[0]);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f_123456");
        fs::write(&path, b"fixture").unwrap();
        {
            let t = Target::check(&path, &base, &base).unwrap();
            let (f, tag, _) = t.open(&t.name, false).unwrap();
            move_checked(&base, 0, &t, &f, &tag).unwrap();
            drop(f);
            let v = store(&base, 0, &t.name, false).unwrap().unwrap();
            let isolated = v.dir.join(&tag);
            fs::write(&path, b"new cache").unwrap();
            let mut plan = None;
            let attempt =
                |plan: &mut Option<Ticket>, commit| purge(&base, &path, &base, plan, commit);
            assert!(attempt(&mut plan, true).is_err());
            attempt(&mut plan, false).unwrap();
            plan.as_mut().unwrap().at -= Duration::from_secs(61);
            assert!(attempt(&mut plan, true).is_err());
            attempt(&mut plan, false).unwrap();
            let busy = File::open(&isolated).unwrap();
            assert!(attempt(&mut plan, true).is_err());
            drop(busy);
            assert!(attempt(&mut plan, true).is_err());
            attempt(&mut plan, false).unwrap();
            let link = base.join("other");
            fs::hard_link(&isolated, &link).unwrap();
            assert!(attempt(&mut plan, true).is_err());
            fs::remove_file(link).unwrap();
            attempt(&mut plan, false).unwrap();
            attempt(&mut plan, true).unwrap();
            assert!(!isolated.exists());
            assert_eq!(fs::read(&path).unwrap(), b"new cache");
            assert!(purge(&base, &base.join("f_123456"), &base, &mut plan, false).is_err());
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn purge_rejects_modified_item() {
        let base = env_temp();
        fs::create_dir(&base).unwrap();
        let dir = base.join(DIRS[0]);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f_123456");
        fs::write(&path, b"fixture").unwrap();
        {
            let t = Target::check(&path, &base, &base).unwrap();
            let (f, tag, _) = t.open(&t.name, false).unwrap();
            move_checked(&base, 0, &t, &f, &tag).unwrap();
            drop(f);
            let isolated = store(&base, 0, &t.name, false)
                .unwrap()
                .unwrap()
                .dir
                .join(tag);
            let mut plan = None;
            purge(&base, &path, &base, &mut plan, false).unwrap();
            fs::write(&isolated, b"modified since preview").unwrap();
            assert!(purge(&base, &path, &base, &mut plan, true).is_err());
            assert_eq!(fs::read(&isolated).unwrap(), b"modified since preview");
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn central_round_trip() {
        let base = env_temp();
        fs::create_dir(&base).unwrap();
        let parent = base.join(DIRS[0]);
        fs::create_dir_all(&parent).unwrap();
        let path = parent.join("f_aaaaaa");
        fs::write(&path, b"fixture").unwrap();
        {
            let t = Target::check(&path, &base, &base).unwrap();
            let v = store(&base, 0, &t.name, true).unwrap().unwrap();
            let (f, tag, _) = t.open(&t.name, false).unwrap();
            rename(&f, &v.dir, &tag).unwrap();
            drop(f);
            assert!(inventory(&base).unwrap().contains("f_aaaaaa"));
            fs::write(&path, b"new").unwrap();
            assert!(v.restore_from(&t.dir).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"new");
            fs::remove_file(&path).unwrap();
            v.restore_from(&t.dir).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"fixture");
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn sandbox_round_trip() {
        let base = env_temp();
        fs::create_dir(&base).unwrap();
        let parent = base.join(DIRS[0]);
        fs::create_dir_all(&parent).unwrap();
        let original = parent.join("f_123456");
        fs::write(&original, b"example").unwrap();
        {
            let t = Target::check(&original, &base, &base).unwrap();
            assert!(t.open(&t.name, true).is_err());
            let (file, tag, _) = t.open(&t.name, false).unwrap();
            rename(&file, &t.dir, &tag).unwrap();
            drop(file);
            assert!(!original.exists());
            fs::write(&original, b"new").unwrap();
            assert!(t.restore_from(&t.dir).is_err());
            assert_eq!(fs::read(&original).unwrap(), b"new");
            fs::remove_file(&original).unwrap();
            t.restore_from(&t.dir).unwrap();
            assert_eq!(fs::read(&original).unwrap(), b"example");
            let link = parent.join("link");
            fs::hard_link(&original, &link).unwrap();
            assert!(t.open(&t.name, false).is_err());
            fs::write(parent.join("Cargo.toml"), b"").unwrap();
            assert!(Target::check(&original, &base, &base).is_err());
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn interrupted_child_recovery() {
        const FLAG: &str = "OPTIMIZE_TEST_VAULT_NONCE";
        let nonce = std::env::var(FLAG).ok();
        let leaf = nonce
            .clone()
            .unwrap_or_else(|| env_temp().file_name().unwrap().to_str().unwrap().to_owned());
        assert!(
            leaf.starts_with("opt-vault-")
                && leaf[10..].bytes().all(|b| b.is_ascii_digit() || b == b'-')
        );
        let base = env_temp().with_file_name(&leaf);
        let path = base.join(DIRS[0]).join("f_aabbcc");
        if nonce.is_some() {
            // Only work inside a directory this test process created exclusively.
            fs::create_dir(&base).unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, b"before exit").unwrap();
            let t = Target::check(&path, &base, &base).unwrap();
            let vault = store(&base, 0, &t.name, true).unwrap().unwrap();
            let (file, tag, _) = t.open(&t.name, false).unwrap();
            rename(&file, &vault.dir, &tag).unwrap();
            std::process::exit(73);
        }
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "vault::tests::interrupted_child_recovery"])
            .env(FLAG, leaf)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(73), "{result:?}");
        assert!(!path.exists());
        assert!(inventory(&base).unwrap().contains("f_aabbcc"));
        {
            let t = Target::check(&path, &base, &base).unwrap();
            let vault = store(&base, 0, &t.name, false).unwrap().unwrap();
            fs::write(&path, b"replacement").unwrap();
            assert!(vault.restore_from(&t.dir).is_err());
            assert_eq!(fs::read(&path).unwrap(), b"replacement");
            fs::remove_file(&path).unwrap();
            vault.restore_from(&t.dir).unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"before exit");
            assert!(vault.restore_from(&t.dir).is_err());
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn interrupted_batch_two_profiles() {
        const FLAG: &str = "OPTIMIZE_TEST_BATCH_CHILD";
        let nonce = std::env::var(FLAG).ok();
        let leaf = nonce
            .clone()
            .unwrap_or_else(|| env_temp().file_name().unwrap().to_str().unwrap().to_owned());
        assert!(
            leaf.starts_with("opt-vault-")
                && leaf[10..].bytes().all(|c| c.is_ascii_digit() || c == b'-')
        );
        let base = env_temp().with_file_name(leaf.clone());
        let items = [(3, "f_112233"), (4, "f_112233"), (3, "f_abcdef")];
        if nonce.is_some() {
            fs::create_dir(&base).unwrap();
            let mut batch = Vec::new();
            for (index, name) in items {
                let dir = base.join(DIRS[index]);
                fs::create_dir_all(&dir).unwrap();
                let path = dir.join(name);
                fs::write(&path, [index as u8]).unwrap();
                use std::os::windows::fs::FileTimesExt;
                let old = std::time::SystemTime::now() - std::time::Duration::from_secs(9 * 86400);
                File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_times(fs::FileTimes::new().set_created(old).set_modified(old))
                    .unwrap();
                let t = Target::check(&path, &base, &base).unwrap();
                let tag = t.open(&t.name, false).unwrap().1;
                batch.push(Entry { index, path, tag });
            }
            assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), base.as_os_str());
            let excluded = base.join("Optimize4/exclusions.txt");
            fs::create_dir(base.join("Optimize4")).unwrap();
            fs::write(&excluded, batch[2].path.to_str().unwrap()).unwrap();
            let preview = crate::cleaner::candidates();
            assert_eq!(preview.len(), 2, "{preview:?}");
            for e in batch.iter().take(2) {
                assert!(preview.contains(&e.path));
                assert_eq!(fs::read(&e.path).unwrap(), [e.index as u8]);
            }
            assert!(execute(&base, &batch[2], false, &base, true).is_err());
            fs::remove_file(excluded).unwrap();
            assert_eq!(crate::cleaner::candidates().len(), 3);
            for e in batch.iter().take(2) {
                execute(&base, e, false, &base, true).unwrap();
            }
            std::process::exit(74);
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "vault::tests::interrupted_batch_two_profiles"])
            .env(FLAG, leaf)
            .env("LOCALAPPDATA", &base)
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(74), "{child:?}");
        assert_eq!(inventory(&base).unwrap().matches("f_112233").count(), 2);
        for (index, name) in items {
            let path = base.join(DIRS[index]).join(name);
            if name == "f_112233" {
                assert!(!path.exists());
                assert!(purge(&base, &path, &base, &mut None, false).is_err());
                let t = Target::check(&path, &base, &base).unwrap();
                let v = store(&base, index, name, false).unwrap().unwrap();
                v.restore_from(&t.dir).unwrap();
            }
            assert_eq!(fs::read(&path).unwrap(), [index as u8]);
        }
        let dir = base.join(DIRS[3]);
        for leaf in ["Cookies", "Login Data", "Sessions", "..\\f_112233"] {
            assert!(Target::check(&dir.join(leaf), &base, &base).is_err());
        }
        fs::write(dir.join("package.json"), b"{}").unwrap();
        assert!(Target::check(&dir.join("f_112233"), &base, &base).is_err());
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn interrupted_restore_batch() {
        const FLAG: &str = "OPTIMIZE_TEST_RESTORE_CHILD";
        let child_id = std::env::var(FLAG).ok();
        let id = child_id
            .as_deref()
            .map(|v| v.parse::<u128>().unwrap())
            .unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            });
        let base = env_temp().with_file_name(format!("opt-vault-restore-{id}"));
        let dir = base.join(DIRS[0]);
        let names = ["f_aaaaaa", "f_bbbbbb", "f_cccccc"];
        if child_id.is_some() {
            fs::create_dir(&base).unwrap();
            fs::create_dir_all(&dir).unwrap();
            let mut entries = Vec::new();
            for name in names {
                let path = dir.join(name);
                fs::write(&path, name.as_bytes()).unwrap();
                let target = Target::check(&path, &base, &base).unwrap();
                let tag = target.open(name, false).unwrap().1;
                entries.push(Entry {
                    path,
                    tag,
                    index: 0,
                });
            }
            for entry in &entries {
                execute(&base, entry, false, &base, false).unwrap();
            }
            execute(&base, &entries[0], true, &base, false).unwrap();
            std::process::exit(75);
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "vault::tests::interrupted_restore_batch"])
            .env(FLAG, id.to_string())
            .output()
            .unwrap();
        assert_eq!(child.status.code(), Some(75), "{child:?}");
        let pending = inventory(&base).unwrap();
        assert!(!pending.contains(names[0]));
        assert_eq!(fs::read(dir.join(names[0])).unwrap(), names[0].as_bytes());
        for name in &names[1..] {
            assert!(pending.contains(*name));
            assert!(!dir.join(name).exists());
        }
        let conflict = dir.join(names[1]);
        File::create_new(&conflict).unwrap();
        fs::write(&conflict, b"replacement").unwrap();
        {
            let blocked = store(&base, 0, names[1], false).unwrap().unwrap();
            assert!(blocked.restore_from(&dir).is_err());
            assert_eq!(fs::read(&conflict).unwrap(), b"replacement");
            let other = store(&base, 0, names[2], false).unwrap().unwrap();
            other.restore_from(&dir).unwrap();
            assert!(inventory(&base).unwrap().contains(names[1]));
            fs::remove_file(&conflict).unwrap();
            blocked.restore_from(&dir).unwrap();
            assert!(blocked.restore_from(&dir).is_err());
        }
        let pending = inventory(&base).unwrap();
        for name in names {
            assert!(!pending.contains(name));
            assert_eq!(fs::read(dir.join(name)).unwrap(), name.as_bytes());
        }
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn restore_batch_rejects_changed_middle_item_only() {
        let base = env_temp();
        fs::create_dir(&base).unwrap();
        let dir = base.join(DIRS[1]);
        fs::create_dir_all(&dir).unwrap();
        let entries = ["f_a11111", "f_b22222", "f_c33333"].map(|name| {
            let path = dir.join(name);
            fs::write(&path, name.as_bytes()).unwrap();
            let target = Target::check(&path, &base, &base).unwrap();
            let tag = target.open(name, false).unwrap().1;
            Entry {
                path,
                tag,
                index: 1,
            }
        });
        for entry in &entries {
            execute(&base, entry, false, &base, false).unwrap();
        }
        let isolated = store(&base, 1, "f_b22222", false)
            .unwrap()
            .unwrap()
            .dir
            .join(&entries[1].tag);
        fs::write(&isolated, b"changed length after quarantine").unwrap();
        let restored = entries
            .each_ref()
            .map(|entry| execute(&base, entry, true, &base, false).is_ok());
        assert_eq!(restored, [true, false, true]);
        assert_eq!(fs::read(&entries[0].path).unwrap(), b"f_a11111");
        assert_eq!(fs::read(&entries[2].path).unwrap(), b"f_c33333");
        assert!(!entries[1].path.exists());
        assert_eq!(
            fs::read(isolated).unwrap(),
            b"changed length after quarantine"
        );
        fs::remove_dir_all(base).unwrap();
    }

    fn env_temp() -> PathBuf {
        let path = std::env::temp_dir().canonicalize().unwrap();
        PathBuf::from(path.to_str().unwrap().trim_start_matches(r"\\?\")).join(format!(
            "opt-vault-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
}

fn move_checked(base: &Path, index: usize, t: &Target, f: &File, tag: &str) -> Result<()> {
    let v = store(base, index, &t.name, true)?.ok_or("Quarentena indisponível")?;
    for entry in fs::read_dir(&v.dir).map_err(error)? {
        if entry
            .map_err(error)?
            .file_name()
            .to_str()
            .and_then(isolated_name)
            == Some(t.name.as_str())
        {
            return Err("Já existe uma versão isolada deste arquivo".into());
        }
    }
    rename(f, &v.dir, tag)
}
#[derive(Clone)]
struct Entry {
    path: PathBuf,
    tag: String,
    index: usize,
}
static PLAN: Mutex<Option<(Instant, Vec<Entry>)>> = Mutex::new(None);
static LAST: Mutex<Vec<Entry>> = Mutex::new(Vec::new());
fn inspect(base: &Path, path: &Path) -> Result<(Entry, u64)> {
    let t = Target::check(path, base, Path::new(""))?;
    let index = DIRS
        .iter()
        .position(|r| base.join(r) == t.dir)
        .ok_or("Perfil inválido")?;
    if crate::cleaner::protected_path(path) {
        return Err("Protegido".into());
    }
    let (_, tag, len) = t.open(&t.name, true)?;
    Ok((
        Entry {
            path: path.to_owned(),
            tag,
            index,
        },
        len,
    ))
}
pub fn plan() -> String {
    *PLAN.lock().unwrap() = None;
    let Ok(base) = local() else {
        return "Perfil local indisponível.".into();
    };
    let mut entries = vec![];
    let mut lines = String::new();
    let mut total = 0u64;
    let images = crate::process::checked_names();
    let mut blocked = std::collections::BTreeSet::new();
    for path in crate::cleaner::candidates().into_iter().take(12) {
        if let Ok((entry, len)) = inspect(&base, &path) {
            if let Err(reason) = browser_gate(entry.index, images.as_ref()) {
                blocked.insert(reason);
                continue;
            }
            lines.push_str(&format!(
                "[{}]    {len} bytes\r\n{}\r\n\r\n",
                entries.len() + 1,
                path.display()
            ));
            entries.push(entry);
            total = total.saturating_add(len);
        }
    }
    for reason in blocked {
        lines.push_str(&reason);
        lines.push_str("\r\n");
    }
    if entries.is_empty() && !lines.is_empty() {
        return format!("Sem itens disponíveis neste lote.\n{lines}");
    }
    if entries.is_empty() {
        return "Nenhum arquivo elegível para isolamento. Arquivos recentes, em uso ou protegidos ficam de fora.".into();
    }
    let text=format!("PRÉVIA    •    {} arquivos    •    {total} bytes\n\nFeche o navegador. A quarentena preserva os dados e não libera espaço. Confirme em até 120 segundos.\n\n{lines}",entries.len());
    *PLAN.lock().unwrap() = Some((Instant::now(), entries));
    text
}
fn execute(base: &Path, e: &Entry, undo: bool, lock_from: &Path, age: bool) -> Result<()> {
    let t = Target::check(&e.path, base, lock_from)?;
    if base.join(DIRS[e.index]) != t.dir {
        return Err("Perfil alterado".into());
    }
    if undo {
        let v = store(base, e.index, &t.name, false)?.ok_or("Ausente")?;
        let (file, tag, _) = v.open(&e.tag, false)?;
        if tag != e.tag {
            return Err("Identidade alterada".into());
        }
        return rename(&file, &t.dir, &t.name);
    }
    if age && crate::cleaner::protected_path(&e.path) {
        return Err("Protegido".into());
    }
    let (file, tag, _) = t.open(&t.name, age)?;
    if tag != e.tag {
        return Err("Arquivo mudou após a prévia".into());
    }
    move_checked(base, e.index, &t, &file, &tag)
}
pub fn count(undo: bool) -> usize {
    if undo {
        return LAST.lock().unwrap().len();
    }
    PLAN.lock()
        .unwrap()
        .as_ref()
        .filter(|(at, _)| at.elapsed().as_secs() < 120)
        .map_or(0, |(_, v)| v.len())
}
fn select<T>(entries: Vec<T>, mask: u16) -> Option<Vec<T>> {
    if mask == 0 || entries.is_empty() || entries.len() > 12 || (mask >> entries.len()) != 0 {
        return None;
    }
    Some(
        entries
            .into_iter()
            .enumerate()
            .filter_map(|(i, e)| ((mask & (1 << i)) != 0).then_some(e))
            .collect(),
    )
}
#[test]
fn selected_entries_only() {
    assert_eq!(select(vec![1, 2, 3], 5), Some(vec![1, 3]));
    assert_eq!(select(vec![1, 2, 3], 8), None);
    assert_eq!(select(vec![1], 0), None);
    assert_eq!(select((1..=12).collect(), 2048), Some(vec![12]));
}
pub fn confirmation(undo: bool, mask: u16) -> Option<String> {
    let items = if undo {
        LAST.lock().ok()?.clone()
    } else {
        let lock = PLAN.lock().ok()?;
        let (at, list) = lock.as_ref()?;
        if at.elapsed().as_secs() >= 120 {
            return None;
        }
        select(list.clone(), mask)?
    };
    if items.is_empty() {
        return None;
    }
    Some(
        items
            .iter()
            .map(|e| {
                format!(
                    "{}    •    {}",
                    VAULT_NAMES[e.index],
                    e.path.file_name().unwrap_or_default().to_string_lossy()
                )
            })
            .collect::<Vec<_>>()
            .join("\n"),
    )
}
pub fn apply(undo: bool, mask: u16) -> String {
    let Ok(base) = local() else {
        return "Perfil indisponível".into();
    };
    let mut last = LAST.lock().unwrap();
    let entries = if undo {
        std::mem::take(&mut *last)
    } else {
        let Some((_, entries)) = PLAN
            .lock()
            .unwrap()
            .take()
            .filter(|(at, _)| at.elapsed().as_secs() < 120)
        else {
            return "Refaça a prévia do lote.".into();
        };
        let Some(chosen) = select(entries, mask) else {
            return "Seleção inválida. Refaça a prévia.".into();
        };
        chosen
    };
    let mut out = String::new();
    let mut next = vec![];
    let mut done = 0;
    for e in entries {
        match require_idle(e.index).and_then(|_| execute(&base, &e, undo, Path::new(""), true)) {
            Ok(()) => {
                done += 1;
                out.push_str(&format!("OK    {}\n", e.path.display()));
                if !undo {
                    next.push(e)
                }
            }
            Err(reason) => {
                out.push_str(&format!(
                    "Ignorado    {}    •    {reason}\n",
                    e.path.display()
                ));
                if undo {
                    next.push(e)
                }
            }
        }
    }
    if undo || done > 0 {
        *last = next
    }
    format!(
        "{}    •    {done} concluídos\n\n{out}",
        if undo { "Restauração" } else { "Isolamento" }
    )
}

struct Ticket {
    path: PathBuf,
    leaf: String,
    at: Instant,
}
static DELETE_PLAN: Mutex<Option<Ticket>> = Mutex::new(None);
fn single_stream(file: &File) -> Result<()> {
    extern "system" {
        fn GetFileInformationByHandleEx(
            h: RawHandle,
            class: i32,
            data: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
    }
    let mut info = [0u64; 128];
    // FileStreamInfo: exactly one unnamed ::$DATA stream; refuse unsupported volumes.
    if unsafe {
        GetFileInformationByHandleEx(file.as_raw_handle(), 7, info.as_mut_ptr().cast(), 1024)
    } == 0
        || info[0] != (14u64 << 32)
        || info[3] != 0x440024003a003a
        || info[4] & 0xffffffffffff != 0x4100540041
    {
        return Err("Fluxos adicionais ou verificação indisponível".into());
    }
    Ok(())
}
fn purge(
    base: &Path,
    path: &Path,
    lock_from: &Path,
    plan: &mut Option<Ticket>,
    commit: bool,
) -> Result<String> {
    let prior = plan.take();
    let t = Target::check(path, base, lock_from)?;
    let index = DIRS
        .iter()
        .position(|r| base.join(r) == t.dir)
        .ok_or("Perfil inválido")?;
    if index >= 3 {
        return Err("Opera GX permite apenas isolamento e restauração".into());
    }
    let v = store(base, index, &t.name, false)?.ok_or("Quarentena vazia")?;
    let leaf = v.isolated_leaf()?;
    let (file, tag, len) = v.open(&leaf, false)?;
    if tag != leaf {
        return Err("Identidade alterada".into());
    }
    single_stream(&file)?;
    if !commit {
        *plan = Some(Ticket {
            path: path.to_owned(),
            leaf: leaf.clone(),
            at: Instant::now(),
        });
        return Ok(format!("EXCLUSÃO PERMANENTE    •    {len} bytes lógicos\n\nOriginal    {}\n\nItem isolado    {}\n\nApenas o item isolado será apagado. Não haverá restauração. A prévia expira em 60 segundos.",path.display(),v.dir.join(leaf).display()));
    }
    if !prior.is_some_and(|x| {
        x.path == path && x.leaf == leaf && x.at.elapsed() < Duration::from_secs(60)
    }) {
        return Err("Refaça a prévia de exclusão".into());
    }
    // FileDispositionInfo applies only to the exclusive, verified vault handle.
    let yes = 1u8;
    if unsafe { SetFileInformationByHandle(file.as_raw_handle(), 4, (&yes as *const u8).cast(), 1) }
        == 0
    {
        return Err(error(io::Error::last_os_error()));
    }
    drop(file);
    Ok(format!(
        "Item removido da quarentena    •    {len} bytes lógicos\n{}",
        path.display()
    ))
}
pub fn deletion(path: &Path, commit: bool) -> String {
    let mut plan = DELETE_PLAN.lock().unwrap();
    if crate::cleaner::protected_path(path) {
        *plan = None;
        return "Recusado: caminho protegido ou lista de exclusões inválida.".into();
    }
    local()
        .and_then(|base| {
            if commit {
                let index = DIRS
                    .iter()
                    .position(|dir| Some(base.join(dir).as_path()) == path.parent());
                if let Err(reason) = index
                    .ok_or_else(|| String::from("Perfil inválido"))
                    .and_then(require_idle)
                {
                    *plan = None;
                    return Err(reason);
                }
            }
            purge(&base, path, Path::new(""), &mut plan, commit)
        })
        .unwrap_or_else(|e| format!("Recusado: {e}"))
}
pub fn ready(path: &Path) -> bool {
    DELETE_PLAN
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|t| t.path == path && t.at.elapsed() < Duration::from_secs(60))
}
#[path = "login.rs"]
pub mod login;
