//! Network actions that only run on an explicit click: connection test, traffic
//! per application and the local traffic history.
use std::{
    collections::BTreeMap,
    fmt::Write,
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs},
    time::{Duration, Instant},
};
use windows_sys::Win32::NetworkManagement::IpHelper::*;

/// `host`, `host:port`, `[ipv6]:port` or a bare IPv6 address. Default port 443.
fn target(text: &str) -> Option<(String, u16)> {
    let text = text.trim();
    let port = |s: &str| s.parse::<u16>().ok().filter(|p| *p > 0);
    if let Ok(ip) = text.parse::<IpAddr>() {
        return Some((ip.to_string(), 443));
    }
    if let Some(rest) = text.strip_prefix('[') {
        let (ip, tail) = rest.split_once(']')?;
        ip.parse::<std::net::Ipv6Addr>().ok()?;
        let p = if tail.is_empty() {
            443
        } else {
            port(tail.strip_prefix(':')?)?
        };
        return Some((ip.into(), p));
    }
    let (host, p) = match text.split_once(':') {
        Some((h, p)) => (h, port(p)?),
        None => (text, 443),
    };
    let ok = !host.is_empty()
        && host.len() <= 253
        && host.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars()
                    .all(|c| c.is_alphanumeric() || c == '-' || c == '_')
        });
    ok.then(|| (host.into(), p))
}

fn ping(ip: std::net::Ipv4Addr) -> Option<u32> {
    let data = [0u8; 32];
    let mut reply = [0u64; 32];
    // SAFETY: handle closed below, buffers with their exact sizes.
    unsafe {
        let h = IcmpCreateFile();
        if h == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return None;
        }
        let n = IcmpSendEcho(
            h,
            u32::from_ne_bytes(ip.octets()),
            data.as_ptr().cast(),
            32,
            std::ptr::null(),
            reply.as_mut_ptr().cast(),
            std::mem::size_of_val(&reply) as u32,
            1500,
        );
        IcmpCloseHandle(h);
        let r = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
        (n > 0 && r.Status == 0).then_some(r.RoundTripTime)
    }
}
fn summary(label: &str, samples: &[Option<f64>]) -> String {
    let ok: Vec<f64> = samples.iter().flatten().copied().collect();
    if ok.is_empty() {
        return format!("{label}   sem resposta em {} tentativas\n", samples.len());
    }
    let mean = ok.iter().sum::<f64>() / ok.len() as f64;
    let (lo, hi) = ok
        .iter()
        .fold((f64::MAX, 0f64), |(a, b), v| (a.min(*v), b.max(*v)));
    // Mean difference between consecutive answers.
    let jitter =
        ok.windows(2).map(|p| (p[1] - p[0]).abs()).sum::<f64>() / (ok.len() - 1).max(1) as f64;
    format!("{label}   {} de {} respostas   •   média {mean:.1} ms   •   mín {lo:.1}   •   máx {hi:.1}   •   variação {jitter:.1} ms\n", ok.len(), samples.len())
}

