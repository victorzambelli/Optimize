//! Metadata-only cache migration preview. No copy path or commit token.
use super::*;
use crate::cleaner::{self, excluded, normalized, LOCAL_PACKAGES};
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{FileStandardInfo, FILE_STANDARD_INFO};
const MAX: usize = 4096;

fn available(dir: &Path) -> Option<u64> {
    let name: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut bytes = 0;
    // Query bytes available to this account, including a legitimate zero.
    (unsafe {
        GetDiskFreeSpaceExW(
            name.as_ptr(),
            &mut bytes,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } != 0)
        .then_some(bytes)
}

pub(super) fn single_link(file: &File) -> io::Result<()> {
    let mut info: FILE_STANDARD_INFO = unsafe { std::mem::zeroed() };
    // A single, ordinary file is required on both sides.
    if unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStandardInfo,
            (&mut info as *mut FILE_STANDARD_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    } == 0
        || info.NumberOfLinks != 1
        || info.DeletePending != 0
    {
        return Err(fail("arquivo com links ou identidade indisponível"));
    }
    Ok(())
}

fn inspect(path: &Path) -> io::Result<Option<(File, fs::Metadata)>> {
    valid(path)?;
    let file = match OpenOptions::new()
        .access_mode(0x80)
        .share_mode(3)
        .custom_flags(DIRECTORY | NO_FOLLOW)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.raw_os_error() == Some(2) => return Ok(None),
        Err(e) => return Err(e),
    };
    let m = file.metadata()?;
    if m.file_attributes() & RISK != 0 || !(m.is_dir() || m.is_file()) {
        return Err(fail("link, junção ou item incompatível"));
    }
    if m.is_file() {
        single_link(&file)?;
    }
    Ok(Some((file, m)))
}

fn separate(a: &Path, b: &Path) -> io::Result<()> {
    let a = PathBuf::from(normalized(a));
    let b = PathBuf::from(normalized(b));
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err(fail("origem e destino sobrepostos"));
    }
    Ok(())
}

#[derive(Default)]
struct Plan {
    missing: usize,
    dirs: usize,
    conflicts: usize,
    skipped: usize,
    protected: usize,
    bytes: u64,
    eligible: u64,
    lines: Vec<String>,
}
impl Plan {
    fn note(&mut self, label: &str, name: &Path) {
        if self.lines.len() < 24 {
            self.lines.push(format!("{label}   {}", name.display()));
        }
    }
    fn summary(&self, free: Option<u64>) -> String {
        let margin = match free {
            Some(n) if n < self.bytes => {
                format!("Faltam {} bytes para os ausentes.", self.bytes - n)
            }
            Some(n) => format!(
                "Saldo lógico estimado após os ausentes: {} bytes.",
                n - self.bytes
            ),
            None => "Saldo desconhecido.".into(),
        };
        format!("Necessário para arquivos ausentes: {} bytes\nDisponível para a conta: {}\n{margin}\nArquivos ausentes: {}   Pastas ausentes: {}   Conflitos: {}\nExclusões explícitas: {}   Protegidos: {}\nTotal elegível: {} bytes\n\n{}\n\nAté 24 detalhes. Nomes existentes são conflitos, mesmo com tamanho igual. Não inclui alocação física, permissões ou resolução de conflitos. Nenhuma alteração foi feita.",
        self.bytes,free.map(|v|format!("{v} bytes")).unwrap_or_else(||"desconhecido".into()),
        self.missing,self.dirs,self.conflicts,self.skipped,self.protected,self.eligible,self.lines.join("\n"))
    }
}

fn resolve_cache(local: &Path, source: &Path) -> io::Result<(&'static str, PathBuf)> {
    // Only the exact help tokens are supported. Never expand arbitrary environment variables.
    for &(app, rel) in LOCAL_PACKAGES {
        let expected = local.join(rel);
        let example = Path::new("%LOCALAPPDATA%").join(rel);
        if source == expected || source == example {
            // Reject dot segments and aliases even if Path::eq normalized them.
            let typed = source
                .to_str()
                .ok_or_else(|| fail("origem inválida"))?
                .replace('/', "\\");
            if [expected.as_path(), example.as_path()]
                .iter()
                .any(|p| p.to_string_lossy().replace('/', "\\") == typed)
            {
                valid(&expected)?;
                return Ok((app, expected));
            }
        }
    }
    Err(fail("origem fora da lista de caches locais"))
}

use std::ffi::OsStr;

