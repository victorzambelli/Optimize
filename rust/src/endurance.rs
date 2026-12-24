use std::{
    fs,
    io::{self, Write},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
fn interval(delta: i128, ms: i128) -> &'static str {
    if delta <= 0 {
        "clock-back"
    } else if delta * 2 > ms * 3 {
        "gap"
    } else if delta * 2 < ms {
        "early"
    } else {
        "ok"
    }
}
// Session-local lifetime only. Dropping the last handle releases the name even on a crash.
struct CollectorSlot(windows_sys::Win32::Foundation::HANDLE);
impl Drop for CollectorSlot {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}
fn acquire_slot(name: &str) -> io::Result<CollectorSlot> {
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(
            attrs: *const std::ffi::c_void,
            owner: i32,
            name: *const u16,
        ) -> windows_sys::Win32::Foundation::HANDLE;
    }
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let ptr = unsafe { CreateMutexW(std::ptr::null(), 0, wide.as_ptr()) };
    let error = io::Error::last_os_error();
    if ptr.is_null() {
        return Err(error);
    }
    let guard = CollectorSlot(ptr);
    if error.kind() == io::ErrorKind::AlreadyExists {
        return Err(error);
    }
    Ok(guard)
}

#[test]
fn collector_slot_is_exclusive_and_reusable() {
    let name = format!(r"Local\OptFixture-{}", std::process::id());
    let first = acquire_slot(&name).unwrap();
    assert!(matches!(acquire_slot(&name),Err(e) if e.kind()==io::ErrorKind::AlreadyExists));
    drop(first);
    assert!(acquire_slot(&name).is_ok());
}

