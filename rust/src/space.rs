//! Allocated size measured from directory listings, without opening any file.
//! Windows returns allocation and file identity for each entry, so a file with
//! several names (hard links) is counted once.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashSet},
    fmt::Write,
    fs::OpenOptions,
    os::windows::{ffi::OsStringExt, fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering::*},
        Mutex,
    },
};
use windows_sys::Win32::Storage::FileSystem::*;

const LISTED: usize = 1000;
const TYPES: usize = 40;

struct Entry {
    name: std::ffi::OsString,
    id: u64,
    attrs: u32,
    logical: u64,
    allocated: u64,
}

fn list(dir: &Path) -> std::io::Result<Vec<Entry>> {
    let handle = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY)
        .share_mode(7)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir)?;
    if std::os::windows::fs::MetadataExt::file_attributes(&handle.metadata()?) & 0x400 != 0 {
        return Err(std::io::Error::other("redirecionada"));
    }
    let mut out = Vec::new();
    let mut buf = vec![0u64; 8192];
    loop {
        // SAFETY: live directory handle and an aligned buffer with its exact size.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle.as_raw_handle(),
                FileIdBothDirectoryInfo,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
            )
        };
        if ok == 0 {
            let e = std::io::Error::last_os_error();
            // ERROR_NO_MORE_FILES
            return if e.raw_os_error() == Some(18) {
                Ok(out)
            } else {
                Err(e)
            };
        }
        let base = buf.as_ptr().cast::<u8>();
        let mut at = 0usize;
        loop {
            // SAFETY: Windows writes complete records linked by NextEntryOffset.
            unsafe {
                let row = &*base.add(at).cast::<FILE_ID_BOTH_DIR_INFO>();
                let name = std::slice::from_raw_parts(
                    std::ptr::addr_of!((*base.add(at).cast::<FILE_ID_BOTH_DIR_INFO>()).FileName)
                        .cast::<u16>(),
                    row.FileNameLength as usize / 2,
                );
                if name != [46] && name != [46, 46] {
                    out.push(Entry {
                        name: std::ffi::OsString::from_wide(name),
                        id: row.FileId as u64,
                        attrs: row.FileAttributes,
                        logical: row.EndOfFile.max(0) as u64,
                        allocated: row.AllocationSize.max(0) as u64,
                    });
                }
                if row.NextEntryOffset == 0 {
                    break;
                }
                at += row.NextEntryOffset as usize;
            }
        }
    }
}

#[derive(Default)]
struct Detail {
    files: u64,
    folders: u64,
    logical: u64,
    allocated: u64,
    repeated: u64,
    skipped: u64,
    links: u64,
    types: BTreeMap<String, (u64, u64)>,
    folders_top: BTreeMap<String, u64>,
    largest: BinaryHeap<Reverse<(u64, u64, PathBuf)>>,
    matched: u64,
}
impl Detail {
    fn rank(&mut self, item: (u64, u64, PathBuf)) {
        self.largest.push(Reverse(item));
        if self.largest.len() > LISTED {
            self.largest.pop();
        }
    }
    fn merge(&mut self, o: Detail) {
        self.files += o.files;
        self.folders += o.folders;
        self.logical += o.logical;
        self.allocated += o.allocated;
        self.repeated += o.repeated;
        self.skipped += o.skipped;
        self.links += o.links;
        self.matched += o.matched;
        for (k, (n, bytes)) in o.types {
            let t = self.types.entry(k).or_default();
            t.0 += n;
            t.1 += bytes;
        }
        for (k, bytes) in o.folders_top {
            *self.folders_top.entry(k).or_default() += bytes;
        }
        for Reverse(item) in o.largest {
            self.rank(item);
        }
    }
}

/// `.ext` selects one extension. Anything else is a part of the file name.
fn selected(name: &str, query: &str) -> bool {
    let name = name.to_lowercase();
    query.is_empty()
        || if query.starts_with('.') {
            name.ends_with(query)
        } else {
            name.contains(query)
        }
}
fn kind(name: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext))
            if !stem.is_empty() && (1..=10).contains(&ext.len()) && ext.is_ascii() =>
        {
            format!(".{}", ext.to_ascii_lowercase())
        }
        _ => "(sem extensão)".into(),
    }
}

