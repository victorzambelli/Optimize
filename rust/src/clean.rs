//! Direct cleaning with a mandatory measured preview, equivalent in scope to
//! Source/Cleaner.cs. Removal is permanent. Every file is checked again through
//! an exclusive handle, and that same handle is the one marked for deletion.
use super::*;
use std::{
    collections::BTreeSet,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, RawHandle},
    },
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Storage::FileSystem::*,
    UI::Shell::{SHEmptyRecycleBinW, SHQueryRecycleBinW, SHQUERYRBINFO},
};

type Names = BTreeMap<u32, String>;
const EXPIRES: Duration = Duration::from_secs(600);
const ITEM_LIMIT: usize = 200_000;

const CHROME: &[&str] = &["chrome.exe"];
const EDGE: &[&str] = &["msedge.exe"];
const BRAVE: &[&str] = &["brave.exe"];
const OPERA_EXE: &[&str] = &["opera.exe", "opera_gx.exe"];
const DISCORD: &[&str] = &["discord.exe", "discordptb.exe", "discordcanary.exe"];
const STEAM: &[&str] = &["steam.exe", "steamwebhelper.exe"];
const EPIC: &[&str] = &["epicgameslauncher.exe", "epicwebhelper.exe"];
const CODE: &[&str] = &["code.exe", "code - insiders.exe"];
const ROBLOX: &[&str] = &["robloxplayerbeta.exe", "robloxstudiobeta.exe"];
const INSTALLERS: &[&str] = &[
    "msiexec.exe",
    "trustedinstaller.exe",
    "tiworker.exe",
    "setuphost.exe",
    "setup.exe",
    "windowsupdatebox.exe",
];

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Files,
    RecycleBin,
    /// Runs in the elevated helper, after one Windows permission request.
    System,
}

struct Group {
    key: &'static str,
    label: &'static str,
    note: &'static str,
    kind: Kind,
    /// One known application, which may be closed and reopened when the user asks for it.
    single: bool,
    processes: &'static [&'static str],
    roots: Vec<(PathBuf, Policy)>,
}

