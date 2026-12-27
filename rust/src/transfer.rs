//! Copy the unnamed stream of one regular file. Never overwrite or remove the original.
use std::{
    ffi::c_void,
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, Prefix},
    time::{SystemTime, UNIX_EPOCH},
};
const LIMIT: u64 = 2 * 1024 * 1024 * 1024;
const NO_FOLLOW: u32 = 0x00200000;
const DIRECTORY: u32 = 0x02000000;
const RISK: u32 = 0x400 | 0x1000 | 0x40000 | 0x400000 | 0x4000;

const DELETE: u32 = 0x10000;
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(path: *const u16) -> u32;
    fn SetFileInformationByHandle(
        h: *mut c_void,
        class: i32,
        data: *const c_void,
        size: u32,
    ) -> i32;
    fn GetFileInformationByHandleEx(
        h: *mut c_void,
        class: i32,
        data: *mut c_void,
        size: u32,
    ) -> i32;
    fn GetDiskFreeSpaceExW(
        path: *const u16,
        free: *mut u64,
        total: *mut u64,
        total_free: *mut u64,
    ) -> i32;
}

fn fail(s: &'static str) -> io::Error {
    io::Error::other(s)
}
fn valid(path: &Path) -> io::Result<()> {
    let Some(Component::Prefix(p)) = path.components().next() else {
        return Err(fail("informe um caminho absoluto"));
    };
    let Prefix::Disk(letter) = p.kind() else {
        return Err(fail("use uma unidade local"));
    };
    let root = [letter as u16, 58, 92, 0];
    let text = path.to_str().ok_or_else(|| fail("caminho inválido"))?;
    if !path.is_absolute() || text.encode_utf16().count() > 245 {
        return Err(fail("caminho longo ou relativo"));
    }
    for s in text[3..].split(['\\', '/']) {
        let name = s
            .split('.')
            .next()
            .unwrap_or_default()
            .trim_end()
            .to_ascii_uppercase();
        if s.is_empty()
            || s.ends_with([' ', '.'])
            || s.contains([':', '*', '?', '<', '>', '"', '|'])
            || s.chars().any(char::is_control)
            || matches!(
                &*name,
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
            )
            || ["COM", "LPT"].iter().any(|p| {
                name.strip_prefix(p)
                    .is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n))
            })
        {
            return Err(fail("nome reservado, ambíguo ou fluxo alternativo"));
        }
    }
    // SAFETY: terminated drive root.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) {
        return Err(fail("unidade não local"));
    }
    Ok(())
}

fn lock_parents(path: &Path) -> io::Result<Vec<File>> {
    valid(path)?;
    let mut locks = vec![];
    for dir in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let f = OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(DIRECTORY | NO_FOLLOW)
            .open(dir)
            .map_err(|e| io::Error::other(format!("{dir:?}: {e}")))?;
        let meta = f.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & RISK != 0 {
            return Err(fail("pasta redirecionada, criptografada ou sob demanda"));
        }
        locks.push(f);
    }
    Ok(locks)
}

fn source(path: &Path) -> io::Result<File> {
    let m = fs::symlink_metadata(path)?;
    if !m.is_file() || m.file_attributes() & RISK != 0 {
        return Err(fail("arquivo incompatível ou sob demanda"));
    }
    let f = OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(NO_FOLLOW)
        .open(path)?;
    let m = f.metadata()?;
    if !m.is_file() || m.file_attributes() & RISK != 0 || m.len() > LIMIT {
        return Err(fail("apenas arquivos locais comuns de até 2 GiB"));
    }
    check_stream(&f)?;
    Ok(f)
}
fn check_stream(f: &File) -> io::Result<()> {
    // FILE_STREAM_INFO begins with next offset and UTF-16 byte count. Only ::$DATA is allowed.
    let mut info = [0u64; 128];
    // SAFETY: aligned, writable 1024-byte buffer and live source handle.
    if unsafe { GetFileInformationByHandleEx(f.as_raw_handle(), 7, info.as_mut_ptr().cast(), 1024) }
        == 0
        || info[0] != (14u64 << 32)
        || info[3] != 0x440024003a003a
        || info[4] & 0xffffffffffff != 0x4100540041
    {
        return Err(fail(
            "fluxos adicionais ou sistema de arquivos sem suporte à verificação",
        ));
    }
    Ok(())
}