fn measure(root: &Path, query: &str, stop: &(dyn Fn() -> bool + Sync)) -> Detail {
    let queue = Mutex::new(vec![(root.to_path_buf(), String::from("."))]);
    // Folders queued or still being read. Zero means that the tree is finished.
    let open = AtomicUsize::new(1);
    let seen = Mutex::new(HashSet::<u64>::new());
    let work = || {
        let mut d = Detail::default();
        while open.load(Acquire) > 0 && !stop() {
            let job = queue.lock().unwrap_or_else(|e| e.into_inner()).pop();
            let Some((dir, group)) = job else {
                std::thread::sleep(std::time::Duration::from_micros(200));
                continue;
            };
            d.folders += 1;
            let Ok(entries) = list(&dir) else {
                d.skipped += 1;
                open.fetch_sub(1, AcqRel);
                continue;
            };
            let mut next = Vec::new();
            let mut files = Vec::new();
            for e in entries {
                if e.attrs & 0x400 != 0 {
                    d.links += 1;
                } else if e.attrs & 0x10 != 0 {
                    let key = if group == "." {
                        e.name.to_string_lossy().into_owned()
                    } else {
                        group.clone()
                    };
                    next.push((dir.join(&e.name), key));
                } else {
                    files.push(e);
                }
            }
            open.fetch_add(next.len(), AcqRel);
            queue.lock().unwrap_or_else(|e| e.into_inner()).extend(next);
            let fresh: Vec<bool> = {
                let mut seen = seen.lock().unwrap_or_else(|e| e.into_inner());
                files
                    .iter()
                    .map(|e| e.id == 0 || seen.insert(e.id))
                    .collect()
            };
            for (e, new) in files.into_iter().zip(fresh) {
                if !new {
                    d.repeated += 1;
                    continue;
                }
                d.files += 1;
                d.logical += e.logical;
                d.allocated += e.allocated;
                *d.folders_top.entry(group.clone()).or_default() += e.allocated;
                let name = e.name.to_string_lossy();
                let t = d.types.entry(kind(&name)).or_default();
                t.0 += 1;
                t.1 += e.allocated;
                if selected(&name, query) {
                    d.matched += 1;
                    if d.largest.len() < LISTED
                        || d.largest
                            .peek()
                            .is_some_and(|Reverse((n, ..))| e.allocated > *n)
                    {
                        d.rank((e.allocated, e.logical, dir.join(&e.name)));
                    }
                }
            }
            open.fetch_sub(1, AcqRel);
        }
        d
    };
    let mut total = Detail::default();
    std::thread::scope(|s| {
        let n = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
        let workers: Vec<_> = (0..n).map(|_| s.spawn(work)).collect();
        for w in workers {
            match w.join() {
                Ok(d) => total.merge(d),
                Err(_) => total.skipped += 1,
            }
        }
    });
    total
}

pub fn report(path: &Path, query: &str) -> String {
    use crate::storage::{size, CANCEL};
    let root = match crate::storage::checked_dir(path, false) {
        Ok(p) => p,
        Err(e) => return format!("Não foi possível analisar: {e}"),
    };
    let query = query.trim().to_lowercase();
    let d = measure(&root, &query, &|| CANCEL.load(Relaxed));
    if CANCEL.load(Relaxed) {
        return "Análise cancelada.".into();
    }
    let mut out = format!(
        "{}\nEspaço ocupado em disco   {}\nTamanho lógico   {}\n{} arquivos em {} pastas\nNomes adicionais do mesmo arquivo, contados uma vez   {}\nPastas inacessíveis   {}   •   Links e pontos de nova análise ignorados   {}\n",
        root.display(), size(d.allocated), size(d.logical), d.files, d.folders, d.repeated, d.skipped, d.links
    );
    if d.skipped > 0 {
        out.push_str("Análise parcial. O total inclui somente pastas acessíveis.\n");
    }
    let total = d.allocated.max(1) as f64;
    let mut folders: Vec<_> = d.folders_top.into_iter().collect();
    folders.sort_unstable_by_key(|x| Reverse(x.1));
    out.push_str("\nPASTAS POR ESPAÇO OCUPADO   •   ponto indica arquivos na raiz\n");
    for (name, bytes) in folders.iter().take(25) {
        let _ = writeln!(
            out,
            "{:.1}%   {}   {name}",
            *bytes as f64 * 100.0 / total,
            size(*bytes)
        );
    }
    let mut types: Vec<_> = d.types.into_iter().collect();
    types.sort_unstable_by_key(|x| Reverse(x.1 .1));
    let _ = writeln!(out, "\nTIPOS DE ARQUIVO   •   {} extensões", types.len());
    for (ext, (n, bytes)) in types.iter().take(TYPES) {
        let _ = writeln!(
            out,
            "{:.1}%   {}   {ext}   {n} {}",
            *bytes as f64 * 100.0 / total,
            size(*bytes),
            if *n == 1 { "arquivo" } else { "arquivos" }
        );
    }
    let filter = if query.is_empty() {
        "sem filtro".into()
    } else {
        format!("filtro {query}")
    };
    let _ = writeln!(
        out,
        "\nMAIORES ARQUIVOS   •   {filter}   •   {} encontrados, até {LISTED} exibidos",
        d.matched
    );
    for Reverse((allocated, logical, path)) in d.largest.into_sorted_vec() {
        if allocated == logical {
            let _ = writeln!(out, "{}   {}", size(allocated), path.display());
        } else {
            let _ = writeln!(
                out,
                "{}   (lógico {})   {}",
                size(allocated),
                size(logical),
                path.display()
            );
        }
    }
    out
}