pub fn connection(text: &str, stop: &dyn Fn() -> bool) -> String {
    let Some((host, port)) = target(text) else {
        return "Informe um servidor ou IP, com porta opcional. Exemplos: exemplo.com   192.168.0.1:80\n\nO teste só envia dados depois deste clique, apenas ao endereço informado e ao DNS configurado no Windows.".into();
    };
    let mut out = format!("TESTE DE CONEXÃO   •   {host}   •   porta {port}\n\n");
    let start = Instant::now();
    let found = (host.as_str(), port).to_socket_addrs();
    let dns = start.elapsed().as_secs_f64() * 1000.0;
    let mut addresses: Vec<SocketAddr> = match found {
        Ok(list) => list.collect(),
        Err(e) => {
            let _ = writeln!(out, "Nome não resolvido em {dns:.0} ms   ({e})\n\nConfira o nome, o DNS e a conexão. Um teste direto por IP separa falha de DNS de falha de rota.");
            return out;
        }
    };
    addresses.dedup();
    if host.parse::<IpAddr>().is_err() {
        let _ = writeln!(out, "Resolução do nome   {dns:.0} ms (pode vir do cache)");
    }
    for a in addresses.iter().take(4) {
        if stop() {
            return "Teste cancelado.".into();
        }
        let _ = writeln!(out, "\n{}", a.ip());
        let mut tcp = Vec::new();
        for _ in 0..4 {
            if stop() {
                return "Teste cancelado.".into();
            }
            let start = Instant::now();
            // Opens and closes the connection. No application data is sent.
            let ok = TcpStream::connect_timeout(a, Duration::from_secs(2)).is_ok();
            tcp.push(ok.then(|| start.elapsed().as_secs_f64() * 1000.0));
            if !ok && tcp.len() >= 2 && tcp.iter().all(Option::is_none) {
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }
        out.push_str(&summary(&format!("Conexão TCP {port}"), &tcp));
        if let IpAddr::V4(ip) = a.ip() {
            let mut echo = Vec::new();
            for _ in 0..4 {
                if stop() {
                    return "Teste cancelado.".into();
                }
                echo.push(ping(ip).map(f64::from));
            }
            out.push_str(&summary("Eco ICMP", &echo));
        }
    }
    out.push_str("\nMuitos servidores ignoram ICMP. Sem resposta ao eco, mas com TCP concluído, a conexão funciona. O teste não mede velocidade.");
    out
}

// ------------------------------------------------------------ per application

type Row = (u32, MIB_TCPROW_LH);
type Row6 = (u32, MIB_TCP6ROW);
fn bytes_of<T>(v: &T) -> Vec<u8> {
    // SAFETY: plain-data rows, only used as a comparison key.
    let all = unsafe {
        std::slice::from_raw_parts((v as *const T).cast::<u8>(), std::mem::size_of::<T>())
    };
    all[4..].to_vec()
}
enum Link {
    V4(MIB_TCPROW_LH),
    V6(MIB_TCP6ROW),
}
impl Link {
    fn enabled(&self) -> Option<bool> {
        let mut rw = [0u8; 1];
        let n = std::ptr::null_mut::<u8>();
        // SAFETY: one-byte record for the data class, other outputs omitted.
        let code = unsafe {
            match self {
                Self::V4(r) => GetPerTcpConnectionEStats(
                    r,
                    TcpConnectionEstatsData,
                    rw.as_mut_ptr(),
                    0,
                    1,
                    n,
                    0,
                    0,
                    n,
                    0,
                    0,
                ),
                Self::V6(r) => GetPerTcp6ConnectionEStats(
                    r,
                    TcpConnectionEstatsData,
                    rw.as_mut_ptr(),
                    0,
                    1,
                    n,
                    0,
                    0,
                    n,
                    0,
                    0,
                ),
            }
        };
        (code == 0).then_some(rw[0] != 0)
    }
    fn enable(&self, on: bool) -> bool {
        let rw = [u8::from(on)];
        // SAFETY: one-byte record for the data class.
        unsafe {
            match self {
                Self::V4(r) => {
                    SetPerTcpConnectionEStats(r, TcpConnectionEstatsData, rw.as_ptr(), 0, 1, 0) == 0
                }
                Self::V6(r) => {
                    SetPerTcp6ConnectionEStats(r, TcpConnectionEstatsData, rw.as_ptr(), 0, 1, 0)
                        == 0
                }
            }
        }
    }
    /// Received and sent payload bytes.
    fn read(&self) -> Option<[u64; 2]> {
        // SAFETY: correctly sized dynamic record, other outputs omitted.
        unsafe {
            let mut d: TCP_ESTATS_DATA_ROD_v0 = std::mem::zeroed();
            let (p, size) = (
                (&mut d as *mut TCP_ESTATS_DATA_ROD_v0).cast(),
                std::mem::size_of::<TCP_ESTATS_DATA_ROD_v0>() as u32,
            );
            let n = std::ptr::null_mut::<u8>();
            let code = match self {
                Self::V4(r) => GetPerTcpConnectionEStats(
                    r,
                    TcpConnectionEstatsData,
                    n,
                    0,
                    0,
                    n,
                    0,
                    0,
                    p,
                    0,
                    size,
                ),
                Self::V6(r) => GetPerTcp6ConnectionEStats(
                    r,
                    TcpConnectionEstatsData,
                    n,
                    0,
                    0,
                    n,
                    0,
                    0,
                    p,
                    0,
                    size,
                ),
            };
            (code == 0).then_some([d.DataBytesIn, d.DataBytesOut])
        }
    }
}
struct Watched {
    pid: u32,
    link: Link,
    restore: bool,
    base: [u64; 2],
    last: [u64; 2],
}

/// Ten-second sample. Collection is switched off again for every connection changed here.
pub fn usage(out: &crate::broker::Report) {
    const TIME: Duration = Duration::from_secs(10);
    let mut seen: BTreeMap<Vec<u8>, Watched> = BTreeMap::new();
    let mut refused = std::collections::BTreeSet::new();
    let start = Instant::now();
    out.status("Medindo o tráfego TCP por 10 segundos");
    while start.elapsed() < TIME && !out.stopped() {
        let (v4, v6): (Vec<Row>, Vec<Row6>) = crate::network::established();
        let links = v4
            .into_iter()
            .map(|(p, r)| (bytes_of(&r), p, Link::V4(r)))
            .chain(v6.into_iter().map(|(p, r)| (bytes_of(&r), p, Link::V6(r))));
        for (key, pid, link) in links {
            if let Some(w) = seen.get_mut(&key).filter(|w| w.pid == pid) {
                if let Some(v) = link.read() {
                    w.last = v;
                }
                continue;
            }
            let restore = link.enabled() == Some(false);
            if restore && !link.enable(true) {
                refused.insert(key);
                continue;
            }
            let base = link.read().unwrap_or_default();
            seen.insert(
                key,
                Watched {
                    pid,
                    link,
                    restore,
                    base,
                    last: base,
                },
            );
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let seconds = start.elapsed().as_secs_f64();
    let mut totals: BTreeMap<u32, ([u64; 2], u32)> = BTreeMap::new();
    for w in seen.values_mut() {
        if let Some(v) = w.link.read() {
            w.last = v;
        }
        if w.restore {
            w.link.enable(false);
        }
        let t = totals.entry(w.pid).or_default();
        for i in 0..2 {
            t.0[i] += w.last[i].saturating_sub(w.base[i]);
        }
        t.1 += 1;
    }
    out.text(&table(&totals, seconds, refused.len() as u32));
}
fn table(totals: &BTreeMap<u32, ([u64; 2], u32)>, seconds: f64, refused: u32) -> String {
    let mut rows: Vec<_> = totals
        .iter()
        .filter(|(_, (b, _))| b[0] + b[1] > 0)
        .collect();
    rows.sort_by_key(|(_, (b, _))| std::cmp::Reverse(b[0] + b[1]));
    let mut out = format!("TRÁFEGO POR APLICATIVO   •   amostra de {seconds:.0} s   •   TCP IPv4 e IPv6\nUDP e QUIC, usados por jogos, chamadas e parte dos navegadores, não entram na conta.\n \n");
    for (pid, (b, n)) in &rows {
        let _ = writeln!(
            out,
            "PID {pid}   ·   recebido {}   ·   enviado {}   ·   {}/s   ·   {n} {}",
            crate::storage::size(b[0]),
            crate::storage::size(b[1]),
            crate::storage::size(((b[0] + b[1]) as f64 / seconds.max(0.1)) as u64),
            if *n == 1 { "conexão" } else { "conexões" }
        );
    }
    if rows.is_empty() {
        out.push_str("Nenhum tráfego TCP observado na amostra.\n");
    }
    if refused > 0 {
        let _ = writeln!(
            out,
            " \nConexões que o Windows não permitiu medir   {refused}"
        );
    }
    out
}

// ------------------------------------------------------------------- history

const HEADER: &str = "OPTIMIZE-NET-1";
const DAYS: usize = 60;
#[derive(Default, Debug, PartialEq)]
struct Log {
    boot: u64,
    saved: u64,
    last: BTreeMap<u64, [u64; 2]>,
    days: BTreeMap<u32, [u64; 2]>,
}
impl Log {
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let mut head = lines.next()?.split(' ');
        if head.next()? != HEADER {
            return None;
        }
        let mut log = Self {
            boot: head.next()?.parse().ok()?,
            saved: head.next()?.parse().ok()?,
            ..Self::default()
        };
        for line in lines {
            let v: Vec<&str> = line.split(' ').collect();
            let [kind, key, rx, tx] = v[..] else {
                return None;
            };
            let pair = [rx.parse().ok()?, tx.parse().ok()?];
            match kind {
                "A" => _ = log.last.insert(key.parse().ok()?, pair),
                "D" => _ = log.days.insert(key.parse().ok()?, pair),
                _ => return None,
            }
        }
        Some(log)
    }
    fn write(&self) -> String {
        let mut s = format!("{HEADER} {} {}\n", self.boot, self.saved);
        for (kind, k, v) in self
            .last
            .iter()
            .map(|(k, v)| ('A', *k, v))
            .chain(self.days.iter().map(|(k, v)| ('D', u64::from(*k), v)))
        {
            let _ = writeln!(s, "{kind} {k} {} {}", v[0], v[1]);
        }
        s
    }
    /// Windows counts since the start of the computer, so the difference also
    /// covers the time in which Optimize was closed.
    fn update(&mut self, boot: u64, now: u64, day: u32, counters: &BTreeMap<u64, [u64; 2]>) {
        let first = self.saved == 0;
        let same = self.boot.abs_diff(boot) <= 180;
        for (id, v) in counters {
            let add = match self.last.get(id) {
                Some(p) if same && v[0] >= p[0] && v[1] >= p[1] => [v[0] - p[0], v[1] - p[1]],
                // Without a base, earlier traffic cannot be assigned to a day.
                None if first || same => [0, 0],
                _ => *v,
            };
            let d = self.days.entry(day).or_default();
            d[0] += add[0];
            d[1] += add[1];
        }
        if !same {
            self.last.clear();
        }
        self.last.extend(counters.iter().map(|(k, v)| (*k, *v)));
        self.boot = boot;
        self.saved = now;
        while self.days.len() > DAYS {
            self.days.pop_first();
        }
    }
}
fn today() -> u32 {
    // SAFETY: the function only fills the returned structure.
    unsafe {
        let mut t = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut t);
        u32::from(t.wYear) * 10000 + u32::from(t.wMonth) * 100 + u32::from(t.wDay)
    }
}
fn collect() -> Result<Log, String> {
    let file = crate::prefs::folder()
        .ok_or("Pasta local indisponível.")?
        .join("network.txt");
    let mut log = match std::fs::read_to_string(&file) {
        Ok(s) => Log::parse(&s)
            .ok_or("Histórico de tráfego ilegível. O arquivo network.txt foi preservado.")?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Log::default(),
        Err(e) => return Err(e.to_string()),
    };
    let counters = crate::network::hardware()
        .map_err(|c| format!("Adaptadores indisponíveis (Windows {c})"))?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let up = unsafe { windows_sys::Win32::System::SystemInformation::GetTickCount64() } / 1000;
    log.update(now.saturating_sub(up), now, today(), &counters);
    crate::prefs::replace(&file, &log.write())?;
    Ok(log)
}
/// Called by the Rede panel, at most every ten minutes.
pub fn tick() {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if last.is_none_or(|t| t.elapsed().as_secs() >= 600) {
        *last = Some(Instant::now());
        let _ = collect();
    }
}
pub fn history() -> String {
    let log = match collect() {
        Ok(log) => log,
        Err(e) => return format!("Histórico de tráfego indisponível. {e}"),
    };
    let size = crate::storage::size;
    let peak = log
        .days
        .values()
        .map(|d| d[0] + d[1])
        .max()
        .unwrap_or(0)
        .max(1);
    let mut out =
        String::from("HISTÓRICO DE TRÁFEGO   •   adaptadores físicos Wi-Fi e Ethernet\n\n");
    for (day, d) in log.days.iter().rev() {
        let bar = "█".repeat(((d[0] + d[1]) as f64 * 24.0 / peak as f64).round() as usize);
        let _ = writeln!(
            out,
            "{:02}/{:02}/{}   recebido {}   enviado {}   {bar}",
            day % 100,
            day / 100 % 100,
            day / 10000,
            size(d[0]),
            size(d[1])
        );
    }
    let sum = log
        .days
        .values()
        .fold([0u64; 2], |a, d| [a[0] + d[0], a[1] + d[1]]);
    let _ = write!(out, "\nTotal guardado   recebido {}   enviado {}\n\nO tráfego entre duas leituras é somado ao dia da leitura mais recente. O que ocorreu depois da última leitura e antes de desligar o computador não é recuperado. Guardado neste computador por até {DAYS} dias com registro.", size(sum[0]), size(sum[1]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targets() {
        assert_eq!(target(" exemplo.com "), Some(("exemplo.com".into(), 443)));
        assert_eq!(target("10.0.0.1:80"), Some(("10.0.0.1".into(), 80)));
        assert_eq!(target("[::1]:22"), Some(("::1".into(), 22)));
        assert_eq!(target("::1"), Some(("::1".into(), 443)));
        for bad in [
            "",
            "http://x.com",
            "a b",
            "x:0",
            "x:99999",
            "-x.com",
            "x..y",
            "a/b",
            "[::1]x",
            "x&y",
        ] {
            assert_eq!(target(bad), None, "{bad}");
        }
    }
    /// Loopback only, so the test never leaves the computer.
    #[test]
    fn local_connection() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let s = connection(&format!("127.0.0.1:{port}"), &|| false);
        assert!(s.contains("4 de 4 respostas"), "{s}");
        assert!(connection("127.0.0.1:9", &|| true).contains("cancelado"));
        assert!(summary("x", &[None, None]).contains("sem resposta em 2"));
        assert!(summary("x", &[Some(10.0), None, Some(20.0)]).contains("média 15.0 ms"));
    }
    #[test]
    fn traffic_table() {
        let t = [
            (7, ([2048, 0], 1)),
            (9, ([1 << 20, 5], 2)),
            (3, ([0, 0], 1)),
        ]
        .into();
        let s = table(&t, 10.0, 1);
        assert!(s.find("PID 9").unwrap() < s.find("PID 7").unwrap());
        assert!(!s.contains("PID 3") && s.contains("não permitiu medir   1"));
    }
    #[test]
    fn history_by_day() {
        let c = |rx, tx| BTreeMap::from([(1u64, [rx, tx])]);
        let mut log = Log::default();
        log.update(1000, 5000, 20260101, &c(700, 70));
        assert_eq!(log.days[&20260101], [0, 0]);
        log.update(1060, 6000, 20260101, &c(900, 90));
        assert_eq!(log.days[&20260101], [200, 20]);
        // New start: everything counted since then belongs to the period.
        log.update(9000, 9500, 20260102, &c(50, 5));
        assert_eq!(log.days[&20260102], [50, 5]);
        // Counter reset by the driver without a restart.
        log.update(9000, 9600, 20260102, &c(10, 1));
        assert_eq!(log.days[&20260102], [60, 6]);
        assert_eq!(Log::parse(&log.write()), Some(log));
        assert!(
            Log::parse("other").is_none() && Log::parse("OPTIMIZE-NET-1 1 2\nD x 1 2").is_none()
        );
        let mut many = Log::default();
        for d in 0..100 {
            many.update(1000, 5000 + d, d as u32, &c(d * 10, 0));
        }
        assert_eq!(
            (many.days.len(), *many.days.keys().next().unwrap()),
            (DAYS, 40)
        );
    }
}
