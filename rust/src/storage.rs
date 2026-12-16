//! Logical file sizes, never opening file contents. History belongs to Optimize.
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    fs,
    io::{self, Read, Write},
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path, PathBuf, Prefix},
    time::{SystemTime, UNIX_EPOCH},
};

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

fn free_space(path: &Path) -> Option<(u64, u64)> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let (mut available, mut total) = (0, 0);
    // SAFETY: nul-terminated path and valid writable output pointers.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut available,
            &mut total,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && total != 0).then_some((available, total))
}

fn plain_dir(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0)
}

fn local_drive(path: &Path) -> io::Result<()> {
    if let Some(Component::Prefix(prefix)) = path.components().next() {
        if let Prefix::Disk(letter) = prefix.kind() {
            let drive = [letter as u16, 58, 92, 0];
            // SAFETY: drive is a nul-terminated drive root. Only removable,
            // fixed, optical and RAM disks are eligible.
            if matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3 | 5 | 6) {
                return Ok(());
            }
        }
    }
    Err(io::Error::other(
        "selecione uma unidade local, sem caminhos UNC ou de rede",
    ))
}

fn checked_dir(path: &Path, create: bool) -> io::Result<PathBuf> {
    let path = std::path::absolute(path)?;
    local_drive(&path)?;
    for p in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        if create
            && matches!(fs::symlink_metadata(p), Err(e) if e.kind() == io::ErrorKind::NotFound)
        {
            fs::create_dir(p)?;
        }
        if !plain_dir(p) {
            return Err(io::Error::other("pasta inválida ou redirecionada"));
        }
    }
    Ok(path)
}

type Sizes = BTreeMap<String, u64>;
#[derive(Default)]
struct Scan {
    sizes: Sizes,
    largest: BinaryHeap<Reverse<(u64, PathBuf)>>,
    age: AgeReview,
    files: u64,
    errors: u64,
    links: u64,
}

const OLD_DAYS: u64 = 180;
const LARGE_BYTES: u64 = 100 * 1024 * 1024;
const GROUP_LIMIT: usize = 4096;

#[derive(Default)]
struct AgeReview {
    // Minimum age among every observed member, including directories.
    // Keep the lexicographically first groups so parallel merge order is irrelevant.
    youngest: BTreeMap<String, u64>,
    limited: bool,
    files: BinaryHeap<Reverse<(u64, PathBuf, u64)>>,
}

impl AgeReview {
    fn note(&mut self, group: &str, days: u64) {
        if group == "." {
            return;
        }
        if let Some(current) = self.youngest.get_mut(group) {
            *current = (*current).min(days);
            return;
        }
        if self.youngest.len() >= GROUP_LIMIT {
            self.limited = true;
            if self
                .youngest
                .last_key_value()
                .is_some_and(|(key, _)| group >= key.as_str())
            {
                return;
            }
            self.youngest.pop_last();
        }
        self.youngest.insert(group.to_owned(), days);
    }
    fn file(&mut self, bytes: u64, path: PathBuf, days: u64) {
        if days < OLD_DAYS || bytes < LARGE_BYTES {
            return;
        }
        self.files.push(Reverse((bytes, path, days)));
        if self.files.len() > 10 {
            self.files.pop();
        }
    }
    fn merge(&mut self, other: Self) {
        self.limited |= other.limited;
        for (group, days) in other.youngest {
            self.note(&group, days);
        }
        for Reverse((bytes, path, days)) in other.files {
            self.file(bytes, path, days);
        }
    }
    fn summary(self, sizes: &Sizes, partial: bool) -> String {
        let mut out=format!("\nREVISÃO • pelo menos {OLD_DAYS} dias sem modificação\nA data de modificação não informa o último uso nem comprova abandono. Confira antes de remover qualquer item.\n\nSUBPASTAS PARA REVISÃO\n");
        if partial {
            out.push_str(
                "Análise incompleta. Não foi possível avaliar a inatividade das pastas.\n",
            );
        } else {
            if self.limited {
                out.push_str("Limite de 4.096 grupos atingido. A seleção pode estar incompleta.\n");
            }
            let mut top = BinaryHeap::new();
            for (key, days) in self.youngest {
                let bytes = sizes.get(&key).copied().unwrap_or(0);
                if days >= OLD_DAYS && bytes > 0 {
                    top.push(Reverse((bytes, key, days)));
                    if top.len() > 10 {
                        top.pop();
                    }
                }
            }
            if top.is_empty() {
                out.push_str("Nenhuma candidata encontrada.\n");
            }
            for Reverse((bytes, key, days)) in top.into_sorted_vec() {
                out.push_str(&format!("{}   •   {days} dias   •   {key}\n", size(bytes)));
            }
        }
        out.push_str("\nMAIORES ARQUIVOS SEM MODIFICAÇÕES RECENTES • a partir de 100 MiB\n");
        if self.files.is_empty() {
            out.push_str("Nenhum arquivo encontrado com esses critérios.\n");
        }
        for Reverse((bytes, path, days)) in self.files.into_sorted_vec() {
            out.push_str(&format!(
                "{}   •   {days} dias   •   {}\n",
                size(bytes),
                path.display()
            ));
        }
        out
    }
}

pub static CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const HELP:&str="Exemplo: .zip min:100 dias:30\r\nDigite parte do nome, tamanho mínimo em MiB (min:) ou dias desde a última modificação (dias:). Combine os filtros em qualquer ordem.";
fn filters(query: &str) -> Option<(String, u64, u64)> {
    if query.trim().is_empty() || query.len() > 1024 {
        return None;
    }
    let (mut minimum, mut days) = (None, None);
    let mut words = vec![];
    let lower = query.to_lowercase();
    for token in lower.split_whitespace() {
        match token.split_once(':') {
            Some(("min", value)) if minimum.is_none() => {
                minimum = Some(value.parse::<u64>().ok()?.checked_mul(1048576)?)
            }
            Some(("dias", value)) if days.is_none() => days = Some(value.parse::<u64>().ok()?),
            Some(_) => return None,
            None => words.push(token),
        }
    }
    Some((words.join(" "), minimum.unwrap_or(0), days.unwrap_or(0)))
}

