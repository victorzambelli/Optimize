use std::{
    collections::BTreeMap,
    env, fs,
    io::ErrorKind,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
    time::SystemTime,
};

#[path = "clean.rs"]
pub mod clean;

#[derive(Clone, Copy, PartialEq)]
enum Policy {
    Browser,
    Shader,
    Package,
    Editor,
    Log,
    Temp,
    Dump,
    /// System folders that only hold disposable data. Elevated helper only.
    System,
}

impl Policy {
    fn days(self) -> u64 {
        match self {
            Self::System => 1,
            Self::Browser => 2,
            Self::Shader => 7,
            Self::Editor | Self::Package | Self::Log | Self::Temp | Self::Dump => 30,
        }
    }

    fn matches(self, name: &str) -> bool {
        let hex = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_hexdigit());
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
        match self {
            Self::Browser => {
                matches!(name, "index" | "the-real-index")
                    || name.strip_prefix("data_").is_some_and(digits)
                    || name.strip_prefix("f_").is_some_and(hex)
                    || name.split_once('_').is_some_and(|(key, part)| {
                        key.len() >= 16 && hex(key) && (part == "s" || digits(part))
                    })
            }
            Self::Shader => {
                // Same layouts as Cleaner.cs: a long hash, optional hash parts, known extension.
                let vendor = [".nvcache", ".nvph", ".nvs", ".nvshader"]
                    .iter()
                    .find_map(|ext| name.strip_suffix(ext));
                if let Some(key) = vendor {
                    return key.len() >= 8 && hex(key);
                }
                let stem = [".bin", ".cache", ".toc"]
                    .iter()
                    .find_map(|ext| name.strip_suffix(ext))
                    .unwrap_or(name);
                let mut parts = stem.split(['.', '_', '-']);
                parts.next().is_some_and(|key| key.len() >= 8 && hex(key)) && parts.all(hex)
            }
            // Count package cache occupancy only. Nothing here authorizes deletion.
            Self::Editor => matches!(name.len(), 32 | 40 | 64) && hex(name),
            Self::Package => true,
            Self::System => name != "desktop.ini",
            Self::Log => name
                .strip_suffix(".log")
                .is_some_and(|n| !n.is_empty() && !protected(n)),
            Self::Dump => name.strip_suffix(".dmp").is_some_and(|n| !n.is_empty()),
            Self::Temp => name.strip_suffix(".tmp").is_some_and(|stem| {
                let (key, min) = stem
                    .strip_prefix("tmp")
                    .or_else(|| stem.strip_prefix('~'))
                    .map_or((stem, 8), |key| (key, 4));
                (min..=32).contains(&key.len()) && hex(key)
            }),
        }
    }
}

pub(crate) fn protected(name: &str) -> bool {
    name.starts_with('.')
        || [
            "cookie",
            "session",
            "password",
            "login",
            "credential",
            "preferences",
            "history",
            "token",
            "bookmark",
            "secret",
            "backup",
        ]
        .iter()
        .any(|s| name.contains(*s))
        || matches!(
            name,
            "network"
                | "indexeddb"
                | "local storage"
                | "service worker"
                | "settings"
                | "localstate"
                | "user data"
                | "node_modules"
                | "venv"
                | "src"
        )
}

// Exclude hidden, system, reparse, offline and recall-on-access entries.
pub(crate) fn blocked(attrs: u32) -> bool {
    attrs & (0x2 | 0x4 | 0x400 | 0x1000 | 0x40000 | 0x400000) != 0
}

fn safe_root(path: &Path) -> std::io::Result<bool> {
    if !path.is_absolute()
        || !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))
        || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return Ok(false);
    }
    let mut current = PathBuf::new();
    for part in path.components() {
        current.push(part);
        if matches!(part, Component::Normal(_)) {
            let m = fs::symlink_metadata(&current)?;
            if !m.is_dir() || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
                return Ok(false);
            }
        }
    }
    Ok(true)
}

#[derive(Default)]
struct Usage {
    bytes: u64,
    files: u64,
}

