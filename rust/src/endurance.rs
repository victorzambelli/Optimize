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
pub fn run(short: bool) -> io::Result<()> {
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
    let mut log = fs::File::create_new(root.with_extension("csv"))?;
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