pub fn search(path: &Path, query: &str) -> String {
    let Some((needle, minimum, days)) = filters(query) else {
        return HELP.into();
    };
    let root = match checked_dir(path, false) {
        Ok(p) => p,
        Err(e) => return format!("Pasta indisponível: {e}"),
    };
    let mut stack = vec![root];
    let now = SystemTime::now();
    let (mut seen, mut found, mut skipped, mut bytes) = (0, 0, 0, 0usize);
    let mut text = String::new();
    let mut status = "";
    let cancelled = || CANCEL.load(std::sync::atomic::Ordering::Relaxed);
    'walk: while let Some(dir) = stack.pop() {
        if cancelled() {
            return "Pesquisa cancelada.".into();
        }
        if !plain_dir(&dir) {
            skipped += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            skipped += 1;
            continue;
        };
        for item in entries {
            if cancelled() {
                return "Pesquisa cancelada.".into();
            }
            if seen >= 250_000
                || bytes >= 16 * 1024 * 1024
                || found >= 100
                || text.len() >= 256 * 1024
            {
                status="Pesquisa parcial. Limite atingido. Refine os filtros ou selecione uma subpasta.\r\n";
                break 'walk;
            }
            seen += 1;
            let Ok(entry) = item else {
                skipped += 1;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                skipped += 1;
                continue;
            };
            if meta.file_attributes() & 0x400 != 0 {
                skipped += 1;
                continue;
            }
            if meta.is_dir() {
                let p = entry.path();
                bytes += p.as_os_str().len();
                stack.push(p);
                continue;
            }
            if !meta.is_file()
                || meta.len() < minimum
                || !entry
                    .file_name()
                    .to_string_lossy()
                    .to_lowercase()
                    .contains(&needle)
            {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                skipped += 1;
                continue;
            };
            let age = now.duration_since(modified).unwrap_or_default().as_secs() / 86400;
            if age < days {
                continue;
            }
            found += 1;
            text.push_str(&format!(
                "{}   •   {} d   •   {}\r\n",
                size(meta.len()),
                age,
                entry.path().display()
            ));
        }
    }
    format!("{found} resultado(s) • {seen} entradas • {skipped} ignoradas\r\n{status}{HELP}\r\n\r\n{text}")
}

fn scan(root: &Path, ignore: &Path) -> Scan {
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    walk(
        root,
        ignore,
        vec![(root.to_owned(), String::from("."))],
        workers,
    )
}

type Job = (PathBuf, String);

impl Scan {
    fn rank(&mut self, n: u64, path: PathBuf) {
        self.largest.push(Reverse((n, path)));
        if self.largest.len() > 10 {
            self.largest.pop();
        }
    }
    fn merge(&mut self, other: Scan) {
        self.age.merge(other.age);
        self.files += other.files;
        self.errors += other.errors;
        self.links += other.links;
        for (key, bytes) in other.sizes {
            *self.sizes.entry(key).or_default() += bytes;
        }
        for Reverse((n, path)) in other.largest {
            self.rank(n, path);
        }
    }
}

fn walk(root: &Path, ignore: &Path, todo: Vec<Job>, workers: usize) -> Scan {
    traverse(root, ignore, todo, workers, None)
}

fn traverse(
    root: &Path,
    ignore: &Path,
    mut todo: Vec<Job>,
    workers: usize,
    review: Option<SystemTime>,
) -> Scan {
    let mut s = Scan::default();
    while !todo.is_empty() {
        if CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
            return s;
        }
        // Split only a broad frontier. Workers traverse each subtree serially
        // and keep independent counters. The caller participates in the pool.
        if workers > 1 && todo.len() >= 16 {
            let jobs = std::sync::Mutex::new(todo);
            let consume = || {
                let mut local = Scan::default();
                while !CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
                    let job = jobs.lock().unwrap_or_else(|e| e.into_inner()).pop();
                    let Some(job) = job else { break };
                    local.merge(traverse(root, ignore, vec![job], 1, review));
                }
                local
            };
            std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for _ in 1..workers.min(4) {
                    if let Ok(h) = std::thread::Builder::new().spawn_scoped(scope, consume) {
                        handles.push(h);
                    }
                }
                s.merge(consume());
                for h in handles {
                    match h.join() {
                        Ok(result) => s.merge(result),
                        Err(_) => s.errors += 1,
                    }
                }
            });
            return s;
        }
        let Some((dir, group)) = todo.pop() else {
            break;
        };
        if !plain_dir(&dir) {
            s.errors += 1;
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            s.errors += 1;
            continue;
        };
        for item in entries {
            if CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
                return s;
            }
            let Ok(entry) = item else {
                s.errors += 1;
                continue;
            };
            let Ok(meta) = entry.metadata() else {
                s.errors += 1;
                continue;
            };
            if meta.file_attributes() & 0x400 != 0 {
                s.links += 1;
                if review.is_some() {
                    s.age.note(&group, 0);
                }
                continue;
            }
            // Unknown, invalid or future timestamps must never make a folder appear stale.
            let days = review
                .and_then(|now| {
                    meta.modified()
                        .ok()
                        .filter(|t| *t > UNIX_EPOCH)
                        .and_then(|t| now.duration_since(t).ok())
                })
                .map_or(0, |d| d.as_secs() / 86400);
            if meta.is_dir() {
                if entry.path() == ignore {
                    continue;
                }
                let key = if dir == root {
                    entry.file_name().to_string_lossy().into_owned()
                } else {
                    group.clone()
                };
                if review.is_some() {
                    s.age.note(&key, days);
                }
                todo.push((entry.path(), key));
            } else if meta.is_file() {
                if review.is_some() {
                    s.age.note(&group, days);
                    if days >= OLD_DAYS && meta.len() >= LARGE_BYTES {
                        s.age.file(meta.len(), entry.path(), days);
                    }
                }
                s.files += 1;
                *s.sizes.entry(group.clone()).or_default() += meta.len();
                if s.largest.len() < 10
                    || s.largest
                        .peek()
                        .is_some_and(|Reverse((n, _))| meta.len() >= *n)
                {
                    s.rank(meta.len(), entry.path());
                }
            }
        }
    }
    s
}

#[derive(Default)]
struct History {
    samples: Vec<(u64, u64)>,
    sizes: Sizes,
    created: BTreeMap<u64, u64>,
}

const LIMIT: usize = 4 * 1024 * 1024;
fn invalid() -> io::Error {
    io::Error::other("histórico inválido ou grande demais")
}