// Borrowed, process-only snapshot. Never serialize or format the previous value.
struct PipPlan<'a> {
    prior: Option<&'a OsStr>,
    proposed: &'a OsStr,
}

#[derive(PartialEq)]
enum ReturnStep<'a> {
    Unset,
    Restore(&'a OsStr),
    Unchanged,
}

impl<'a> PipPlan<'a> {
    fn return_step(&self, current: Option<&OsStr>) -> io::Result<ReturnStep<'a>> {
        // Compare the exact environment value, not normalized filesystem paths.
        if current != Some(self.proposed) {
            return Err(fail(
                "retorno recusado: PIP_CACHE_DIR mudou ou foi removida",
            ));
        }
        Ok(match self.prior {
            None => ReturnStep::Unset,
            Some(old) if old == self.proposed => ReturnStep::Unchanged,
            Some(old) => ReturnStep::Restore(old),
        })
    }

    fn preview(&self, observed: Option<&OsStr>) -> io::Result<&'static str> {
        if observed != self.prior {
            return Err(fail(
                "PIP_CACHE_DIR mudou durante a análise. Refaça a prévia.",
            ));
        }
        // No redirect is applied. Describe the result only for the hypothetical child.
        Ok(match self.return_step(Some(self.proposed))? {
            ReturnStep::Unset => "remover a variável antes ausente",
            ReturnStep::Restore(old) if old.is_empty() => "restaurar o valor vazio",
            ReturnStep::Restore(_) => "restaurar o valor anterior",
            ReturnStep::Unchanged => "nenhuma mudança necessária",
        })
    }
}

fn redirect_hint(
    app: &str,
    dest: &Path,
    prior: Option<&OsStr>,
    observed: Option<&OsStr>,
) -> io::Result<String> {
    if app != "pip" {
        return Ok(String::new());
    }
    let step = PipPlan {
        prior,
        proposed: dest.as_os_str(),
    }
    .preview(observed)?;
    let state = match prior {
        None => "ausente",
        Some(value) if value.is_empty() => "vazia",
        Some(value) if value == dest.as_os_str() => "já aponta para a proposta",
        Some(_) => "definida com outro valor",
    };
    Ok(format!("\n\nPIP • configuração temporária\nPIP_CACHE_DIR no processo atual: {state}.\nCaminho proposto: {}\nPara uso isolado, defina PIP_CACHE_DIR apenas no processo filho. Fechar o filho preserva a configuração anterior. Confira com python -m pip cache dir. Outras opções podem prevalecer. O Optimize não executa o pip nem aplica a proposta.\nRetorno previsto no filho: {step}. Recusar se a variável mudar ou desaparecer. A estimativa cobre a pasta padrão e pode não refletir o cache ativo.",dest.display()))
}

#[test]
fn hint_does_not_expose_prior_location() {
    let target = Path::new(r"D:\cache");
    let redirect_hint = |app: &str, target: &Path, old: Option<&OsStr>| {
        self::redirect_hint(app, target, old, old).unwrap()
    };
    let other = std::ffi::OsStr::new(r"C:\private\original");
    assert!(redirect_hint("uv", target, None).is_empty());
    assert!(redirect_hint("pip", target, None).contains("ausente"));
    assert!(redirect_hint("pip", target, Some(target.as_os_str())).contains("já aponta"));
    let msg = redirect_hint("pip", target, Some(other));
    assert!(!msg.contains("private") && msg.contains("outro valor"));
}

fn plan(
    local: &Path,
    source: &Path,
    base: &Path,
    rules: &[String],
    stop: &AtomicBool,
) -> io::Result<String> {
    scan(local, source, base, rules, || stop.load(Ordering::Relaxed))
}

fn scan(
    local: &Path,
    source: &Path,
    base: &Path,
    rules: &[String],
    cancelled: impl FnMut() -> bool,
) -> io::Result<String> {
    visit_missing(local, source, base, rules, cancelled, |_, _| Ok(()))
}

