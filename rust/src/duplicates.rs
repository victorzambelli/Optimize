//! Read-only duplicate preview. The prefix hash only shortlists candidates.
use crate::storage::size;
use std::{
    collections::{hash_map::DefaultHasher, BTreeMap},
    fs::{self, File, OpenOptions},
    hash::Hasher,
    io::{self, Read},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

const MAX_ENTRIES: usize = 100_000;
const PATH_BUDGET: usize = 16 * 1024 * 1024;
const READ_BUDGET: u64 = 4 * 1024 * 1024 * 1024;
const MAX_COPIES: usize = 100;
// REPARSE_POINT | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS.
const UNSAFE_ATTRS: u32 = 0x400 | 0x1000 | 0x40000 | 0x400000;
const OPEN_REPARSE_POINT: u32 = 0x00200000;
const OPEN_NO_RECALL: u32 = 0x00100000;

#[repr(C)]
#[derive(Default)]
struct HandleInfo {
    attrs: u32,
    creation: [u32; 2],
    access: [u32; 2],
    write: [u32; 2],
    volume: u32,
    high: u32,
    low: u32,
    links: u32,
    index: [u32; 2],
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(path: *const u16) -> u32;
    fn GetFileInformationByHandle(
        handle: *mut std::ffi::c_void,
        result: *mut std::ffi::c_void,
    ) -> i32;
}

fn local(path: &Path) -> bool {
    let Some(Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    if let Prefix::Disk(drive) = p.kind() {
        let root = [drive as u16, 58, 92, 0];
        // SAFETY: root is a terminated UTF-16 drive root.
        return matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 5 | 6);
    }
    false
}

fn safe_dir(dir: &Path) -> bool {
    dir.ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .all(|p| {
            fs::symlink_metadata(p)
                .is_ok_and(|m| m.is_dir() && m.file_attributes() & UNSAFE_ATTRS == 0)
        })
}

fn rejected() -> io::Error {
    io::Error::other("arquivo indisponível ou alterado")
}

fn open_file(path: &Path, len: u64) -> io::Result<File> {
    if !path.parent().is_some_and(safe_dir) {
        return Err(rejected());
    }
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.file_attributes() & UNSAFE_ATTRS != 0 || meta.len() != len {
        return Err(rejected());
    }
    // Deny concurrent writers and renames for the duration of comparison.
    let f = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(OPEN_REPARSE_POINT | OPEN_NO_RECALL)
        .open(path)?;
    let mut info = HandleInfo::default();
    // SAFETY: f is live and the output matches BY_HANDLE_FILE_INFORMATION.
    if unsafe { GetFileInformationByHandle(f.as_raw_handle(), std::ptr::addr_of_mut!(info).cast()) }
        == 0
        || info.links != 1
        || info.attrs & (UNSAFE_ATTRS | 0x10) != 0
        || ((info.high as u64) << 32 | info.low as u64) != len
    {
        return Err(rejected());
    }
    Ok(f)
}

fn prefix(file: &mut File, len: u64) -> io::Result<u64> {
    let mut buf = [0; 4096];
    let bytes = &mut buf[..len.min(4096) as usize];
    file.read_exact(bytes)?;
    let mut hash = DefaultHasher::new();
    hash.write(bytes);
    Ok(hash.finish())
}

fn equal(a: &Path, b: &Path, len: u64) -> io::Result<bool> {
    let (mut f, mut g) = (open_file(a, len)?, open_file(b, len)?);
    let (mut x, mut y) = ([0; 32768], [0; 32768]);
    let mut remaining = len;
    while remaining != 0 {
        let n = remaining.min(x.len() as u64) as usize;
        f.read_exact(&mut x[..n])?;
        g.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

pub fn report(path: &Path) -> String {
    let Ok(root) = std::path::absolute(path) else {
        return "Caminho inválido.".into();
    };
    if !local(&root) || !safe_dir(&root) {
        return "Escolha uma pasta local sem links ou redirecionamentos.".into();
    }
    let mut todo = vec![root];
    let mut paths = BTreeMap::<u64, Vec<PathBuf>>::new();
    let (mut count, mut skipped, mut limited, mut bytes) = (0, 0, false, 0);
    'folders: while let Some(dir) = todo.pop() {
        if !safe_dir(&dir) {
            skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            skipped += 1;
            continue;
        };
        for item in entries {
            if count >= MAX_ENTRIES {
                limited = true;
                break 'folders;
            }
            count += 1;
            let Ok(e) = item else {
                skipped += 1;
                continue;
            };
            let Ok(meta) = e.metadata() else {
                skipped += 1;
                continue;
            };
            if meta.file_attributes() & UNSAFE_ATTRS != 0 {
                skipped += 1;
                continue;
            }
            let p = e.path();
            bytes += p.as_os_str().len();
            if bytes > PATH_BUDGET {
                limited = true;
                break 'folders;
            }
            if meta.is_dir() {
                todo.push(p)
            } else if meta.is_file() && meta.len() > 0 {
                paths.entry(meta.len()).or_default().push(p)
            }
        }
    }
    let mut budget = READ_BUDGET;
    let mut copies = 0;
    let mut groups: Vec<(u64, Vec<PathBuf>)> = vec![];
    for (len, files) in paths.into_iter().rev() {
        if files.len() < 2 {
            continue;
        }
        if len > budget / 2 {
            limited = true;
            continue;
        }
        // Each inner list holds files already confirmed equal to its first one.
        let mut buckets = BTreeMap::<u64, Vec<Vec<PathBuf>>>::new();
        let mut stop = false;
        'files: for path in files {
            if budget < len.min(4096) {
                stop = true;
                break;
            }
            budget -= len.min(4096);
            let Ok(hash) = open_file(&path, len).and_then(|mut f| prefix(&mut f, len)) else {
                skipped += 1;
                continue;
            };
            let candidates = buckets.entry(hash).or_default();
            for group in candidates.iter_mut() {
                if budget < len * 2 {
                    limited = true;
                    break 'files;
                }
                budget -= len * 2;
                match equal(&group[0], &path, len) {
                    Ok(true) => {
                        copies += 1;
                        group.push(path);
                        if copies == MAX_COPIES {
                            stop = true;
                            break 'files;
                        }
                        continue 'files;
                    }
                    Ok(false) => (),
                    Err(_) => {
                        skipped += 1;
                        continue 'files;
                    }
                }
            }
            candidates.push(vec![path]);
        }
        groups.extend(
            buckets
                .into_values()
                .flatten()
                .filter(|g| g.len() > 1)
                .map(|g| (len, g)),
        );
        if stop {
            limited = true;
            break;
        }
    }
    let status = if limited {
        "Análise parcial • limite de leitura, entradas ou resultados atingido.\r\n"
    } else {
        ""
    };
    let extra = |(len, g): &(u64, Vec<PathBuf>)| len * (g.len() as u64 - 1);
    groups.sort_by_key(|g| std::cmp::Reverse(extra(g)));
    let total = size(groups.iter().map(extra).sum());
    crate::facts::stage([
        ("Cópias confirmadas", copies.to_string()),
        ("Espaço em cópias", total.clone()),
        ("Grupos", groups.len().to_string()),
    ]);
    let mut output = String::new();
    for g in &mut groups {
        let repeated = size(extra(g));
        g.1.sort();
        output.push_str(&format!(
            "\r\n{} arquivos iguais   •   {} cada   •   {repeated} em cópias\r\n",
            g.1.len(),
            size(g.0)
        ));
        for p in &g.1 {
            output.push_str(&format!("    {}\r\n", p.display()));
        }
    }
    format!(
        "Duplicatas • cópias confirmadas byte a byte: {copies}\r\nEspaço ocupado pelas cópias   {total}\r\n{count} entradas • {skipped} ignoradas ou inacessíveis\r\n{status}Somente leitura. Arquivos vazios, links e conteúdo sob demanda são excluídos.\r\n{output}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_network_and_devices() {
        assert!(!local(Path::new(r"\\server\share")));
        assert!(!local(Path::new(r"\\?\C:\folder")));
    }
    #[test]
    fn same_prefix_different_tail_and_hardlinks() {
        let root = std::env::temp_dir().join(format!(
            "opt-dups-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let mut bytes = vec![1u8; 70000];
        for name in ["first", "copy", "linked"] {
            fs::write(root.join(name), &bytes).unwrap()
        }
        fs::hard_link(root.join("linked"), root.join("alias")).unwrap();
        bytes[69999] = 2;
        fs::write(root.join("different"), &bytes).unwrap();
        for name in ["small 1", "small 2", "small 3"] {
            fs::write(root.join(name), [7; 1024]).unwrap()
        }
        let result = report(&root);
        assert!(result.contains("byte a byte: 3\r\n"), "{result}");
        assert!(result.contains("3 arquivos iguais   •   1.0 KiB cada   •   2.0 KiB em cópias"));
        assert!(result.contains("cópias   70.4 KiB"), "{result}");
        assert_eq!(result.matches("small 1").count(), 1);
        // The group that takes more space comes first.
        assert!(result.find("first") < result.find("small 1"));
        assert!(result.contains("first") && result.contains("copy"));
        assert!(
            !result.contains("linked")
                && !result.contains("alias")
                && !result.contains("different")
        );
        assert_eq!(fs::read(root.join("different")).unwrap(), bytes);
        fs::remove_dir_all(root).unwrap();
    }
}
