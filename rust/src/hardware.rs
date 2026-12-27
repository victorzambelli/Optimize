//! Local, read-only Windows x64 dashboard. Call report on a worker thread.
use std::{fmt::Write, mem::size_of, thread, time::Duration};

#[repr(C)]
#[derive(Default)]
struct Memory {
    length: u32,
    load: u32,
    total: u64,
    available: u64,
    total_page: u64,
    available_page: u64,
    total_virtual: u64,
    available_virtual: u64,
    extended_virtual: u64,
}

#[repr(C)]
#[derive(Default)]
struct Power {
    ac: u8,
    battery_flags: u8,
    percent: u8,
    saver: u8,
    remaining: u32,
    full_lifetime: u32,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct FileTime {
    low: u32,
    high: u32,
}

impl FileTime {
    fn ticks(self) -> u64 {
        (u64::from(self.high) << 32) | u64::from(self.low)
    }
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GlobalMemoryStatusEx(status: *mut Memory) -> i32;
    fn GetSystemPowerStatus(status: *mut Power) -> i32;
    fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
    fn GetTickCount64() -> u64;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetDiskFreeSpaceExW(
        root: *const u16,
        available: *mut u64,
        total: *mut u64,
        free: *mut u64,
    ) -> i32;
}

pub fn times() -> Option<[u64; 3]> {
    let mut idle = FileTime::default();
    let mut kernel = FileTime::default();
    let mut user = FileTime::default();
    // SAFETY: each output is a separate initialized FILETIME.
    (unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) } != 0)
        .then(|| [idle.ticks(), kernel.ticks(), user.ticks()])
}

pub fn usage(start: [u64; 3], end: [u64; 3]) -> Option<f64> {
    // Windows counts idle time as part of kernel time.
    let idle = end[0].checked_sub(start[0])?;
    let kernel = end[1].checked_sub(start[1])?;
    let user = end[2].checked_sub(start[2])?;
    let total = kernel.checked_add(user)?;
    let busy = total.checked_sub(idle)?;
    (total > 0).then(|| 100.0 * busy as f64 / total as f64)
}

#[cfg(target_arch = "x86_64")]
fn cpu_name() -> Option<String> {
    use std::arch::x86_64::__cpuid;
    let mut bytes = Vec::with_capacity(48);
    // SAFETY: CPUID is available on x64. Check extended leaves before reading.
    #[allow(unused_unsafe)]
    unsafe {
        if __cpuid(0x8000_0000).eax < 0x8000_0004 {
            return None;
        }
        for leaf in 0x8000_0002..=0x8000_0004 {
            let r = __cpuid(leaf);
            for word in [r.eax, r.ebx, r.ecx, r.edx] {
                bytes.extend_from_slice(&word.to_le_bytes());
            }
        }
    }
    let name = String::from_utf8(bytes).ok()?;
    let name = name.trim_matches('\0').trim();
    (!name.is_empty()).then(|| name.to_owned())
}

#[cfg(not(target_arch = "x86_64"))]
fn cpu_name() -> Option<String> {
    None
}

fn gib(bytes: u64) -> f64 {
    bytes as f64 / 1_073_741_824.0
}

fn drives(out: &mut String) -> Vec<crate::chart::Volume> {
    let mut volumes = Vec::new();
    // SAFETY: no arguments, bitmask uses bit 0 for A.
    let mask = unsafe { GetLogicalDrives() };
    let mut found = false;
    for index in 0..26 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = b'A' + index;
        let root = [u16::from(letter), 58, 92, 0];
        // SAFETY: root is a NUL-terminated UTF-16 drive root.
        if unsafe { GetDriveTypeW(root.as_ptr()) } != 3 {
            continue; // DRIVE_FIXED only
        }
        found = true;
        let letter = char::from(letter);
        let mut available = 0;
        let mut total = 0;
        // SAFETY: both outputs are valid u64s. Last output is optional.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                root.as_ptr(),
                &mut available,
                &mut total,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || total == 0 || available > total {
            let _ = writeln!(out, "{letter}:   Espaço indisponível");
            continue;
        }
        let percent = 100.0 * available as f64 / total as f64;
        volumes.push(crate::chart::Volume {
            letter,
            free: gib(available),
            total: gib(total),
        });
        let alert = if percent < 10.0 {
            "   •   Pouco espaço"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "{letter}:   {:.1} GiB livres de {:.1} GiB   ({percent:.1}% livres){alert}",
            gib(available),
            gib(total)
        );
    }
    if !found {
        out.push_str("Nenhuma unidade fixa acessível.\n");
    }
    volumes
}