// Only eligible missing files reach this visitor. Production never reads contents.
pub(super) fn visit_missing(
    local: &Path,
    source: &Path,
    base: &Path,
    rules: &[String],
    mut cancelled: impl FnMut() -> bool,
    mut visit: impl FnMut(&Path, &File) -> io::Result<()>,
) -> io::Result<String> {
    let (app, src) = resolve_cache(local, source)?;
    let before = (app == "pip")
        .then(|| std::env::var_os("PIP_CACHE_DIR"))
        .flatten();
    valid(base)?;
    let dest = base.join("OptimizeCaches").join(app);
    valid(&dest)?;
    if base.components().any(|c|matches!(c, Component::Normal(n) if matches!(n.to_string_lossy().to_ascii_lowercase().as_str(), "windows" | "program files" | "program files (x86)" | "programdata" | "optimize4" | "system volume information" | "$recycle.bin"))){
        return Err(fail("pasta-base protegida"));
    }
    for (_, other) in LOCAL_PACKAGES {
        separate(&local.join(other), base)?;
    }
    if cancelled() {
        return Err(fail("prévia cancelada"));
    }

    if excluded(rules, &src) || excluded(rules, &dest) {
        return Err(fail("raiz excluída por exclusions.txt"));
    }
    let _local = lock_parents(&local.join("probe"))?;
    let _base = lock_parents(&base.join("probe"))?;
    let canonical = base.canonicalize()?;
    let canonical_local = local.canonicalize()?;
    if normalized(&canonical_local).trim_start_matches(r"\\?\") != normalized(local) {
        return Err(fail("perfil com alias"));
    }
    if normalized(&canonical).trim_start_matches(r"\\?\") != normalized(base) {
        return Err(fail("use a pasta-base local sem alias"));
    }
    let mut pins = Vec::new();
    let mut dir = local.to_owned();
    for part in src
        .strip_prefix(local)
        .map_err(|_| fail("perfil inválido"))?
        .components()
    {
        dir.push(part);
        match inspect(&dir)? {
            Some((handle, m)) if m.is_dir() => pins.push(handle),
            None => return Err(fail("cache de origem ausente")),
            _ => return Err(fail("origem não é uma pasta")),
        }
    }
    let mut result = Plan::default();
    let mut incomplete = false;
    let mut exists = true;
    for folder in [base.join("OptimizeCaches"), dest.clone()] {
        if exists {
            match inspect(&folder)? {
                Some((file, m)) if m.is_dir() => pins.push(file),
                Some(_) => return Err(fail("conflito na pasta de destino")),
                None => exists = false,
            }
        }
        if !exists {
            result.dirs += 1;
        }
    }
    let mut pending = vec![(PathBuf::new(), exists)];
    let mut seen = BTreeSet::new();
    let mut count = 0;
    while let Some((relative, has_dest)) = pending.pop() {
        let input = src.join(&relative);
        let output = dest.join(&relative);
        let _left = lock_parents(&input.join("probe"))?;
        let _right = if has_dest {
            Some(lock_parents(&output.join("probe"))?)
        } else {
            None
        };
        for item in fs::read_dir(&input)? {
            if cancelled() {
                return Err(fail("prévia cancelada"));
            }
            count += 1;
            if count > MAX {
                return Err(fail("limite de 4096 entradas excedido"));
            }
            let item = item?;
            let name = item.file_name();
            let path = item.path();
            let target = output.join(&name);
            let short = relative.join(&name);
            if excluded(rules, &path) || excluded(rules, &target) {
                result.skipped += 1;
                continue;
            }
            valid(&target)?;
            if !seen.insert(normalized(&short)) {
                return Err(fail("colisão de nomes no destino"));
            }
            let (_handle, m) =
                inspect(&path)?.ok_or_else(|| fail("origem mudou durante a prévia"))?;
            if cleaner::protected(&name.to_string_lossy().to_lowercase())
                || cleaner::blocked(m.file_attributes())
            {
                result.protected += 1;
                continue;
            }
            let other = if has_dest { inspect(&target)? } else { None };
            if m.is_dir() {
                match other {
                    Some((_, meta)) if meta.is_dir() => pending.push((short, true)),
                    Some(_) => {
                        result.conflicts += 1;
                        incomplete = true;
                        result.note("Conflito de pasta", &short);
                    }
                    None => {
                        result.dirs += 1;
                        pending.push((short, false));
                    }
                }
            } else {
                result.eligible = result
                    .eligible
                    .checked_add(m.len())
                    .ok_or_else(|| fail("tamanho inválido"))?;
                if other.is_some() {
                    result.conflicts += 1;
                    result.note("Conflito", &short);
                } else {
                    visit(&short, &_handle)?;
                    result.bytes += m.len();
                    result.missing += 1;
                    result.note("Ausente", &short);
                }
            }
        }
    }
    if cancelled() {
        return Err(fail("prévia cancelada"));
    }
    if incomplete {
        return Err(fail(
            "conflito de pasta no destino impede estimar a árvore completa",
        ));
    }
    Ok(format!("PRÉVIA DE CACHE • {app} • SOMENTE LEITURA\nOrigem: {}\nDestino proposto: {}\n{}\n\nEstimativa pontual. Subpastas bloqueadas por conflito não são percorridas.{}",src.display(),dest.display(),result.summary(available(base)),redirect_hint(app,&dest,before.as_deref(),std::env::var_os("PIP_CACHE_DIR").as_deref())?))
}