pub fn run(short: bool) -> io::Result<()> {
    let _slot = if short {
        None
    } else {
        Some(acquire_slot(r"Local\Optimize4-Native-24h-v1")?)
    };
    let clock = || {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)
    };
    let root = std::env::temp_dir().join(format!("OptimizeFixture-{:032x}", clock()?.as_nanos()));
    fs::create_dir(&root)?;
    fs::File::create_new(root.join(".optimize-fixture"))?;
    let input = root.join("input");
    fs::create_dir(&input)?;
    let csv = root.with_extension("csv");
    let mut log = fs::File::create_new(&csv)?;
    writeln!(log, "sample,unix_ms,delta_ms,timing,state,active,newAlerts")?;
    let (count, period) = if short { (3, 5000) } else { (97, 900000) };
    let mut last = None;
    let mut active = 0;
    let mut issue = false;
    for n in 1..=count {
        let begin = Instant::now();
        let now = clock()?.as_millis() as i128;
        let delta = now - last.unwrap_or(now);
        let timing = if last.is_none() {
            "start"
        } else {
            interval(delta, period)
        };
        last = Some(now);
        if !matches!(timing, "start" | "ok") {
            issue = true;
        }
        let result = (|| -> io::Result<u8> {
            fs::File::create_new(input.join(format!("sample-{n}.bin")))?.write_all(&[1])?;
            crate::storage::fixture(&root)?;
            let text = fs::read_to_string(root.join("result.txt"))?;
            if text.contains("Análise parcial")
                || (n > 1
                    && (!text.contains("Intervalo desde a")
                        || !text.contains("Tamanho total da pasta: +1.0 B")))
            {
                return Err(io::Error::other("history"));
            }
            Ok(crate::tray::warnings(&text).0)
        })();
        let (state, new) = match result {
            Ok(flags) => {
                let new = crate::tray::newly_active(active, flags);
                active = flags;
                ("ok", new)
            }
            Err(_) => {
                issue = true;
                ("failed", 0)
            }
        };
        writeln!(log, "{n},{now},{delta},{timing},{state},{active},{new}")?;
        log.sync_data()?;
        if state == "failed" {
            break;
        }
        if n < count {
            std::thread::sleep(
                Duration::from_millis(period as u64).saturating_sub(begin.elapsed()),
            );
        }
    }
    drop(log);
    validate(&csv, short)?;
    if issue {
        return Err(io::Error::other("review CSV"));
    }
    Ok(())
}
#[test]
fn schedule_limits() {
    for (d, status) in [
        (0, "clock-back"),
        (-1, "clock-back"),
        (449999, "early"),
        (450000, "ok"),
        (1350000, "ok"),
        (1350001, "gap"),
    ] {
        assert_eq!(interval(d, 900000), status);
    }
}

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid monitor CSV")
}
pub fn validate(path: &std::path::Path, short: bool) -> io::Result<()> {
    use std::io::Read;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    let mut parts = path.components();
    if !matches!(parts.next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || !path.is_absolute()
        || path.extension() != Some(std::ffi::OsStr::new("csv"))
    {
        return Err(bad());
    }
    crate::storage::check_log_parent(path.parent().ok_or_else(bad)?)?;
    let file = fs::File::options()
        .read(true)
        .custom_flags(0x00200000)
        .open(path)?;
    let m = file.metadata()?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 || m.len() > 65536 {
        return Err(bad());
    }
    let mut text = String::new();
    file.take(65537).read_to_string(&mut text)?;
    if text.len() > 65536 {
        return Err(bad());
    }
    verify(&text, short)
}
fn verify(text: &str, short: bool) -> io::Result<()> {
    let mut rows = text.trim_start_matches('\u{feff}').lines();
    if rows.next() != Some("sample,unix_ms,delta_ms,timing,state,active,newAlerts") {
        return Err(bad());
    }
    let (count, ms) = if short { (3, 5000) } else { (97, 900000) };
    let mut first = 0;
    let mut prev = 0;
    let mut flags = 0;
    for n in 1..=count {
        let mut fields = rows.next().ok_or_else(bad)?.split(',');
        let num = |v: Option<&str>| v.and_then(|x| x.parse::<u64>().ok()).ok_or_else(bad);
        if num(fields.next())? != n {
            return Err(bad());
        }
        let now = num(fields.next())?;
        let dt = num(fields.next())?;
        let label = fields.next();
        if n == 1 {
            first = now;
            prev = now;
        }
        if now.checked_sub(prev) != Some(dt)
            || label != Some(if n == 1 { "start" } else { "ok" })
            || fields.next() != Some("ok")
            || (n > 1 && interval(dt as i128, ms as i128) != "ok")
        {
            return Err(bad());
        }
        let current = num(fields.next())?;
        if current > 3
            || num(fields.next())? != crate::tray::newly_active(flags, current as u8) as u64
            || fields.next().is_some()
        {
            return Err(bad());
        }
        flags = current as u8;
        prev = now;
    }
    if rows.next().is_some() || prev - first < ms * (count - 1) {
        return Err(bad());
    }
    Ok(())
}
#[test]
fn validate_series() {
    let mut data=String::from("sample,unix_ms,delta_ms,timing,state,active,newAlerts\n1,100,0,start,ok,1,1\n2,5100,5000,ok,ok,1,0\n3,10100,5000,ok,ok,3,2\n");
    assert!(verify(&data, true).is_ok());
    assert!(verify(&data, false).is_err());
    for (old, new) in [
        ("1,0\n", "1,1\n"),
        ("3,2\n", "3,2,x\n"),
        ("2,5100", "2,4100"),
        ("ok,ok", "ok,failed"),
        ("3,10100", "4,10100"),
        ("3,10100,5000", "3,10099,4999"),
        ("sample", "junk"),
    ] {
        assert!(verify(&data.replace(old, new), true).is_err(), "{old}");
    }
    data.truncate(data.find('\n').unwrap() + 1);
    for i in 0..97 {
        data.push_str(&format!(
            "{},{},{},{},ok,0,0\n",
            i + 1,
            i * 900000,
            if i == 0 { 0 } else { 900000 },
            if i == 0 { "start" } else { "ok" }
        ));
    }
    assert!(verify(&data, false).is_ok());
    assert!(verify(&data.replace("2,900000,900000", "2,1800000,1800000"), false).is_err());
}
