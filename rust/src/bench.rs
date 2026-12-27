//! Short comparative microbenchmarks. No driver or persistent result files.
use std::{
    collections::VecDeque,
    fmt::Write as _,
    fs::{self, File, OpenOptions},
    hint::black_box,
    io::{self, Read, Seek, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MIB: usize = 1 << 20;
const BLOCKS: usize = 8;
const DELETE_ON_CLOSE: u32 = 0x04000000;
static STOP: AtomicBool = AtomicBool::new(false);
static RUN: Mutex<()> = Mutex::new(());
type Sample = [Option<f64>; 5];
#[derive(Default)]
struct History {
    count: u64,
    rows: VecDeque<Sample>,
}
impl History {
    fn record(&mut self, row: Sample) {
        self.count += 1;
        if self.rows.len() == 10 {
            self.rows.pop_front();
        }
        self.rows.push_back(row);
    }
}
static HISTORY: Mutex<History> = Mutex::new(History {
    count: 0,
    rows: VecDeque::new(),
});
pub fn cancel() {
    STOP.store(true, Ordering::Release);
}
fn stopped() -> bool {
    STOP.load(Ordering::Acquire)
}
const CANCELED: &str = "Benchmark cancelado. Resultados parciais descartados.";
fn check() -> io::Result<()> {
    if stopped() {
        Err(io::Error::other(CANCELED))
    } else {
        Ok(())
    }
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
}

fn check_volume(dir: &Path) -> io::Result<()> {
    let Some(Component::Prefix(p)) = dir.components().next() else {
        return Err(io::Error::other("TEMP não é local"));
    };
    let Prefix::Disk(d) = p.kind() else {
        return Err(io::Error::other("TEMP não é local"));
    };
    let root = [d as u16, 58, 92, 0];
    // SAFETY: root is a null-terminated drive name.
    if !dir.is_absolute()
        || unsafe { GetDriveTypeW(root.as_ptr()) } != 3
        || dir.components().any(|c| matches!(c, Component::ParentDir))
    {
        return Err(io::Error::other("TEMP requer uma unidade fixa local"));
    }
    for p in dir.ancestors().collect::<Vec<_>>().iter().rev() {
        let m = fs::symlink_metadata(p)?;
        if !m.is_dir() || m.file_attributes() & 0x400 != 0 {
            return Err(io::Error::other("TEMP redirecionado ou inválido"));
        }
    }
    let path: Vec<_> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // SAFETY: path and output remain alive, remaining fields are optional.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if available < 256 * MIB as u64 {
        return Err(io::Error::other("menos de 256 MiB livres"));
    }
    Ok(())
}

fn scratch(dir: &Path) -> io::Result<(File, PathBuf)> {
    check_volume(dir)?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let path = dir.join(format!("Optimize-test-{}-{nonce}.tmp", std::process::id()));
    // Never replace an existing file. Windows removes this specific object when its handle closes, including on error or process exit.
    let file = OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(DELETE_ON_CLOSE)
        .open(&path)?;
    Ok((file, path))
}

fn rate(work: usize, elapsed: Duration) -> f64 {
    work as f64 / elapsed.as_secs_f64().max(1e-9)
}
fn step(mut x: u64) -> u64 {
    x ^= x << 13;
    x ^= x >> 7;
    x ^ (x << 17)
}
fn cpu() -> f64 {
    let start = Instant::now();
    let mut x = black_box(0xa781_3142u64);
    let mut count = 0;
    for _ in 0..256 {
        if stopped() {
            break;
        }
        for _ in 0..100_000 {
            x = step(x);
        }
        black_box(x);
        count += 100_000;
        if start.elapsed() >= Duration::from_millis(80) {
            break;
        }
    }
    rate(count, start.elapsed()) / 1e6
}
fn memory(data: &[u8], dest: &mut [u8]) -> f64 {
    dest.copy_from_slice(data);
    let start = Instant::now();
    let mut count = 0;
    for _ in 0..32 {
        if stopped() {
            break;
        }
        black_box(&mut *dest).copy_from_slice(black_box(data));
        count += data.len();
        if start.elapsed() >= Duration::from_millis(80) {
            break;
        }
    }
    black_box(dest);
    rate(count, start.elapsed()) / MIB as f64
}

fn latency(f: &mut File, data: &[u8]) -> io::Result<f64> {
    const PAGE: usize = 4096;
    let mut buf = [0u8; PAGE];
    let mut seed = 0x5a9314u64;
    let mut micros = [0.0; 129];
    let total = Instant::now();
    for t in &mut micros {
        check()?;
        if total.elapsed() > Duration::from_secs(3) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "latência elevada"));
        }
        seed = step(seed);
        let pos = seed as usize % (data.len() / PAGE) * PAGE;
        let start = Instant::now();
        f.seek(io::SeekFrom::Start(pos as u64))?;
        f.read_exact(&mut buf)?;
        *t = start.elapsed().as_secs_f64() * 1e6;
        if buf != data[pos..pos + PAGE] {
            return Err(io::Error::other("conteúdo divergente"));
        }
    }
    micros.sort_unstable_by(f64::total_cmp);
    Ok(micros[micros.len() / 2])
}
fn disk(dir: &Path, data: &[u8], dest: &mut [u8]) -> io::Result<(f64, f64, f64)> {
    check()?;
    if data.len() < 4096 {
        return Err(io::Error::other("dados insuficientes"));
    }
    let (mut f, _) = scratch(dir)?;
    let start = Instant::now();
    for block in data.chunks(MIB) {
        check()?;
        if start.elapsed() > Duration::from_secs(3) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "gravação lenta"));
        }
        f.write_all(block)?;
    }
    check()?;
    f.sync_all()?;
    let write = rate(data.len(), start.elapsed()) / MIB as f64;
    f.rewind()?;
    let start = Instant::now();
    for block in dest.chunks_mut(MIB) {
        check()?;
        if start.elapsed() > Duration::from_secs(3) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "leitura lenta"));
        }
        f.read_exact(block)?;
    }
    let read = rate(data.len(), start.elapsed()) / MIB as f64;
    if data != dest {
        return Err(io::Error::other("conteúdo divergente na releitura"));
    }
    Ok((write, read, latency(&mut f, data)?))
}