#[derive(Default)]
struct Preview {
    developer: Vec<DevUsage>,
    candidates: Vec<PathBuf>,
    exclusions: Vec<String>,
    rows: BTreeMap<(&'static str, u64), Usage>,
    skipped: usize,
}

impl Preview {
    fn scan(&mut self, app: &'static str, root: PathBuf, policy: Policy) {
        if excluded(&self.exclusions, &root) {
            return;
        }
        match safe_root(&root) {
            Ok(true) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => return,
            _ => {
                self.skipped += 1;
                return;
            }
        }
        let now = SystemTime::now();
        let mut bytes = 0u64;
        let mut pending = vec![root.clone()];
        while let Some(dir) = pending.pop() {
            let Ok(entries) = fs::read_dir(dir) else {
                self.skipped += 1;
                continue;
            };
            for entry in entries {
                let Ok(e) = entry else {
                    self.skipped += 1;
                    continue;
                };
                let Ok(name) = e.file_name().into_string() else {
                    continue;
                };
                let name = name.to_ascii_lowercase();
                if excluded(&self.exclusions, &e.path()) || protected(&name) {
                    continue;
                }
                let Ok(m) = e.metadata() else {
                    self.skipped += 1;
                    continue;
                };
                if blocked(m.file_attributes()) {
                    self.skipped += 1;
                    continue;
                }
                if m.is_dir() {
                    if policy != Policy::Temp {
                        pending.push(e.path());
                    }
                    continue;
                }
                if !m.is_file() || !policy.matches(&name) {
                    continue;
                }
                if matches!(policy, Policy::Temp | Policy::Log)
                    && (m.file_attributes() & (0x4000 | 1) != 0 || !old(&m, 30))
                {
                    continue;
                }
                if policy == Policy::Temp
                    && !m
                        .accessed()
                        .ok()
                        .and_then(|t| now.duration_since(t).ok())
                        .is_some_and(|d| d.as_secs() >= 30 * 86400)
                {
                    continue;
                }
                if policy == Policy::Package {
                    bytes = bytes.saturating_add(m.len());
                }
                if !m
                    .modified()
                    .ok()
                    .and_then(|v| now.duration_since(v).ok())
                    .is_some_and(|age| age.as_secs() >= policy.days() * 86400)
                {
                    continue;
                }
                if self.candidates.len() < 12
                    && eligible(app, &e.path())
                    && old(&m, 7)
                    && m.file_attributes() & !(0x20 | 0x80 | 0x2000 | 0x800) == 0
                {
                    if let Some(path) = candidate_path(&e.path(), &self.exclusions) {
                        self.candidates.push(path);
                    }
                }
                let row = self.rows.entry((app, policy.days())).or_default();
                row.bytes = row.bytes.saturating_add(m.len());
                row.files += 1;
            }
        }
        if bytes > 0 {
            self.developer.push((bytes, app, root));
        }
    }

    fn chromium_shaders(&mut self, base: &Path) {
        for name in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"] {
            self.scan("Shaders Chromium", base.join(name), Policy::Shader);
        }
    }
    fn chromium(&mut self, app: &'static str, base: &Path) {
        for cache in [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
        ] {
            self.scan(app, base.join(cache), Policy::Browser);
        }
    }
}

pub(crate) const LOCAL_PACKAGES: &[(&str, &str)] = &[
    ("pip", "pip/Cache"),
    ("uv", "uv/cache"),
    ("npm", "npm-cache/_cacache"),
    ("pnpm", "pnpm/store"),
    ("Yarn", "Yarn/Cache"),
    ("Electron", "electron/Cache"),
    ("Electron Builder", "electron-builder/Cache"),
    ("NuGet", "NuGet/v3-cache"),
    ("node-gyp", "node-gyp/Cache"),
    ("Cypress", "Cypress/Cache"),
    ("Go", "go-build"),
];

