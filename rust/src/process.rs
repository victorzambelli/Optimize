//! Read-only, on-demand process snapshot for Windows 10/11.
use std::{cmp::Reverse, ffi::c_void, fmt::Write, io, mem::size_of};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
    time::Instant,
};

type RawHandle = *mut c_void;
const TH32CS_SNAPPROCESS: u32 = 2;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const ERROR_NO_MORE_FILES: i32 = 18;

#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}

#[repr(C)]
#[derive(Default)]
struct MemoryCounters {
    size: u32,
    page_faults: u32,
    peak_working_set: usize,
    working_set: usize,
    // Paged pool, nonpaged pool, pagefile (current and peak).
    remaining: [usize; 6],
}

#[repr(C)]
#[derive(Default)]
struct IoCounters {
    operations: [u64; 3],
    read: u64,
    written: u64,
    other: u64,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> RawHandle;
    fn Process32FirstW(snapshot: RawHandle, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: RawHandle, entry: *mut ProcessEntry) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> RawHandle;
    fn K32GetProcessMemoryInfo(handle: RawHandle, counters: *mut MemoryCounters, size: u32) -> i32;
    fn GetProcessIoCounters(handle: RawHandle, counters: *mut IoCounters) -> i32;
    fn GetProcessTimes(
        handle: RawHandle,
        created: *mut u64,
        exited: *mut u64,
        kernel: *mut u64,
        user: *mut u64,
    ) -> i32;
    fn GetActiveProcessorCount(group: u16) -> u32;
    fn QueryFullProcessImageNameW(
        handle: RawHandle,
        flags: u32,
        path: *mut u16,
        len: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: RawHandle) -> i32;
}

struct Handle(RawHandle);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only successful snapshot/open calls construct this unique owner.
        unsafe { CloseHandle(self.0) };
    }
}

#[derive(Default)]
struct Row {
    pid: u32,
    parent: u32,
    name: String,
    path: Option<String>,
    ram: Option<u64>,
    read: Option<u64>,
    written: Option<u64>,
    timing: Option<Timing>,
    cpu: Option<f64>,
    rates: [Option<u64>; 2],
}

#[derive(Clone, Copy)]
struct Timing {
    created: u64,
    ticks: u64,
    when: Instant,
}

fn utilization(first: Timing, last: Timing, processors: u32) -> Option<f64> {
    if first.created != last.created || processors == 0 {
        return None;
    }
    let interval = last.when.checked_duration_since(first.when)?.as_secs_f64();
    if interval < 0.1 {
        return None;
    }
    let elapsed = last.ticks.checked_sub(first.ticks)? as f64 / 10_000_000.0;
    Some((100.0 * elapsed / interval / processors as f64).min(100.0))
}

type History = BTreeMap<u32, (Timing, [Option<u64>; 2])>;
fn io_rates(
    first: Timing,
    last: Timing,
    old: [Option<u64>; 2],
    new: [Option<u64>; 2],
) -> [Option<u64>; 2] {
    let seconds = last
        .when
        .saturating_duration_since(first.when)
        .as_secs_f64();
    if first.created == 0 || first.created != last.created || !(0.1..60.).contains(&seconds) {
        return [None; 2];
    }
    std::array::from_fn(|i| {
        let delta = new[i]?.checked_sub(old[i]?)?;
        Some((delta as f64 / seconds).round() as u64)
    })
}
fn rate_label(value: Option<u64>) -> String {
    match value {
        None => "—".into(),
        Some(0) => "0 B/s".into(),
        Some(v) if v < 1024 => format!("{v} B/s"),
        Some(v) if v < 1048576 => format!("{:.1} KiB/s", v as f64 / 1024.),
        Some(v) => format!("{:.2} MiB/s", v as f64 / 1048576.),
    }
}
fn update(rows: &mut [Row], previous: &mut History, processors: u32) {
    let mut next = BTreeMap::new();
    for row in rows {
        row.rates = [None; 2];
        if let Some(timing) = row.timing {
            row.cpu = previous
                .get(&row.pid)
                .and_then(|prev| utilization(prev.0, timing, processors));
            let io = [row.read, row.written];
            if let Some((before, old)) = previous.get(&row.pid) {
                row.rates = io_rates(*before, timing, *old, io);
            }
            next.insert(row.pid, (timing, io));
        }
    }
    *previous = next;
}