fn load(file: &Path, header: &str) -> io::Result<History> {
    let mut h = History::default();
    match fs::symlink_metadata(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(h),
        Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => (),
        _ => return Err(invalid()),
    }
    let mut data = String::new();
    fs::File::open(file)?
        .take(LIMIT as u64 + 1)
        .read_to_string(&mut data)?;
    let mut lines = data.lines();
    if data.len() > LIMIT || lines.next() != Some(header) || !data.ends_with('\n') {
        return Err(invalid());
    }
    for line in lines {
        let (kind, pair) = line.split_once('\t').ok_or_else(invalid)?;
        let (value, name) = pair.split_once('\t').ok_or_else(invalid)?;
        let n = value.parse().map_err(|_| invalid())?;
        match kind {
            "S" if h.samples.len() < 30 => {
                h.samples.push((n, name.parse().map_err(|_| invalid())?))
            }
            "D" if !name.is_empty() => {
                if h.sizes.insert(name.to_owned(), n).is_some() {
                    return Err(invalid());
                }
            }
            "F" if h.created.len() < 10 => {
                let key = name.parse().map_err(|_| invalid())?;
                if h.created.insert(key, n).is_some() {
                    return Err(invalid());
                }
            }
            _ => return Err(invalid()),
        }
    }
    if h.samples.is_empty() {
        return Err(invalid());
    }
    Ok(h)
}

fn save(
    file: &Path,
    header: &str,
    samples: &[(u64, u64)],
    sizes: &Sizes,
    created: &BTreeMap<u64, u64>,
) -> io::Result<()> {
    let mut data = format!("{header}\n");
    for (t, n) in samples {
        data.push_str(&format!("S\t{t}\t{n}\n"));
    }
    for (id, t) in created {
        data.push_str(&format!("F\t{t}\t{id}\n"));
    }
    for (key, n) in sizes {
        if key.contains(['\r', '\n']) {
            return Err(invalid());
        }
        data.push_str(&format!("D\t{n}\t{key}\n"));
        if data.len() > LIMIT {
            return Err(invalid());
        }
    }
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)?;
    out.write_all(data.as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(tmp, file)
}

// Keep the most recent measurement in each UTC hour. Repeated manual refreshes
// should not displace a day of observations from the 30-slot history.
fn hourly(samples: &[(u64, u64)], now: u64, free: u64) -> Option<Vec<(u64, u64)>> {
    let mut observations: Vec<(u64, u64)> = Vec::with_capacity(31);
    for (time, bytes) in samples.iter().copied().chain([(now, free)]) {
        if let Some((last_time, last_free)) = observations.last_mut() {
            if time < *last_time {
                return None;
            }
            if time / 3600 == *last_time / 3600 {
                *last_time = time;
                *last_free = bytes;
                continue;
            }
        }
        observations.push((time, bytes));
    }
    if observations.len() > 30 {
        observations.drain(..observations.len() - 30);
    }
    Some(observations)
}

fn largest_drop(samples: &[(u64, u64)]) -> Option<(u64, u64, u64)> {
    samples
        .windows(2)
        .filter_map(|w| {
            let [(start, a), (end, b)] = w else {
                return None;
            };
            let loss = a.checked_sub(*b)?;
            (*end > *start && loss > 0).then_some((*start, *end, loss))
        })
        .max_by_key(|x| x.2)
}

#[test]
fn drop_ignores_gains_and_invalid_intervals() {
    assert_eq!(
        largest_drop(&[(0, 30), (1, 10), (2, 60), (4, 20)]),
        Some((2, 4, 40))
    );
    assert_eq!(largest_drop(&[(4, 90), (4, 20), (5, 25)]), None);
}
#[test]
fn pause_projection_when_recent_decline_stops() {
    let d = 86400;
    for last in [50, 55] {
        assert_eq!(
            forecast(&[
                (0, 100),
                (d, 80),
                (2 * d, 60),
                (3 * d, 50),
                (4 * d, 50),
                (5 * d, last)
            ]),
            None
        );
    }
}

fn forecast(samples: &[(u64, u64)]) -> Option<f64> {
    let (start, first) = *samples.first()?;
    let (end, last) = *samples.last()?;
    if samples.windows(2).rev().take(2).all(|w| w[1].1 >= w[0].1) {
        return None;
    }
    let span = end.checked_sub(start)?;
    if samples.len() < 3 || span < 86400 || last == 0 || last >= first {
        return None;
    }
    // Theil–Sen slope over at most 435 pairs. A single step down followed
    // by a plateau is not evidence of sustained consumption.
    if samples.windows(2).filter(|w| w[1].1 < w[0].1).count() < 2 {
        return None;
    }
    let mut rates = Vec::new();
    for (i, &(time, bytes)) in samples.iter().enumerate() {
        for &(later, remaining) in &samples[i + 1..] {
            if later <= time {
                return None;
            }
            let loss = i128::from(bytes) - i128::from(remaining);
            rates.push(loss as f64 / (later - time) as f64);
        }
    }
    rates.sort_unstable_by(f64::total_cmp);
    let rate = (rates[(rates.len() - 1) / 2] + rates[rates.len() / 2]) / 2.;
    if rate <= 0. {
        return None;
    }
    Some(last as f64 / rate / 86400.)
}

fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB"] {
        if n < 1024. {
            return format!("{n:.1} {unit}");
        }
        n /= 1024.;
    }
    format!("{n:.2} TiB")
}

fn trend(samples: &[(u64, u64)]) -> String {
    let Some(min) = samples.iter().map(|p| p.1).min() else {
        return String::new();
    };
    let max = samples.iter().map(|p| p.1).max().unwrap_or(min);
    if min == max {
        return format!("Estável em {}\n", size(min));
    }
    let blocks = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let bars: String = samples
        .iter()
        .map(|&(_, n)| blocks[(((n - min) as u128 * 7) / (max - min) as u128) as usize])
        .collect();
    format!(
        "Antes  {bars}  Agora   •   mín. {}   máx. {}\n",
        size(min),
        size(max)
    )
}

fn path_id(path: &Path) -> u64 {
    path.as_os_str()
        .encode_wide()
        .fold(14695981039346656037u64, |a, b| {
            (a ^ b as u64).wrapping_mul(1099511628211)
        })
}