/// Opens a new Explorer window with the item selected. Never runs the item itself.
pub fn reveal(path: &Path) -> String {
    let text = path.to_string_lossy();
    let local = crate::storage::checked_dir(path.parent().unwrap_or(path), false).is_ok();
    if !local || text.contains('"') || std::fs::symlink_metadata(path).is_err() {
        return "Informe o caminho completo de um arquivo ou pasta local existente.".into();
    }
    let Some(windows) = std::env::var_os("SystemRoot").map(PathBuf::from) else {
        return "Windows não localizado.".into();
    };
    match std::process::Command::new(windows.join("explorer.exe"))
        .raw_arg(format!("/select,\"{text}\""))
        .spawn()
    {
        Ok(_) => format!("Pasta aberta no Explorador de Arquivos\n\n{text}"),
        Err(e) => format!("Não iniciado: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn measures_links_once_and_filters() {
        let root = std::env::temp_dir().join(format!("opt-space-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub/deep")).unwrap();
        fs::write(root.join("sub/deep/big.BIN"), vec![1u8; 300_000]).unwrap();
        fs::write(root.join("note.txt"), vec![1u8; 9_000]).unwrap();
        fs::write(root.join("noext"), b"x").unwrap();
        fs::hard_link(root.join("note.txt"), root.join("sub/other.txt")).unwrap();
        for i in 0..900 {
            fs::write(root.join("sub/deep").join(format!("many-{i:04}.dat")), b"").unwrap();
        }
        let d = measure(&root, ".bin", &|| false);
        assert_eq!((d.files, d.repeated, d.folders, d.skipped), (903, 1, 3, 0));
        assert_eq!(d.logical, 309_001);
        assert!(
            d.allocated >= 309_000 && d.allocated < 340_000,
            "{}",
            d.allocated
        );
        assert_eq!(d.matched, 1);
        assert!(d.largest.into_sorted_vec()[0]
            .0
             .2
            .ends_with("sub/deep/big.BIN"));
        assert_eq!(d.types[".txt"].0, 1);
        assert_eq!(d.types["(sem extensão)"].0, 1);
        let all = measure(&root, "", &|| false);
        assert_eq!(all.matched, 903);
        assert_eq!(measure(&root, "", &|| true).files, 0);
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(measure(&root, "", &|| false).skipped, 1);
    }
    #[test]
    fn names() {
        assert_eq!(kind("a.TAR"), ".tar");
        assert_eq!(kind(".gitignore"), "(sem extensão)");
        assert!(selected("Filme.MP4", ".mp4") && !selected("mp4.txt", ".mp4"));
        assert!(selected("Relatório final.pdf", "relatório"));
    }
    #[test]
    fn reveal_refuses_what_it_cannot_select() {
        for p in [r"\\server\share\a", "relative", r"C:\não-existe-optimize\x"] {
            assert!(reveal(Path::new(p)).starts_with("Informe"));
        }
    }
}