fn decode(value: &[u16]) -> String {
    let end = value.iter().position(|&c| c == 0).unwrap_or(value.len());
    String::from_utf16_lossy(&value[..end]).replace(char::is_control, " ")
}

fn sample(entry: &ProcessEntry, path: &mut [u16]) -> Row {
    let mut row = Row {
        pid: entry.pid,
        parent: entry.parent,
        name: decode(&entry.name),
        ..Row::default()
    };
    // SAFETY: query only, no rights to modify or terminate a process.
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.pid) };
    if raw.is_null() {
        return row;
    }
    let handle = Handle(raw);
    let bytes = size_of::<MemoryCounters>() as u32;
    let mut memory = MemoryCounters {
        size: bytes,
        ..Default::default()
    };
    let mut io = IoCounters::default();
    let mut len = path.len() as u32;
    // SAFETY: writable C-layout buffers and valid handle remain live through all calls.
    unsafe {
        // FILETIME is two consecutive DWORDs in little-endian order.
        let (mut created, mut exited, mut kernel, mut user) = (0, 0, 0, 0);
        if GetProcessTimes(handle.0, &mut created, &mut exited, &mut kernel, &mut user) != 0 {
            row.timing = Some(Timing {
                created,
                ticks: kernel.saturating_add(user),
                when: Instant::now(),
            });
        }
        if K32GetProcessMemoryInfo(handle.0, &mut memory, bytes) != 0 {
            row.ram = Some(memory.working_set as u64);
        }
        if GetProcessIoCounters(handle.0, &mut io) != 0 {
            row.read = Some(io.read);
            row.written = Some(io.written);
        }
        if QueryFullProcessImageNameW(handle.0, 0, path.as_mut_ptr(), &mut len) != 0 {
            row.path = Some(decode(&path[..len as usize]));
        }
    }
    row
}

fn snapshot() -> io::Result<Vec<Row>> {
    // SAFETY: snapshot ignores PID when enumerating all processes.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw as isize == -1 {
        return Err(io::Error::last_os_error());
    }
    let handle = Handle(raw);
    let mut rows = Vec::new();
    let mut path = vec![0u16; 32768];
    // SAFETY: the entry contains only integers. Both enumeration calls receive
    // a properly sized, initialized entry and a live snapshot handle.
    let mut entry: ProcessEntry = unsafe { std::mem::zeroed() };
    entry.size = size_of::<ProcessEntry>() as u32;
    let mut ok = unsafe { Process32FirstW(handle.0, &mut entry) };
    while ok != 0 {
        rows.push(sample(&entry, &mut path));
        ok = unsafe { Process32NextW(handle.0, &mut entry) };
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() != Some(ERROR_NO_MORE_FILES) {
        return Err(error);
    }
    Ok(rows)
}

fn mib(bytes: Option<u64>) -> String {
    match bytes {
        Some(value) => format!("{:.1}", value as f64 / 1_048_576.0),
        None => "—".to_owned(),
    }
}

fn tree(rows: &[Row], out: &mut String) {
    let by_pid: BTreeMap<_, _> = rows.iter().map(|row| (row.pid, row)).collect();
    let mut children = BTreeMap::<u32, Vec<&Row>>::new();
    let mut roots = Vec::new();
    for row in rows {
        let parent = by_pid.get(&row.parent).filter(|parent| {
            row.parent != 0 && row.pid != row.parent &&
            !matches!((parent.timing, row.timing), (Some(p), Some(c)) if p.created > c.created)
        });
        if parent.is_some() {
            children.entry(row.parent).or_default().push(row);
        } else {
            roots.push(row);
        }
    }
    out.push_str("\nÁrvore de processos   ·   PID e filhos diretos\n");
    let mut seen = BTreeSet::new();
    // A stale PID can introduce cycles. Include unvisited groups once.
    for root in roots.into_iter().chain(rows.iter()) {
        if seen.contains(&root.pid) || !children.contains_key(&root.pid) {
            continue;
        }
        let mut stack = vec![(root, 0usize)];
        while let Some((node, depth)) = stack.pop() {
            if !seen.insert(node.pid) {
                continue;
            }
            let kids = children
                .get(&node.pid)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "{}{}  ·  PID {}  ·  {} filho(s)",
                "    ".repeat(depth.min(12)),
                node.name,
                node.pid,
                kids.len()
            );
            stack.extend(kids.iter().rev().map(|&child| (child, depth + 1)));
        }
    }
    let _ = writeln!(
        out,
        "{} processos sem grupo aparecem apenas no ranking.",
        rows.len() - seen.len()
    );
}