fn checked_plan(local: &Path, source: &Path, base: &Path, rules: &[String]) -> io::Result<String> {
    let text = plan(local, source, base, rules, &crate::storage::CANCEL)?;
    if cleaner::rules().as_deref() != Ok(rules) {
        return Err(fail(
            "exclusões alteradas ou indisponíveis. Refaça a prévia",
        ));
    }
    Ok(text)
}

pub fn report(source: &Path, base: &Path) -> String {
    if base.as_os_str().is_empty() {
        let origins = LOCAL_PACKAGES
            .iter()
            .map(|(_, p)| format!("    %LOCALAPPDATA%\\{}", p.replace('/', "\\")))
            .collect::<Vec<_>>()
            .join("\n");
        return format!("PRÉVIA DE CACHE • SOMENTE LEITURA\n\nAcima, cole um dos caminhos abaixo. Abaixo, informe uma pasta-base local existente e separada. O destino proposto fica em OptimizeCaches dentro da base. Nenhuma pasta será criada.\n\n{origins}");
    }
    let Some(local) = cleaner::custom_root() else {
        return "LocalAppData não confirmado. Estimativa desconhecida.".into();
    };
    let Ok(rules) = cleaner::rules() else {
        return "Lista de exclusões inválida ou inacessível. Estimativa desconhecida.".into();
    };
    checked_plan(&local,source,base,&rules).unwrap_or_else(|e|{
        let roots=LOCAL_PACKAGES.iter().map(|(_,p)|format!("    {}",local.join(p).display())).collect::<Vec<_>>().join("\n");
        format!("PRÉVIA INCONCLUSIVA • {e}\nEspaço necessário e disponível desconhecidos.\n\nInforme acima uma origem exata e abaixo uma pasta-base local existente e separada. A prévia considera OptimizeCaches dentro da base.\n{roots}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "OptMig-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        dir
    }
    #[test]
    fn only_advertised_tokens() {
        let local = std::env::temp_dir().join("OptMigLocal");
        for &(app, rel) in LOCAL_PACKAGES {
            let token = Path::new("%LOCALAPPDATA%").join(rel.replace('/', "\\"));
            assert_eq!(
                resolve_cache(&local, &token).unwrap(),
                (app, local.join(rel))
            );
        }
        for p in [
            r"%USERPROFILE%\pip\Cache",
            r"%LOCALAPPDATA%\pip\Cache\..\Cache",
            r"%LOCALAPPDATA%\pip\.\Cache",
            r"%LOCALAPPDATA%\pip\Cache\other",
            r"\\server\share\pip\Cache",
            r"%LOCALAPPDATA%\Optimize4",
        ] {
            assert!(resolve_cache(&local, Path::new(p)).is_err());
        }
    }
    #[test]
    fn zero_unknown_and_shortfall() {
        let mut p = Plan::default();
        assert!(p
            .summary(Some(0))
            .contains("Disponível para a conta: 0 bytes"));
        assert!(p
            .summary(None)
            .contains("Disponível para a conta: desconhecido"));
        p.bytes = 17;
        assert!(p.summary(Some(0)).contains("Faltam 17 bytes"));
        assert!(p.summary(Some(17)).contains("ausentes: 0 bytes"));
        assert!(p.summary(Some(3)).contains("Faltam 14 bytes"));
        assert!(p.summary(None).contains("Saldo desconhecido"));
    }
    #[test]
    fn scoped_preview_and_exclusions() {
        let dir = root();
        let local = dir.join("Local");
        let src = local.join("pip/Cache");
        let base = dir.join("destino á");
        fs::create_dir(&base).unwrap();
        fs::create_dir_all(&src).unwrap();
        let dest = base.join("OptimizeCaches/pip");
        let stop = AtomicBool::new(false);
        let show = |rules: &[String]| plan(&local, &src, &base, rules, &stop).unwrap();
        let empty = show(&[]);
        assert!(
            empty.contains("arquivos ausentes: 0 bytes") && !empty.contains("desconhecido"),
            "{empty}"
        );
        assert!(!base.join("OptimizeCaches").exists());
        fs::create_dir(src.join("ignore")).unwrap();
        fs::write(src.join("ignore/secret.bin"), [42; 31]).unwrap();
        for (name, len) in [
            ("new", 6),
            ("exists", 9),
            ("ignore-neighbor", 3),
            ("zero", 0),
            ("blocked", 7),
            ("Cookies", 44),
        ] {
            fs::write(src.join(name), vec![17; len]).unwrap();
        }
        let rules = [
            normalized(&src.join("IGNORE")),
            normalized(&dest.join("blocked")),
        ];
        let fresh = show(&rules);
        assert!(fresh.contains("arquivos ausentes: 18 bytes"), "{fresh}");
        assert!(!base.join("OptimizeCaches").exists());
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("exists"), [88; 9]).unwrap();
        let actual = show(&rules);
        for pattern in [
            "arquivos ausentes: 9 bytes",
            "Arquivos ausentes: 3",
            "Conflitos: 1",
            "Exclusões explícitas: 2",
            "Protegidos: 1",
            "Ausente   zero",
            "Conflito   exists",
        ] {
            assert!(actual.contains(pattern), "{actual}");
        }
        assert_eq!(fs::read(dest.join("exists")).unwrap(), [88; 9]);
        assert_eq!(fs::read(src.join("exists")).unwrap(), [17; 9]);
        assert_eq!(fs::read_dir(&dest).unwrap().count(), 1);
        assert_eq!(fs::read_dir(&src).unwrap().count(), 7);
        assert!(plan(&local, &src, &base, &[normalized(&src)], &stop).is_err());
        assert!(plan(&local, &src, &base, &[normalized(&dest)], &stop).is_err());
        assert!(plan(&local, &local.join("uv/cache"), &base, &[], &stop)
            .unwrap_err()
            .to_string()
            .contains("ausente"));
        assert!(plan(&local, &src, &dir.join("missing"), &[], &stop).is_err());
        assert!(!dir.join("missing").exists());
        for bad in [
            &src,
            &local,
            &src.join("ignore"),
            Path::new(r"\\host\share\test"),
            Path::new(r"C:\foo\..\dir"),
        ] {
            assert!(plan(&local, &src, bad, &[], &stop).is_err());
        }
        for bad in [
            &local,
            &dir,
            &src.join("ignore"),
            &local.join("project/cache"),
        ] {
            assert!(plan(&local, bad, &base, &[], &stop).is_err());
        }
        stop.store(true, Ordering::Relaxed);
        assert!(plan(&local, &src, &base, &[], &stop).is_err());
    }
    #[test]
    fn refuse_links_and_parent_collisions() {
        let d = root();
        let local = d.join("Local");
        let src = local.join("uv/cache");
        let out = d.join("out");
        fs::create_dir_all(&src).unwrap();
        fs::create_dir(&out).unwrap();
        fs::write(src.join("x"), b"x").unwrap();
        let stop = AtomicBool::new(false);
        fs::write(out.join("OptimizeCaches"), b"unrelated").unwrap();
        assert!(plan(&local, &src, &out, &[], &stop)
            .unwrap_err()
            .to_string()
            .contains("conflito"));
        assert_eq!(fs::read(out.join("OptimizeCaches")).unwrap(), b"unrelated");
        let target = d.join("other");
        fs::create_dir(&target).unwrap();
        fs::hard_link(src.join("x"), d.join("external")).unwrap();
        assert!(plan(&local, &src, &target, &[], &stop)
            .unwrap_err()
            .to_string()
            .contains("links"));
        assert!(!target.join("OptimizeCaches").exists());
    }
    #[test]
    fn actual_exclusion_file_in_child() {
        const KEY: &str = "OPT_MIGRATION_RULES_FIXTURE";
        if let Some(value) = std::env::var_os(KEY) {
            let local = PathBuf::from(value);
            assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), local.as_os_str());
            let src = local.join("uv/cache");
            let out = local.join("out");
            let rules = cleaner::rules().unwrap();
            let text = plan(&local, &src, &out, &rules, &AtomicBool::new(false)).unwrap();
            assert!(
                text.contains("Exclusões explícitas: 1")
                    && text.contains("arquivos ausentes: 5 bytes"),
                "{text}"
            );
            return;
        }
        let d = root();
        for rel in ["Optimize4", "uv/cache", "out"] {
            fs::create_dir_all(d.join(rel)).unwrap();
        }
        let excluded_file = d.join("uv/cache/private.bin");
        fs::write(&excluded_file, [7; 25]).unwrap();
        fs::write(d.join("uv/cache/private.bin2"), [9; 5]).unwrap();
        let file = d.join("Optimize4/exclusions.txt");
        let original = format!("\u{feff}{}\r\n", excluded_file.display());
        fs::write(&file, &original).unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "transfer::migration::tests::actual_exclusion_file_in_child",
                "--nocapture",
            ])
            .env(KEY, &d)
            .env("LOCALAPPDATA", &d)
            .output()
            .unwrap();
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
            "{child:?}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), original);
        assert!(!d.join("out/OptimizeCaches").exists());
    }

    #[test]
    fn changed_rules_in_child() {
        const KEY: &str = "OPT_RULES_CHILD_38";
        if let Some(d) = std::env::var_os(KEY) {
            let d = PathBuf::from(d);
            assert_eq!(std::env::var_os("LOCALAPPDATA").unwrap(), d.as_os_str());
            let src = d.join("uv/cache");
            let out = d.join("out");
            let stale = vec![normalized(&src.join("one.bin"))];
            let fresh = cleaner::rules().unwrap();
            let text = checked_plan(&d, &src, &out, &fresh).unwrap();
            if stale == fresh {
                assert!(text.contains("arquivos ausentes: 11 bytes"));
            } else {
                assert!(checked_plan(&d, &src, &out, &stale)
                    .unwrap_err()
                    .to_string()
                    .contains("exclusões alteradas"));
                assert!(text.contains("arquivos ausentes: 3 bytes"));
            }
            return;
        }
        let d = root();
        for rel in ["Optimize4", "uv/cache", "out"] {
            fs::create_dir_all(d.join(rel)).unwrap();
        }
        let src = d.join("uv/cache");
        fs::write(src.join("one.bin"), [1; 3]).unwrap();
        fs::write(src.join("two.bin"), [2; 11]).unwrap();
        for name in ["one.bin", "two.bin"] {
            let file = d.join("Optimize4/exclusions.txt");
            let value = src.join(name).display().to_string();
            fs::write(&file, &value).unwrap();
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "transfer::migration::tests::changed_rules_in_child",
                ])
                .env(KEY, &d)
                .env("LOCALAPPDATA", &d)
                .output()
                .unwrap();
            assert!(
                child.status.success()
                    && String::from_utf8_lossy(&child.stdout).contains("1 passed"),
                "{}",
                String::from_utf8_lossy(&child.stdout)
            );
            assert_eq!(fs::read_to_string(file).unwrap(), value);
            assert!(!d.join("out/OptimizeCaches").exists());
        }
    }

    #[test]
    fn restart_rechecks_tree() {
        let local = root();
        let src = local.join("uv/cache");
        let out = local.join("out");
        let dest = out.join("OptimizeCaches/uv");
        fs::create_dir_all(src.join("nested")).unwrap();
        fs::create_dir(&out).unwrap();
        let a = src.join("a.bin");
        let b = src.join("nested/b.bin");
        fs::write(&a, [1; 7]).unwrap();
        fs::write(&b, [2; 13]).unwrap();
        let stop = AtomicBool::new(false);
        let run = |rules: &[String]| plan(&local, &src, &out, rules, &stop).unwrap();
        assert!(run(&[]).contains("arquivos ausentes: 20 bytes"));
        // One preflight, three entries and the final publication check.
        for limit in [3, 5] {
            let mut calls = 0;
            let err = scan(&local, &src, &out, &[], || {
                calls += 1;
                if calls == limit {
                    stop.store(true, Ordering::Relaxed);
                }
                stop.load(Ordering::Relaxed)
            })
            .unwrap_err();
            assert!(err.to_string().contains("cancelada"));
            assert_eq!(calls, limit);
            assert!(!dest.exists());
            stop.store(false, Ordering::Relaxed);
        }
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("a.bin"), [9; 2]).unwrap();
        let resumed = run(&[normalized(&b)]);
        assert!(
            resumed.contains("Conflitos: 1")
                && resumed.contains("arquivos ausentes: 0 bytes")
                && resumed.contains("Exclusões explícitas: 1")
        );
        let changed = run(&[normalized(&dest.join("a.bin"))]);
        assert!(
            changed.contains("Conflitos: 0") && changed.contains("arquivos ausentes: 13 bytes")
        );
        assert!(run(&[]).contains("Conflitos: 1"));
        assert_eq!(fs::read(&a).unwrap(), [1; 7]);
        assert_eq!(fs::read(&b).unwrap(), [2; 13]);
        assert_eq!(fs::read(dest.join("a.bin")).unwrap(), [9; 2]);
        assert!(!dest.join("nested").exists());
    }

    #[test]
    fn metadata_failure_is_inconclusive() {
        let d = root();
        let src = d.join("uv/cache");
        let base = d.join("target");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::create_dir_all(base.join("OptimizeCaches/uv")).unwrap();
        fs::write(base.join("OptimizeCaches/uv/sub"), b"collision").unwrap();
        let stop = AtomicBool::new(false);
        let err = plan(&d, &src, &base, &[], &stop).unwrap_err();
        assert!(err.to_string().contains("conflito"), "{err}");
        assert!(plan(&d, &src, &d.join("Windows"), &[], &stop)
            .unwrap_err()
            .to_string()
            .contains("protegida"));
        assert!(plan(&d, &src, &d.join("pip/Cache"), &[], &stop).is_err());
        let invalid = report(Path::new(""), Path::new(""));
        assert!(invalid.contains("SOMENTE LEITURA") && invalid.contains("pip"));
    }

    #[test]
    #[ignore = "requires a prepared disposable junction"]
    fn junction_fixture() {
        let d = PathBuf::from(
            std::env::var_os("OPTIMIZE_MIGRATION_JUNCTION").expect("junction fixture"),
        );
        let local = d.join("Local");
        let stop = AtomicBool::new(false);
        for (name, base) in [
            ("pip/Cache", "out"),
            ("uv/cache", "alias"),
            ("uv/cache", "nested"),
        ] {
            let err = plan(&local, &local.join(name), &d.join(base), &[], &stop).unwrap_err();
            assert!(
                err.to_string().contains("junção") || err.to_string().contains("redirecionada"),
                "{err}"
            );
        }
    }
}