pub fn report() -> String {
    preview_windows(env::var_os("SystemRoot"))
}
fn preview_windows(windows: Option<std::ffi::OsString>) -> String {
    let Ok(exclusions) = rules() else {
        return "Análise bloqueada. Confira %LOCALAPPDATA%/Optimize4/exclusions.txt.".into();
    };
    let mut p = Preview {
        exclusions,
        ..Preview::default()
    };
    if let Some(local) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        for (app, rel) in [
            ("Chrome", "Google/Chrome/User Data"),
            ("Edge", "Microsoft/Edge/User Data"),
            ("Brave", "BraveSoftware/Brave-Browser/User Data"),
            ("Steam", "Steam/htmlcache"),
        ] {
            let base = local.join(rel);
            if app == "Steam" {
                p.chromium(app, &base);
            }
            if let Ok(true) = safe_root(&base) {
                if let Ok(entries) = fs::read_dir(base) {
                    for e in entries.flatten() {
                        let name = e.file_name();
                        let n = name.to_string_lossy();
                        if n == "Default"
                            || n == "Guest Profile"
                            || n.strip_prefix("Profile ").is_some_and(|s| {
                                !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
                            })
                        {
                            p.chromium(app, &e.path());
                        }
                    }
                } else {
                    p.skipped += 1;
                }
            }
        }
        for (app, rel) in [
            ("Spotify", "Spotify"),
            ("Spotify", "Spotify/Browser"),
            ("Spotify", "Spotify/Default"),
            ("Opera GX", "Opera Software/Opera GX Stable"),
            ("Opera GX", "Opera Software/Opera GX Stable/Default"),
            ("Opera", "Opera Software/Opera Stable"),
        ] {
            p.chromium(app, &local.join(rel));
        }
        p.scan("Roblox logs", local.join("Roblox/logs"), Policy::Log);
        p.scan("Temp local", local.join("Temp"), Policy::Temp);
        let epic = local.join("EpicGamesLauncher/Saved");
        p.scan("Epic Games logs", epic.join("Logs"), Policy::Log);
        if matches!(safe_root(&epic), Ok(true)) {
            if let Ok(entries) = fs::read_dir(epic) {
                for entry in entries.flatten() {
                    if epic_cache(&entry.file_name().to_string_lossy()) {
                        p.chromium("Epic Games", &entry.path());
                        p.chromium("Epic Games", &entry.path().join("Default"));
                    }
                }
            }
        }
        for base in ["Google/Chrome/User Data", "Steam/htmlcache"] {
            p.chromium_shaders(&local.join(base));
        }
        for rel in ["NVIDIA/DXCache", "NVIDIA/GLCache", "D3DSCache"] {
            p.scan("Shaders", local.join(rel), Policy::Shader);
        }
        for rel in ["AMD/DxCache", "AMD/GLCache"] {
            p.scan("Shaders AMD", local.join(rel), Policy::Shader);
        }
        for &(app, rel) in LOCAL_PACKAGES {
            p.scan(app, local.join(rel), Policy::Package);
        }
    } else {
        p.skipped += 1;
    }
    if let Some(win) = windows {
        p.scan(
            "Temp Windows",
            PathBuf::from(win).join("Temp"),
            Policy::Temp,
        );
    }
    if let Some(home) = env::var_os("USERPROFILE").map(PathBuf::from) {
        p.scan("Cargo", home.join(".cargo/registry/cache"), Policy::Package);
    }
    if let Some(roam) = env::var_os("APPDATA").map(PathBuf::from) {
        for app in [
            "Code",
            "Cursor",
            "discord",
            "discordptb",
            "discordcanary",
            "GitHub Desktop",
            "obsidian",
            "Claude",
            "slobs-client",
        ] {
            p.chromium(app, &roam.join(app));
        }
        p.chromium("Teams clássico", &roam.join("Microsoft/Teams"));
        for (name, root) in [
            ("VS Code CachedData", "Code"),
            ("Cursor CachedData", "Cursor"),
        ] {
            p.scan(name, roam.join(root).join("CachedData"), Policy::Editor);
        }
        let opera = roam.join("Opera Software/Opera GX Stable");
        p.chromium("Opera GX roaming", &opera);
        p.chromium("Opera GX roaming", &opera.join("Default"));
        p.chromium_shaders(&opera);
        p.chromium_shaders(&roam.join("discord"));
        p.scan("CUDA", roam.join("NVIDIA/ComputeCache"), Policy::Shader);
    }
    let mut rows: Vec<_> = p.rows.into_iter().collect();
    crate::facts::stage([
        (
            "Tamanho lógico",
            crate::facts::size(rows.iter().map(|(_, v)| v.bytes).sum()),
        ),
        (
            "Arquivos encontrados",
            rows.iter().map(|(_, v)| v.files).sum::<u64>().to_string(),
        ),
        ("Candidatos ao lote", p.candidates.len().to_string()),
    ]);
    rows.sort_by_key(|(_, u)| std::cmp::Reverse(u.bytes));
    let mut out=String::from("Prévia • somente leitura\nTamanho lógico por idade de modificação. Espaço recuperável não garantido.\n\n");
    out.push_str(
        "Exclusões: %LOCALAPPDATA%/Optimize4/exclusions.txt • um caminho completo por linha.\n\n",
    );
    if rows.is_empty() {
        out.push_str("Nenhum cache antigo identificado nos caminhos verificados.\n");
    }
    for ((app, days), u) in rows {
        if u.bytes >= 1073741824 {
            out.push_str("ACIMA DE 1 GiB   •   ")
        }
        let risk = match days {
            2 => "baixo",
            7 => "médio",
            _ => "revisar",
        };
        out.push_str(&format!(
            "{app}   {:.2} MiB   •   {} arquivos   •   ≥ {days} dias   •   {risk}\n",
            u.bytes as f64 / 1048576.0,
            u.files
        ));
    }
    out.push_str(&format!("\nPacotes podem ser necessários offline. Shaders exigem recompilação.\nErros e entradas bloqueadas detectados: {}",p.skipped));
    out.push_str(
        "\n\nCandidatos à prévia de isolamento • 7+ dias • até 12 • sujeitos à validação\n",
    );
    if p.candidates.is_empty() {
        out.push_str("Nenhum candidato encontrado.\n")
    }
    for path in p.candidates {
        out.push_str(&path.to_string_lossy());
        out.push_str("\n");
    }
    out.push_str(&ranking(&mut p.developer));
    out.push_str(&downloads(&p.exclusions));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_browser_layouts() {
        for name in ["data_0", "f_f001", "ab01020304050607_s", "the-real-index"] {
            assert!(Policy::Browser.matches(name));
        }
        for name in ["data_", "f_.txt", "ab_s", "index.html", "cache.db"] {
            assert!(!Policy::Browser.matches(name));
        }
    }
    #[test]
    fn avoid_sensitive_entries() {
        for name in [
            ".git",
            ".env",
            "node_modules",
            "session storage",
            "cookies",
            "login data",
            "credentials.json",
            "token.txt",
        ] {
            assert!(protected(name));
        }
        for flag in [2, 4, 0x400, 0x1000, 0x40000, 0x400000] {
            assert!(blocked(flag | 16));
        }
        assert!(!blocked(32));
    }
    #[test]
    fn reject_unsafe_bases() {
        for path in [r"relative", r"C:\temp\..\Windows", r"\\server\share\cache"] {
            assert!(!safe_root(Path::new(path)).unwrap());
        }
    }
}

