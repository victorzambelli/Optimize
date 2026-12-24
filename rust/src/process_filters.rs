use super::*;
struct Item {
    pid: u32,
    name: String,
    values: [Option<f64>; 5],
}
struct Frame {
    at: Instant,
    gpu: Option<Instant>,
    items: Vec<Item>,
}
static FRAME: Mutex<Option<Frame>> = Mutex::new(None);
pub(super) fn clear() {
    *FRAME.lock().unwrap() = None;
}
// Only sum a metric when every reported adapter has a value.
fn video_totals(row: &Row, memory: &VideoMemory, age: u64) -> [Option<f64>; 2] {
    let Some(devices) = memory_for(row, memory, age).filter(|d| !d.is_empty()) else {
        return [None; 2];
    };
    [false, true].map(|shared| {
        devices
            .values()
            .try_fold(0u64, |sum, &(d, s)| {
                sum.checked_add(if shared { s? } else { d? })
            })
            .map(|n| n as f64 / 1048576.)
    })
}
pub(super) fn capture(rows: &[Row]) {
    let cache = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let items = rows
        .iter()
        .map(|r| {
            let [dedicated, shared] = cache
                .as_ref()
                .map(|(t, g)| video_totals(r, &g.memory, t.elapsed().as_secs()))
                .unwrap_or([None; 2]);
            Item {
                pid: r.pid,
                name: r.name.clone(),
                values: [
                    r.ram.map(|n| n as f64 / 1048576.),
                    cache
                        .as_ref()
                        .and_then(|(t, g)| gpu_value(r, &g.engines, t.elapsed().as_secs())),
                    r.rates[1].map(|n| n as f64 / 1048576.),
                    dedicated,
                    shared,
                ],
            }
        })
        .collect();
    *FRAME.lock().unwrap() = Some(Frame {
        at: Instant::now(),
        gpu: cache.as_ref().map(|x| x.0),
        items,
    });
}
const HELP:&str="Filtros de Processos\nram>=512 gpu>=5 escrita>=1 ordem:escrita\nRAM em MiB, GPU em %, escrita de E/S em MiB/s.\ndedicada>=512 compartilhada=? ordem:dedicada\nMemória gráfica em MiB, soma dos adaptadores informados. Métrica parcial aparece como indisponível.\nCombine com nome ou PID. Operadores >= <= > < =. Use gpu=? para indisponível e gpu=0 para zero medido.\nordem:ram, ordem:gpu, ordem:escrita, ordem:dedicada ou ordem:compartilhada, maior primeiro. Empates por PID. Atualize Sensores para GPU, Processos duas vezes para escrita.";
const KEYS: [&str; 5] = ["ram", "gpu", "escrita", "dedicada", "compartilhada"];
fn parse_metric(s: &str) -> Option<usize> {
    KEYS.iter().position(|&k| k == s)
}
fn execute(frame: &Frame, q: &str, now: Instant) -> Option<String> {
    let lower = q.to_lowercase();
    let mut terms = Vec::new();
    let mut checks = Vec::new();
    let mut order = None;
    for token in lower.split_whitespace() {
        if let Some(key) = token.strip_prefix("ordem:") {
            if order.is_some() {
                return Some(HELP.into());
            }
            let Some(i) = parse_metric(key) else {
                return Some(HELP.into());
            };
            order = Some(i);
            continue;
        }
        let Some(pos) = token.find(['<', '>', '=']) else {
            terms.push(token);
            continue;
        };
        let Some(i) = parse_metric(&token[..pos]) else {
            return Some(HELP.into());
        };
        let tail = &token[pos..];
        let Some(op) = [">=", "<=", ">", "<", "="]
            .into_iter()
            .find(|op| tail.starts_with(op))
        else {
            return Some(HELP.into());
        };
        let text = &tail[op.len()..];
        let target = if text == "?" && op == "=" {
            None
        } else {
            let Ok(n) = text.replace(',', ".").parse::<f64>() else {
                return Some(HELP.into());
            };
            if !text
                .bytes()
                .all(|b| b.is_ascii_digit() || b == b'.' || b == b',')
                || !n.is_finite()
                || n > if i == 1 {
                    100.
                } else {
                    u64::MAX as f64 / 1048576.
                }
            {
                return Some(HELP.into());
            }
            Some(n)
        };
        checks.push((i, op, target));
    }
    if checks.is_empty() && order.is_none() {
        return None;
    }
    if now.saturating_duration_since(frame.at).as_secs() >= 60 {
        return Some("Amostra vencida. Atualize Processos.".into());
    }
    let gpu_valid = frame
        .gpu
        .is_some_and(|t| now.saturating_duration_since(t).as_secs() < 60);
    let mut hits = Vec::new();
    for item in &frame.items {
        let mut v = item.values;
        if !gpu_valid {
            v[1] = None;
            v[3] = None;
            v[4] = None;
        }
        if !terms.is_empty() {
            let s = format!("{} pid {}", item.name.to_lowercase(), item.pid);
            if !terms.iter().all(|t| s.contains(t)) {
                continue;
            }
        }
        if checks.iter().all(|&(i, op, target)| match (v[i], target) {
            (None, None) => true,
            (Some(x), Some(y)) => match op {
                ">=" => x >= y,
                "<=" => x <= y,
                ">" => x > y,
                "<" => x < y,
                _ => x == y,
            },
            _ => false,
        }) {
            hits.push((item, v));
        }
    }
    let key = order.unwrap_or(0);
    hits.sort_by(|a, b| {
        b.1[key]
            .partial_cmp(&a.1[key])
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.pid.cmp(&b.0.pid))
    });
    let mut out = format!(
        "Resultados: {} · ordem decrescente por {} · — indisponível\n",
        hits.len(),
        KEYS[key]
    );
    if !gpu_valid {
        out.push_str("GPU sem amostra recente. Atualize Sensores e volte a Processos.\n");
    }
    let label = |v: Option<f64>| match v {
        None => "—".into(),
        Some(0.) => "0".into(),
        Some(x) if x < 0.001 => "<0,001".into(),
        Some(x) => format!("{x:.3}"),
    };
    for (item, [ram, gpu, write, dedicated, shared]) in hits {
        let _ = writeln!(
            out,
            "PID {}   {}   | RAM {} MiB   GPU {}%   Escrita {} MiB/s   Dedicada {} MiB   Compartilhada {} MiB",
            item.pid,
            item.name,
            label(ram),
            label(gpu),
            label(write),label(dedicated),label(shared)
        );
    }
    Some(out)
}
pub fn apply(q: &str) -> Option<String> {
    if q.trim() == "?" {
        return Some(HELP.into());
    }
    execute(FRAME.lock().unwrap().as_ref()?, q, Instant::now())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Frame {
        let at = Instant::now();
        Frame {
            at,
            gpu: Some(at),
            items: [
                (9, Some(100.), Some(0.)),
                (3, Some(0.), None),
                (1, Some(100.), Some(2.5)),
                (2, None, Some(0.)),
            ]
            .into_iter()
            .map(|(pid, g, w)| Item {
                pid,
                name: "Demo".into(),
                values: [Some(512.), g, w, g, w],
            })
            .collect(),
        }
    }
    #[test]
    fn thresholds() {
        let f = sample();
        let run = |q| execute(&f, q, f.at).unwrap();
        assert!(run("demo ram>=512 gpu=100 escrita>=2,5").starts_with("Resultados: 1"));
        for (q, pid) in [
            ("gpu=0", 3),
            ("gpu=?", 2),
            ("escrita=?", 3),
            ("ram<=512 gpu>0 escrita<1", 9),
        ] {
            let s = run(q);
            assert!(s.starts_with("Resultados: 1") && s.contains(&format!("PID {pid} ")))
        }
        assert!(run("ram>512").starts_with("Resultados: 0"));
        for bad in [
            "gpu=101",
            "ram=-1",
            "escrita=NaN",
            "gpu=>5",
            "ordem:foo",
            "gpu<=?",
        ] {
            assert_eq!(run(bad), HELP)
        }
        assert!(execute(&f, "Demo", f.at).is_none());
    }
    #[test]
    fn stable_order_and_age() {
        let mut f = sample();
        for (q, ids) in [
            ("ordem:gpu", [1, 9, 3, 2]),
            ("ordem:escrita", [1, 2, 9, 3]),
            ("ordem:ram", [1, 2, 3, 9]),
        ] {
            let out = execute(&f, q, f.at).unwrap();
            let positions = ids.map(|id| out.find(&format!("PID {id} ")).unwrap());
            assert!(positions.windows(2).all(|w| w[0] < w[1]));
        }
        let later = f.at + std::time::Duration::from_secs(60);
        assert!(execute(&f, "gpu=0", later).unwrap().contains("vencida"));
        f.at = later;
        assert!(execute(&f, "gpu=?", later)
            .unwrap()
            .starts_with("Resultados: 4"));
    }

    #[test]
    fn video_filter_limits() {
        let mut f = sample();
        let run = |q| execute(&f, q, f.at).unwrap();
        assert!(run("dedicada=0 compartilhada=?").contains("PID 3 "));
        assert!(run("dedicada=? compartilhada=0").contains("PID 2 "));
        let view = run("dedicada>=100 ram>=512 ordem:compartilhada");
        assert!(view.starts_with("Resultados: 2"));
        assert!(view.find("PID 1 ").unwrap() < view.find("PID 9 ").unwrap());
        assert!(run("dedicada>512").starts_with("Resultados: 0"));
        assert_eq!(run("compartilhada>=?"), HELP);
        f.at += std::time::Duration::from_secs(60);
        assert!(execute(&f, "dedicada=? compartilhada=?", f.at)
            .unwrap()
            .starts_with("Resultados: 4"));
        assert!(execute(&f, "dedicada=0", f.at)
            .unwrap()
            .starts_with("Resultados: 0"));
    }
    #[test]
    fn video_totals_are_complete_or_unknown() {
        let mut row = Row {
            pid: 8,
            timing: Some(Timing {
                created: 11,
                ticks: 0,
                when: Instant::now(),
            }),
            ..Default::default()
        };
        let mut m = VideoMemory::from([(
            8,
            (
                11,
                Devices::from([
                    ("a".into(), (Some(0), Some(1048576))),
                    ("b".into(), (None, Some(524288))),
                ]),
            ),
        )]);
        assert_eq!(video_totals(&row, &m, 59), [None, Some(1.5)]);
        m.get_mut(&8)
            .unwrap()
            .1
            .insert("b".into(), (Some(0), Some(u64::MAX)));
        assert_eq!(video_totals(&row, &m, 59), [Some(0.), None]);
        assert_eq!(video_totals(&row, &m, 60), [None; 2]);
        row.timing.as_mut().unwrap().created = 12;
        assert_eq!(video_totals(&row, &m, 1), [None; 2]);
    }
}