#[cfg(test)]
mod rollback {
    use super::*;
    #[test]
    fn preserves_absent_empty_defined_and_identical() {
        let proposed = OsStr::new("fixture");
        let empty = OsStr::new("");
        let old = OsStr::new("old");
        for (prior, expected) in [
            (None, ReturnStep::Unset),
            (Some(empty), ReturnStep::Restore(empty)),
            (Some(old), ReturnStep::Restore(old)),
            (Some(proposed), ReturnStep::Unchanged),
        ] {
            let p = PipPlan { prior, proposed };
            assert!(p.return_step(Some(proposed)).unwrap() == expected);
            assert!(p.preview(prior).is_ok());
        }
    }
    #[test]
    fn refuses_drift_even_when_original_was_absent() {
        let proposed = OsStr::new("fixture");
        for prior in [
            None,
            Some(OsStr::new("")),
            Some(OsStr::new("old")),
            Some(proposed),
        ] {
            let p = PipPlan { prior, proposed };
            for current in [
                None,
                Some(OsStr::new("")),
                Some(OsStr::new("fixture/")),
                Some(OsStr::new("replacement")),
                Some(OsStr::new("old")),
            ] {
                assert!(p.return_step(current).is_err());
            }
        }
    }
    #[test]
    fn stale_preview_has_no_private_value() {
        let secret = Some(OsStr::new("sentinel-private"));
        for (before, now) in [
            (None, secret),
            (secret, None),
            (secret, Some(OsStr::new("other"))),
        ] {
            let error = redirect_hint("pip", Path::new("fixture"), before, now).unwrap_err();
            assert!(!error.to_string().contains("sentinel"));
            assert_eq!(
                redirect_hint("uv", Path::new("fixture"), before, now).unwrap(),
                ""
            );
        }
    }