pub(crate) fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .to_lowercase()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_owned()
}
pub(crate) fn excluded(rules: &[String], path: &Path) -> bool {
    if rules.is_empty() {
        return false;
    }
    let n = normalized(path);
    rules.iter().any(|rule| {
        n == *rule
            || n.strip_prefix(rule)
                .is_some_and(|tail| tail.starts_with('\\'))
    })
}
fn read_config(name: &str) -> Result<String, ()> {
    use std::{io::Read, os::windows::fs::OpenOptionsExt};
    let dir = PathBuf::from(env::var_os("LOCALAPPDATA").ok_or(())?).join("Optimize4");
    match safe_root(&dir) {
        Ok(true) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(String::new()),
        _ => return Err(()),
    }
    let path = dir.join(name);
    match fs::symlink_metadata(&path) {
        Ok(m) if m.is_file() && !blocked(m.file_attributes()) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(String::new()),
        _ => return Err(()),
    }
    let mut text = String::new();
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(|_| ())?;
    let m = file.metadata().map_err(|_| ())?;
    if !m.is_file() || blocked(m.file_attributes()) || m.len() > 65536 {
        return Err(());
    }
    file.take(65537).read_to_string(&mut text).map_err(|_| ())?;
    if text.len() > 65536 {
        return Err(());
    }
    Ok(text)
}
pub(crate) fn rules() -> Result<Vec<String>, ()> {
    let text = read_config("exclusions.txt")?;
    let mut rules = Vec::new();
    for line in text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let p = Path::new(line);
        if rules.len() >= 256
            || !p.is_absolute()
            || !matches!(p.components().next(),Some(Component::Prefix(pre)) if matches!(pre.kind(),Prefix::Disk(_)))
            || p.components().any(|c| matches!(c, Component::ParentDir))
            || line.contains(['*', '?', '"'])
        {
            return Err(());
        }
        rules.push(normalized(p))
    }
    Ok(rules)
}
pub fn protected_path(path: &Path) -> bool {
    rules().map_or(true, |r| excluded(&r, path))
}
#[test]
fn exclusions_cover_only_descendants() {
    let v = vec![normalized(Path::new("C:/TEST/"))];
    assert!(excluded(&v, Path::new(r"c:\test\a")));
    assert!(!excluded(&v, Path::new("c:/test2")));
}
fn eligible(app: &str, path: &Path) -> bool {
    let accepted = if app == "Opera GX" {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .is_some_and(|base| opera_dir(&base, path))
    } else {
        matches!(app, "Chrome" | "Edge" | "Brave")
            && path
                .parent()
                .is_some_and(|p| p.ends_with("Default/Cache/Cache_Data"))
    };
    if !accepted {
        return false;
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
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
fn old(m: &fs::Metadata, days: u64) -> bool {
    [m.modified(), m.created()].into_iter().all(|t| {
        t.ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age.as_secs() >= days * 86400)
    })
}
fn installer(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    !protected(&n)
        && (n.ends_with(".msi")
            || n.ends_with(".msix")
            || n.ends_with(".msixbundle")
            || (n.ends_with(".exe") && (n.contains("setup") || n.contains("install"))))
}
fn downloads(exclusions: &[String]) -> String {
    let mut out = String::from(
        "\nPossíveis instaladores antigos • Downloads local • 90+ dias • apenas inventário\n",
    );
    let Some(dir) = env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Downloads")) else {
        return out + "Perfil indisponível.";
    };
    if excluded(exclusions, &dir) || !matches!(safe_root(&dir), Ok(true)) {
        return out + "Pasta ignorada ou indisponível.";
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        return out + "Pasta inacessível.";
    };
    let mut items = vec![];
    for entry in entries.flatten() {
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !installer(&name) || excluded(exclusions, &entry.path()) {
            continue;
        }
        let Ok(m) = entry.metadata() else { continue };
        if m.is_file() && !blocked(m.file_attributes()) && old(&m, 90) {
            items.push((m.len(), name));
        }
    }
    items.sort_unstable_by(|a, b| b.cmp(a));
    out.push_str(&format!("{} encontrados • até 12 maiores\n", items.len()));
    for (bytes, name) in items.iter().take(12) {
        out.push_str(&format!("{:.1} MiB   {name}\n", *bytes as f64 / 1048576.0))
    }
    out
}
#[test]
fn supported_paths() {
    let path = Path::new("C:/Default/Cache/Cache_Data/f_abcdef");
    assert!(eligible("Chrome", path));
    assert!(!eligible("Steam", path));
    assert!(!eligible(
        "Edge",
        Path::new("C:/Profile 2/Cache/Cache_Data/f_abcdef")
    ));
    assert!(!eligible(
        "Brave",
        Path::new("C:/Default/Cache/Cache_Data/Cookies")
    ));
    assert!(installer("ProductSetup.EXE"));
    assert!(installer("product.msi"));
    assert!(!installer("setup.exe.txt"));
    assert!(!installer("app.exe"));
}
fn candidate_path(path: &Path, exclusions: &[String]) -> Option<PathBuf> {
    if !path.is_absolute()
        || excluded(exclusions, path)
        || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return None;
    }
    Some(PathBuf::from(path.to_str()?.replace('/', "\\")))
}