#[repr(C)]
struct Rename {
    replace: u32,
    root: *mut c_void,
    bytes: u32,
    name: [u16; 260],
}
fn publish(file: &File, to: &Path) -> io::Result<()> {
    let mut info = Rename {
        replace: 0,
        root: std::ptr::null_mut(),
        bytes: 0,
        name: [0; 260],
    };
    for (slot, c) in info.name.iter_mut().zip(to.as_os_str().encode_wide()) {
        *slot = if c == 47 { 92 } else { c };
        info.bytes += 2;
    }
    // SAFETY: repr(C) FILE_RENAME_INFO. ReplaceIfExists is false.
    if unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            3,
            (&info as *const Rename).cast(),
            std::mem::size_of::<Rename>() as u32,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

// Publish a report only after it is fully flushed. Never touch an existing destination.
pub(crate) fn save_report(
    to: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let _pins = lock_parents(to)?;
    let parent = to.parent().ok_or_else(|| fail("pasta inválida"))?;
    let serial = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = parent.join(format!(".opt-report-{serial:x}.tmp"));
    valid(&stage)?;
    if stage == to {
        return Err(fail("nome reservado"));
    }
    let mut file = OpenOptions::new()
        .access_mode(0x40000000 | DELETE)
        .share_mode(0)
        .create_new(true)
        .custom_flags(NO_FOLLOW)
        .open(stage)?;
    let result = write(&mut file)
        .and_then(|_| file.sync_all())
        .and_then(|_| publish(&file, to));
    if result.is_err() {
        // FILE_DISPOSITION_INFO applies only to our unpublished, exclusive temporary handle.
        let yes = 1u8;
        if unsafe {
            SetFileInformationByHandle(file.as_raw_handle(), 4, (&yes as *const u8).cast(), 1)
        } == 0
        {
            return Err(fail(
                "falha ao exportar, arquivo temporário permaneceu na pasta",
            ));
        }
    }
    result
}

#[test]
fn atomic_export_fixture() {
    let dir = std::env::temp_dir().join(format!(
        "OptReport-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    let target = dir.join("relatório.csv");
    assert!(save_report(&target, |f| {
        f.write_all(b"partial")?;
        Err(fail("fixture"))
    })
    .is_err());
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    save_report(&target, |f| f.write_all(b"complete")).unwrap();
    assert!(save_report(&target, |f| f.write_all(b"do not overwrite")).is_err());
    assert_eq!(fs::read(&target).unwrap(), b"complete");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    assert!(save_report(&dir.join("relatório.csv:ads"), |_| Ok(())).is_err());
    if let Some(root) = std::env::var_os("OPTIMIZE_MIGRATION_JUNCTION") {
        let linked = std::path::PathBuf::from(root).join("alias/redirected.json");
        assert!(save_report(&linked, |_| Ok(())).is_err());
        assert!(!linked.exists());
    }
}

fn transfer(from: &Path, to: &Path) -> io::Result<u64> {
    let _src_dirs = lock_parents(from)?;
    let _dst_dirs = lock_parents(to)?;
    copy_locked(from, to)
}
fn copy_locked(from: &Path, to: &Path) -> io::Result<u64> {
    match fs::symlink_metadata(to) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        _ => return Err(fail("destino existente ou inacessível")),
    }
    let mut src = source(from)?;
    let n = src.metadata()?.len();
    let parent = to.parent().ok_or_else(|| fail("pasta inexistente"))?;
    let p: Vec<_> = parent.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: terminated directory path and live output variable.
    if unsafe {
        GetDiskFreeSpaceExW(
            p.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
        || free < n + 64 * 1024 * 1024
    {
        return Err(fail(
            "espaço insuficiente ou desconhecido (reserva de 64 MiB)",
        ));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let stage = parent.join(format!(".opt-{now:x}.tmp"));
    if stage == to {
        return Err(fail("destino reservado"));
    }
    let mut dst = OpenOptions::new()
        .read(true)
        .write(true)
        .access_mode(0xc0000000 | DELETE)
        .create_new(true)
        .share_mode(0)
        .custom_flags(NO_FOLLOW)
        .open(stage)?;
    let result = (|| {
        let mut a = vec![0u8; 262144];
        let mut b = vec![0u8; 262144];
        for verify in [false, true] {
            let mut remaining = n;
            while remaining > 0 {
                let len = remaining.min(a.len() as u64) as usize;
                src.read_exact(&mut a[..len])?;
                if verify {
                    dst.read_exact(&mut b[..len])?;
                    if a[..len] != b[..len] {
                        return Err(fail("conteúdo divergente"));
                    }
                } else {
                    dst.write_all(&a[..len])?;
                }
                remaining -= len as u64;
            }
            if !verify {
                dst.sync_all()?;
                src.rewind()?;
                dst.rewind()?;
            }
        }
        if dst.metadata()?.len() != n || src.metadata()?.len() != n {
            return Err(fail("tamanho divergente"));
        }
        publish(&dst, to)?;
        Ok(n)
    })();
    if result.is_err() {
        // SAFETY: disposition only on our unpublished create_new file, never a user path.
        let yes = 1u8;
        if unsafe {
            SetFileInformationByHandle(dst.as_raw_handle(), 4, (&yes as *const u8).cast(), 1)
        } == 0
        {
            return Err(fail(
                "cópia interrompida, arquivo temporário permaneceu na pasta",
            ));
        }
    }
    result
}
pub fn copy(from: &Path, to: &Path) -> String {
    match transfer(from, to) {
        Ok(n) => {
            crate::facts::stage([
                ("Cópia", crate::facts::size(n)),
                ("Verificação", "Byte a byte".into()),
                ("Original", "Preservado".into()),
            ]);
            format!("Cópia verificada byte a byte • {n} bytes\n{}\nOriginal preservado. A cópia usa as permissões da pasta de destino.",to.display())
        }
        Err(e) => format!("Cópia não concluída • {e}"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsafe_names() {
        for s in [
            r"\\host\dir\file",
            r"C:\a:b",
            r"C:\a\..\b",
            r"C:\nul.txt",
            r"C:\COM1",
            r"C:\file.",
        ] {
            assert!(valid(Path::new(s)).is_err())
        }
    }
    #[test]
    fn verified_copy() {
        let dir = std::env::temp_dir().join(format!(
            "opt-transfer-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        let bytes = vec![42; 300007];
        fs::write(&a, &bytes).unwrap();
        assert_eq!(copy_locked(&a, &b).unwrap(), bytes.len() as u64);
        assert_eq!(fs::read(&a).unwrap(), bytes);
        assert_eq!(fs::read(&b).unwrap(), bytes);
        fs::write(&a, b"changed").unwrap();
        assert!(copy_locked(&a, &b).is_err());
        assert_eq!(fs::read(&b).unwrap(), bytes);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_file(a).unwrap();
        fs::remove_file(b).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

#[path = "integrity.rs"]
pub mod integrity;

#[path = "migration.rs"]
pub mod migration;

#[cfg(test)]
#[path = "migration_lab.rs"]
mod migration_lab;