impl Group {
    fn new(label: &'static str, single: bool, processes: &'static [&'static str]) -> Self {
        Self {
            key: "",
            label,
            note: "",
            kind: Kind::Files,
            single,
            processes,
            roots: Vec::new(),
        }
    }
    fn note(mut self, note: &'static str) -> Self {
        self.note = note;
        self
    }
    fn root(mut self, path: PathBuf, policy: Policy) -> Self {
        if !self.roots.iter().any(|(p, _)| *p == path) {
            self.roots.push((path, policy));
        }
        self
    }
    fn chromium(mut self, base: PathBuf) -> Self {
        for cache in [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
        ] {
            self = self.root(base.join(cache), Policy::Browser);
        }
        self
    }
    fn profiles(mut self, base: PathBuf) -> Self {
        for dir in children(&base, |n| {
            n == "Default"
                || n == "Guest Profile"
                || n.strip_prefix("Profile ")
                    .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        }) {
            self = self.chromium(dir);
        }
        self
    }
    fn busy(&self, names: Option<&Names>) -> Option<String> {
        if self.processes.is_empty() {
            return None;
        }
        let Some(names) = names.filter(|n| !n.is_empty()) else {
            return Some("processos não verificados".into());
        };
        names
            .values()
            .find(|n| self.processes.iter().any(|p| n.eq_ignore_ascii_case(p)))
            .map(|n| format!("{n} aberto"))
    }
}

fn children(base: &Path, accept: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    if !matches!(safe_root(base), Ok(true)) {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| accept(&e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect()
}

/// The only source of cleanable locations. Nothing typed by the user reaches it.
fn catalog(local: &Path, roaming: &Path, windows: Option<&Path>) -> Vec<Group> {
    let gx = "Opera Software/Opera GX Stable";
    let stable = "Opera Software/Opera Stable";
    let epic = local.join("EpicGamesLauncher/Saved");
    let mut epic_group = Group::new("Epic Games", true, EPIC);
    for dir in children(&epic, epic_cache) {
        epic_group = epic_group.chromium(dir.join("Default")).chromium(dir);
    }
    let mut shaders = Group::new("Shaders de navegadores e apps", false, SHADER_APPS)
        .note("recompilados no próximo uso");
    for base in [
        local.join("Google/Chrome/User Data"),
        local.join("Steam/htmlcache"),
        roaming.join(gx),
        roaming.join("discord"),
    ] {
        for name in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"] {
            shaders = shaders.root(base.join(name), Policy::Shader);
        }
    }
    let mut games = Group::new("Shaders de jogos (NVIDIA, AMD, DirectX)", false, &[])
        .note("jogos podem engasgar até recompilar");
    for rel in [
        "NVIDIA/DXCache",
        "NVIDIA/GLCache",
        "D3DSCache",
        "AMD/DxCache",
        "AMD/GLCache",
    ] {
        games = games.root(local.join(rel), Policy::Shader);
    }
    let mut temp = Group::new("Temporários antigos", false, INSTALLERS)
        .note("somente nomes temporários no primeiro nível")
        .root(local.join("Temp"), Policy::Temp);
    if let Some(windows) = windows {
        temp = temp.root(windows.join("Temp"), Policy::Temp);
    }
    vec![
        Group::new("Chrome", true, CHROME).profiles(local.join("Google/Chrome/User Data")),
        Group::new("Edge", true, EDGE).profiles(local.join("Microsoft/Edge/User Data")),
        Group::new("Brave", true, BRAVE)
            .profiles(local.join("BraveSoftware/Brave-Browser/User Data")),
        Group::new("Opera GX", true, OPERA_EXE)
            .chromium(local.join(gx))
            .chromium(local.join(gx).join("Default"))
            .chromium(roaming.join(gx))
            .chromium(roaming.join(gx).join("Default")),
        Group::new("Opera", true, OPERA_EXE)
            .chromium(local.join(stable))
            .chromium(local.join(stable).join("Default"))
            .chromium(roaming.join(stable))
            .chromium(roaming.join(stable).join("Default")),
        Group::new("Discord", true, DISCORD)
            .chromium(roaming.join("discord"))
            .chromium(roaming.join("discordptb"))
            .chromium(roaming.join("discordcanary")),
        Group::new("Spotify", true, &["spotify.exe"])
            .chromium(local.join("Spotify"))
            .chromium(local.join("Spotify/Browser"))
            .chromium(local.join("Spotify/Default")),
        Group::new("Steam", true, STEAM)
            .chromium(local.join("Steam/htmlcache"))
            .profiles(local.join("Steam/htmlcache")),
        epic_group,
        Group::new("VS Code", true, CODE).chromium(roaming.join("Code")),
        Group::new("Cursor", true, &["cursor.exe"]).chromium(roaming.join("Cursor")),
        Group::new("GitHub Desktop", true, &["githubdesktop.exe"])
            .chromium(roaming.join("GitHub Desktop")),
        Group::new("Obsidian", true, &["obsidian.exe"]).chromium(roaming.join("obsidian")),
        Group::new(
            "Streamlabs",
            true,
            &[
                "streamlabs obs.exe",
                "streamlabs desktop.exe",
                "slobs-client.exe",
            ],
        )
        .chromium(roaming.join("slobs-client")),
        Group::new("Teams clássico", true, &["teams.exe", "ms-teams.exe"])
            .chromium(roaming.join("Microsoft/Teams")),
        Group::new(
            "Código compilado de editores",
            false,
            &["code.exe", "code - insiders.exe", "cursor.exe"],
        )
        .note("CachedData de VS Code e Cursor")
        .root(roaming.join("Code/CachedData"), Policy::Editor)
        .root(roaming.join("Cursor/CachedData"), Policy::Editor),
        shaders,
        games,
        Group::new("Logs antigos do Roblox", false, ROBLOX)
            .note("úteis para suporte")
            .root(local.join("Roblox/logs"), Policy::Log),
        Group::new("Logs antigos da Epic Games", false, EPIC)
            .note("úteis para suporte")
            .root(epic.join("Logs"), Policy::Log),
        Group::new("Despejos de falhas de apps", false, &[])
            .note("úteis para investigar travamentos")
            .root(local.join("CrashDumps"), Policy::Dump),
        temp,
    ]
}
/// Groups that need administrator rights, in the order in which they run.
/// Equivalent to the elevated steps of FullClean.cs.
fn system_catalog(windows: &Path, data: &Path) -> Vec<Group> {
    let group = |key, label, note, processes| Group {
        kind: Kind::System,
        key,
        ..Group::new(label, false, processes).note(note)
    };
    let wer = data.join("Microsoft/Windows/WER");
    vec![
        group(
            "wintemp",
            "Temporários do Windows",
            "Windows\\Temp",
            INSTALLERS,
        )
        .root(windows.join("Temp"), Policy::System),
        group(
            "update",
            "Cache do Windows Update",
            "baixado de novo se necessário",
            INSTALLERS,
        )
        .root(
            windows.join("SoftwareDistribution/Download"),
            Policy::System,
        ),
        group(
            "delivery",
            "Otimização de Entrega",
            "cópias de atualizações compartilhadas",
            &[],
        ),
        group(
            "reports",
            "Relatórios de erro do Windows",
            "úteis para suporte",
            &[],
        )
        .root(wer.join("ReportArchive"), Policy::System)
        .root(wer.join("ReportQueue"), Policy::System)
        .root(wer.join("Temp"), Policy::System),
        group(
            "dumps",
            "Despejos de tela azul",
            "úteis para investigar falhas",
            &[],
        )
        .root(windows.join("Minidump"), Policy::System)
        .root(windows.join("LiveKernelReports"), Policy::System),
        group(
            "prefetch",
            "Prefetch",
            "não recomendado, programas abrem mais devagar por dias",
            &[],
        )
        .root(windows.join("Prefetch"), Policy::System),
        group(
            "dism",
            "Componentes substituídos (DISM)",
            "5 a 15 minutos, sem reversão",
            INSTALLERS,
        ),
        group("dns", "Cache DNS", "nenhum arquivo removido", &[]),
        group(
            "defrag",
            "Otimizar unidade do sistema",
            "TRIM ou desfragmentação, por último",
            &[],
        ),
    ]
}
/// The elevated scan can see more files than the caller. Bind each disk
/// operation to the exact identities shown in the preview. This digest is
/// a consistency check, not authentication of the caller or file contents.
fn inventory_id(found: &Found) -> Option<String> {
    use std::{
        os::windows::ffi::OsStrExt,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::Security::Cryptography::*;
    if found.items.is_empty() || found.items.len() >= ITEM_LIMIT {
        return None;
    }
    struct Hash(BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE);
    impl Drop for Hash {
        fn drop(&mut self) {
            // SAFETY: the handles were initialized by BCrypt below.
            unsafe {
                if !self.1.is_null() {
                    BCryptDestroyHash(self.1);
                }
                if !self.0.is_null() {
                    BCryptCloseAlgorithmProvider(self.0, 0);
                }
            }
        }
    }
    let mut items: Vec<_> = found.items.iter().collect();
    items.sort_unstable_by(|a, b| a.path.as_os_str().cmp(b.path.as_os_str()));
    let mut hash = Hash(null_mut(), null_mut());
    let mut output = [0u8; 32];
    // SAFETY: Windows owns the hash object. All buffers outlive the calls.
    unsafe {
        if BCryptOpenAlgorithmProvider(&mut hash.0, BCRYPT_SHA256_ALGORITHM, null(), 0) < 0
            || BCryptCreateHash(hash.0, &mut hash.1, null_mut(), 0, null(), 0, 0) < 0
        {
            return None;
        }
        let mut row = Vec::new();
        for item in items {
            row.clear();
            row.extend(
                item.path
                    .as_os_str()
                    .encode_wide()
                    .chain([0])
                    .flat_map(u16::to_le_bytes),
            );
            let s = item.stamp;
            row.extend(s.volume.to_le_bytes());
            row.extend(s.id.to_le_bytes());
            row.extend(s.size.to_le_bytes());
            row.extend(s.created.to_le_bytes());
            row.extend(s.modified.to_le_bytes());
            row.extend(s.changed.to_le_bytes());
            row.extend(item.allocated.to_le_bytes());
            if BCryptHashData(hash.1, row.as_ptr(), row.len().try_into().ok()?, 0) < 0 {
                return None;
            }
        }
        if BCryptFinishHash(hash.1, output.as_mut_ptr(), 32, 0) < 0 {
            return None;
        }
    }
    Some(output.iter().map(|x| format!("{x:02x}")).collect())
}
fn system_request(f: &Found) -> Option<String> {
    if f.group.roots.is_empty() {
        return Some(f.group.key.to_owned());
    }
    Some(format!("{}={}", f.group.key, inventory_id(f)?))
}
pub fn valid_system_requests(keys: &str) -> bool {
    let mut seen = BTreeSet::new();
    let catalog = system_catalog(Path::new(""), Path::new(""));
    keys.split(',').all(|entry| {
        let (key, id) = entry.split_once('=').unwrap_or((entry, ""));
        let Some(group) = catalog.iter().find(|g| g.key == key) else {
            return false;
        };
        seen.insert(key)
            && if group.roots.is_empty() {
                entry == key
            } else {
                id.len() == 64 && id.bytes().all(|c| c.is_ascii_hexdigit())
            }
    })
}
fn approved_inventory(found: &Found, expected: &str) -> bool {
    inventory_id(found).is_some_and(|actual| actual == expected)
}

#[cfg(test)]
pub fn system_key(key: &str) -> bool {
    !key.is_empty()
        && system_catalog(Path::new(""), Path::new(""))
            .iter()
            .any(|g| g.key == key)
}
const SHADER_APPS: &[&str] = &[
    "chrome.exe",
    "opera.exe",
    "opera_gx.exe",
    "discord.exe",
    "steam.exe",
    "steamwebhelper.exe",
];

/// Identity and content markers captured without reading file contents.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Stamp {
    volume: u32,
    id: u64,
    size: u64,
    created: i64,
    modified: i64,
    changed: i64,
}
struct Item {
    path: PathBuf,
    policy: Policy,
    stamp: Stamp,
    allocated: u64,
}

fn stamp(file: &fs::File) -> Result<(Stamp, u64), &'static str> {
    const FAILED: &str = "identidade indisponível";
    let h = file.as_raw_handle();
    // SAFETY: live handle, correctly sized and aligned plain-data output records.
    unsafe {
        let mut id: BY_HANDLE_FILE_INFORMATION = std::mem::zeroed();
        let mut basic: FILE_BASIC_INFO = std::mem::zeroed();
        let mut standard: FILE_STANDARD_INFO = std::mem::zeroed();
        if GetFileInformationByHandle(h, &mut id) == 0
            || GetFileInformationByHandleEx(
                h,
                FileBasicInfo,
                (&mut basic as *mut FILE_BASIC_INFO).cast(),
                std::mem::size_of::<FILE_BASIC_INFO>() as u32,
            ) == 0
            || GetFileInformationByHandleEx(
                h,
                FileStandardInfo,
                (&mut standard as *mut FILE_STANDARD_INFO).cast(),
                std::mem::size_of::<FILE_STANDARD_INFO>() as u32,
            ) == 0
        {
            return Err(FAILED);
        }
        let index = (u64::from(id.nFileIndexHigh) << 32) | u64::from(id.nFileIndexLow);
        if index == 0 || standard.Directory != 0 || standard.DeletePending != 0 {
            return Err(FAILED);
        }
        // Deleting one name of a shared file frees nothing and may remove user data.
        if standard.NumberOfLinks != 1 {
            return Err("arquivo com vários vínculos");
        }
        Ok((
            Stamp {
                volume: id.dwVolumeSerialNumber,
                id: index,
                size: standard.EndOfFile as u64,
                created: basic.CreationTime,
                modified: basic.LastWriteTime,
                changed: basic.ChangeTime,
            },
            standard.AllocationSize as u64,
        ))
    }
}

fn accepted(policy: Policy, name: &str, m: &fs::Metadata) -> bool {
    let attrs = m.file_attributes();
    let name = name.to_ascii_lowercase();
    m.is_file()
        && !blocked(attrs)
        && attrs & (0x1 | 0x4000) == 0 // read-only, encrypted
        && !protected(&name)
        && policy.matches(&name)
        && old(m, policy.days())
        && (policy != Policy::Temp
            || m.accessed()
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|d| d.as_secs() >= policy.days() * 86400))
}