pub fn report() -> String {
    let Ok(_guard) = RUN.try_lock() else {
        return "Benchmark já em andamento.".into();
    };
    STOP.store(false, Ordering::Release);
    let thermal = match crate::thermal::guard() {
        Ok(note) => note,
        Err(reason) => return reason,
    };
    let mut data = vec![0u8; BLOCKS * MIB];
    let mut dest = vec![0u8; data.len()];
    let mut seed = 0x9e3779b97f4a7c15;
    for block in data.chunks_mut(MIB) {
        if stopped() {
            return CANCELED.into();
        }
        for chunk in block.chunks_exact_mut(8) {
            seed = step(seed);
            chunk.copy_from_slice(&seed.to_le_bytes())
        }
    }
    let cpu_rate = cpu();
    if stopped() {
        return CANCELED.into();
    }
    let copy_rate = memory(&data, &mut dest);
    if stopped() {
        return CANCELED.into();
    }
    dest.fill(0);
    let dir = std::env::temp_dir();
    let mut out = String::from("BENCHMARK RÁPIDO   •   Comparação local\n\n");
    let (write, read, delay) = match disk(&dir, &data, &mut dest) {
        Ok((w, r, l)) => (Some(w), Some(r), Some(l)),
        Err(e) => {
            let _ = writeln!(out, "Disco indisponível • {e}\n");
            (None, None, None)
        }
    };
    if stopped() {
        return CANCELED.into();
    }
    let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let prev = history.rows.back().copied().unwrap_or([None; 5]);
    for (slot, (title, value, unit)) in prev.into_iter().zip([
        (
            "CPU • xorshift64 em uma thread",
            Some(cpu_rate),
            "milhões de iterações/s",
        ),
        (
            "Memória • cópia de blocos de 8 MiB",
            Some(copy_rate),
            "MiB/s",
        ),
        ("Gravação com sincronização", write, "MiB/s"),
        ("Releitura com cache", read, "MiB/s"),
        ("Latência com cache • mediana de 129 leituras aleatórias de 4 KiB, incluindo busca (menor é melhor)",delay,"µs"),
    ]) {
        if let Some(v) = value {
            let _ = write!(out, "{title}\n{v:.1} {unit}");
            if let Some(last) = slot.filter(|&n|n>0.0) {
                let _ = write!(out, "   ({:+.1}% vs. anterior)", 100.0 * (v / last - 1.0));
            }
            out.push_str("\n\n");
        }
    }
    crate::facts::stage([
        ("CPU", format!("{cpu_rate:.1} M/s")),
        ("RAM", format!("{copy_rate:.1} MiB/s")),
        (
            "Latência",
            delay.map_or_else(|| "—".into(), |n| format!("{n:.1} µs")),
        ),
    ]);
    history.record([Some(cpu_rate), Some(copy_rate), write, read, delay]);
    out.push_str("HISTÓRICO DA SESSÃO   •   Até 10 medições recentes\nCPU (M/s)  |  RAM, gravação e leitura (MiB/s)  |  Latência (µs)\n");
    for (i, row) in history.rows.iter().rev().enumerate() {
        let values = row.map(|v| v.map_or_else(|| "—".into(), |n| format!("{n:.1}")));
        let _ = writeln!(
            out,
            "#{}   {}",
            history.count - i as u64,
            values.join("   |   ")
        );
    }
    out.push('\n');
    let _ = writeln!(
        out,
        "Pasta temporária • {}\nArquivo de teste de 8 MiB com remoção automática ao fechar.\n",
        dir.display()
    );
    let _ = writeln!(out, "{thermal}\n");
    out.push_str("Execute novamente para comparar nesta sessão. A carga do sistema e os caches da CPU e do Windows afetam os resultados. A releitura pode vir da RAM. Este teste não mede a velocidade física isolada do disco.");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_network() {
        assert!(check_volume(Path::new(r"\\host\share")).is_err());
        assert!(check_volume(Path::new("relative")).is_err())
    }
    #[test]
    fn auto_cleanup() {
        let (f, p) = scratch(&std::env::temp_dir()).unwrap();
        assert!(File::open(&p).is_err());
        drop(f);
        assert!(!p.try_exists().unwrap())
    }
    #[test]
    fn roundtrip() {
        let _guard = RUN.lock().unwrap();
        STOP.store(false, Ordering::Release);
        let data = vec![37; 4096];
        let mut out = vec![0; 4096];
        let (w, r, l) = disk(&std::env::temp_dir(), &data, &mut out).unwrap();
        assert_eq!(out, data);
        assert!(w > 0.0 && r > 0.0 && l.is_finite() && l >= 0.0)
    }
    #[test]
    fn bounded_history() {
        let mut h = History::default();
        for i in 1..=30 {
            h.record([Some(i as f64); 5]);
        }
        assert_eq!(h.count, 30);
        assert_eq!(h.rows.len(), 10);
        assert_eq!(h.rows[0][0], Some(21.0));
    }
    #[test]
    fn canceled_disk_is_skipped() {
        let _guard = RUN.lock().unwrap();
        cancel();
        let result = disk(&std::env::temp_dir(), &[0; 4096], &mut [0; 4096]);
        STOP.store(false, Ordering::Release);
        assert_eq!(result.unwrap_err().to_string(), CANCELED);
    }
    #[test]
    fn rates() {
        assert_eq!(rate(100, Duration::from_millis(500)), 200.0)
    }
}