pub fn candidates() -> Vec<PathBuf> {
    let (Ok(exclusions), Some(base)) = (rules(), env::var_os("LOCALAPPDATA").map(PathBuf::from))
    else {
        return vec![];
    };
    let mut p = Preview {
        exclusions,
        ..Preview::default()
    };
    for (app, dir) in [
        ("Chrome", r"Google\Chrome\User Data"),
        ("Edge", r"Microsoft\Edge\User Data"),
        ("Brave", r"BraveSoftware\Brave-Browser\User Data"),
    ] {
        p.scan(
            app,
            base.join(dir).join(r"Default\Cache\Cache_Data"),
            Policy::Browser,
        );
        if p.candidates.len() >= 12 {
            break;
        }
    }
    for dir in OPERA {
        if p.candidates.len() >= 12 {
            break;
        }
        p.scan("Opera GX", base.join(dir), Policy::Browser);
    }
    p.candidates
}

#[test]
fn candidate_uses_exact_windows_path() {
    let path = Path::new(r"C:\Users\Name/AppData/Local\Cache_Data/f_abcdef");
    let result = candidate_path(path, &[]).unwrap();
    assert_eq!(
        result.as_os_str(),
        r"C:\Users\Name\AppData\Local\Cache_Data\f_abcdef"
    );
    assert!(candidate_path(path, &[normalized(Path::new("C:/users/name/AppData"))]).is_none());
    assert!(candidate_path(Path::new("Cache_Data/f_abcdef"), &[]).is_none());
}
type DevUsage = (u64, &'static str, PathBuf);
fn ranking(items: &mut [DevUsage]) -> String {
    items.sort_by_key(|v| std::cmp::Reverse(v.0));
    let mut out=String::from("\nCaches de desenvolvimento • até 10 maiores pastas\nTamanho lógico atual dos arquivos acessíveis após filtros, incluindo recentes. Sem histórico comparável.\n");
    if items.is_empty() {
        out.push_str("Nenhum cache mensurável.\n")
    }
    for (bytes, app, path) in items.iter().take(10) {
        out.push_str(&format!(
            "{app}   {:.2} MiB   {}\n",
            *bytes as f64 / 1048576.0,
            path.display().to_string().replace('/', "\\")
        ));
    }
    out
}
#[test]
fn ranked_top_ten() {
    let mut items: Vec<_> = (1..=12)
        .map(|i| (i, "test", PathBuf::from(format!("C:/cache-{i:02}"))))
        .collect();
    let t = ranking(&mut items);
    assert_eq!(t.matches(" MiB").count(), 10);
    assert!(t.find(r"C:\cache-12").unwrap() < t.find(r"C:\cache-03").unwrap());
    assert!(!t.contains("cache-02"));
}
#[test]
fn excluded_root_absent() {
    let mut p = Preview {
        exclusions: vec![normalized(Path::new("C:/Dev"))],
        ..Default::default()
    };
    p.scan("test", PathBuf::from("C:/dev/cache"), Policy::Package);
    assert!(p.developer.is_empty());
    assert_eq!(p.skipped, 0);
}

// Custom rules are metadata-only. They never feed the quarantine candidate list.
pub(crate) fn custom_root() -> Option<PathBuf> {
    known(28, "LOCALAPPDATA")
}
/// Per-user folder reported by the shell (28 local, 26 roaming), only when it is a
/// plain folder on a fixed drive and matches the inherited environment.
pub(crate) fn known(folder: i32, variable: &str) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetFolderPathW(
            hwnd: isize,
            folder: i32,
            token: isize,
            flags: u32,
            out: *mut u16,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let mut buf = [0u16; 260];
    // No CSIDL_FLAG_CREATE.
    if unsafe { SHGetFolderPathW(0, folder, 0, 0, buf.as_mut_ptr()) } != 0 {
        return None;
    }
    let n = buf.iter().position(|&v| v == 0)?;
    if n < 3
        || buf[1] != 58
        || buf[2] != 92
        || unsafe { GetDriveTypeW([buf[0], 58, 92, 0].as_ptr()) } != 3
    {
        return None;
    }
    let local = PathBuf::from(std::ffi::OsString::from_wide(&buf[..n]));
    (local.as_os_str() == env::var_os(variable)? && safe_root(&local).ok()?).then_some(local)
}

fn custom_rules(text: &str) -> Result<Vec<PathBuf>, usize> {
    let mut list = vec![];
    for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let parts: Vec<_> = line.split(['/', '\\']).collect();
        if list.len() >= 32
            || !(2..=4).contains(&parts.len())
            || !matches!(
                parts.last().unwrap().to_ascii_lowercase().as_str(),
                "cache" | "code cache" | "gpucache" | "dawngraphitecache" | "dawnwebgpucache"
            )
        {
            return Err(index + 1);
        }
        for segment in parts {
            let s = segment.to_ascii_lowercase();
            if s.is_empty()
                || s.len() > 64
                || s.trim() != s
                || !s
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b' ' | b'-' | b'_'))
                || protected(&s)
                || matches!(
                    s.as_str(),
                    "con"
                        | "prn"
                        | "aux"
                        | "nul"
                        | "temp"
                        | "projects"
                        | "repos"
                        | "documents"
                        | "programs"
                        | "windows"
                        | "packages"
                        | "optimize4"
                        | "vault"
                        | "identity"
                        | "keys"
                        | "wallet"
                        | "auth"
                )
                || ((s.starts_with("com") || s.starts_with("lpt"))
                    && s.len() == 4
                    && s.as_bytes()[3].is_ascii_digit())
            {
                return Err(index + 1);
            }
        }
        let relative = PathBuf::from(line.replace('/', "\\"));
        if list
            .iter()
            .any(|p: &PathBuf| normalized(p) == normalized(&relative))
        {
            return Err(index + 1);
        }
        list.push(relative);
    }
    Ok(list)
}