struct Found {
    group: Group,
    items: Vec<Item>,
    logical: u64,
    allocated: u64,
    skipped: usize,
    busy: Option<String>,
    recycled: Option<(i64, i64)>,
}

fn scan(group: Group, rules: &[String], names: Option<&Names>, stop: &dyn Fn() -> bool) -> Found {
    let mut found = Found {
        busy: group.busy(names),
        items: Vec::new(),
        logical: 0,
        allocated: 0,
        skipped: 0,
        recycled: None,
        group,
    };
    for (root, policy) in &found.group.roots {
        if excluded(rules, root) {
            continue;
        }
        match safe_root(root) {
            Ok(true) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            _ => {
                found.skipped += 1;
                continue;
            }
        }
        let shallow = matches!(policy, Policy::Temp | Policy::Dump);
        let mut pending = vec![root.clone()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                found.skipped += 1;
                continue;
            };
            for entry in entries {
                if stop() || found.items.len() >= ITEM_LIMIT {
                    return found;
                }
                let Ok(entry) = entry else {
                    found.skipped += 1;
                    continue;
                };
                let (Ok(name), Ok(m)) = (entry.file_name().into_string(), entry.metadata()) else {
                    found.skipped += 1;
                    continue;
                };
                let path = entry.path();
                if excluded(rules, &path) {
                    continue;
                }
                if m.is_dir() {
                    if !shallow
                        && !blocked(m.file_attributes())
                        && !protected(&name.to_ascii_lowercase())
                    {
                        pending.push(path);
                    }
                    continue;
                }
                if !accepted(*policy, &name, &m) {
                    continue;
                }
                let opened = fs::OpenOptions::new()
                    .access_mode(FILE_READ_ATTRIBUTES)
                    .share_mode(7)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(&path)
                    .ok()
                    .and_then(|f| stamp(&f).ok());
                let Some((stamp, allocated)) = opened else {
                    found.skipped += 1;
                    continue;
                };
                found.logical += stamp.size;
                found.allocated += allocated;
                found.items.push(Item {
                    path,
                    policy: *policy,
                    stamp,
                    allocated,
                });
            }
        }
    }
    found
}

/// Opens exclusively, repeats every rule on the handle, then marks that handle.
fn remove(item: &Item, rules: &[String]) -> Result<(), &'static str> {
    if excluded(rules, &item.path) {
        return Err("protegido por exclusão");
    }
    let file = fs::OpenOptions::new()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&item.path)
        .map_err(|e| match e.kind() {
            ErrorKind::NotFound => "já não existe",
            _ if e.raw_os_error() == Some(32) => "em uso",
            _ => "acesso negado",
        })?;
    if stamp(&file)?.0 != item.stamp {
        return Err("alterado após a prévia");
    }
    if !same_path(file.as_raw_handle(), &item.path) {
        return Err("caminho redirecionado");
    }
    let name = item.path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let meta = file.metadata().map_err(|_| "identidade indisponível")?;
    if !accepted(item.policy, name, &meta) {
        return Err("fora dos critérios");
    }
    let mark = FILE_DISPOSITION_INFO { DeleteFile: 1 };
    // SAFETY: the handle has DELETE access and the record matches the class.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&mark as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of::<FILE_DISPOSITION_INFO>() as u32,
        )
    } == 0
    {
        return Err("remoção recusada pelo Windows");
    }
    Ok(())
}

fn same_path(h: RawHandle, expected: &Path) -> bool {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = vec![0u16; 32768];
    // SAFETY: writable buffer with its exact length.
    let n = unsafe { GetFinalPathNameByHandleW(h, buf.as_mut_ptr(), buf.len() as u32, 0) } as usize;
    if n < 5 || n >= buf.len() {
        return false;
    }
    let actual = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    normalized(&actual) == format!(r"\\?\{}", normalized(expected))
}

#[derive(Default)]
struct Outcome {
    removed: usize,
    logical: u64,
    allocated: u64,
    ignored: BTreeMap<String, usize>,
}
impl Outcome {
    fn ignore(&mut self, reason: &str, n: usize) {
        if n > 0 {
            *self.ignored.entry(reason.to_owned()).or_default() += n;
        }
    }
    fn merge(&mut self, other: Self) {
        self.removed += other.removed;
        self.logical += other.logical;
        self.allocated += other.allocated;
        for (reason, n) in other.ignored {
            self.ignore(&reason, n);
        }
    }
}

fn clean(
    found: &Found,
    rules: &[String],
    names: &dyn Fn() -> Option<Names>,
    stop: &dyn Fn() -> bool,
) -> Outcome {
    let mut out = Outcome::default();
    let mut checked: Option<Instant> = None;
    for (i, item) in found.items.iter().enumerate() {
        let rest = found.items.len() - i;
        if stop() {
            out.ignore("cancelado", rest);
            break;
        }
        // An application may be started while a long group is being cleaned.
        if checked.is_none_or(|t| t.elapsed() >= Duration::from_millis(500)) {
            if let Some(reason) = found.group.busy(names().as_ref()) {
                out.ignore(&reason, rest);
                break;
            }
            checked = Some(Instant::now());
        }
        match remove(item, rules) {
            Ok(()) => {
                out.removed += 1;
                out.logical += item.stamp.size;
                out.allocated += item.allocated;
            }
            Err(reason) => out.ignore(reason, 1),
        }
    }
    out
}

struct Plan {
    at: Instant,
    drive: PathBuf,
    found: Vec<Found>,
    /// Applications named in the confirmation, with the images of their group.
    restarts: Vec<(crate::apps::Restart, &'static [&'static str])>,
}
static PLAN: Mutex<Option<Plan>> = Mutex::new(None);

fn stopped() -> bool {
    crate::storage::CANCEL.load(std::sync::atomic::Ordering::Relaxed)
}
fn plan() -> std::sync::MutexGuard<'static, Option<Plan>> {
    PLAN.lock().unwrap_or_else(|e| e.into_inner())
}
fn size(bytes: u64) -> String {
    crate::storage::size(bytes)
}

fn recycle_bin() -> Option<(i64, i64)> {
    // SAFETY: initialized size field. A null root queries every drive.
    unsafe {
        let mut info: SHQUERYRBINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHQUERYRBINFO>() as u32;
        (SHQueryRecycleBinW(std::ptr::null(), &mut info) == 0)
            .then_some((info.i64Size, info.i64NumItems))
    }
}

/// Local, Roaming, Windows, and whether they belong to the real profile.
fn places() -> Option<(PathBuf, PathBuf, Option<PathBuf>, bool)> {
    // Debug builds only: a disposable tree in TEMP for the interface rehearsal.
    #[cfg(debug_assertions)]
    if let Some(base) = env::var_os("OPTIMIZE_CLEAN_FIXTURE").map(PathBuf::from) {
        let name = base.file_name()?.to_str()?;
        if !name.starts_with("opt-clean-ui-") || base.parent()? != env::temp_dir().as_path() {
            return None;
        }
        return Some((
            base.join("Local"),
            base.join("Roaming"),
            Some(base.join("Windows")),
            false,
        ));
    }
    Some((
        custom_root()?,
        known(26, "APPDATA")?,
        env::var_os("SystemRoot").map(PathBuf::from),
        true,
    ))
}

pub fn analyze() -> String {
    *plan() = None;
    let Some((local, roaming, windows, real)) = places() else {
        return "AppData local indisponível ou redirecionado. Nenhuma limpeza foi preparada."
            .into();
    };
    let Ok(rules) = rules() else {
        return "Análise bloqueada. Confira %LOCALAPPDATA%/Optimize4/exclusions.txt.".into();
    };
    let names = crate::process::checked_names();
    let mut found = Vec::new();
    for group in catalog(&local, &roaming, windows.as_deref()) {
        found.push(scan(group, &rules, names.as_ref(), &stopped));
        if stopped() {
            return "Análise cancelada. Nada foi removido.".into();
        }
    }
    let skipped: usize = found.iter().map(|f| f.skipped).sum();
    found.retain(|f| !f.items.is_empty());
    if let Some((bytes, count)) = recycle_bin().filter(|v| real && v.1 > 0) {
        found.push(Found {
            group: Group {
                kind: Kind::RecycleBin,
                ..Group::new("Lixeira", false, &[]).note("todas as unidades")
            },
            items: Vec::new(),
            logical: bytes.max(0) as u64,
            allocated: bytes.max(0) as u64,
            skipped: 0,
            busy: None,
            recycled: Some((bytes, count)),
        });
    }
    if let Some(windows) = windows.filter(|_| real) {
        let data = known(35, "ProgramData").unwrap_or_default();
        for group in system_catalog(&windows, &data) {
            // Without permission this is only an indication. The helper measures again.
            found.push(scan(group, &rules, names.as_ref(), &stopped));
        }
    }
    let review = review(&idle_folders(&local.join("Temp"), &rules, &stopped));
    if stopped() {
        return "Análise cancelada. Nada foi removido.".into();
    }
    let text = summary(&found, skipped, &review);
    crate::facts::stage([
        (
            "Espaço medido",
            size(found.iter().map(|f| f.allocated).sum()),
        ),
        ("Grupos listados", found.len().to_string()),
        ("Ignorados", skipped.to_string()),
    ]);
    if !found.is_empty() {
        *plan() = Some(Plan {
            at: Instant::now(),
            drive: local,
            found,
            restarts: Vec::new(),
        });
    }
    text
}

