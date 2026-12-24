//! Detailed trajectory beside the main history: where a folder grew, which files
//! changed and one free-space measurement per day. Metadata only.
use super::*;
use std::{collections::BTreeSet, sync::Mutex};

const DEPTH: usize = 4;
const DAYS: usize = 90;
const BIG_FILES: usize = 512;
const FRESH_FILES: usize = 15;
/// Most recently written files whose real size is confirmed after the walk.
const RECHECK: usize = 2000;
const FOLDER_LIMIT: usize = 200_000;
/// Text reserved for folder totals, well below the 4 MiB file limit.
const FOLDER_TEXT: usize = 3 * 1024 * 1024;
const FOLDER_ROWS: usize = 20_000;
const BLOCKED: usize = 2000;

/// Unix seconds to the 100 ns ticks used by file times.
fn ticks(seconds: u64) -> u64 {
    seconds
        .saturating_add(11_644_473_600)
        .saturating_mul(10_000_000)
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Seen {
    bytes: u64,
    path: PathBuf,
    created: u64,
    /// Already included in the totals of changed files by the walk.
    counted: bool,
}

/// Collected during the monitor walk only.
#[derive(Default)]
pub(super) struct Tracked {
    since: u64,
    folders: Sizes,
    limited: bool,
    /// Folders that could not be read, relative to the root.
    blocked: BTreeSet<String>,
    big: BinaryHeap<Reverse<Seen>>,
    fresh: BinaryHeap<Reverse<Seen>>,
    fresh_count: u64,
    fresh_bytes: u64,
    /// Last change, path and listed size.
    recent: BinaryHeap<Reverse<(u64, PathBuf, u64)>>,
    /// Open files whose listed size was stale, and the bytes that were missing.
    stale: (u64, u64),
}
fn keep(heap: &mut BinaryHeap<Reverse<Seen>>, item: Seen, limit: usize) {
    heap.push(Reverse(item));
    if heap.len() > limit {
        heap.pop();
    }
}
fn fits(heap: &BinaryHeap<Reverse<Seen>>, bytes: u64, limit: usize) -> bool {
    heap.len() < limit || heap.peek().is_some_and(|Reverse(s)| bytes >= s.bytes)
}
impl Tracked {
    pub(super) fn new(since: Option<u64>) -> Self {
        Self {
            since: since.map_or(0, ticks),
            ..Self::default()
        }
    }
    pub(super) fn file(&mut self, meta: &fs::Metadata, path: impl Fn() -> PathBuf) {
        let bytes = meta.len();
        let created = meta.creation_time();
        let changed = meta.last_write_time().max(created);
        let counted = self.since != 0 && changed >= self.since;
        if self.recent.len() < RECHECK || self.recent.peek().is_some_and(|Reverse(r)| changed > r.0)
        {
            self.recheck((changed, path(), bytes));
        }
        if fits(&self.big, bytes, BIG_FILES) {
            let item = Seen {
                bytes,
                path: path(),
                created,
                counted,
            };
            keep(&mut self.big, item, BIG_FILES);
        }
        if !counted {
            return;
        }
        self.fresh_count += 1;
        self.fresh_bytes = self.fresh_bytes.saturating_add(bytes);
        if fits(&self.fresh, bytes, FRESH_FILES) {
            let item = Seen {
                bytes,
                path: path(),
                created,
                counted,
            };
            keep(&mut self.fresh, item, FRESH_FILES);
        }
    }
    fn recheck(&mut self, item: (u64, PathBuf, u64)) {
        self.recent.push(Reverse(item));
        if self.recent.len() > RECHECK {
            self.recent.pop();
        }
    }
    /// Adds the direct bytes of one directory to it and to its visible ancestors.
    pub(super) fn folder(&mut self, relative: &Path, bytes: u64) {
        let mut key = String::new();
        for part in relative.components().take(DEPTH) {
            if !key.is_empty() {
                key.push('\\');
            }
            key.push_str(&part.as_os_str().to_string_lossy());
            self.add(&key, bytes);
        }
    }
    pub(super) fn blocked(&mut self, relative: &Path) {
        if self.blocked.len() < BLOCKED {
            self.blocked.insert(relative.to_string_lossy().into_owned());
        } else {
            self.limited = true;
        }
    }
    pub(super) fn incomplete(&mut self) {
        self.limited = true;
    }
    fn add(&mut self, key: &str, bytes: u64) {
        if let Some(total) = self.folders.get_mut(key) {
            *total = total.saturating_add(bytes);
        } else if self.folders.len() < FOLDER_LIMIT {
            self.folders.insert(key.to_owned(), bytes);
        } else {
            self.limited = true;
        }
    }
    pub(super) fn merge(&mut self, other: Self) {
        self.limited |= other.limited;
        self.fresh_count += other.fresh_count;
        self.fresh_bytes = self.fresh_bytes.saturating_add(other.fresh_bytes);
        for (key, bytes) in other.folders {
            self.add(&key, bytes);
        }
        for key in other.blocked {
            self.blocked(Path::new(&key));
        }
        for Reverse(s) in other.big {
            keep(&mut self.big, s, BIG_FILES);
        }
        for Reverse(r) in other.recent {
            self.recheck(r);
        }
        for Reverse(s) in other.fresh {
            keep(&mut self.fresh, s, FRESH_FILES);
        }
    }
}

/// Windows updates the size in a folder listing only when the file is closed. A
/// log that is still open can look empty there, so recent and large files are
/// queried again. Only attributes are requested, never the content.
pub(super) fn refresh(root: &Path, s: &mut Scan) {
    let recent = std::mem::take(&mut s.track.recent);
    let since = s.track.since;
    let mut listed: BTreeMap<PathBuf, (u64, bool)> = recent
        .into_iter()
        .map(|Reverse((t, p, n))| (p, (n, since != 0 && t >= since)))
        .collect();
    for Reverse(b) in &s.track.big {
        listed.insert(b.path.clone(), (b.bytes, b.counted));
    }
    for (path, (before, counted)) in listed {
        if CANCEL.load(std::sync::atomic::Ordering::Relaxed) {
            return;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if !meta.is_file() || meta.file_attributes() & 0x400 != 0 || meta.len() <= before {
            continue;
        }
        let (bytes, extra) = (meta.len(), meta.len() - before);
        s.track.stale.0 += 1;
        s.track.stale.1 = s.track.stale.1.saturating_add(extra);
        let relative = path.strip_prefix(root).unwrap_or(&path);
        let parent = relative.parent().unwrap_or(Path::new(""));
        let group = parent
            .components()
            .next()
            .map_or(".".into(), |c| c.as_os_str().to_string_lossy());
        *s.sizes.entry(group.into_owned()).or_default() += extra;
        s.track.folder(parent, extra);
        let created = meta.creation_time();
        // It may be listed as unchanged while it grows through an open handle.
        if since != 0 {
            s.track.fresh.retain(|Reverse(f)| f.path != path);
            s.track.fresh_bytes = s.track.fresh_bytes.saturating_add(extra);
            if !counted {
                s.track.fresh_count += 1;
                s.track.fresh_bytes = s.track.fresh_bytes.saturating_add(before);
            }
        }
        let item = Seen {
            bytes,
            path: path.clone(),
            created,
            counted: since != 0,
        };
        s.track.big.retain(|Reverse(b)| b.path != path);
        if since != 0 {
            keep(&mut s.track.fresh, item.clone(), FRESH_FILES);
        }
        keep(&mut s.track.big, item, BIG_FILES);
        s.largest.retain(|Reverse((_, p))| *p != path);
        s.rank(bytes, path);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Day {
    time: u64,
    free: u64,
    folder: Option<u64>,
}

/// State saved after the last analysis, including the folders it could not read.
#[derive(Clone, Debug, Default, PartialEq)]
struct Detail {
    /// Time of the matching sample in the main history, and when its scan began.
    stamp: u64,
    started: u64,
    /// Folders absent from the list held at most this many bytes.
    floor: u64,
    days: Vec<Day>,
    files: BTreeMap<u64, (u64, u64)>,
    folders: Sizes,
    blocked: BTreeSet<String>,
}

pub(super) struct Previous {
    detail: io::Result<Detail>,
    usable: bool,
}
impl Previous {
    pub(super) fn since(&self) -> Option<u64> {
        match &self.detail {
            Ok(d) if self.usable => Some(d.started),
            _ => None,
        }
    }
}

fn header(root: &Path) -> String {
    format!("Optimize detail v1 {root:?}")
}
fn paths(root: &Path, history: &Path) -> (PathBuf, PathBuf) {
    let base = history.join(format!("storage-{:016x}.v2", path_id(root)));
    (base.with_extension("v3"), base)
}
/// Latest free-space series, from a complete or from a partial analysis.
fn main_history(root: &Path, history: &Path) -> Vec<(u64, u64)> {
    let file = paths(root, history).1;
    let series =
        |file: &Path, header: String| load(file, &header).map(|h| h.samples).unwrap_or_default();
    let full = series(&file, format!("Optimize 4 v2 {root:?}"));
    let partial = series(
        &file.with_extension("space"),
        format!("Optimize space v1 {root:?}"),
    );
    space_series(&full, &partial).unwrap_or_default().to_vec()
}

pub(super) fn open(root: &Path, history: &Path) -> Previous {
    let detail = read(&paths(root, history).0, &header(root));
    let last = main_history(root, history).last().map(|s| s.0);
    let usable = detail
        .as_ref()
        .is_ok_and(|d| d.started != 0 && Some(d.stamp) == last);
    Previous { detail, usable }
}

fn read(file: &Path, header: &str) -> io::Result<Detail> {
    let mut d = Detail::default();
    match fs::symlink_metadata(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(d),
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
    let number = |s: Option<&str>| s.and_then(|s| s.parse::<u64>().ok()).ok_or_else(invalid);
    for (i, line) in lines.enumerate() {
        let (kind, rest) = line.split_once('\t').ok_or_else(invalid)?;
        let fresh = match kind {
            "T" if i == 0 => {
                let mut f = rest.split('\t');
                d.stamp = number(f.next())?;
                d.started = number(f.next())?;
                d.floor = number(f.next())?;
                f.next().is_none()
            }
            "A" if d.days.len() < DAYS => {
                let mut f = rest.split('\t');
                let (time, free) = (number(f.next())?, number(f.next())?);
                let folder = match f.next() {
                    Some("-") => None,
                    value => Some(number(value)?),
                };
                let ordered = d.days.last().is_none_or(|l| l.time / 86400 < time / 86400);
                d.days.push(Day { time, free, folder });
                ordered && f.next().is_none()
            }
            "B" if d.files.len() < BIG_FILES => {
                let mut f = rest.split('\t');
                let (id, bytes, made) = (number(f.next())?, number(f.next())?, number(f.next())?);
                d.files.insert(id, (bytes, made)).is_none() && f.next().is_none()
            }
            "E" if d.blocked.len() < BLOCKED => d.blocked.insert(rest.to_owned()),
            "P" => {
                let (bytes, key) = rest.split_once('\t').ok_or_else(invalid)?;
                !key.is_empty()
                    && d.folders
                        .insert(key.to_owned(), number(Some(bytes))?)
                        .is_none()
            }
            _ => false,
        };
        if !fresh {
            return Err(invalid());
        }
    }
    if d.days.is_empty() {
        return Err(invalid());
    }
    Ok(d)
}

fn write(file: &Path, header: &str, d: &Detail) -> io::Result<()> {
    let mut data = format!("{header}\nT\t{}\t{}\t{}\n", d.stamp, d.started, d.floor);
    for day in &d.days {
        let folder = day.folder.map_or("-".into(), |n| n.to_string());
        data.push_str(&format!("A\t{}\t{}\t{folder}\n", day.time, day.free));
    }
    for (id, (bytes, made)) in &d.files {
        data.push_str(&format!("B\t{id}\t{bytes}\t{made}\n"));
    }
    for key in &d.blocked {
        data.push_str(&format!("E\t{key}\n"));
    }
    for (key, bytes) in &d.folders {
        if key.contains(['\r', '\n']) {
            return Err(invalid());
        }
        data.push_str(&format!("P\t{bytes}\t{key}\n"));
    }
    if data.len() > LIMIT {
        return Err(invalid());
    }
    let tmp = file.with_extension(format!("v3-{}.tmp", std::process::id()));
    let mut out = fs::File::create_new(&tmp)?;
    let result = out
        .write_all(data.as_bytes())
        .and_then(|()| out.sync_all())
        .and_then(|()| {
            drop(out);
            fs::rename(&tmp, file)
        });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Largest folders first until the budget ends. Returns the biggest omitted size.
fn bounded(folders: &Sizes, rows: usize, text: usize) -> (Sizes, u64) {
    let mut all: Vec<_> = folders.iter().collect();
    all.sort_unstable_by_key(|(k, n)| (Reverse(**n), *k));
    let (mut out, mut used) = (Sizes::new(), 0);
    for (key, n) in all {
        used += key.len() + 24;
        if out.len() >= rows || used > text {
            return (out, *n);
        }
        out.insert(key.clone(), *n);
    }
    (out, 0)
}

/// One measurement per UTC day, the latest. None when the clock went back.
fn daily(days: &[Day], new: Day) -> Option<Vec<Day>> {
    let mut out = days.to_vec();
    if let Some(last) = out.last().copied() {
        if new.time < last.time {
            return None;
        }
        if new.time / 86400 == last.time / 86400 {
            out.pop();
            // A partial analysis does not erase the folder total of the same day.
            out.push(Day {
                folder: new.folder.or(last.folder),
                ..new
            });
            return Some(out);
        }
    }
    out.push(new);
    if out.len() > DAYS {
        out.drain(..out.len() - DAYS);
    }
    Some(out)
}

fn trajectory(days: &[Day]) -> String {
    let mut out = format!("\nTRAJETÓRIA • última medição de cada dia, até {DAYS} dias\n");
    let Some(last) = days.last() else {
        return out;
    };
    if days.len() < 2 {
        out.push_str("Só há medições de um dia. A comparação começa no próximo.\n");
        return out;
    }
    let series: Vec<_> = days.iter().map(|d| (d.time, d.free)).collect();
    out.push_str(&trend(&series));
    let mut used = None;
    for window in [7, 30, 90] {
        let start = (last.time / 86400).saturating_sub(window);
        let Some(first) = days.iter().find(|d| d.time / 86400 >= start) else {
            continue;
        };
        if first.time == last.time || used == Some(first.time) {
            continue;
        }
        used = Some(first.time);
        let span = last.time / 86400 - first.time / 86400;
        let count = days.iter().filter(|d| d.time >= first.time).count();
        out.push_str(&format!(
            "Em {span} dia(s), {count} com medição   •   livre na unidade: {}",
            delta(first.free, last.free)
        ));
        if let (Some(a), Some(b)) = (first.folder, last.folder) {
            out.push_str(&format!("   •   esta pasta: {}", delta(a, b)));
        }
        out.push('\n');
    }
    if let Some((a, b)) = days
        .windows(2)
        .filter(|w| w[1].free < w[0].free)
        .max_by_key(|w| w[0].free - w[1].free)
        .map(|w| (w[0], w[1]))
    {
        out.push_str(&format!(
            "Maior queda entre dias medidos: -{}, há {} a {} dia(s).\n",
            size(a.free - b.free),
            last.time / 86400 - b.time / 86400,
            last.time / 86400 - a.time / 86400
        ));
    }
    out
}

/// Follows the child that explains at least 60% of a change, up to four levels.
/// Folders whose readable content changed between analyses are not comparable.
fn drill(from: &Sizes, to: &Sizes, floor: u64, skip: &BTreeSet<String>) -> Vec<(u64, String, u64)> {
    let inside = |a: &str, b: &str| {
        a.strip_prefix(b)
            .is_some_and(|rest| b.is_empty() || rest.is_empty() || rest.starts_with('\\'))
    };
    let skipped = |key: &str| skip.iter().any(|s| inside(s, key) || inside(key, s));
    let mut diffs = BTreeMap::new();
    for (key, n) in to {
        let base = from.get(key).copied().unwrap_or(floor);
        if *n > base && !skipped(key) {
            diffs.insert(key.clone(), n - base);
        }
    }
    let mut top: Vec<_> = diffs
        .iter()
        .filter(|(k, _)| k.rsplit_once('\\').is_none_or(|(p, _)| skipped(p)))
        .map(|(k, n)| (*n, k.as_str()))
        .collect();
    top.sort_unstable_by_key(|(n, k)| (Reverse(*n), *k));
    top.truncate(5);
    top.into_iter()
        .map(|(total, start)| {
            let (mut current, mut key) = (total, start);
            loop {
                let prefix = format!("{key}\\");
                let child = diffs
                    .range::<str, _>((
                        std::ops::Bound::Included(prefix.as_str()),
                        std::ops::Bound::Unbounded,
                    ))
                    .take_while(|(k, _)| k.starts_with(&prefix))
                    .filter(|(k, _)| !k[prefix.len()..].contains('\\'))
                    .max_by_key(|(k, n)| (**n, Reverse(k.as_str())));
                match child {
                    Some((k, n)) if u128::from(*n) * 10 >= u128::from(current) * 6 => {
                        (current, key) = (*n, k.as_str())
                    }
                    _ => break,
                }
            }
            let share = (u128::from(current) * 100 / u128::from(total)) as u64;
            (current, key.to_owned(), share)
        })
        .collect()
}

fn origin(title: &str, sign: char, rows: &[(u64, String, u64)], out: &mut String) {
    if rows.is_empty() {
        return;
    }
    out.push_str(title);
    for (n, key, share) in rows {
        out.push_str(&format!("{sign}{}   {key}", size(*n)));
        if let Some((top, _)) = key.split_once('\\') {
            out.push_str(&format!("   •   {share}% da variação de {top}"));
        }
        out.push('\n');
    }
}

fn changed_files(old: &Detail, t: &Tracked, root: &Path, out: &mut String) -> Vec<PathBuf> {
    out.push_str(
        "\nARQUIVOS NOVOS OU ALTERADOS DESDE A ÚLTIMA ANÁLISE • pelas datas registradas\n",
    );
    if t.fresh_count == 0 {
        out.push_str("Nenhum arquivo com data posterior.\n");
        return Vec::new();
    }
    out.push_str(&format!(
        "{} arquivo(s), {} no total. O tamanho mostrado é o atual, não o quanto cresceu.\n",
        t.fresh_count,
        size(t.fresh_bytes)
    ));
    let mut files: Vec<_> = t.fresh.iter().map(|Reverse(s)| s).collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    for s in &files {
        let note = match old.files.get(&path_id(&s.path)) {
            Some((bytes, made)) if *made == s.created => {
                format!("variação {}", delta(*bytes, s.bytes))
            }
            _ if s.created >= t.since => "novo neste local".into(),
            _ => "alterado, tamanho anterior não registrado".into(),
        };
        out.push_str(&format!(
            "{}   •   {note}   •   {}\n",
            size(s.bytes),
            s.path.strip_prefix(root).unwrap_or(&s.path).display()
        ));
    }
    files.iter().take(5).map(|s| s.path.clone()).collect()
}

type Writers = BTreeMap<u32, (u64, String, u64)>;
/// Counters of the current session, compared only with the matching analysis.
static WRITERS: Mutex<BTreeMap<u64, (u64, Writers)>> = Mutex::new(BTreeMap::new());

/// `since` is a file time. A process born later wrote everything afterwards.
fn written(old: &Writers, new: &Writers, since: u64) -> Vec<(u64, u32, String)> {
    let mut rows: Vec<_> = new
        .iter()
        .filter_map(|(pid, (born, name, bytes))| {
            let n = match old.get(pid) {
                Some((b, _, before)) if b == born => bytes.checked_sub(*before)?,
                _ if *born >= since => *bytes,
                _ => return None,
            };
            (n > 0).then(|| (n, *pid, name.clone()))
        })
        .collect();
    rows.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    rows.truncate(5);
    rows
}

fn evidence(files: &[PathBuf], root: &Path, rows: Option<Vec<(u64, u32, String)>>) -> String {
    let mut out = String::new();
    for path in files {
        if let Some(names) = crate::locks::holders(path).filter(|n| !n.is_empty()) {
            out.push_str(&format!(
                "{} está aberto agora por {}\n",
                path.strip_prefix(root).unwrap_or(path).display(),
                names.join(", ")
            ));
        }
    }
    if let Some(rows) = rows.filter(|r| !r.is_empty()) {
        out.push_str(
            "Processos ainda ativos que mais gravaram desde a última análise, em qualquer disco, rede ou dispositivo:\n",
        );
        for (n, pid, name) in rows {
            out.push_str(&format!("{}   {name}   •   PID {pid}\n", size(n)));
        }
    }
    if out.is_empty() {
        return out;
    }
    format!("\nINDÍCIOS DE PROCESSO • não provam quem ocupou o espaço\n{out}Processos já encerrados ou sem acesso não aparecem.\n")
}

fn storage_note(history: &Path) -> Option<String> {
    let (mut count, mut bytes) = (0u64, 0u64);
    for entry in fs::read_dir(history).ok()?.flatten() {
        let meta = entry.metadata().ok()?;
        if meta.is_file() && entry.file_name().to_string_lossy().starts_with("storage-") {
            count += 1;
            bytes += meta.len();
        }
    }
    Some(format!(
        "\nHISTÓRICO DO MONITOR • {count} arquivo(s), {} em {}\n",
        size(bytes),
        history.display()
    ))
}

/// Runs after the main history was handled, so both files describe one analysis.
pub(super) fn section(
    root: &Path,
    history: &Path,
    scan: &Scan,
    previous: Previous,
    started: u64,
    text: &mut String,
) -> io::Result<()> {
    let t = &scan.track;
    let old = match previous.detail {
        Ok(d) => d,
        Err(e) => {
            text.push_str("Histórico detalhado inválido. Arquivo preservado.\n");
            return Err(e);
        }
    };
    let complete = scan.errors == 0;
    let samples = main_history(root, history);
    // The main history is written with the time of the analysis. An older stamp
    // means that it was refused and nothing may be compared or replaced.
    let stamp = samples.last().map(|s| s.0).filter(|s| *s >= started);
    let Some(stamp) = stamp else {
        return Ok(());
    };
    if previous.usable && !t.limited {
        let skip: BTreeSet<_> = old
            .blocked
            .symmetric_difference(&t.blocked)
            .cloned()
            .collect();
        if !t.blocked.is_empty() || !skip.is_empty() {
            text.push_str(&format!(
                "\nCOMPARAÇÃO DO QUE É ACESSÍVEL • {} pasta(s) sem leitura, {} com acesso diferente da análise anterior\n",
                t.blocked.len(),
                skip.len()
            ));
        }
        let up = drill(&old.folders, &t.folders, old.floor, &skip);
        let down = drill(&t.folders, &old.folders, 0, &skip);
        origin(
            "\nONDE CRESCEU • caminho que concentra o aumento\n",
            '+',
            &up,
            text,
        );
        origin(
            "\nONDE DIMINUIU • caminho que concentra a redução\n",
            '-',
            &down,
            text,
        );
        if old.floor > 0 && !up.is_empty() {
            text.push_str(&format!(
                "Pastas que tinham até {} podem aparecer com aumento menor que o real.\n",
                size(old.floor)
            ));
        }
    }
    let rows = crate::process::writers().and_then(|now| {
        let mut all = WRITERS.lock().unwrap_or_else(|e| e.into_inner());
        let id = path_id(root);
        let rows = all
            .get(&id)
            .filter(|(time, _)| previous.usable && *time == old.stamp)
            .map(|(time, before)| written(before, &now, ticks(*time)));
        if all.len() >= 8 && !all.contains_key(&id) {
            all.pop_first();
        }
        all.insert(id, (stamp, now));
        rows
    });
    if previous.usable {
        let files = changed_files(&old, t, root, text);
        text.push_str(&evidence(&files, root, rows));
    } else {
        text.push_str("\nO detalhe por caminho e por arquivo começa na próxima análise.\n");
    }
    if t.stale.0 > 0 {
        text.push_str(&format!(
            "\nARQUIVOS ABERTOS • {} com tamanho desatualizado na listagem do Windows, {} acrescentados às somas\n",
            t.stale.0,
            size(t.stale.1)
        ));
    }
    let mut next = old;
    if next.days.is_empty() {
        for (time, free) in &samples {
            let day = Day {
                time: *time,
                free: *free,
                folder: None,
            };
            next.days = daily(&next.days, day).unwrap_or(next.days);
        }
    }
    let (free, _) = free_space(root).ok_or_else(io::Error::last_os_error)?;
    let today = Day {
        time: stamp,
        free,
        folder: complete.then(|| {
            scan.sizes
                .values()
                .fold(0, |a: u64, b| a.saturating_add(*b))
        }),
    };
    let Some(days) = daily(&next.days, today) else {
        text.push_str("Trajetória preservada. O relógio do Windows voltou no tempo.\n");
        return Ok(());
    };
    next.days = days;
    text.push_str(&trajectory(&next.days));
    next.stamp = stamp;
    next.started = started;
    (next.folders, next.floor) = if t.limited {
        (Sizes::new(), u64::MAX)
    } else {
        bounded(&t.folders, FOLDER_ROWS, FOLDER_TEXT)
    };
    next.files = t
        .big
        .iter()
        .map(|Reverse(s)| (path_id(&s.path), (s.bytes, s.created)))
        .collect();
    next.blocked = t.blocked.clone();
    write(&paths(root, history).0, &header(root), &next)?;
    if let Some(note) = storage_note(history) {
        text.push_str(&note);
    }
    Ok(())
}

#[cfg(test)]
#[path = "growth_tests.rs"]
mod tests;