fn clean_folder(p: &Path) -> bool {
    matches!(fs::symlink_metadata(p),Ok(m) if m.is_dir() && !blocked(m.file_attributes()))
        && [
            ".git",
            ".env",
            ".venv",
            "Cargo.toml",
            "package.json",
            "pyproject.toml",
            "go.mod",
            "node_modules",
            "Cookies",
            "Login Data",
            "Sessions",
            "Local Storage",
            "IndexedDB",
            "credentials.json",
        ]
        .iter()
        .all(|m| matches!(fs::symlink_metadata(p.join(m)),Err(e) if e.kind()==ErrorKind::NotFound))
}

fn custom_usage(local: &Path, relative: &Path, exclusions: &[String]) -> Option<Usage> {
    let root = local.join(relative);
    if excluded(exclusions, &root) || !safe_root(&root).ok()? {
        return None;
    }
    for p in root.ancestors().take_while(|p| *p != local) {
        if !clean_folder(p) {
            return None;
        }
    }
    let mut usage = Usage::default();
    // Only known Chromium cache directories, no general recursive walk.
    for suffix in ["", "Cache_Data", "index-dir", r"Cache_Data\index-dir"] {
        let dir = root.join(suffix);
        if excluded(exclusions, &dir)
            || !matches!(safe_root(&dir), Ok(true))
            || !dir.ancestors().take_while(|p| *p != root).all(clean_folder)
        {
            continue;
        }
        for entry in fs::read_dir(dir).ok()? {
            let e = entry.ok()?;
            let Ok(name) = e.file_name().into_string() else {
                continue;
            };
            if protected(&name.to_ascii_lowercase())
                || !Policy::Browser.matches(&name)
                || excluded(exclusions, &e.path())
            {
                continue;
            }
            let m = e.metadata().ok()?;
            if m.is_file() && !blocked(m.file_attributes()) && old(&m, 2) {
                usage.files += 1;
                usage.bytes = usage.bytes.saturating_add(m.len());
            }
        }
    }
    Some(usage)
}