const IDLE_DAYS: u64 = 7;
const IDLE_BYTES: u64 = 100 << 20;
/// First-level temporary folders that are large and have had no new file for a week.
/// For review only: these paths never enter the plan. Returns bytes, days and path.
fn idle_folders(
    temp: &Path,
    rules: &[String],
    stop: &dyn Fn() -> bool,
) -> Vec<(u64, u64, PathBuf)> {
    let mut out = Vec::new();
    if excluded(rules, temp) || !matches!(safe_root(temp), Ok(true)) {
        return out;
    }
    for dir in fs::read_dir(temp).into_iter().flatten().flatten() {
        if let Some((bytes, days)) = idle(&dir, rules, stop) {
            if bytes >= IDLE_BYTES {
                out.push((bytes, days, dir.path()));
            }
        }
    }
    out.sort_by_key(|f| std::cmp::Reverse(f.0));
    out.truncate(5);
    out
}
/// Total size and days since the newest file. None when recent, unreadable or excluded.
fn idle(dir: &fs::DirEntry, rules: &[String], stop: &dyn Fn() -> bool) -> Option<(u64, u64)> {
    const REPARSE: u32 = 0x400;
    let folder = |m: &fs::Metadata| m.is_dir() && m.file_attributes() & REPARSE == 0;
    dir.metadata().ok().filter(folder)?;
    let mut pending = vec![dir.path()];
    let (mut bytes, mut newest, mut seen) = (0u64, u64::MAX, 0usize);
    while let Some(path) = pending.pop() {
        if excluded(rules, &path) {
            return None;
        }
        for entry in fs::read_dir(path).ok()? {
            seen += 1;
            if stop() || seen > ITEM_LIMIT {
                return None;
            }
            let entry = entry.ok()?;
            let m = entry.metadata().ok()?;
            if folder(&m) {
                pending.push(entry.path());
            } else if m.is_file() {
                for time in [m.modified(), m.created()] {
                    let age = time.ok()?.elapsed().ok()?.as_secs() / 86400;
                    if age < IDLE_DAYS {
                        return None;
                    }
                    newest = newest.min(age);
                }
                bytes += m.len();
            }
        }
    }
    Some((bytes, newest))
}
fn review(folders: &[(u64, u64, PathBuf)]) -> String {
    if folders.is_empty() {
        return String::new();
    }
    let mut out = String::from("\nPASTAS GRANDES E PARADAS EM TEMPORÁRIOS   •   só para revisão\nO Optimize não apaga estas pastas. Confira o conteúdo em Explorar pasta antes de decidir.\n");
    for (bytes, days, path) in folders {
        out.push_str(&format!(
            "{}   {}   sem arquivos novos há {days} dias\n",
            size(*bytes),
            path.display()
        ));
    }
    out
}

fn summary(found: &[Found], skipped: usize, review: &str) -> String {
    if found.is_empty() {
        return format!("Nada para limpar com os critérios atuais. {skipped} entradas inacessíveis ou protegidas.\n{review}");
    }
    let mut out = String::from("PRÉVIA • nada foi removido\nMarque os grupos, desmarque Bloquear alterações e escolha Limpar selecionados.\nA remoção é definitiva e libera espaço. Para guardar uma cópia reversível, use a quarentena em Smart Cleaner.\n\n");
    for f in found {
        if f.group.kind == Kind::System {
            continue;
        }
        let days = f.group.roots.first().map(|(_, p)| p.days());
        out.push_str(&format!(
            "{}   •   {}   •   {}",
            f.group.label,
            size(f.allocated),
            items(count(f))
        ));
        if let Some(days) = days {
            out.push_str(&format!("   •   sem alterações há {days} dias ou mais"));
        }
        if !f.group.note.is_empty() {
            out.push_str(&format!("   •   {}", f.group.note));
        }
        if f.items.len() >= ITEM_LIMIT {
            out.push_str("   •   limite por análise atingido");
        }
        out.push('\n');
        let mut largest: Vec<_> = f.items.iter().collect();
        largest.sort_by_key(|i| std::cmp::Reverse(i.allocated));
        for item in largest.iter().take(2) {
            out.push_str(&format!(
                "      {}   {}\n",
                size(item.allocated),
                item.path.display().to_string().replace('/', "\\")
            ));
        }
    }
    let system: Vec<_> = found
        .iter()
        .filter(|f| f.group.kind == Kind::System)
        .collect();
    if !system.is_empty() {
        out.push_str("\nGRUPOS DO SISTEMA   •   pedem permissão de administrador uma vez\nMedidos de novo na execução. O tamanho aparece antes disso só onde o Windows permite a leitura.\n");
        for f in system {
            out.push_str(&format!(
                "{}   •   {}   •   {}\n",
                f.group.label,
                measured(f),
                f.group.note
            ));
        }
    }
    out.push_str(review);
    out.push_str(&format!(
        "\nEntradas inacessíveis ou protegidas: {skipped}\nExclusões: %LOCALAPPDATA%/Optimize4/exclusions.txt • um caminho por linha.\nPreservados: cookies, sessões, senhas, históricos, favoritos, tokens e arquivos recentes. A prévia vale por 10 minutos."
    ));
    out
}
fn measured(f: &Found) -> String {
    if f.group.kind == Kind::System && f.items.is_empty() {
        return if f.group.roots.is_empty() {
            "—".into()
        } else {
            "a medir".into()
        };
    }
    size(f.allocated)
}
fn items(n: usize) -> String {
    format!("{n} {}", if n == 1 { "item" } else { "itens" })
}
fn count(f: &Found) -> usize {
    f.recycled.map_or(f.items.len(), |(_, n)| n.max(0) as usize)
}

pub struct Row {
    pub columns: [String; 4],
    pub marked: bool,
}
/// Groups marked by the user since the program started, by label.
static MARKS: Mutex<Option<BTreeSet<String>>> = Mutex::new(None);
fn marks() -> std::sync::MutexGuard<'static, Option<BTreeSet<String>>> {
    MARKS.lock().unwrap_or_else(|e| e.into_inner())
}
/// Follows one box toggled by the user.
pub fn mark(row: usize, on: bool) {
    let guard = plan();
    let Some(f) = guard.as_ref().and_then(|p| p.found.get(row)) else {
        return;
    };
    let mut marks = marks();
    let set = marks.get_or_insert_with(|| crate::prefs::get().clean.unwrap_or_default());
    if on {
        set.insert(f.group.label.into());
    } else {
        set.remove(f.group.label);
    }
}
/// Only a choice of the user marks a group: in this session or in the last confirmed run.
fn premarked(f: &Found, choice: &BTreeSet<String>) -> bool {
    f.busy.is_none() && f.group.kind != Kind::RecycleBin && choice.contains(f.group.label)
}
pub fn valid_preview() -> bool {
    plan().as_ref().is_some_and(|p| p.at.elapsed() < EXPIRES)
}
/// One line per group of the current preview, in the order used by the masks.
pub fn rows() -> Vec<Row> {
    let guard = plan();
    let Some(p) = guard.as_ref().filter(|p| p.at.elapsed() < EXPIRES) else {
        return Vec::new();
    };
    let choice = marks()
        .clone()
        .or_else(|| crate::prefs::get().clean)
        .unwrap_or_default();
    p.found
        .iter()
        .map(|f| Row {
            columns: [
                f.group.label.into(),
                measured(f),
                if f.group.kind == Kind::System {
                    "administrador".into()
                } else {
                    items(count(f))
                },
                match (&f.busy, f.group.kind) {
                    (Some(reason), _) => format!("{reason}, será ignorado"),
                    (None, Kind::RecycleBin) => "não pode ser desfeito".into(),
                    (None, _) if f.group.note.is_empty() => "pronto".into(),
                    (None, _) => f.group.note.into(),
                },
            ],
            marked: premarked(f, &choice),
        })
        .collect()
}