fn cpu(row: &Row) -> String {
    row.cpu
        .map_or_else(|| "—".into(), |value| format!("{value:.1}%"))
}

fn render(mut rows: Vec<Row>) -> String {
    rows.sort_unstable_by_key(|row| (Reverse(row.ram), row.pid));
    let mut output = format!(
        "{} processos  ·  Ordem por RAM residente (MiB)\nLeitura e escrita acumuladas em MiB, incluindo rede e dispositivos.\n— indica dado indisponível ou acesso restrito.\n\n",
        rows.len()
    );
    output.push_str(&ram_summary(&rows, crate::hardware::total_ram()));
    let mut high: Vec<_> = rows
        .iter()
        .filter(|r| r.cpu.is_some_and(|v| v >= 20.0))
        .collect();
    high.sort_by(|a, b| {
        b.cpu
            .partial_cmp(&a.cpu)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    if rows.iter().all(|r| r.cpu.is_none()) {
        output.push_str("Atualize a lista para medir a CPU entre duas consultas.\n\n");
    } else {
        let _ = writeln!(
            output,
            "CPU média desde a consulta anterior   ·   {} processos com 20% ou mais do total",
            high.len()
        );
        for row in high.iter().take(5) {
            let _ = writeln!(output, "    {}   {}   PID {}", cpu(row), row.name, row.pid);
        }
        output.push('\n');
    }
    let mut writers: Vec<_> = rows
        .iter()
        .filter_map(|row| Some((row.rates[1]?, row)))
        .filter(|(speed, _)| *speed > 0)
        .collect();
    writers.sort_by_key(|(speed, row)| (Reverse(*speed), row.pid));
    if rows.iter().any(|r| r.rates.iter().any(Option::is_some)) {
        output.push_str("E/S por segundo · média entre consultas, inclui rede e dispositivos.\n");
        if !writers.is_empty() {
            output.push_str("Maiores taxas de escrita de E/S · até 5 processos\n");
            for (speed, row) in writers.iter().take(5) {
                let _ = writeln!(
                    output,
                    "    {}   {}   PID {}",
                    rate_label(Some(*speed)),
                    row.name,
                    row.pid
                );
            }
        }
    } else {
        output.push_str(
            "E/S por segundo · atualize Processos em menos de 60 s para comparar duas consultas.\n",
        );
    }
    let cached = GPU.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let elapsed = cached
        .as_ref()
        .map(|(time, _)| time.elapsed().as_secs())
        .unwrap_or(60);
    if let Some((_, samples)) = cached
        .as_ref()
        .filter(|(_, s)| elapsed < 60 && !s.engines.is_empty())
    {
        let _=writeln!(output,"GPU · motor mais ocupado por processo há {elapsed} s, inclui zeros medidos. Atualize em Sensores. {} amostras coletadas.",samples.engines.len());
    } else {
        output.push_str(
            "GPU · consulte Sensores para coletar atividade por processo. Validade de 60 s.\n",
        );
    }
    if let Some((_, data)) = &cached {
        if elapsed < 60 && !data.memory.is_empty() {
            let _ = writeln!(
                output,
                "VRAM por adaptador · coleta iniciada há {elapsed} s · — indica dado indisponível."
            );
        } else if elapsed >= 60 {
            output.push_str("VRAM por processo · amostra vencida. Atualize em Sensores.\n");
        } else {
            output.push_str("VRAM por processo indisponível. Consulte Sensores.\n");
        }
    }
    for row in &rows {
        let gpu = cached
            .as_ref()
            .and_then(|(_, m)| gpu_value(row, &m.engines, elapsed))
            .map(|value| format!("   |   GPU {value:.1}%"))
            .unwrap_or_default();
        let _ = writeln!(
            output,
            "{} MiB   {}   |   PID {}   Pai {}   |   CPU {}{gpu}   |   Leitura {}   Escrita {}\n    {}",
            mib(row.ram),
            row.name,
            row.pid,
            row.parent,
            cpu(row),
            mib(row.read),
            mib(row.written),
            row.path.as_deref().unwrap_or("—")
        );
        if row.rates.iter().any(Option::is_some) {
            let _ = writeln!(
                output,
                "    E/S   Leitura {}   Escrita {}",
                rate_label(row.rates[0]),
                rate_label(row.rates[1])
            );
        }
        if let Some((_, data)) = &cached {
            if let Some(devices) = memory_for(row, &data.memory, elapsed) {
                for (device, (dedicated, shared)) in devices {
                    let _ = writeln!(
                        output,
                        "    VRAM [{device}]   Dedicada {}   Compartilhada {}",
                        memory_size(*dedicated),
                        memory_size(*shared)
                    );
                }
            }
        }
    }
    tree(&rows, &mut output);
    output
}

static PREVIOUS: Mutex<History> = Mutex::new(BTreeMap::new());
pub fn reset() {
    PREVIOUS.lock().unwrap().clear();
    clear_gpu();
    filters::clear();
}
pub fn report() -> String {
    match snapshot() {
        Ok(mut rows) => {
            // SAFETY: ALL_PROCESSOR_GROUPS returns the system-wide count.
            let processors = unsafe { GetActiveProcessorCount(u16::MAX) };
            if let Ok(mut previous) = PREVIOUS.lock() {
                update(&mut rows, &mut previous, processors);
            }
            let peak = rows.iter().filter_map(|r| r.ram).max();
            let busy = rows.iter().filter_map(|r| r.cpu).reduce(f64::max);
            crate::facts::stage([
                ("Processos", rows.len().to_string()),
                (
                    "Maior uso de RAM",
                    peak.map_or_else(|| "—".into(), |v| format!("{:.1} MiB", v as f64 / 1048576.)),
                ),
                (
                    "Maior uso de CPU",
                    busy.map_or_else(|| "—".into(), |v| format!("{v:.1}%")),
                ),
            ]);
            filters::capture(&rows);
            render(rows)
        }
        Err(error) => {
            filters::clear();
            format!("Não foi possível consultar os processos. {error}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_accounts_for_cores_and_reused_pids() {
        let first = Timing {
            created: 1,
            ticks: 5,
            when: Instant::now(),
        };
        let last = Timing {
            created: 1,
            ticks: 10_000_005,
            when: first.when + std::time::Duration::from_secs(1),
        };
        assert_eq!(utilization(first, last, 4), Some(25.0));
        assert_eq!(utilization(first, Timing { created: 2, ..last }, 4), None);
        assert_eq!(utilization(first, first, 4), None);
    }

    #[test]
    fn tree_stops_on_cycles_and_includes_each_child_once() {
        let row = |pid, parent| Row {
            pid,
            parent,
            ..Default::default()
        };
        let mut out = String::new();
        tree(&[row(1, 2), row(2, 1), row(3, 2)], &mut out);
        assert_eq!(out.matches("PID 1").count(), 1);
        assert_eq!(out.matches("PID 2").count(), 1);
        assert_eq!(out.matches("PID 3").count(), 1);
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn windows_x64_layout() {
        assert_eq!(size_of::<ProcessEntry>(), 568);
        assert_eq!(size_of::<MemoryCounters>(), 72);
        assert_eq!(size_of::<IoCounters>(), 48);
    }

    #[test]
    fn inaccessible_processes_sort_after_zero() {
        let row = |pid, ram| Row {
            pid,
            ram,
            ..Row::default()
        };
        let output = render(vec![row(1, None), row(2, Some(0)), row(3, Some(1_048_576))]);
        assert!(output.find("PID 3").unwrap() < output.find("PID 2").unwrap());
        assert!(output.find("PID 2").unwrap() < output.find("PID 1").unwrap());
        assert_eq!(mib(None), "—");
        assert_eq!(mib(Some(1_048_576)), "1.0");
    }

    #[test]
    fn current_process_is_visible() {
        let rows = snapshot().unwrap();
        let own = rows
            .iter()
            .find(|row| row.pid == std::process::id())
            .unwrap();
        assert!(own.ram.is_some() && own.path.is_some() && own.read.is_some());
    }
}

/// Creation time, name and total bytes written by each readable process.
pub(crate) fn writers() -> Option<BTreeMap<u32, (u64, String, u64)>> {
    let rows = snapshot().ok()?;
    Some(
        rows.into_iter()
            .filter_map(|r| Some((r.pid, (r.timing?.created, r.name, r.written?))))
            .collect(),
    )
}

pub fn names() -> BTreeMap<u32, String> {
    checked_names().unwrap_or_default()
}

pub(crate) fn checked_names() -> Option<BTreeMap<u32, String>> {
    let mut names = BTreeMap::new();
    // Only enumerate the image names. No per-process handles or elevated rights.
    unsafe {
        let raw = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if raw as isize == -1 {
            return None;
        }
        let handle = Handle(raw);
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = size_of::<ProcessEntry>() as u32;
        let mut ok = Process32FirstW(handle.0, &mut entry);
        while ok != 0 {
            names.insert(entry.pid, decode(&entry.name));
            ok = Process32NextW(handle.0, &mut entry);
        }
        if std::io::Error::last_os_error().raw_os_error() != Some(18) || names.is_empty() {
            return None; // Only ERROR_NO_MORE_FILES indicates complete enumeration.
        }
    }
    Some(names)
}
pub fn image(pid: u32) -> std::io::Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let raw = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    let handle = Handle(raw);
    let mut buf = vec![0u16; 32768];
    let mut len = buf.len() as u32;
    if unsafe { QueryFullProcessImageNameW(handle.0, 0, buf.as_mut_ptr(), &mut len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(std::ffi::OsString::from_wide(&buf[..len as usize]).into())
}
#[test]
fn resolves_self() {
    assert_eq!(
        image(std::process::id()).unwrap(),
        std::env::current_exe().unwrap()
    );
    assert!(image(0).is_err())
}

// Rows already sorted by resident bytes, descending.
fn ram_summary(rows: &[Row], total: Option<u64>) -> String {
    let Some(total) = total.filter(|v| *v > 0) else {
        return "RAM física indisponível. Classificação suspensa.\n".into();
    };
    let mut count = 0;
    let mut list = String::new();
    let mut unknown = 0;
    for r in rows {
        let Some(bytes) = r.ram.filter(|b| *b <= total) else {
            unknown += 1;
            continue;
        };
        if bytes >= total.div_ceil(10) {
            count += 1;
            if count <= 5 {
                let _ = writeln!(
                    list,
                    "    {:.1}%   {} MiB   {}   PID {}",
                    bytes as f64 * 100. / total as f64,
                    mib(r.ram),
                    r.name,
                    r.pid
                );
            }
        }
    }
    format!("RAM alta · {count} com pelo menos 10% da RAM física · {unknown} sem leitura válida\n{list}Até 5 destaques. A memória residente inclui páginas compartilhadas.\n\n")
}
#[test]
fn ram_threshold_and_unavailable() {
    let rows = [Some(101), Some(100), Some(99), None].map(|ram| Row {
        pid: ram.unwrap_or_default() as u32,
        ram,
        ..Default::default()
    });
    let s = ram_summary(&rows, Some(1000));
    assert!(
        s.contains("2 com")
            && s.contains("1 sem")
            && s.contains("PID 100")
            && !s.contains("PID 99")
    );
    assert!(ram_summary(&rows, Some(1001)).contains("1 com"));
    for v in [None, Some(0)] {
        assert!(ram_summary(&rows, v).contains("suspensa"))
    }
}
#[test]
fn ram_limits_and_bounds() {
    let rows = (1..=7)
        .map(|pid| Row {
            pid,
            ram: Some(u64::MAX),
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let s = ram_summary(&rows, Some(u64::MAX));
    assert!(s.contains("7 com"));
    assert_eq!(s.matches("PID ").count(), 5);
    assert!(ram_summary(&rows, Some(100)).contains("7 sem"));
}

type Engines = BTreeMap<u32, (u64, f64)>;
static GPU: Mutex<Option<(Instant, Graphics)>> = Mutex::new(None);
pub fn clear_gpu() {
    *GPU.lock().unwrap_or_else(|e| e.into_inner()) = None;
}
pub fn gpu_identities() -> (Instant, BTreeMap<u32, u64>) {
    let start = Instant::now();
    let ids = snapshot()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|r| Some((r.pid, r.timing?.created)))
        .collect();
    (start, ids)
}
fn parse_engines(ids: &BTreeMap<u32, u64>, raw: &str) -> Engines {
    let mut values = Engines::new();
    for line in raw.lines() {
        let Some((pid, v)) = line
            .strip_prefix("PID|Engine|")
            .and_then(|s| s.split_once('|'))
        else {
            continue;
        };
        let (Ok(pid), Ok(v)) = (pid.parse::<u32>(), v.parse::<f64>()) else {
            continue;
        };
        if let Some(&created) = ids
            .get(&pid)
            .filter(|&&t| t != 0 && pid != 0 && v >= 0. && v <= 100.)
        {
            let entry = values.entry(pid).or_insert((created, v));
            entry.1 = entry.1.max(v);
        }
    }
    values
}
pub fn store_gpu((time, ids): (Instant, BTreeMap<u32, u64>), raw: &str) {
    let values = Graphics {
        engines: parse_engines(&ids, raw),
        memory: parse_memory(&ids, raw),
    };
    *GPU.lock().unwrap_or_else(|e| e.into_inner()) = Some((time, values));
}
fn gpu_value(row: &Row, values: &Engines, age: u64) -> Option<f64> {
    let &(created, value) = values.get(&row.pid)?;
    valid_identity(row, created, age).then_some(value)
}
#[test]
fn gpu_peak_and_identity() {
    let ids = BTreeMap::from([(8, 11), (9, 12)]);
    let v = parse_engines(
        &ids,
        "PID|Engine|8|20\nPID|Engine|8|55\nPID|Engine|8|101\nPID|Engine|9|NaN\nPID|Engine|10|50",
    );
    assert_eq!(v.len(), 1);
    let mut row = Row {
        pid: 8,
        ..Default::default()
    };
    assert_eq!(gpu_value(&row, &v, 1), None);
    row.timing = Some(Timing {
        created: 11,
        ticks: 1,
        when: Instant::now(),
    });
    assert_eq!(gpu_value(&row, &v, 59), Some(55.));
    assert_eq!(gpu_value(&row, &v, 60), None);
    row.timing.as_mut().unwrap().created = 42;
    assert_eq!(gpu_value(&row, &v, 0), None);
}

type Devices = BTreeMap<String, (Option<u64>, Option<u64>)>;
type VideoMemory = BTreeMap<u32, (u64, Devices)>;
#[derive(Clone)]
struct Graphics {
    engines: Engines,
    memory: VideoMemory,
}
fn valid_identity(row: &Row, created: u64, age: u64) -> bool {
    age < 60 && created != 0 && row.timing.is_some_and(|t| t.created == created)
}
fn memory_for<'a>(row: &Row, values: &'a VideoMemory, age: u64) -> Option<&'a Devices> {
    let (created, devices) = values.get(&row.pid)?;
    valid_identity(row, *created, age).then_some(devices)
}
fn memory_size(v: Option<u64>) -> String {
    match v {
        None => "—".into(),
        Some(0) => "0 MiB".into(),
        Some(n) if n < 104858 => format!("{n} B"),
        Some(n) => format!("{:.1} MiB", n as f64 / 1048576.),
    }
}
fn parse_memory(ids: &BTreeMap<u32, u64>, raw: &str) -> VideoMemory {
    let mut result = VideoMemory::new();
    for line in raw.lines().filter_map(|line| line.strip_prefix("PM|")) {
        let mut f = line.split('|');
        let (Some(pid), Some(device), Some(d), Some(s), None) =
            (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        let Ok(pid) = pid.parse::<u32>() else {
            continue;
        };
        let Some(&created) = ids.get(&pid) else {
            continue;
        };
        if pid == 0
            || created == 0
            || !device.starts_with("luid_")
            || device.len() > 80
            || !device
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            continue;
        }
        let metric = |text: &str| text.parse::<u64>().ok().filter(|v| *v != u64::MAX);
        let pair = (metric(d), metric(s));
        if pair == (None, None) {
            continue;
        }
        let devices = &mut result
            .entry(pid)
            .or_insert_with(|| (created, Devices::new()))
            .1;
        devices
            .entry(device.to_ascii_lowercase())
            .and_modify(|old| {
                if old.0 != pair.0 {
                    old.0 = None;
                }
                if old.1 != pair.1 {
                    old.1 = None;
                }
            })
            .or_insert(pair);
    }
    result
}
#[test]
fn memory_identity_expiry_and_adapters() {
    let m = parse_memory(
        &BTreeMap::from([(8, 11)]),
        "PM|8|luid_a|0|\nPM|8|luid_b||4096\nPM|9|luid_a|1|2",
    );
    let mut r = Row {
        pid: 8,
        ..Default::default()
    };
    assert_eq!(m.len(), 1);
    assert!(memory_for(&r, &m, 0).is_none());
    r.timing = Some(Timing {
        created: 11,
        ticks: 0,
        when: Instant::now(),
    });
    let devices = memory_for(&r, &m, 59).unwrap();
    assert_eq!(devices["luid_a"], (Some(0), None));
    assert_eq!(devices["luid_b"], (None, Some(4096)));
    assert!(memory_for(&r, &m, 60).is_none());
    r.timing.as_mut().unwrap().created = 12;
    assert!(memory_for(&r, &m, 0).is_none());
}
#[test]
fn memory_conflicts_and_units() {
    let m = parse_memory(
        &BTreeMap::from([(8, 11)]),
        "PM|8|luid_a|0|5\nPM|8|luid_a|2|5\nPM|8|luid_b|-1|NaN\nPM|8|luid_c|18446744073709551615|",
    );
    assert_eq!(m[&8].1.len(), 1);
    assert_eq!(m[&8].1["luid_a"], (None, Some(5)));
    assert_eq!(memory_size(None), "—");
    assert_eq!(memory_size(Some(0)), "0 MiB");
    assert_eq!(memory_size(Some(1)), "1 B");
    assert_eq!(memory_size(Some(1048576)), "1.0 MiB");
}

#[test]
fn per_process_io_interval() {
    let a = Timing {
        created: 99,
        ticks: 0,
        when: Instant::now(),
    };
    let later = |ms| Timing {
        when: a.when + std::time::Duration::from_millis(ms),
        ..a
    };
    let old = [Some(1), Some(50)];
    let new = [Some(1), Some(2097202)];
    assert_eq!(io_rates(a, later(2000), old, new), [Some(0), Some(1048576)]);
    for ms in [0, 99, 60000] {
        assert_eq!(io_rates(a, later(ms), old, new), [None; 2]);
    }
    assert_eq!(
        io_rates(
            a,
            Timing {
                created: 2,
                ..later(1000)
            },
            old,
            new
        ),
        [None; 2]
    );
    assert_eq!(io_rates(a, later(1000), new, old), [Some(0), None]);
    assert_eq!(
        io_rates(a, later(1000), [None, Some(0)], old),
        [None, Some(50)]
    );
}
#[test]
fn per_process_io_ranking() {
    let t = Timing {
        created: 1,
        ticks: 0,
        when: Instant::now(),
    };
    let mut rows = [2, 3].map(|pid| Row {
        pid,
        timing: Some(t),
        written: Some(0),
        ..Default::default()
    });
    let mut history = History::new();
    update(&mut rows, &mut history, 1);
    assert!(rows.iter().all(|r| r.rates == [None; 2]));
    for row in &mut rows {
        row.written = Some(row.pid as u64 * 1024);
        row.timing.as_mut().unwrap().when += std::time::Duration::from_secs(1);
    }
    update(&mut rows, &mut history, 1);
    let out = render(Vec::from(rows));
    assert!(out.find("3.0 KiB/s").unwrap() < out.find("2.0 KiB/s").unwrap());
    assert!(out.contains("Leitura —   Escrita 3.0 KiB/s"));
}

#[path = "process_filters.rs"]
pub mod filters;
