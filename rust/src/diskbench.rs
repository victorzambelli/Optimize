//! Two short, unbuffered, sequential probes. No persistent benchmark files.
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, Prefix},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const MIB: usize = 1 << 20;
const COUNT: usize = 8;
static RUN: Mutex<()> = Mutex::new(());
static STOP: AtomicBool = AtomicBool::new(false);
pub fn cancel() {
    STOP.store(true, Ordering::Release);
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        path: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
    fn QueryDosDeviceW(device: *const u16, target: *mut u16, capacity: u32) -> u32;
}
fn pin(dir: &Path) -> io::Result<Vec<File>> {
    let bad = || io::Error::other("Escolha uma pasta local em disco fixo, sem redirecionamentos.");
    let Some(Component::Prefix(prefix)) = dir.components().next() else {
        return Err(bad());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(bad());
    };
    if !dir.is_absolute()
        || dir.components().any(|c| match c {
            Component::ParentDir => true,
            Component::Normal(name) => {
                let s = name.to_string_lossy();
                s.ends_with([' ', '.']) || s.contains(':')
            }
            _ => false,
        })
    {
        return Err(bad());
    }
    let root = [letter as u16, 58, 92, 0];
    let drive = [letter as u16, 58, 0];
    let mut target = [0u16; 1024];
    // SAFETY: null-terminated stack inputs and writable output of the indicated length.
    let n = unsafe { QueryDosDeviceW(drive.as_ptr(), target.as_mut_ptr(), target.len() as u32) };
    if n == 0
        || !String::from_utf16_lossy(&target).starts_with(r"\Device\HarddiskVolume")
        || unsafe { GetDriveTypeW(root.as_ptr()) } != 3
    {
        return Err(bad());
    }
    let mut handles = Vec::new();
    for part in dir.ancestors().collect::<Vec<_>>().into_iter().rev() {
        // BACKUP_SEMANTICS | OPEN_REPARSE_POINT, no FILE_SHARE_DELETE.
        let h = OpenOptions::new()
            .access_mode(0)
            .share_mode(3)
            .custom_flags(0x02200000)
            .open(part)
            .map_err(|e| io::Error::new(e.kind(), format!("{} {e}", part.display())))?;
        let meta = h.metadata()?;
        if !meta.is_dir() || meta.file_attributes() & 0x441400 != 0 {
            return Err(bad());
        }
        handles.push(h);
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: live NUL terminated string and one writable result, optional outputs omitted.
    if unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if free < 256 * MIB as u64 {
        return Err(io::Error::other("São necessários 256 MiB livres."));
    }
    Ok(handles)
}
fn scratch(file: &Path) -> io::Result<File> {
    // WRITE_THROUGH | NO_BUFFERING | DELETE_ON_CLOSE. Never reopen or remove by path.
    OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .custom_flags(0xa4000000)
        .open(file)
}
fn aligned(buf: &mut [u8]) -> &mut [u8] {
    let offset = buf.as_ptr().align_offset(65536);
    &mut buf[offset..offset + MIB]
}
fn check(start: Instant) -> io::Result<()> {
    if STOP.load(Ordering::Acquire) {
        return Err(io::Error::other("Comparação cancelada."));
    }
    if start.elapsed() > Duration::from_secs(15) {
        return Err(io::Error::other("Tempo de teste excedido."));
    }
    Ok(())
}
fn speed(t: Duration) -> f64 {
    COUNT as f64 / t.as_secs_f64().max(1e-9)
}
fn probe(dir: &Path, data: &mut [u8], copy: &mut [u8], start: Instant) -> io::Result<(f64, f64)> {
    check(start)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut file =
        scratch(&dir.join(format!("Optimize-probe-{}-{nonce}.tmp", std::process::id())))?;
    let writing = Instant::now();
    for i in 0..COUNT {
        check(start)?;
        data[0] = i as u8;
        file.write_all(data)?;
    }
    file.sync_all()
        .map_err(|e| io::Error::other(format!("file.sync_all() {e}")))?;
    let write = speed(writing.elapsed());
    file.rewind()
        .map_err(|e| io::Error::other(format!("file.rewind() {e}")))?;
    let mut read = Duration::ZERO;
    for i in 0..COUNT {
        check(start)?;
        let t = Instant::now();
        file.read_exact(copy)?;
        read += t.elapsed();
        data[0] = i as u8;
        if copy != data {
            return Err(io::Error::other(
                "Falha na verificação dos dados temporários.",
            ));
        }
    }
    Ok((write, speed(read)))
}
fn execute(path: &Path, other: &Path) -> io::Result<String> {
    let _guard = RUN
        .try_lock()
        .map_err(|_| io::Error::other("Teste já em andamento."))?;
    STOP.store(false, Ordering::Release);
    let start = Instant::now();
    let _a = pin(path)?;
    let _b = pin(other)?;
    measure(path, other, start)
}
fn measure(path: &Path, other: &Path, start: Instant) -> io::Result<String> {
    let mut a = vec![0u8; MIB + 65536];
    let mut b = vec![0u8; MIB + 65536];
    let data = aligned(&mut a);
    let copy = aligned(&mut b);
    let mut seed = 0x6a09e667_f3bcc909u64;
    for x in data.chunks_exact_mut(8) {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        x.copy_from_slice(&seed.to_le_bytes());
    }
    let (wa, ra) = probe(path, data, copy, start)?;
    let (wb, rb) = probe(other, data, copy, start)?;
    let note = if path.components().next() == other.components().next() {
        "Mesma unidade lógica. "
    } else {
        ""
    };
    Ok(format!("COMPARAÇÃO DE ARMAZENAMENTO\n\nA   {}\nEscrita   {wa:.1} MiB/s     Leitura   {ra:.1} MiB/s\n\nB   {}\nEscrita   {wb:.1} MiB/s     Leitura   {rb:.1} MiB/s\n\nB em relação a A\nEscrita   {:+.1}%     Leitura   {:+.1}%\n\n{note}Amostra sequencial de 8 MiB por pasta, blocos de 1 MiB, sem cache do Windows. Velocidade instantânea sujeita ao cache do dispositivo e à carga do sistema.",path.display(),other.display(),100.0*(wb/wa-1.0),100.0*(rb/ra-1.0)))
}
pub fn compare(path: &Path, other: &Path) -> String {
    execute(path, other).unwrap_or_else(|e| format!("Comparação interrompida • {e}"))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_network_and_parent_paths() {
        for p in [r"\\host\dir", r"C:\..\dir", r"tmp", r"\\?\C:\tmp"] {
            assert!(pin(Path::new(p)).is_err());
        }
    }
    #[test]
    fn disposable_pair() {
        let root = std::env::temp_dir().join(format!(
            "opt-db-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&root).unwrap();
        let sub = root.join("b");
        std::fs::create_dir(&sub).unwrap();
        let p = sub.join("test.tmp");
        let h = scratch(&p).unwrap();
        assert!(scratch(&p).is_err());
        drop(h);
        assert!(!p.exists());
        // A sandbox can deny opening a profile ancestor. Still exercise both probes in the fresh fixture.
        let result = match execute(&root, &sub) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                measure(&root, &sub, Instant::now()).unwrap()
            }
            other => other.unwrap(),
        };
        assert!(result.contains("MiB/s"));
        cancel();
        assert!(check(Instant::now()).is_err());
        std::fs::remove_dir(sub).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