pub fn custom() -> String {
    let mut out=String::from("Regras personalizadas • somente leitura • sem isolamento\n%LOCALAPPDATA%\\Optimize4\\cache-rules.txt (UTF-8)\nAté 32 caminhos relativos, um por linha. Exemplo: MeuApp\\Cache\nUse 1 a 3 pastas antes de Cache, Code Cache, GPUCache, DawnGraphiteCache ou DawnWebGPUCache. Letras sem acentos, dígitos, espaço, hífen e sublinhado.\nSomente arquivos de cache Chromium de 2 dias ou mais.\n\n");
    let Some(local) = custom_root() else {
        return out + "AppData local indisponível ou redirecionado.";
    };
    let (Ok(text), Ok(exclusions)) = (read_config("cache-rules.txt"), rules()) else {
        return out + "Configuração ou exclusões inválidas. Análise bloqueada.";
    };
    match custom_rules(&text) {
        Err(n) => out.push_str(&format!(
            "Linha {n} inválida ou duplicada. Análise bloqueada."
        )),
        Ok(list) if list.is_empty() => out.push_str("Nenhuma regra definida."),
        Ok(list) => {
            for relative in list {
                let result = match custom_usage(&local, &relative, &exclusions) {
                    Some(u) => format!(
                        "{} arquivos • {:.2} MiB",
                        u.files,
                        u.bytes as f64 / 1048576.0
                    ),
                    None => "ignorada, protegida ou indisponível".into(),
                };
                out.push_str(&format!("{} • {result}\n", relative.display()));
            }
        }
    }
    out
}