fn changes(previous: &History, current: &Scan, free: u64) -> io::Result<String> {
    let Some(&(_, last_free)) = previous.samples.last() else {
        return Ok(String::new());
    };
    let sum = |sizes: &Sizes| {
        sizes
            .values()
            .try_fold(0u64, |sum, &value| sum.checked_add(value))
            .ok_or_else(invalid)
    };
    let mut summary = format!(
        "\nVARIAÇÃO DESDE A ÚLTIMA ANÁLISE COMPLETA\nEspaço livre da unidade: {}\n",
        delta(last_free, free)
    );
    if current.errors == 0 {
        let before = sum(&previous.sizes)?;
        let after = sum(&current.sizes)?;
        summary.push_str(&format!(
            "Tamanho total da pasta: {} ({} → {})\n",
            delta(before, after),
            size(before),
            size(after)
        ));
    } else {
        summary.push_str("Variação da pasta indisponível por falhas de acesso.\n");
    }
    Ok(summary)
}

fn rapid_drop(samples: &[(u64, u64)], now: u64, free: u64) -> Option<String> {
    if samples.iter().any(|&(time, _)| time > now) {
        return None;
    }
    // Compare against the most recent peak retained in the rolling window.
    let &(peak_time, peak_free) = samples
        .iter()
        .filter(|&&(time, _)| now - time <= 86_400)
        .max_by_key(|&&(time, bytes)| (bytes, time))?;
    let elapsed = now - peak_time;
    let lost = peak_free.checked_sub(free)?;
    if lost < 2 * 1024 * 1024 * 1024 {
        return None;
    }
    let interval = if elapsed == 0 {
        "menos de 1 s".to_string()
    } else {
        format!(
            "{} h {} min {} s",
            elapsed / 3600,
            elapsed / 60 % 60,
            elapsed % 60
        )
    };
    Some(format!(
        "ALERTA • O espaço livre da unidade caiu {} em {interval}. A causa ainda é desconhecida.\n",
        size(lost)
    ))
}

// Partial scans can measure volume space, but never replace directory totals.
fn space_series<'a>(
    complete: &'a [(u64, u64)],
    partial: &'a [(u64, u64)],
) -> io::Result<&'a [(u64, u64)]> {
    for samples in [complete, partial] {
        if samples.windows(2).any(|w| w[0].0 >= w[1].0) {
            return Err(invalid());
        }
    }
    Ok(
        if partial.last().map(|v| v.0) > complete.last().map(|v| v.0) {
            partial
        } else {
            complete
        },
    )
}
#[test]
fn partial_history_order() {
    let full = [(100, 50)];
    let partial = [(100, 50), (3700, 30)];
    assert_eq!(space_series(&full, &partial).unwrap(), partial);
    assert_eq!(space_series(&[], &partial).unwrap(), partial);
    assert_eq!(space_series(&full, &[(100, 0)]).unwrap(), full);
    assert_eq!(space_series(&full, &[(99, 0)]).unwrap(), full);
    assert!(space_series(&full, &[(101, 0), (99, 2)]).is_err());
}
fn monitor(root: &Path, history: &Path, s: &Scan, text: &mut String) -> io::Result<()> {
    let (free, total) = free_space(root).ok_or_else(io::Error::last_os_error)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    text.push_str(&format!(
        "Disponível na unidade: {} de {}\n",
        size(free),
        size(total)
    ));
    if free < total / 10 {
        text.push_str("ALERTA • menos de 10% disponível\n");
    }
    let id = path_id(root);
    let header = format!("Optimize 4 v1 {:?}", root);
    let file = checked_dir(history, true)?.join(format!("storage-{id:016x}.dat"));
    let mut previous = load(&file, &header)?;
    let side = file.with_extension("space");
    let space_header = format!("Optimize space v1 {:?}", root);
    let partial = match load(&side, &space_header) {
        Ok(data) if data.sizes.is_empty() && data.created.is_empty() => Some(data),
        _ => {
            text.push_str("Histórico parcial inválido. Arquivo preservado, usando apenas análises completas.\n");
            None
        }
    };
    let history_samples = space_series(
        &previous.samples,
        partial.as_ref().map_or(&[], |h| h.samples.as_slice()),
    )?;
    let Some(observations) = hourly(history_samples, now, free) else {
        text.push_str("Datas fora de ordem. Verifique o relógio do Windows. Histórico preservado e projeção suspensa.\n");
        return Ok(());
    };
    if let Some(&(last, _)) = history_samples.last() {
        let delta = now - last;
        text.push_str(&format!(
            "Intervalo desde a última leitura salva: {delta} s.\n"
        ));
        if delta > 10800 {
            text.push_str("Lacuna de amostragem acima de 3 h. Não há medições intermediárias.\n");
        }
    }
    if let Some(alert) = rapid_drop(history_samples, now, free) {
        text.push_str(&alert);
    }
    text.push_str(&changes(&previous, s, free)?);
    let mut created = BTreeMap::new();
    if s.errors > 0 {
        text.push_str("Análise parcial. A referência de pastas não será alterada.\n");
    } else if !previous.samples.is_empty() {
        let mut growth: Vec<_> = s
            .sizes
            .iter()
            .map(|(key, n)| {
                (
                    n.saturating_sub(*previous.sizes.get(key).unwrap_or(&0)),
                    key,
                )
            })
            .filter(|(n, _)| *n > 0)
            .collect();
        growth.sort_unstable_by_key(|x| Reverse(x.0));
        text.push_str("\nCRESCIMENTO DESDE A ÚLTIMA ANÁLISE\n");
        if growth.is_empty() {
            text.push_str("Sem aumento detectado.\n");
        }
        for (n, key) in growth.iter().take(10) {
            text.push_str(&format!("+{}   {key}\n", size(*n)));
        }
        let mut reductions: Vec<_> = previous
            .sizes
            .iter()
            .filter_map(|(key, n)| {
                let diff = n.saturating_sub(*s.sizes.get(key).unwrap_or(&0));
                (diff > 0).then_some((diff, key))
            })
            .collect();
        reductions.sort_unstable_by_key(|x| Reverse(x.0));
        if !reductions.is_empty() {
            text.push_str("\nREDUÇÕES DESDE A ÚLTIMA ANÁLISE\n");
            for (n, key) in reductions.iter().take(10) {
                text.push_str(&format!("-{}   {key}\n", size(*n)));
            }
        }
    } else {
        text.push_str("Primeira análise desta pasta. Repita para comparar.\n");
    }
    if s.errors == 0 {
        // Only retain path fingerprints and creation times for the current top ten.
        for Reverse((_, path)) in &s.largest {
            let Ok(meta) = fs::symlink_metadata(path) else {
                continue;
            };
            if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.creation_time() == 0 {
                continue;
            }
            let key = path_id(path);
            let stamp = meta.creation_time();
            if previous.created.get(&key).is_some_and(|&old| stamp > old) {
                text.push_str(&format!(
                    "Possível recriação (data de criação mudou): {}\n",
                    path.display()
                ));
            }
            created.insert(key, stamp);
        }
    }
    previous.samples = observations;
    text.push_str("\nESPAÇO LIVRE • última medição de cada hora com análise\n");
    if previous.samples.len() > 1 {
        text.push_str(&trend(&previous.samples));
    }
    for (t, n) in previous.samples.iter().rev().take(5) {
        text.push_str(&format!(
            "há {} min   {}\n",
            now.saturating_sub(*t) / 60,
            size(*n)
        ));
    }
    if let Some((start, end, loss)) = largest_drop(&previous.samples) {
        text.push_str(&format!(
            "Maior queda entre medições da unidade    {} em {} min, entre {} e {} min atrás.\n",
            size(loss),
            (end - start).div_ceil(60),
            now.saturating_sub(start) / 60,
            now.saturating_sub(end) / 60
        ));
    }
    let recent = continuous(&previous.samples);
    if recent.len() != previous.samples.len() {
        text.push_str("Projeção considera somente a série após a última lacuna superior a 3 h.\n");
    }
    if let Some(days) = forecast(recent) {
        text.push_str(&format!(
            "Consumo líquido estimado    {}/dia, com {} medições em {} h.\n",
            size((free as f64 / days).round() as u64),
            recent.len(),
            (now - recent[0].0) / 3600
        ));
        text.push_str(&format!(
            "Se a tendência da unidade continuar, o espaço pode acabar em aproximadamente {days:.1} dias.\n"
        ));
    } else {
        text.push_str("A projeção requer queda persistente e medições em pelo menos 3 horas distintas ao longo de 24 h ou mais.\n");
    }
    if s.errors > 0 {
        if partial.is_none() {
            return Err(invalid());
        }
        save(
            &side,
            &space_header,
            &previous.samples,
            &Sizes::new(),
            &BTreeMap::new(),
        )?;
        text.push_str("Somente o espaço livre foi salvo. Última análise completa preservada.\n");
        return Ok(());
    }
    save(&file, &header, &previous.samples, &s.sizes, &created)
}

