use super::*;
struct Item {
    pid: u32,
    name: String,
    values: [Option<f64>; 3],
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
pub(super) fn capture(rows: &[Row]) {
    let cache = GPU.lock().unwrap_or_else(|e| e.into_inner());
    let items = rows
        .iter()
        .map(|r| Item {
            pid: r.pid,
            name: r.name.clone(),
            values: [
                r.ram.map(|n| n as f64 / 1048576.),
                cache
                    .as_ref()
                    .and_then(|(t, g)| gpu_value(r, &g.engines, t.elapsed().as_secs())),
                r.rates[1].map(|n| n as f64 / 1048576.),
            ],
        })
        .collect();
    *FRAME.lock().unwrap() = Some(Frame {
        at: Instant::now(),
        gpu: cache.as_ref().map(|x| x.0),
        items,
    });
}
const HELP:&str="Filtros de Processos\nram>=512 gpu>=5 escrita>=1 ordem:escrita\nRAM em MiB, GPU em %, escrita de E/S em MiB/s.\nCombine com nome ou PID. Operadores >= <= > < =. Use gpu=? para indisponível e gpu=0 para zero medido.\nordem:ram, ordem:gpu ou ordem:escrita, maior primeiro. Empates por PID. Atualize Sensores para GPU, Processos duas vezes para escrita.";
const KEYS: [&str; 3] = ["ram", "gpu", "escrita"];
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
    for (item, [ram, gpu, write]) in hits {
        let _ = writeln!(
            out,
            "PID {}   {}   | RAM {} MiB   GPU {}%   Escrita {} MiB/s",
            item.pid,
            item.name,
            label(ram),
            label(gpu),
            label(write)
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
                values: [Some(512.), g, w],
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
}