#[test]
fn strict_custom_rules() {
    assert_eq!(
        custom_rules("Vendor/App/Code Cache\nTool\\GPUCache")
            .unwrap()
            .len(),
        2
    );
    for value in [
        "Cache",
        "C:/App/Cache",
        "//host/share/Cache",
        "App/../Cache",
        "App/.git/Cache",
        "App/Sessions/Cache",
        "App/Cache:ads",
        "App/Cache.",
        "App/Downloads",
        "App/COM1/Cache",
        "App~1/Cache",
        "App/Cache\nAPP/cache",
        "App/*/Cache",
        "App/credentials/Cache",
        "App/Cache ",
    ] {
        assert!(custom_rules(value).is_err(), "{value}");
    }
    let many = (0..33)
        .map(|i| format!("App{i}/Cache"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(custom_rules(&many).unwrap_err(), 33);
}

const OPERA: [&str; 2] = [
    r"Opera Software\Opera GX Stable\Cache\Cache_Data",
    r"Opera Software\Opera GX Stable\Default\Cache\Cache_Data",
];
fn opera_dir(base: &Path, path: &Path) -> bool {
    base.is_absolute()
        && OPERA
            .iter()
            .any(|d| path.parent().is_some_and(|p| p == base.join(d)))
}
fn epic_cache(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n == "webcache"
        || n.strip_prefix("webcache_")
            .is_some_and(|v| !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()))
}
#[test]
fn legacy_preview_rules() {
    for n in ["tmpa0bc.tmp", "~aaaa.tmp", "01234567.tmp"] {
        assert!(Policy::Temp.matches(n));
    }
    for n in [
        "abc.tmp",
        "~abcd.tmp.exe",
        "project.tmp",
        "tmp123.tmp",
        "tmpgggg.tmp",
    ] {
        assert!(!Policy::Temp.matches(n));
    }
    assert!(Policy::Log.matches("client.log"));
    assert!(!Policy::Log.matches("session.log"));
    assert!(!Policy::Log.matches("client.log.bak"));
    assert!(epic_cache("WEBcache_123") && epic_cache("webcache"));
    for n in ["webcache_", "webcache_31.bak", "webcache2"] {
        assert!(!epic_cache(n));
    }
}
#[test]
fn opera_local_only() {
    let base = Path::new("C:/fixture/Local");
    for d in OPERA {
        let file = base.join(d).join("f_abcdef");
        assert!(opera_dir(base, &file));
        assert!(!opera_dir(Path::new("C:/fixture/Roaming"), &file));
        assert!(!opera_dir(base, &base.join(d).join("sub/f_abcdef")));
    }
}

#[test]
fn preview_disposable_profile() {
    use std::os::windows::fs::FileTimesExt;
    const KEY: &str = "OPTIMIZE_FIXTURE_PREVIEW_ID";
    if let Ok(id) = env::var(KEY) {
        assert!(id.parse::<u128>().is_ok());
        let base = env::temp_dir().join(format!("opt-preview-{id}"));
        assert_eq!(PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()), base);
        assert_eq!(
            PathBuf::from(env::var_os("APPDATA").unwrap()),
            base.join("Roaming")
        );
        assert_eq!(
            PathBuf::from(env::var_os("USERPROFILE").unwrap()),
            base.join("User")
        );
        fs::create_dir(&base).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60 * 86400);
        let mut originals = Vec::new();
        for rel in [
            "Windows/Temp/tmp1234.tmp",
            "Temp/tmpabcd.tmp",
            "Roblox/logs/client.log",
            "EpicGamesLauncher/Saved/Logs/client.log",
            "Opera Software/Opera GX Stable/Cache/Cache_Data/f_112233",
            "Opera Software/Opera GX Stable/Cache/Cache_Data/f_abcdef",
            "Opera Software/Opera GX Stable/Cache/Cache_Data/Cookies",
            "Opera Software/Opera GX Stable/Cache/Cache_Data/f_111111",
            "AMD/DxCache/abcdef01.bin",
            "AMD/GLCache/12345678.cache",
            "Roaming/Microsoft/Teams/Cache/Cache_Data/f_123456",
            "Roaming/Code/CachedData/abc/0123456789abcdef0123456789abcdef",
            "Roaming/Cursor/CachedData/0123456789abcdef0123456789abcdef",
            "Roaming/Code/CachedData/credentials/0123456789abcdef0123456789abcdef",
            "Roaming/Microsoft/Teams/Cache/Cookies",
        ] {
            let p = base.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, b"fixture").unwrap();
            if !rel.ends_with("111111") {
                fs::File::options()
                    .write(true)
                    .open(&p)
                    .unwrap()
                    .set_times(
                        fs::FileTimes::new()
                            .set_created(old)
                            .set_accessed(old)
                            .set_modified(old),
                    )
                    .unwrap();
            }
            originals.push(p);
        }
        fs::create_dir(base.join("Optimize4")).unwrap();
        fs::write(
            base.join("Optimize4/exclusions.txt"),
            originals[5].to_str().unwrap(),
        )
        .unwrap();
        let report = preview_windows(Some(base.join("Windows").into_os_string()));
        for label in [
            "Temp Windows",
            "Temp local",
            "Roblox logs",
            "Epic Games logs",
            "Opera GX",
            "f_112233",
            "Shaders AMD",
            "Teams clássico",
            "VS Code CachedData",
            "Cursor CachedData",
        ] {
            assert!(report.contains(label), "{label} {report}");
        }
        for label in ["f_abcdef", "Cookies", "f_111111"] {
            assert!(!report.contains(label));
        }
        for (label, count) in [
            ("VS Code CachedData", 1),
            ("Cursor CachedData", 1),
            ("Teams clássico", 1),
            ("Shaders AMD", 2),
        ] {
            let line = report.lines().find(|line| line.starts_with(label)).unwrap();
            assert!(line.contains(&format!("{count} arquivos")), "{line}");
        }
        assert_eq!(candidates(), vec![originals[4].clone()]);
        for path in originals {
            assert_eq!(fs::read(path).unwrap(), b"fixture");
        }
        fs::remove_dir_all(base).unwrap();
        return;
    }
    let id = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let base = env::temp_dir().join(format!("opt-preview-{id}"));
    let child = std::process::Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            "cleaner::preview_disposable_profile",
            "--nocapture",
        ])
        .env(KEY, id.to_string())
        .env("LOCALAPPDATA", &base)
        .env("APPDATA", base.join("Roaming"))
        .env("USERPROFILE", base.join("User"))
        .output()
        .unwrap();
    assert!(
        child.status.success(),
        "{}",
        String::from_utf8_lossy(&child.stderr)
    );
}

#[test]
fn editor_metadata_rejects_projects() {
    for name in [
        "settings.json",
        "globalStorage",
        "Cookies",
        "secret",
        "12345678",
        "README.md",
        "0123456789abcdef0123456789abcdef.js",
    ] {
        assert!(!Policy::Editor.matches(name));
    }
    assert!(Policy::Editor.matches(&"a".repeat(40)));
}

#[test]
fn shader_names_match_the_reference() {
    for name in [
        "0123456789ab",
        "01234567.bin",
        "01234567_ab.cd-ef.toc",
        "01234567.nvph",
    ] {
        assert!(Policy::Shader.matches(name), "{name}");
    }
    for name in [
        "0123456.bin",
        "01234567_.bin",
        "01234567_xy.bin",
        "01234567_ab.nvph",
        "01234567.exe",
        "shader.bin",
    ] {
        assert!(!Policy::Shader.matches(name), "{name}");
    }
}