    #[test]
    fn isolated_child_observation() {
        const MODE: &str = "OPTIMIZE_TEST_PIP_RETURN_36";
        const KEY: &str = "PIP_CACHE_DIR";
        if let Ok(mode) = std::env::var(MODE) {
            let now = std::env::var_os(KEY);
            let plan = PipPlan {
                prior: None,
                proposed: OsStr::new("fixture"),
            };
            match mode.as_str() {
                "expected" => assert!(matches!(
                    plan.return_step(now.as_deref()),
                    Ok(ReturnStep::Unset)
                )),
                "changed" | "removed" => assert!(plan.return_step(now.as_deref()).is_err()),
                _ => panic!("invalid test mode"),
            }
            return;
        }
        for (mode, value) in [
            ("expected", Some("fixture")),
            ("changed", Some("fixture-other")),
            ("removed", None),
        ] {
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.args([
                "--exact",
                "transfer::migration::rollback::isolated_child_observation",
            ])
            .env(MODE, mode)
            .env_remove(KEY);
            if let Some(v) = value {
                cmd.env(KEY, v);
            }
            let result = cmd.output().unwrap();
            assert!(
                result.status.success()
                    && String::from_utf8_lossy(&result.stdout).contains("1 passed")
            );
        }
    }
}

#[cfg(test)]
mod pip_lab {
    use super::*;
    use std::process::Command;
    const KEY: &str = "PIP_CACHE_DIR";