/// Labels to mark in the next preview. Groups absent from this one keep their choice.
pub fn remember(mask: u64) {
    let guard = plan();
    let Some(p) = guard.as_ref() else { return };
    let marked: Vec<_> = chosen(p, mask).iter().map(|f| f.group.label).collect();
    let before = crate::prefs::get().clean;
    let next = p
        .found
        .iter()
        .fold(before.unwrap_or_default(), |mut set, f| {
            let label = f.group.label;
            if marked.contains(&label) && f.group.kind != Kind::RecycleBin {
                set.insert(label.to_owned());
            } else {
                set.remove(label);
            }
            set
        });
    let _ = crate::prefs::edit(|p| p.clean = Some(next));
}
fn chosen(p: &Plan, mask: u64) -> Vec<&Found> {
    p.found
        .iter()
        .enumerate()
        .filter(|(i, _)| *i < 64 && mask & (1 << i) != 0)
        .map(|(_, f)| f)
        .collect()
}
pub fn selected(mask: u64) -> String {
    let guard = plan();
    let Some(p) = guard.as_ref() else {
        return "Analise para montar a lista.".into();
    };
    let list = chosen(p, mask);
    if list.is_empty() {
        return "Nenhum grupo marcado.".into();
    }
    format!(
        "Marcado: {} em {}. Grupos: {}.",
        size(list.iter().map(|f| f.allocated).sum()),
        items(list.iter().map(|f| count(f)).sum()),
        list.len()
    )
}

/// Open applications of the chosen groups: which can be reopened, which are skipped.
fn open_apps(
    list: &[&Found],
    names: &Names,
    find: &dyn Fn(&Names, &[&str]) -> Option<crate::apps::Restart>,
) -> (
    Vec<(crate::apps::Restart, &'static [&'static str])>,
    Vec<&'static str>,
) {
    let mut restarts = Vec::new();
    let mut manual = Vec::new();
    for f in list.iter().filter(|f| f.group.busy(Some(names)).is_some()) {
        // Installers and shared groups are never closed on the user's behalf.
        let single = f.group.single;
        match find(names, f.group.processes).filter(|_| single) {
            Some(target) => {
                if !restarts.iter().any(|(t, _)| *t == target) {
                    restarts.push((target, f.group.processes));
                }
            }
            None => manual.push(f.group.label),
        }
    }
    (restarts, manual)
}

pub fn confirmation(mask: u64, reopen: bool) -> Option<String> {
    let names = crate::process::checked_names().unwrap_or_default();
    let mut guard = plan();
    let p = guard.as_mut().filter(|p| p.at.elapsed() < EXPIRES)?;
    p.restarts.clear();
    let list = chosen(p, mask);
    if list.is_empty() {
        return None;
    }
    let mut text = format!(
        "Apagar definitivamente até {}?\n\n",
        size(list.iter().map(|f| f.allocated).sum())
    );
    for f in &list {
        text.push_str(&format!(
            "•  {}   {}   {}\n",
            f.group.label,
            measured(f),
            if f.group.kind == Kind::System {
                f.group.note.into()
            } else {
                items(count(f))
            }
        ));
    }
    if list.iter().any(|f| f.group.kind == Kind::System) {
        text.push_str(
            "\nO Windows pedirá permissão de administrador uma vez para os grupos do sistema.\n",
        );
    }
    if list.iter().any(|f| f.group.kind == Kind::RecycleBin) {
        text.push_str("\nA Lixeira de todas as unidades será esvaziada.\n");
    }
    let (restarts, manual) = if reopen {
        open_apps(&list, &names, &crate::apps::restartable)
    } else {
        (Vec::new(), Vec::new())
    };
    if reopen {
        text.push_str("\nAs abas do navegador podem não voltar ao reabrir os aplicativos.\n");
    }
    if !restarts.is_empty() {
        let labels: Vec<_> = restarts.iter().map(|(t, _)| t.label()).collect();
        text.push_str(&format!(
            "\nSerão fechados normalmente e reabertos: {}. Salve seu trabalho antes.\n",
            labels.join(", ")
        ));
    }
    if !manual.is_empty() {
        text.push_str(&format!(
            "\nAbertos sem fechamento automático, serão ignorados: {}.\n",
            manual.join(", ")
        ));
    }
    drop(list);
    p.restarts = restarts;
    text.push_str("\nEsta ação não pode ser desfeita. Aplicativos abertos, arquivos em uso ou alterados após a prévia serão ignorados.");
    Some(text)
}

pub fn execute(mask: u64, owner: usize) -> String {
    let Some(p) = plan().take().filter(|p| p.at.elapsed() < EXPIRES) else {
        return "Recusado: a prévia expirou. Analise novamente.".into();
    };
    let Ok(rules) = rules() else {
        return "Recusado: lista de exclusões inválida.".into();
    };
    let list = chosen(&p, mask);
    if list.is_empty() {
        return "Recusado: nenhum grupo marcado.".into();
    }
    let before = crate::storage::free_space(&p.drive).map(|v| v.0);
    let mut total = Outcome::default();
    let mut lines = String::new();
    let mut closed = Vec::new();
    for (app, images) in &p.restarts {
        match crate::apps::close_for_cleaning(app, &stopped) {
            Ok(()) => closed.push((app, images)),
            Err(reason) => lines.push_str(&format!("{reason}\n")),
        }
    }
    if !closed.is_empty() {
        // Helper processes leave shortly after the main window.
        std::thread::sleep(Duration::from_secs(2));
    }
    let mut keys = Vec::new();
    for f in list.iter().filter(|f| f.group.kind == Kind::System) {
        if let Some(request) = system_request(f) {
            keys.push(request);
        } else {
            total.ignore("sem inventário verificável", 1);
            lines.push_str(&format!(
                "{}   •   sem inventário verificável. Nada removido.\n",
                f.group.label
            ));
        }
    }
    for f in list.into_iter().filter(|f| f.group.kind != Kind::System) {
        let out = if f.group.kind == Kind::RecycleBin {
            empty_bin(f)
        } else {
            clean(f, &rules, &crate::process::checked_names, &stopped)
        };
        lines.push_str(&describe(f.group.label, &out));
        total.merge(out);
    }
    for (app, images) in closed {
        lines.push_str(&format!("{}\n", crate::apps::reopen(app, images)));
    }
    if !keys.is_empty() && !stopped() {
        lines.push_str("\nGRUPOS DO SISTEMA\n");
        match crate::broker::request(owner, &format!("clean:{}", keys.join(","))) {
            Ok(answer) => {
                lines.push_str(&answer.text);
                let [removed, logical, allocated] = answer.totals;
                total.removed += removed as usize;
                total.logical += logical;
                total.allocated += allocated;
            }
            Err(reason) => {
                lines.push_str(&format!("{reason}\n"));
                total.ignore("grupos do sistema não concluídos", keys.len());
            }
        }
    }
    let after = crate::storage::free_space(&p.drive).map(|v| v.0);
    crate::facts::stage([
        ("Itens removidos", total.removed.to_string()),
        ("Espaço dos removidos", size(total.allocated)),
        (
            "Ignorados",
            total.ignored.values().sum::<usize>().to_string(),
        ),
    ]);
    report(&total, before.zip(after), &lines, stopped())
}