/// Explorer is independent of the monitor and does not create snapshots.
pub fn explore(path: &Path) -> String {
    let root = match checked_dir(path, false) {
        Ok(p) => p,
        Err(e) => return format!("Não foi possível analisar: {e}"),
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let s = traverse(
        &root,
        Path::new(""),
        vec![(root.clone(), ".".into())],
        workers,
        Some(SystemTime::now()),
    );
    if CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
        return "Análise cancelada. Histórico preservado.".into();
    }
    let total: u64 = s.sizes.values().sum();
    let mut text = format!("{}\n{} em {} arquivos (tamanho lógico)\n{} inacessíveis • {} links ou pontos de nova análise ignorados\n",root.display(),size(total),s.files,s.errors,s.links);
    if s.errors > 0 {
        text.push_str("Análise parcial. O total inclui somente arquivos acessíveis.\n");
    }
    let review = s.age.summary(&s.sizes, s.errors > 0);
    let mut folders: Vec<_> = s.sizes.into_iter().collect();
    folders.sort_unstable_by_key(|x| Reverse(x.1));
    text.push_str("\nOCUPAÇÃO • ponto indica arquivos na raiz\n");
    let mut covered = 0;
    for (key, n) in folders.iter().take(15) {
        covered += *n;
        let pct = *n as f64 * 100. / total.max(1) as f64;
        let bar = "█".repeat((pct / 5.).round() as usize);
        text.push_str(&format!("{pct:.1}%   {}   {key}   {bar}\n", size(*n)));
    }
    if folders.len() > 15 {
        text.push_str(&format!("Outros grupos: {}\n", size(total - covered)));
    }
    text.push_str("\nMAIORES ARQUIVOS\n");
    for Reverse((n, p)) in s.largest.into_sorted_vec() {
        text.push_str(&format!("{}   {}\n", size(n), p.display()));
    }
    text.push_str(&review);
    text.replace('\n', "\r\n")
}

fn delta(a: u64, b: u64) -> String {
    if a == b {
        return "0 B".into();
    }
    format!("{}{}", if b > a { "+" } else { "-" }, size(a.abs_diff(b)))
}