    #[test]
    fn portuguese_preview() {
        let hint = redirect_hint("pip", Path::new("fixture"), None, None).unwrap();
        assert!(hint.contains("configura\u{e7}\u{e3}o tempor\u{e1}ria"));
        assert!(hint.contains("vari\u{e1}vel antes ausente"));
        assert!(!hint.contains(['\u{fffd}', '\u{c3}']));
    }

    fn observed(cmd: &Command) -> Option<&OsStr> {
        cmd.get_envs()
            .find(|(k, _)| *k == KEY)
            .expect("explicit child state")
            .1
    }

    fn rollback(cmd: &mut Command, plan: &PipPlan<'_>) -> io::Result<()> {
        match plan.return_step(observed(cmd))? {
            ReturnStep::Unset => {
                cmd.env_remove(KEY);
            }
            ReturnStep::Restore(old) => {
                cmd.env(KEY, old);
            }
            ReturnStep::Unchanged => {}
        }
        Ok(())
    }

    fn probe(cmd: &mut Command) -> PathBuf {
        let out = cmd.output().expect("Python unavailable");
        assert!(out.status.success(), "pip cache dir failed");
        let path = std::str::from_utf8(&out.stdout)
            .expect("invalid pip encoding")
            .trim_end_matches(['\r', '\n']);
        assert!(Path::new(path).is_absolute() && path.lines().count() == 1);
        PathBuf::from(path)
    }