/// Elevated helper: cleans or runs the chosen system groups, one at a time.
pub fn system(keys: &str, out: &crate::broker::Report) {
    let (Some(windows), Some(data), Ok(rules)) = (
        Some(crate::windows_dir()).filter(|p| p.is_absolute()),
        known(35, "ProgramData"),
        rules(),
    ) else {
        out.text(
            "Pastas do sistema indisponíveis ou lista de exclusões inválida. Nada foi removido.",
        );
        return;
    };
    if !valid_system_requests(keys) {
        return;
    }
    let keys: BTreeMap<_, _> = keys
        .split(',')
        .map(|entry| entry.split_once('=').unwrap_or((entry, "")))
        .collect();
    let stop = || out.stopped();
    let names = crate::process::checked_names;
    for group in system_catalog(&windows, &data) {
        let Some(expected) = keys.get(group.key) else {
            continue;
        };
        if stop() {
            return;
        }
        let label = group.label;
        out.status(&format!(
            "{label}. Cancelar interrompe antes da próxima etapa."
        ));
        let busy = group.busy(names().as_ref());
        let line = match (busy, group.key) {
            (Some(reason), _) => format!("{label}   •   ignorado   •   {reason}"),
            (_, "delivery") => delivery(label, &windows),
            (_, "dism") => tool(
                label,
                &windows,
                "Dism.exe",
                &[
                    "/Online",
                    "/Cleanup-Image",
                    "/StartComponentCleanup",
                    "/NoRestart",
                ],
            ),
            (_, "dns") => tool(label, &windows, "ipconfig.exe", &["/flushdns"]),
            (_, "defrag") => tool(label, &windows, "defrag.exe", &[&drive(&windows), "/O"]),
            (_, key) => {
                let found = scan(group, &rules, names().as_ref(), &stop);
                if stop() {
                    return;
                }
                if !approved_inventory(&found, expected) {
                    out.text(&format!("{label}   •   prévia alterada ou indisponível. Nada removido. Analise novamente."));
                    continue;
                }
                // Both guards start the services again at the end of this step.
                let services: &[&str] = if key == "update" {
                    &["wuauserv", "bits"]
                } else {
                    &[]
                };
                let paused: Result<Vec<_>, _> =
                    services.iter().map(|s| crate::service::pause(s)).collect();
                match paused {
                    Err(reason) => format!("{label}   •   ignorado   •   {reason}"),
                    Ok(_guards) => {
                        let result = clean(&found, &rules, &names, &stop);
                        out.total([result.removed as u64, result.logical, result.allocated]);
                        let mut text = describe(label, &result);
                        if found.skipped > 0 {
                            text.push_str(&format!(
                                "      Sem acesso ou protegidos    {}\n",
                                found.skipped
                            ));
                        }
                        text
                    }
                }
            }
        };
        out.text(&line);
    }
}
fn drive(windows: &Path) -> String {
    windows.to_string_lossy().chars().take(2).collect()
}
fn hidden(exe: PathBuf, args: &[&str]) -> std::io::Result<Option<i32>> {
    use std::{os::windows::process::CommandExt, process::*};
    Command::new(exe)
        .args(args)
        .creation_flags(0x0800_0000)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.code())
}
fn tool(label: &str, windows: &Path, exe: &str, args: &[&str]) -> String {
    match hidden(windows.join("System32").join(exe), args) {
        Ok(Some(0)) => format!("{label}   •   concluído"),
        Ok(Some(3010)) => format!("{label}   •   concluído, com reinicialização pendente. O Optimize não reinicia o computador"),
        Ok(code) => format!("{label}   •   o Windows retornou o código {}", code.unwrap_or(-1)),
        Err(e) => format!("{label}   •   não iniciado   •   {e}"),
    }
}
/// The service owns this folder, so Windows removes the files through its own command.
fn delivery(label: &str, windows: &Path) -> String {
    let free = || crate::storage::free_space(windows).map(|v| v.0);
    let before = free();
    let shell = windows.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let run = hidden(
        shell,
        &[
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            "Delete-DeliveryOptimizationCache -Force -ErrorAction Stop",
        ],
    );
    match run {
        Ok(Some(0)) => {
            let change = before
                .zip(free())
                .map_or("—".into(), |(a, b)| crate::storage::delta(a, b));
            format!("{label}   •   concluído   •   variação do espaço livre {change}")
        }
        Ok(_) => format!("{label}   •   recusado pelo Windows"),
        Err(e) => format!("{label}   •   não iniciado   •   {e}"),
    }
}

fn empty_bin(f: &Found) -> Outcome {
    let mut out = Outcome::default();
    let n = count(f);
    if stopped() {
        out.ignore("cancelado", n);
    } else if recycle_bin() != f.recycled {
        out.ignore("Lixeira alterada após a prévia", n);
    } else if unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), std::ptr::null(), 7) } != 0 {
        out.ignore("recusado pelo Windows", n);
    } else {
        out.removed = n;
        out.logical = f.logical;
        out.allocated = f.allocated;
    }
    out
}

fn describe(label: &str, out: &Outcome) -> String {
    let mut line = format!(
        "{label}   •   {}   •   {}\n",
        items(out.removed),
        size(out.allocated)
    );
    for (reason, n) in &out.ignored {
        line.push_str(&format!("      Ignorado    {n}   •   {reason}\n"));
    }
    line
}