/// Compare independent local scans without creating or reading history.
pub fn compare(path: &Path, other: &Path) -> String {
    if !path.is_absolute() || !other.is_absolute() {
        return "Informe dois caminhos locais completos e clique em Comparar.".into();
    }
    let cancelled = || CANCEL.load(std::sync::atomic::Ordering::Relaxed);
    const STOP: &str = "Comparação cancelada.";
    if cancelled() {
        return STOP.into();
    }
    let a = match checked_dir(path, false) {
        Ok(p) => p,
        Err(e) => return format!("Pasta A indisponível: {e}"),
    };
    let b = match checked_dir(other, false) {
        Ok(p) => p,
        Err(e) => return format!("Pasta B indisponível: {e}"),
    };
    let left = scan(&a, Path::new(""));
    if cancelled() {
        return STOP.into();
    }
    let right = scan(&b, Path::new(""));
    if cancelled() {
        return STOP.into();
    }
    let mut text = String::from("COMPARAÇÃO • tamanho lógico dos arquivos acessíveis\r\n");
    for (label, p, s) in [("A", &a, &left), ("B", &b, &right)] {
        let capacity = free_space(p)
            .map(|(free, total)| format!("{} de {}", size(free), size(total)))
            .unwrap_or_else(|| "indisponível".into());
        text.push_str(&format!("\r\n{label}   {}\r\n{} em {} arquivos • livre na unidade: {capacity}\r\n{} inacessíveis • {} links ignorados\r\n",p.display(),size(s.sizes.values().sum()),s.files,s.errors,s.links));
    }
    if left.errors > 0 || right.errors > 0 {
        text.push_str("\r\nComparação parcial. Falhas de acesso podem alterar as diferenças.\r\n");
    }
    text.push_str(&format!(
        "\r\nDiferença total (B − A): {}\r\n",
        delta(left.sizes.values().sum(), right.sizes.values().sum())
    ));
    let mut top = BinaryHeap::new();
    let mut count = 0;
    for key in left
        .sizes
        .keys()
        .chain(right.sizes.keys().filter(|k| !left.sizes.contains_key(*k)))
    {
        if cancelled() {
            return STOP.into();
        }
        let x = left.sizes.get(key).copied().unwrap_or_default();
        let y = right.sizes.get(key).copied().unwrap_or_default();
        if x != y {
            count += 1;
            top.push(Reverse((x.abs_diff(y), key, x, y)));
            if top.len() > 25 {
                top.pop();
            }
        }
    }
    if count == 0 {
        text.push_str(
            "Sem diferenças de tamanho por grupo. O conteúdo dos arquivos não foi comparado.\r\n",
        );
    } else {
        text.push_str(&format!("\r\n{} de {count} diferenças por nome exato de subpasta • ponto indica arquivos na raiz\r\n",top.len()));
        for Reverse((_, key, x, y)) in top.into_sorted_vec() {
            text.push_str(&format!(
                "{}   {key}   •   A {}   →   B {}\r\n",
                delta(x, y),
                size(x),
                size(y)
            ));
        }
    }
    text
}