    #[test]
    #[ignore = "requires explicit local Python 3 with pip"]
    fn roundtrip() {
        let python =
            PathBuf::from(std::env::var_os("OPTIMIZE_LAB_PYTHON").expect("set Python path"));
        assert!(python.is_absolute() && python.is_file());
        let root = std::env::temp_dir().join(format!(
            "Optimize-pip-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let old = root.join("old cache");
        let target = root.join("destino \u{e1}");
        let other = root.join("other");
        let case_change = root.join("Destino \u{e1}");
        // pip 25 normalizes Windows case for display. Never normalize raw return guards.
        let displayed = |a: &Path, b: &Path| a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
        let mut cmd = Command::new(python);
        cmd.current_dir(&root)
            .args(["-I", "-B", "-X", "utf8", "-m", "pip", "cache", "dir"]);
        for (key, _) in std::env::vars_os() {
            if key
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("PIP_")
            {
                cmd.env_remove(key);
            }
        }
        cmd.env("PIP_CONFIG_FILE", "NUL")
            .env("PIP_NO_INDEX", "1")
            .env("PIP_DISABLE_PIP_VERSION_CHECK", "1")
            .env("LOCALAPPDATA", &root)
            .env_remove(KEY);
        let default = probe(&mut cmd);
        assert!(default != target && default != old && default != other);
        for prior in [None, Some(old.as_os_str())] {
            match prior {
                Some(v) => {
                    cmd.env(KEY, v);
                }
                None => {
                    cmd.env_remove(KEY);
                }
            }
            let before = probe(&mut cmd);
            assert!(displayed(
                &before,
                if prior.is_some() { &old } else { &default }
            ));
            let plan = PipPlan {
                prior,
                proposed: target.as_os_str(),
            };
            plan.preview(observed(&cmd)).unwrap();
            cmd.env(KEY, &target);
            assert!(displayed(&probe(&mut cmd), &target));
            rollback(&mut cmd, &plan).unwrap();
            assert!(observed(&cmd) == prior && probe(&mut cmd) == before);
            for changed in [Some(other.as_os_str()), Some(case_change.as_os_str()), None] {
                cmd.env(KEY, &target);
                match changed {
                    Some(v) => {
                        cmd.env(KEY, v);
                    }
                    None => {
                        cmd.env_remove(KEY);
                    }
                }
                let actual = probe(&mut cmd);
                assert!(displayed(
                    &actual,
                    changed.map(Path::new).unwrap_or(&default)
                ));
                assert!(rollback(&mut cmd, &plan).is_err());
                assert!(observed(&cmd) == changed && probe(&mut cmd) == actual);
            }
        }
        assert!(std::fs::read_dir(&root).unwrap().next().is_none());
        std::fs::remove_dir(root).unwrap();
    }
}