fn report(total: &Outcome, free: Option<(u64, u64)>, lines: &str, cancelled: bool) -> String {
    let mut out = format!(
        "{} • removidos: {}\nEspaço que estes itens ocupavam em disco: {}   (tamanho lógico {})\n",
        if cancelled {
            "Limpeza cancelada no meio"
        } else {
            "Limpeza concluída"
        },
        items(total.removed),
        size(total.allocated),
        size(total.logical)
    );
    out.push_str(&match free {
        Some((a, b)) => format!(
            "Espaço livre na unidade: {} → {}   ({}, inclui a atividade de outros programas)\n",
            size(a),
            size(b),
            crate::storage::delta(a, b)
        ),
        None => "Espaço livre da unidade indisponível para comparação.\n".into(),
    });
    let ignored: usize = total.ignored.values().sum();
    out.push_str(&format!("Itens ignorados: {ignored}\n\n{lines}"));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_user_marks_a_group() {
        let found = |kind, busy: Option<&str>| Found {
            group: Group {
                kind,
                ..Group::new("Chrome", true, CHROME)
            },
            items: Vec::new(),
            logical: 0,
            allocated: 0,
            skipped: 0,
            busy: busy.map(Into::into),
            recycled: None,
        };
        let none = BTreeSet::new();
        let chrome = BTreeSet::from(["Chrome".to_string()]);
        // An application that has just been closed stays unmarked.
        assert!(!premarked(&found(Kind::Files, None), &none));
        assert!(premarked(&found(Kind::Files, None), &chrome));
        assert!(!premarked(&found(Kind::Files, Some("aberto")), &chrome));
        assert!(!premarked(&found(Kind::RecycleBin, None), &chrome));
    }
    #[test]
    fn idle_folders_are_only_reported() {
        let base = std::env::temp_dir().join(format!("opt-idle-{}", std::process::id()));
        let file = |rel: &str, days: u64, bytes: u64| {
            let path = base.join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            let f = fs::File::create(&path).unwrap();
            f.set_len(bytes).unwrap();
            let t = std::time::SystemTime::now() - Duration::from_secs(days * 86400 + 60);
            use std::os::windows::fs::FileTimesExt;
            f.set_times(
                fs::FileTimes::new()
                    .set_modified(t)
                    .set_created(t)
                    .set_accessed(t),
            )
            .unwrap();
        };
        file("old/a/frame.jpg", 12, IDLE_BYTES);
        file("mixed/a.bin", 12, IDLE_BYTES);
        file("mixed/sub/new.bin", 1, 1);
        file("small/a.bin", 12, 5);
        file("loose.bin", 12, IDLE_BYTES);
        let list = idle_folders(&base, &[], &|| false);
        let kept = base.join("old/a/frame.jpg").exists();
        let excluded = idle_folders(&base, &[normalized(&base.join("old"))], &|| false);
        let stopped = idle_folders(&base, &[], &|| true);
        fs::remove_dir_all(&base).unwrap();
        assert_eq!(list, [(IDLE_BYTES, 12, base.join("old"))]);
        assert!(kept && excluded.is_empty() && stopped.is_empty());
        assert!(review(&list).contains("há 12 dias") && review(&[]).is_empty());
    }
    #[test]
    fn system_groups_are_explicit_and_bounded() {
        let groups = system_catalog(Path::new(r"C:\Windows"), Path::new(r"C:\ProgramData"));
        let keys: Vec<_> = groups.iter().map(|g| g.key).collect();
        assert_eq!(
            keys,
            [
                "wintemp", "update", "delivery", "reports", "dumps", "prefetch", "dism", "dns",
                "defrag"
            ]
        );
        for g in &groups {
            assert!(!g.single && g.kind == Kind::System && system_key(g.key));
            for (root, policy) in &g.roots {
                assert!(*policy == Policy::System);
                // Always a named leaf, never the Windows or ProgramData folder itself.
                assert!(root.components().count() >= 4, "{}", root.display());
            }
        }
        assert!(!system_key("") && !system_key("Temp"));
        assert!(!Policy::System.matches("desktop.ini") && Policy::System.matches("a.cab"));
        assert_eq!(drive(Path::new(r"C:\Windows")), "C:");
    }

    #[test]
    fn review_preview_scope_change() {
        let lab = Lab::new();
        let preview_file = lab.file("Windows/Temp/first.tmp", 3);
        let inventory = || {
            let win = lab.0.join("Windows");
            let g = system_catalog(&win, &lab.0)
                .into_iter()
                .find(|g| g.key == "wintemp")
                .unwrap();
            assert!(g.roots.iter().all(|(root, _)| root.starts_with(&lab.0)));
            scan(g, &[], Some(&idle()), &|| false)
        };
        let before = inventory();
        assert_eq!((before.items.len(), before.logical), (1, 5000));
        let expected = inventory_id(&before).unwrap();
        assert!(approved_inventory(&inventory(), &expected));
        assert!(valid_system_requests(&system_request(&before).unwrap()));
        let later_file = lab.file("Windows/Temp/second.tmp", 3);
        let after = inventory();
        assert_eq!((after.items.len(), after.logical), (2, 10000));
        assert!(!approved_inventory(&after, &expected));
        let second = inventory_id(&after).unwrap();
        let mut changed = inventory();
        changed.items.reverse();
        assert!(approved_inventory(&changed, &second));
        changed.items[0].stamp.id ^= 1;
        assert!(!approved_inventory(&changed, &second));
        let mut changed = inventory();
        changed.items[0].stamp.modified += 1;
        assert!(!approved_inventory(&changed, &second));
        let mut changed = inventory();
        changed.items[0].path = lab.0.join("other");
        assert!(!approved_inventory(&changed, &second));
        assert!(!approved_inventory(&before, &second));
        changed.items.clear();
        assert!(system_request(&changed).is_none());
        assert!(preview_file.exists() && later_file.exists());
        println!("preview=1/5000; second inventory=2/10000; both retained; no cleaning invoked");
    }
    #[test]
    fn system_folder_keeps_recent_files_and_folders() {
        let lab = Lab::new();
        let root = lab.0.join("SoftwareDistribution/Download");
        fs::create_dir_all(root.join("a1/b2")).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3 * 86400);
        for (name, aged) in [("a1/b2/x.cab", true), ("y.psf", true), ("new.cab", false)] {
            fs::write(root.join(name), vec![0u8; 5000]).unwrap();
            if aged {
                let f = fs::OpenOptions::new()
                    .write(true)
                    .open(root.join(name))
                    .unwrap();
                f.set_times(fs::FileTimes::new().set_modified(old).set_created(old))
                    .unwrap();
            }
        }
        let group = system_catalog(&lab.0, &lab.0).swap_remove(1);
        let found = scan(
            group,
            &[],
            Some(&Names::from([(1, "x.exe".into())])),
            &|| false,
        );
        assert_eq!((found.items.len(), found.logical), (2, 10_000));
        let out = clean(
            &found,
            &[],
            &|| Some(Names::from([(1, "x.exe".into())])),
            &|| false,
        );
        assert_eq!(out.removed, 2);
        assert!(root.join("new.cab").exists() && root.join("a1/b2").exists());
    }
    use std::os::windows::fs::FileTimesExt;

    struct Lab(PathBuf);
    impl Lab {
        fn new() -> Self {
            let temp = env::temp_dir().canonicalize().unwrap();
            let root =
                PathBuf::from(temp.to_str().unwrap().trim_start_matches(r"\\?\")).join(format!(
                    "opt-clean-{}-{}",
                    std::process::id(),
                    SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos()
                ));
            fs::create_dir(&root).unwrap();
            for dir in ["Local", "Roaming", "Windows"] {
                fs::create_dir(root.join(dir)).unwrap();
            }
            Self(root)
        }
        fn file(&self, rel: &str, days: u64) -> PathBuf {
            let path = PathBuf::from(self.0.join(rel).to_str().unwrap().replace('/', "\\"));
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, [7u8; 5000]).unwrap();
            age(&path, days);
            path
        }
        fn scan(&self, rules: &[String], names: &Names) -> Vec<Found> {
            catalog(
                &self.0.join("Local"),
                &self.0.join("Roaming"),
                Some(&self.0.join("Windows")),
            )
            .into_iter()
            .map(|g| scan(g, rules, Some(names), &|| false))
            .collect()
        }
    }
    impl Drop for Lab {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn age(path: &Path, days: u64) {
        let t = SystemTime::now() - Duration::from_secs(days * 86400);
        fs::File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_times(
                fs::FileTimes::new()
                    .set_created(t)
                    .set_modified(t)
                    .set_accessed(t),
            )
            .unwrap();
    }
    fn idle() -> Names {
        [(4, "System".to_string())].into()
    }
    fn pick<'a>(list: &'a [Found], label: &str) -> &'a Found {
        list.iter().find(|f| f.group.label == label).unwrap()
    }
    const CHROME_CACHE: &str = "Local/Google/Chrome/User Data/Default/Cache/Cache_Data";

    #[test]
    fn every_group_finds_its_own_files_and_nothing_sensitive() {
        let lab = Lab::new();
        let cases = [
            ("Chrome", format!("{CHROME_CACHE}/f_00aa11"), 3),
            (
                "Chrome",
                "Local/Google/Chrome/User Data/Profile 12/GPUCache/data_1".into(),
                3,
            ),
            (
                "Edge",
                "Local/Microsoft/Edge/User Data/Guest Profile/Code Cache/js/0123456789abcdef_0"
                    .into(),
                3,
            ),
            (
                "Brave",
                "Local/BraveSoftware/Brave-Browser/User Data/Default/Cache/data_0".into(),
                3,
            ),
            (
                "Opera GX",
                "Roaming/Opera Software/Opera GX Stable/Default/GPUCache/data_2".into(),
                3,
            ),
            (
                "Opera",
                "Local/Opera Software/Opera Stable/Cache/Cache_Data/f_00aa11".into(),
                3,
            ),
            (
                "Discord",
                "Roaming/discordptb/Cache/Cache_Data/f_00aa11".into(),
                3,
            ),
            (
                "Spotify",
                "Local/Spotify/Browser/Cache/Cache_Data/f_00aa11".into(),
                3,
            ),
            (
                "Steam",
                "Local/Steam/htmlcache/Default/Cache/Cache_Data/f_00aa11".into(),
                3,
            ),
            (
                "Epic Games",
                "Local/EpicGamesLauncher/Saved/webcache_4430/Cache/f_00aa11".into(),
                3,
            ),
            (
                "VS Code",
                "Roaming/Code/Cache/Cache_Data/f_00aa11".into(),
                3,
            ),
            ("Cursor", "Roaming/Cursor/GPUCache/data_1".into(), 3),
            (
                "GitHub Desktop",
                "Roaming/GitHub Desktop/GPUCache/data_1".into(),
                3,
            ),
            ("Obsidian", "Roaming/obsidian/GPUCache/data_1".into(), 3),
            (
                "Streamlabs",
                "Roaming/slobs-client/Code Cache/js/0123456789abcdef_0".into(),
                3,
            ),
            (
                "Teams clássico",
                "Roaming/Microsoft/Teams/GPUCache/data_1".into(),
                3,
            ),
            (
                "Código compilado de editores",
                format!(
                    "Roaming/Code/CachedData/{0}/chrome/js/{0}",
                    "0123456789abcdef0123456789abcdef"
                ),
                31,
            ),
            (
                "Shaders de navegadores e apps",
                "Local/Google/Chrome/User Data/ShaderCache/GPUCache/0123456789ab".into(),
                8,
            ),
            (
                "Shaders de jogos (NVIDIA, AMD, DirectX)",
                "Local/NVIDIA/DXCache/0123456789ab_01cd.bin".into(),
                8,
            ),
            (
                "Logs antigos do Roblox",
                "Local/Roblox/logs/player.log".into(),
                31,
            ),
            (
                "Logs antigos da Epic Games",
                "Local/EpicGamesLauncher/Saved/Logs/EpicGamesLauncher.log".into(),
                31,
            ),
            (
                "Despejos de falhas de apps",
                "Local/CrashDumps/app.exe.1234.dmp".into(),
                31,
            ),
            ("Temporários antigos", "Local/Temp/tmp12ab.tmp".into(), 31),
            ("Temporários antigos", "Windows/Temp/tmp12ab.tmp".into(), 31),
        ];
        let mut expected = BTreeMap::<&str, Vec<PathBuf>>::new();
        for (label, rel, days) in &cases {
            expected
                .entry(label)
                .or_default()
                .push(lab.file(rel, *days));
        }
        // None of these may ever be offered, whatever their age.
        for rel in [
            "Local/Google/Chrome/User Data/Default/Cache/Cookies",
            "Local/Google/Chrome/User Data/Default/Network/data_1",
            "Local/Google/Chrome/User Data/Default/Cache/Session Storage/data_1",
            "Local/Google/Chrome/User Data/Default/Cache/readme.txt",
            "Local/Google/Chrome/User Data/Default/Login Data",
            "Local/Google/Chrome/User Data/System Profile/Cache/data_1",
            "Roaming/Code/User/settings.json",
            "Local/Temp/project/tmp12ab.tmp",
            "Local/Temp/autosave.tmp",
            "Local/CrashDumps/sub/other.dmp",
        ] {
            lab.file(rel, 400);
        }
        // Too recent for the policy of each location.
        lab.file(&format!("{CHROME_CACHE}/f_00aa22"), 1);
        lab.file("Local/NVIDIA/DXCache/0123456789cd.bin", 6);
        lab.file("Local/Temp/tmp99ab.tmp", 29);
        let list = lab.scan(&[], &idle());
        assert_eq!(list.len(), expected.len(), "group without a fixture");
        for f in &list {
            let mut paths: Vec<_> = f.items.iter().map(|i| normalized(&i.path)).collect();
            let mut wanted: Vec<_> = expected[f.group.label]
                .iter()
                .map(|p| normalized(p))
                .collect();
            paths.sort();
            wanted.sort();
            assert_eq!(paths, wanted, "{}", f.group.label);
            assert!(f.allocated >= f.logical && f.busy.is_none());
        }
        let text = summary(&list, 0, "");
        assert!(text.contains("nada foi removido") && text.contains("Chrome"));
    }

    #[test]
    fn removes_only_unchanged_preview_items() {
        let lab = Lab::new();
        let make = |n: &str| lab.file(&format!("{CHROME_CACHE}/{n}"), 5);
        let gone = make("f_000001");
        let changed = make("f_000002");
        let same_dates = make("f_000003");
        let replaced = make("f_000004");
        let linked = make("f_000005");
        let open = make("f_000006");
        let excluded_later = make("f_000007");
        let missing = make("f_000008");
        let other_group = lab.file("Roaming/discord/GPUCache/data_1", 5);
        let list = lab.scan(&[], &idle());
        let chrome = pick(&list, "Chrome");
        assert_eq!(chrome.items.len(), 8);

        fs::write(&changed, b"different length").unwrap();
        // Same size and restored dates: only the change time reveals the edit.
        fs::write(&same_dates, [9u8; 5000]).unwrap();
        age(&same_dates, 5);
        fs::rename(&replaced, lab.0.join("kept.bin")).unwrap();
        fs::copy(lab.0.join("kept.bin"), &replaced).unwrap();
        age(&replaced, 5);
        fs::hard_link(&linked, lab.0.join("second-name")).unwrap();
        let reader = fs::File::open(&open).unwrap();
        fs::remove_file(&missing).unwrap();
        let rules = vec![normalized(&excluded_later)];

        let out = clean(chrome, &rules, &|| Some(idle()), &|| false);
        assert_eq!(out.removed, 1, "{:?}", out.ignored);
        assert_eq!(out.logical, 5000);
        assert!(out.allocated >= 5000);
        assert!(!gone.exists());
        for path in [
            &changed,
            &same_dates,
            &replaced,
            &linked,
            &open,
            &excluded_later,
            &other_group,
        ] {
            assert!(path.exists(), "{}", path.display());
        }
        assert_eq!(fs::read(lab.0.join("kept.bin")).unwrap(), [7u8; 5000]);
        for (reason, n) in [
            ("alterado após a prévia", 3),
            ("arquivo com vários vínculos", 1),
            ("em uso", 1),
            ("protegido por exclusão", 1),
            ("já não existe", 1),
        ] {
            assert_eq!(
                out.ignored.get(reason),
                Some(&n),
                "{reason} {:?}",
                out.ignored
            );
        }
        drop(reader);
        let text = report(&out, Some((100, 300)), &describe("Chrome", &out), false);
        assert!(text.contains("+200.0 B") && text.contains("Itens ignorados: 7"));
        assert!(text.contains("Ignorado    1   •   em uso"));
    }

    #[test]
    fn open_applications_and_cancellation_preserve_files() {
        let lab = Lab::new();
        let file = lab.file(&format!("{CHROME_CACHE}/f_000001"), 5);
        let running: Names = [(9, "CHROME.EXE".to_string())].into();
        assert!(pick(&lab.scan(&[], &running), "Chrome").busy.is_some());
        let list = lab.scan(&[], &idle());
        let chrome = pick(&list, "Chrome");
        assert!(chrome.busy.is_none());
        // Started after the preview, unknown process list, cancelled.
        for (names, stop) in [
            (Some(running), false),
            (None, false),
            (Some(Names::new()), false),
            (Some(idle()), true),
        ] {
            let out = clean(chrome, &[], &|| names.clone(), &|| stop);
            assert_eq!(out.removed, 0);
            assert_eq!(out.ignored.values().sum::<usize>(), 1);
            assert!(file.exists());
        }
        assert_eq!(clean(chrome, &[], &|| Some(idle()), &|| false).removed, 1);
        assert!(!file.exists());
    }

    #[test]
    fn redirected_folders_are_refused_before_and_after_preview() {
        let junction = |link: &Path, target: &Path| {
            let made = std::process::Command::new("cmd")
                .args(["/d", "/c", "mklink", "/J"])
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        };
        let lab = Lab::new();
        let outside = lab.file("outside/f_000001", 5);
        fs::create_dir_all(lab.0.join(r"Local\Spotify")).unwrap();
        junction(&lab.0.join(r"Local\Spotify\Cache"), &lab.0.join("outside"));
        lab.file("Roaming/Code/Cache/Cache_Data/f_000001", 5);
        let list = lab.scan(&[], &idle());
        assert!(pick(&list, "Spotify").items.is_empty());
        assert_eq!(pick(&list, "Spotify").skipped, 1);
        // Same file object, now reached through a junction created after the preview.
        let code = lab.0.join(r"Roaming\Code");
        fs::rename(code.join("Cache"), lab.0.join("moved")).unwrap();
        junction(&code.join("Cache"), &lab.0.join("moved"));
        let out = clean(pick(&list, "VS Code"), &[], &|| Some(idle()), &|| false);
        assert_eq!(out.removed, 0);
        assert_eq!(
            out.ignored.get("caminho redirecionado"),
            Some(&1),
            "{:?}",
            out.ignored
        );
        assert!(outside.exists() && lab.0.join(r"moved\Cache_Data\f_000001").exists());
        fs::remove_dir(code.join("Cache")).unwrap();
        fs::remove_dir(lab.0.join(r"Local\Spotify\Cache")).unwrap();
    }

    #[test]
    fn excluded_locations_never_enter_the_preview() {
        let lab = Lab::new();
        lab.file(&format!("{CHROME_CACHE}/f_000001"), 5);
        lab.file("Roaming/discord/GPUCache/data_1", 5);
        let rules = vec![normalized(&lab.0.join("Local/Google"))];
        let list = lab.scan(&rules, &idle());
        assert!(pick(&list, "Chrome").items.is_empty());
        assert_eq!(pick(&list, "Discord").items.len(), 1);
    }

    #[test]
    fn execution_requires_a_live_preview() {
        assert!(execute(u64::MAX, 0).starts_with("Recusado"));
        assert!(confirmation(1, true).is_none());
        assert!(rows().is_empty());
    }
}