pub fn report(path: &Path, history: &Path) -> String {
    let root = match checked_dir(path, false) {
        Ok(p) => p,
        Err(e) => return format!("Não foi possível analisar: {e}"),
    };
    let history = std::path::absolute(history).unwrap_or_else(|_| history.to_owned());
    let s = scan(&root, &history);
    if CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
        return "Análise cancelada. Histórico preservado.".into();
    }
    let mut text = format!("{}\n{} em {} arquivos (tamanho lógico)\n{} inacessíveis • {} links ou pontos de nova análise ignorados\n",root.display(),size(s.sizes.values().sum()),s.files,s.errors,s.links);
    if let Err(e) = monitor(&root, &history, &s, &mut text) {
        text.push_str(&format!("Histórico não salvo: {e}\n"));
    }
    if s.errors > 0 {
        text.push_str("Análise parcial. Falhas de acesso podem distorcer comparações.\n");
    }
    let mut folders: Vec<_> = s.sizes.into_iter().collect();
    folders.sort_unstable_by_key(|x| Reverse(x.1));
    text.push_str("\nMAIORES PASTAS • ponto indica arquivos na raiz\n");
    for (key, n) in folders.iter().take(10) {
        text.push_str(&format!("{}   {key}\n", size(*n)));
    }
    text.push_str("\nMAIORES ARQUIVOS\n");
    for Reverse((n, p)) in s.largest.into_sorted_vec() {
        text.push_str(&format!("{}   {}\n", size(n), p.display()));
    }
    text.replace('\n', "\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recent_descendants_and_missing_dates_exclude_folders() {
        let mut a = AgeReview::default();
        let mut b = AgeReview::default();
        let mut sizes = Sizes::new();
        for key in ["old-data", "recent-data", "unknown-data"] {
            a.note(key, OLD_DAYS);
            sizes.insert(key.to_owned(), 10);
        }
        b.note("recent-data", OLD_DAYS - 1);
        b.note("unknown-data", 0);
        a.merge(b);
        let text = a.summary(&sizes, false);
        assert!(
            text.contains("old-data")
                && !text.contains("recent-data")
                && !text.contains("unknown-data")
        );
        let mut partial = AgeReview::default();
        partial.note("old-data", OLD_DAYS);
        assert!(!partial.summary(&sizes, true).contains("old-data"));
    }
    #[test]
    fn age_review_is_bounded_and_deterministic() {
        let mut a = AgeReview::default();
        let mut b = AgeReview::default();
        for i in 0..GROUP_LIMIT + 2 {
            a.note(&format!("dir{i}"), OLD_DAYS);
            b.note(&format!("dir{}", GROUP_LIMIT + 1 - i), OLD_DAYS);
        }
        assert!(a.limited && b.limited);
        assert_eq!(a.youngest.len(), GROUP_LIMIT);
        assert_eq!(a.youngest, b.youngest);
        a.file(LARGE_BYTES - 1, "small".into(), OLD_DAYS);
        a.file(LARGE_BYTES, "new".into(), OLD_DAYS - 1);
        assert!(a.files.is_empty());
        for i in 0..15 {
            a.file(LARGE_BYTES, format!("a{i}").into(), OLD_DAYS);
            b.file(LARGE_BYTES, format!("a{}", 14 - i).into(), OLD_DAYS);
        }
        assert_eq!(a.files.len(), 10);
        assert_eq!(a.files.into_sorted_vec(), b.files.into_sorted_vec());
    }
    #[test]
    fn rapid_drop_threshold_and_window() {
        let gib = 1u64 << 30;
        let samples = [(1, 20 * gib), (100, 4 * gib)];
        let alert = rapid_drop(&samples, 86500, 2 * gib).unwrap();
        assert!(
            alert.starts_with("ALERTA")
                && alert.contains("24 h 0 min 0 s")
                && alert.contains("2.0 GiB")
        );
        let samples = &samples[1..];
        assert!(rapid_drop(samples, 100 + 3723, gib)
            .unwrap()
            .contains("1 h 2 min 3 s"));
        assert!(rapid_drop(samples, 100, gib)
            .unwrap()
            .contains("menos de 1 s"));
        assert!(rapid_drop(samples, 101, 2 * gib + 1).is_none());
        assert!(rapid_drop(samples, 86501, 0).is_none());
        assert!(rapid_drop(samples, 99, 0).is_none());
        assert!(rapid_drop(samples, 101, 6 * gib).is_none());
        assert!(rapid_drop(&[], 101, 0).is_none());
    }
    #[test]
    fn rapid_drop_accumulates_and_respects_recovery() {
        let gib = 1u64 << 30;
        let samples = [(0, 9 * gib), (3600, 10 * gib), (7200, 9 * gib)];
        let alert = rapid_drop(&samples, 90_000, 8 * gib).unwrap();
        assert!(alert.contains("24 h 0 min 0 s") && alert.contains("2.0 GiB"));
        assert!(rapid_drop(&samples, 90_001, 8 * gib).is_none());
        assert!(rapid_drop(&samples, 90_000, 8 * gib + 1).is_none());
        assert!(rapid_drop(&samples, 90_000, 10 * gib).is_none());
        assert!(rapid_drop(&samples, 7199, 7 * gib).is_none());
    }
    #[test]
    fn parallel_parity_with_ties_and_exclusions() {
        let root = std::env::temp_dir().join(format!(
            "opt-parallel-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let ignore = root.join("0");
        for i in 0..24 {
            let dir = root.join(i.to_string()).join("nested");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("same"), "abc").unwrap();
        }
        fs::write(root.join("file"), "12345").unwrap();
        let run = |workers| walk(&root, &ignore, vec![(root.clone(), ".".into())], workers);
        let serial = run(1);
        let parallel = run(4);
        assert_eq!(parallel.files, 24);
        assert_eq!(parallel.files, serial.files);
        assert_eq!(parallel.errors, serial.errors);
        assert_eq!(parallel.links, serial.links);
        assert_eq!(parallel.sizes, serial.sizes);
        assert_eq!(
            parallel.largest.into_sorted_vec(),
            serial.largest.into_sorted_vec()
        );
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn search_filters_reject_invalid_values() {
        assert_eq!(
            filters("Minha Foto MIN:4 dias:7"),
            Some(("minha foto".into(), 4194304, 7))
        );
        for q in [
            "",
            "min:18446744073709551615",
            "min:-1",
            "dias:3 dias:4",
            "foo:3",
        ] {
            assert!(filters(q).is_none());
        }
    }
    #[test]
    fn rejects_unc_before_access() {
        assert!(local_drive(Path::new(r"\\server\share\folder")).is_err());
        assert!(local_drive(Path::new(r"\\?\UNC\server\share")).is_err());
    }
    #[test]
    fn hourly_refresh_preserves_long_term_history() {
        let mut observations = vec![(0, 100), (3600, 90)];
        for i in 0..100 {
            observations = hourly(&observations, 86400 + i, 500 - i).unwrap();
        }
        assert_eq!(observations, vec![(0, 100), (3600, 90), (86499, 401)]);
        assert!(hourly(&observations, 80000, 100).is_none());
        for i in 25..60 {
            observations = hourly(&observations, i * 3600, 100).unwrap();
        }
        assert_eq!(observations.len(), 30);
        assert_eq!(observations[0].0, 30 * 3600);
    }
    #[test]
    fn forecast_rejects_plateaus_and_resists_single_outlier() {
        let d = 86400;
        assert_eq!(
            forecast(&[(0, 100), (d, 100), (2 * d, 50), (3 * d, 50)]),
            None
        );
        assert_eq!(forecast(&[(0, 100), (0, 90), (d, 80)]), None);
        assert_eq!(forecast(&[(0, 100), (2 * d, 90), (d, 80)]), None);
        let samples = [(0, 100), (d, 90), (2 * d, 10), (3 * d, 70), (4 * d, 60)];
        assert!((forecast(&samples).unwrap() - 6.).abs() < 1e-9);
    }
    #[test]
    fn requires_real_decline_and_time() {
        assert_eq!(forecast(&[(0, 100), (1, 90), (86400, 80)]), Some(4.));
        assert_eq!(forecast(&[(0, 100), (1, 90), (86400, 100)]), None);
        assert_eq!(forecast(&[(0, 100), (1, 90), (3, 80)]), None);
    }
    #[test]
    fn trend_handles_extreme_values() {
        assert!(trend(&[(0, 0), (1, u64::MAX)]).contains("▁█"));
        assert!(trend(&[(0, 9), (1, 9)]).contains("Estável"));
    }
    #[test]
    fn rejects_malformed_history_and_supports_legacy_records() {
        let file = std::env::temp_dir().join(format!(
            "opt-malformed-{}-{}.dat",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::File::create_new(&file).unwrap();
        for content in [
            "wrong\nS\t1\t2\n",
            "test\n",
            "test\nS\t1\tbad\n",
            "test\nS\t1\t2",
            "test\nS\t1\t2\nD\t3\tx\nD\t4\tx\n",
        ] {
            fs::write(&file, content).unwrap();
            assert!(load(&file, "test").is_err());
            assert_eq!(fs::read_to_string(&file).unwrap(), content);
        }
        fs::write(&file, "test\nS\t1\t2\nD\t3\tx\n").unwrap();
        assert_eq!(load(&file, "test").unwrap().sizes["x"], 3);
        fs::remove_file(file).unwrap();
    }
    #[test]
    fn compares_two_local_roots() {
        let base = std::env::temp_dir().join(format!(
            "opt-compare-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let a = base.join("a");
        let b = base.join("b");
        fs::create_dir_all(a.join("old")).unwrap();
        fs::create_dir_all(b.join("new")).unwrap();
        fs::write(a.join("old/test"), "ab").unwrap();
        fs::write(b.join("new/test"), "abcde").unwrap();
        let out = compare(&a, &b);
        assert!(
            out.contains("+3.0 B") && out.contains("-2.0 B   old") && out.contains("+5.0 B   new"),
            "{out}"
        );
        assert!(compare(&a, &a).contains("Sem diferenças"));
        assert!(compare(&a, Path::new(r"\\server\share")).contains("Pasta B indisponível"));
        fs::remove_dir_all(base).unwrap();
    }
    #[test]
    fn snapshot_changes_distinguish_folder_and_drive() {
        let mut h = History::default();
        h.samples.push((100, 200));
        h.sizes.insert("old".into(), 60);
        h.sizes.insert("other".into(), 5);
        let mut current = Scan::default();
        current.sizes.insert("new".into(), 95);
        let full = changes(&h, &current, 150).unwrap();
        assert!(full.contains("unidade: -50.0 B"));
        assert!(full.contains("pasta: +30.0 B"));
        current.errors = 1;
        let partial = changes(&h, &current, 250).unwrap();
        assert!(partial.contains("unidade: +50.0 B"));
        assert!(!partial.contains("Tamanho total da pasta"));
        current.errors = 0;
        h.sizes.insert("overflow".into(), u64::MAX);
        assert!(changes(&h, &current, 250).is_err());
    }
    #[test]
    fn persisted_48h_drop_and_recovery() {
        // Synthetic time and free bytes, real history persistence across each scan.
        let dir = std::env::temp_dir().join(format!(
            "opt-48h-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("history.dat");
        let header = "Optimize 4 v1 fixture";
        let baseline = 16_u64 << 30;
        let step = 128_u64 << 20;
        for hour in 0..=48_u64 {
            let now = hour * 3600;
            let free = if hour < 32 {
                baseline - hour * step
            } else {
                baseline
            };
            let before = load(&file, header).unwrap();
            assert_eq!(
                rapid_drop(&before.samples, now, free).is_some(),
                (16..32).contains(&hour),
                "hour {hour}"
            );
            let series = hourly(&before.samples, now, free).unwrap();
            save(&file, header, &series, &Sizes::new(), &BTreeMap::new()).unwrap();
            let saved = load(&file, header).unwrap();
            assert_eq!(saved.samples, series);
            assert_eq!(saved.samples.len(), (hour as usize + 1).min(30));
            assert_eq!(forecast(&saved.samples).is_some(), (24..32).contains(&hour));
        }
        let stored = load(&file, header).unwrap();
        assert_eq!(stored.samples[0].0, 19 * 3600);
        assert!(hourly(&stored.samples, 47 * 3600, baseline).is_none());
        assert_eq!(load(&file, header).unwrap().samples, stored.samples);
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn compares_without_modifying_input() {
        let base = std::env::temp_dir().join(format!(
            "opt-storage-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&base).unwrap();
        let root = base.join("input");
        let history = base.join("history");
        fs::create_dir_all(root.join("dados")).unwrap();
        let file = root.join("dados").join("a.txt");
        fs::write(&file, "abc").unwrap();
        assert!(search(&root, ".TXT").contains("a.txt"));
        assert!(!search(&root, ".TXT min:1").contains("a.txt"));
        assert!(!search(&root, "dias:1").contains("a.txt"));
        assert!(explore(&root).contains("100.0%"));
        assert!(!history.exists());
        let first = report(&root, &history);
        assert!(first.contains("Primeira análise"), "{first}");
        fs::write(&file, "abcdef").unwrap();
        assert!(report(&root, &history).contains("+3.0 B   dados"));
        assert_eq!(fs::read(&file).unwrap(), b"abcdef");
        let snapshot = fs::read_dir(&history)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let original = fs::read(&snapshot).unwrap();
        let partial = Scan {
            errors: 1,
            ..Default::default()
        };
        let mut msg = String::new();
        monitor(&root, &history, &partial, &mut msg).unwrap();
        assert!(msg.contains("Somente o espaço livre"));
        let side = snapshot.with_extension("space");
        let stored = load(&side, &format!("Optimize space v1 {:?}", root)).unwrap();
        assert_eq!(stored.samples.len(), 1);
        assert!(stored.sizes.is_empty() && stored.created.is_empty());
        fs::write(&side, "unexpected").unwrap();
        assert!(monitor(&root, &history, &partial, &mut String::new()).is_err());
        assert_eq!(fs::read_to_string(&side).unwrap(), "unexpected");
        assert_eq!(fs::read(&snapshot).unwrap(), original);
        fs::write(&file, "a").unwrap();
        assert!(report(&root, &history).contains("-5.0 B   dados"));
        fs::remove_dir_all(base).unwrap();
    }
}

fn continuous(series: &[(u64, u64)]) -> &[(u64, u64)] {
    let pos = series
        .windows(2)
        .rposition(|w| w[1].0.saturating_sub(w[0].0) > 10800)
        .map_or(0, |i| i + 1);
    &series[pos..]
}
#[test]
fn resume_after_gap() {
    let mut samples: Vec<_> = (0..=24).map(|i| (i * 3600, 1000 - i)).collect();
    assert!(forecast(continuous(&samples)).is_some());
    samples.push((27 * 3600, 973));
    assert_eq!(continuous(&samples).len(), 26);
    samples = hourly(&samples, 31 * 3600, 969).unwrap();
    assert_eq!(continuous(&samples), &[(31 * 3600, 969)]);
    assert!(forecast(continuous(&samples)).is_none());
    for i in 32..=55 {
        samples = hourly(&samples, i * 3600, 1000 - i).unwrap();
    }
    assert_eq!(continuous(&samples).len(), 25);
    assert!(forecast(continuous(&samples)).is_some());
}
pub fn fixture(base: &Path) -> io::Result<()> {
    let temp = std::env::temp_dir();
    let leaf = base
        .file_name()
        .and_then(|v| v.to_str())
        .and_then(|v| v.strip_prefix("OptimizeFixture-"))
        .ok_or_else(invalid)?;
    if base.parent() != Some(temp.as_path())
        || leaf.len() != 32
        || !leaf.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(invalid());
    }
    checked_dir(base, false)?;
    let marker = fs::symlink_metadata(base.join(".optimize-fixture"))?;
    if !marker.is_file() || marker.file_attributes() & 0x400 != 0 || marker.len() != 0 {
        return Err(invalid());
    }
    let input = checked_dir(&base.join("input"), false)?;
    let history = checked_dir(&base.join("history"), true)?;
    let text = report(&input, &history);
    if !text.contains("Disponível na unidade")
        || text.contains("Histórico não salvo")
        || text.contains("Datas fora de ordem")
    {
        return Err(invalid());
    }
    let dst = base.join("result.txt");
    if let Ok(m) = fs::symlink_metadata(&dst) {
        if !m.is_file()
            || m.file_attributes() & 0x400 != 0
            || m.len() > 131072
            || !fs::read_to_string(&dst)?.starts_with(&input.display().to_string())
        {
            return Err(invalid());
        }
    }
    let tmp = base.join(format!("result-{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    fs::rename(tmp, dst)
}
#[test]
fn reject_unmarked_fixture() {
    let root = std::env::temp_dir().join(format!(
        "OptimizeFixture-{:032x}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    assert!(fixture(&root).is_err());
    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
    fs::remove_dir(root).unwrap();
}