pub fn report() -> String {
    let mut out = String::from("PROCESSADOR\n");
    let cpu = cpu_name();
    if let Some(name) = cpu.as_ref() {
        let _ = writeln!(out, "{name}");
    }
    if let Ok(count) = thread::available_parallelism() {
        let _ = writeln!(out, "Processadores lógicos disponíveis   {count}");
    }
    let load = times().and_then(|start| {
        thread::sleep(Duration::from_millis(200));
        usage(start, times()?)
    });
    match load {
        Some(value) => {
            let _ = writeln!(out, "Uso da CPU   {value:.1}%");
        }
        None => out.push_str("Uso da CPU indisponível\n"),
    }
    out.push_str("\nMEMÓRIA RAM\n");
    let (mem, valid) = physical_memory();

    if valid {
        let _ = writeln!(
            out,
            "{}% em uso   •   {:.1} GiB de {:.1} GiB   •   {:.1} GiB disponíveis",
            mem.load,
            gib(mem.total - mem.available),
            gib(mem.total),
            gib(mem.available)
        );
    } else {
        out.push_str("Leitura indisponível\n");
    }
    out.push_str("\nUNIDADES FIXAS\n");
    let volume = drives(&mut out);
    crate::chart::sample(
        [load, valid.then_some(mem.load as f64)],
        cpu,
        valid.then(|| (gib(mem.total - mem.available), gib(mem.total))),
        volume,
    );
    out.push_str("\nSISTEMA\n");
    // SAFETY: GetTickCount64 accepts no inputs.
    let minutes = unsafe { GetTickCount64() } / 60_000;
    let _ = writeln!(
        out,
        "Desde a inicialização   {} d  {} h  {} min",
        minutes / 1440,
        minutes / 60 % 24,
        minutes % 60
    );
    let mut power = Power::default();
    // SAFETY: power is a writable SYSTEM_POWER_STATUS.
    if unsafe { GetSystemPowerStatus(&mut power) } != 0 {
        match power.ac {
            1 => out.push_str("Fonte de energia   Rede elétrica\n"),
            0 => out.push_str("Fonte de energia   Bateria\n"),
            _ => {}
        }
        if power.battery_flags & 128 == 0 && power.percent <= 100 {
            let _ = writeln!(out, "Carga da bateria   {}%", power.percent);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_excludes_idle_once() {
        assert_eq!(usage([10, 20, 5], [85, 100, 25]), Some(25.0));
        assert_eq!(usage([0; 3], [100, 100, 0]), Some(0.0));
        assert_eq!(usage([0; 3], [0, 100, 0]), Some(100.0));
    }

    #[test]
    fn invalid_samples_do_not_fake_zero() {
        assert_eq!(usage([0; 3], [0; 3]), None);
        assert_eq!(usage([0; 3], [11, 10, 0]), None);
        assert_eq!(usage([1; 3], [0; 3]), None);
    }

    #[test]
    fn windows_layout_and_time() {
        assert_eq!(size_of::<Memory>(), 64);
        assert_eq!(size_of::<Power>(), 12);
        assert_eq!(size_of::<FileTime>(), 8);
        assert_eq!(FileTime { low: 5, high: 1 }.ticks(), (1u64 << 32) + 5);
    }
}

fn physical_memory() -> (Memory, bool) {
    let mut mem = Memory {
        length: size_of::<Memory>() as u32,
        ..Memory::default()
    };
    // SAFETY: MEMORYSTATUSEX has the required length field initialized.
    let valid = unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 && mem.total >= mem.available;
    let ok = valid && mem.total > 0;
    (mem, ok)
}
pub fn ram_load() -> Option<u32> {
    let (mem, valid) = physical_memory();
    valid.then_some(mem.load)
}
pub fn total_ram() -> Option<u64> {
    let (mem, valid) = physical_memory();
    valid.then_some(mem.total)
}
