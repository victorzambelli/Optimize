//! Local counters and endpoint tables only. No DNS lookups or probes.
use std::{
    collections::{BTreeMap, VecDeque},
    fmt::Write,
    mem::size_of,
    net::{Ipv4Addr, Ipv6Addr},
    ptr,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS},
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    Networking::WinSock::{AF_INET, AF_INET6},
};

struct Adapter {
    name: String,
    received: u64,
    sent: u64,
}

fn adapters() -> Result<BTreeMap<u64, Adapter>, u32> {
    let mut table = ptr::null_mut();
    // SAFETY: GetIfTable2 supplies NumEntries contiguous rows on success.
    // All retained values are owned before the single FreeMibTable call.
    unsafe {
        let status = GetIfTable2(&mut table);
        if status != ERROR_SUCCESS {
            return Err(status);
        }
        let rows = std::slice::from_raw_parts(
            ptr::addr_of!((*table).Table).cast::<MIB_IF_ROW2>(),
            (*table).NumEntries as usize,
        );
        let mut result = BTreeMap::new();
        for row in rows {
            if row.OperStatus != IfOperStatusUp || row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let kind = match row.Type {
                IF_TYPE_IEEE80211 => "Wi-Fi",
                IF_TYPE_ETHERNET_CSMACD => "Ethernet",
                _ => "Outro",
            };
            let len = row
                .Alias
                .iter()
                .position(|&n| n == 0)
                .unwrap_or(row.Alias.len());
            let alias = String::from_utf16_lossy(&row.Alias[..len]).replace(char::is_control, " ");
            result.insert(
                row.InterfaceLuid.Value,
                Adapter {
                    name: format!("{alias} ({kind})"),
                    received: row.InOctets,
                    sent: row.OutOctets,
                },
            );
        }
        FreeMibTable(table.cast());
        Ok(result)
    }
}

fn rate(before: u64, after: u64, seconds: f64) -> String {
    match after.checked_sub(before) {
        Some(delta) if seconds > 0.0 => format!("{:.1} KiB/s", delta as f64 / 1024.0 / seconds),
        _ => "—".into(),
    }
}

#[derive(Default)]
struct History {
    initialized: bool,
    name: String,
    base: [u64; 2],
    last: [u64; 2],
    samples: VecDeque<[f64; 2]>,
}

const KEEP: usize = 32;
static HISTORY: Mutex<BTreeMap<u64, History>> = Mutex::new(BTreeMap::new());

pub fn reset() {
    HISTORY.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

impl History {
    fn record(&mut self, start: [u64; 2], end: [u64; 2], seconds: f64) -> bool {
        let reset = (0..2).any(|i| start[i] < self.last[i] || end[i] < start[i]);
        if reset {
            self.samples.clear();
            self.base = end;
        } else {
            if !self.initialized {
                self.base = start;
            }
            if self.samples.len() >= KEEP {
                self.samples.pop_front();
            }
            self.samples
                .push_back([0, 1].map(|i| (end[i] - start[i]) as f64 / seconds.max(0.001)));
        }
        self.initialized = true;
        self.last = end;
        reset
    }
    fn chart(&self, i: usize) -> String {
        let peak = self.samples.iter().map(|s| s[i]).fold(0.0, f64::max);
        self.samples
            .iter()
            .map(|s| {
                if s[i] == 0.0 {
                    '·'
                } else {
                    ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'][(7.0 * (s[i] / peak)).round() as usize]
                }
            })
            .collect()
    }
}

fn disconnect(
    history: &mut BTreeMap<u64, History>,
    start: &BTreeMap<u64, Adapter>,
    end: &BTreeMap<u64, Adapter>,
    out: &mut String,
) {
    history.retain(|id, h| {
        let active = start.contains_key(id) && end.contains_key(id);
        if !active {
            let _ = writeln!(
                out,
                "{}   ·   Desconexão observada. Histórico encerrado.",
                h.name
            );
        }
        active
    });
}

fn traffic(out: &mut String) -> Result<(), u32> {
    let start = adapters()?;
    let time = Instant::now();
    thread::sleep(Duration::from_millis(600));
    let end = adapters()?;
    let seconds = time.elapsed().as_secs_f64();
    if end.is_empty() {
        out.push_str("Nenhum adaptador ativo.\n");
    }
    let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    disconnect(&mut history, &start, &end, out);
    out.push_str("Gráficos por consulta, até 32 amostras. Escalas independentes por direção.\n");
    for (id, adapter) in end {
        let _ = writeln!(out, "{}", adapter.name);
        if let Some(prev) = start.get(&id) {
            if history.len() < 128 || history.contains_key(&id) {
                let h = history.entry(id).or_default();
                h.name.clone_from(&adapter.name);
                if h.record(
                    [prev.received, prev.sent],
                    [adapter.received, adapter.sent],
                    seconds,
                ) {
                    out.push_str(
                        "    Contadores reiniciados. Nova sessão a partir desta consulta.\n",
                    );
                    continue;
                }
                let _ = writeln!(
                    out,
                    "    Sessão   ·   {} bytes recebidos   ·   {} bytes enviados\n    ↓ {}    ↑ {}",
                    h.last[0] - h.base[0],
                    h.last[1] - h.base[1],
                    h.chart(0),
                    h.chart(1)
                );
            }
            let _ = writeln!(
                out,
                "    Recepção {}   ·   Envio {}",
                rate(prev.received, adapter.received, seconds),
                rate(prev.sent, adapter.sent, seconds)
            );
        }
        let _ = writeln!(
            out,
            "    Contadores do Windows   ·   {:.1} MiB recebidos   ·   {:.1} MiB enviados",
            adapter.received as f64 / 1048576.0,
            adapter.sent as f64 / 1048576.0
        );
    }
    Ok(())
}

fn port(value: u32) -> u16 {
    u16::from_be(value as u16)
}
fn v4(addr: u32, p: u32) -> String {
    format!("{}:{}", Ipv4Addr::from(addr.to_ne_bytes()), port(p))
}
fn v6(addr: [u8; 16], scope: u32, p: u32) -> String {
    let zone = if scope == 0 {
        String::new()
    } else {
        format!("%{scope}")
    };
    format!("[{}{zone}]:{}", Ipv6Addr::from(addr), port(p))
}

fn tcp(pid: u32, state: u32, local: String, remote: String) -> String {
    let status = match state {
        1 => "CLOSED",
        2 => return format!("PID {pid}  ·  {local}  ·  LISTEN"),
        3 => "SYN_SENT",
        4 => "SYN_RCVD",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT1",
        7 => "FIN_WAIT2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => "—",
    };
    format!("PID {pid}  ·  {local}  →  {remote}  ·  {status}")
}

#[derive(Clone, Copy)]
enum Table {
    Tcp4,
    Tcp6,
    Udp4,
    Udp6,
}

impl Table {
    fn read(self) -> Result<Vec<u32>, String> {
        let family = match self {
            Self::Tcp4 | Self::Udp4 => AF_INET,
            _ => AF_INET6,
        };
        let mut buf = vec![0u32; 4096];
        // Endpoint counts can change while resizing. Bound both retries and memory.
        for _ in 0..5 {
            let mut len = (buf.len() * 4) as u32;
            let target = buf.as_mut_ptr().cast();
            // SAFETY: all four OWNER_PID table variants use DWORD alignment.
            // len is the actual available capacity in bytes.
            let result = unsafe {
                match self {
                    Self::Tcp4 | Self::Tcp6 => GetExtendedTcpTable(
                        target,
                        &mut len,
                        1,
                        family.into(),
                        TCP_TABLE_OWNER_PID_ALL,
                        0,
                    ),
                    _ => GetExtendedUdpTable(
                        target,
                        &mut len,
                        1,
                        family.into(),
                        UDP_TABLE_OWNER_PID,
                        0,
                    ),
                }
            };
            if result == ERROR_SUCCESS {
                return Ok(buf);
            }
            if result != ERROR_INSUFFICIENT_BUFFER {
                return Err(format!("Windows {result}"));
            }
            if len > 16 * 1024 * 1024 {
                return Err("Tabela acima de 16 MiB".into());
            }
            buf.resize((len as usize).div_ceil(4), 0);
        }
        Err("Tabela em alteração. Atualize para tentar novamente.".into())
    }

    fn display(self, out: &mut String, buf: &[u32]) {
        // SAFETY: the header is one DWORD. These four repr(C) rows contain
        // only DWORD and byte fields, with no invalid bit patterns.
        macro_rules! rows {
            ($ty:ty, $fmt:expr) => {{
                let count = buf[0] as usize;
                if count > std::mem::size_of_val(&buf[1..]) / size_of::<$ty>() {
                    out.push_str("Tabela incompleta.\n");
                    return;
                }
                let entries =
                    unsafe { std::slice::from_raw_parts(buf[1..].as_ptr().cast::<$ty>(), count) };
                let _ = writeln!(out, "{count} registros");
                for row in entries.iter().take(500) {
                    let _ = writeln!(out, "    {}", ($fmt)(row));
                }
                if count > 500 {
                    out.push_str("    Exibindo os primeiros 500.\n");
                }
            }};
        }
        match self {
            Self::Tcp4 => rows!(MIB_TCPROW_OWNER_PID, |r: &MIB_TCPROW_OWNER_PID| tcp(
                r.dwOwningPid,
                r.dwState,
                v4(r.dwLocalAddr, r.dwLocalPort),
                v4(r.dwRemoteAddr, r.dwRemotePort)
            )),
            Self::Tcp6 => rows!(MIB_TCP6ROW_OWNER_PID, |r: &MIB_TCP6ROW_OWNER_PID| tcp(
                r.dwOwningPid,
                r.dwState,
                v6(r.ucLocalAddr, r.dwLocalScopeId, r.dwLocalPort),
                v6(r.ucRemoteAddr, r.dwRemoteScopeId, r.dwRemotePort)
            )),
            Self::Udp4 => rows!(MIB_UDPROW_OWNER_PID, |r: &MIB_UDPROW_OWNER_PID| format!(
                "PID {}  ·  {}",
                r.dwOwningPid,
                v4(r.dwLocalAddr, r.dwLocalPort)
            )),
            Self::Udp6 => rows!(MIB_UDP6ROW_OWNER_PID, |r: &MIB_UDP6ROW_OWNER_PID| format!(
                "PID {}  ·  {}",
                r.dwOwningPid,
                v6(r.ucLocalAddr, r.dwLocalScopeId, r.dwLocalPort)
            )),
        }
    }
}

pub fn report() -> String {
    let mut out = String::from("Rede   ·   Amostra local por adaptador ativo\n\n");
    if let Err(code) = traffic(&mut out) {
        let _ = writeln!(out, "Adaptadores indisponíveis (Windows {code})");
    }
    for (table, title) in [
        (Table::Tcp4, "TCP IPv4"),
        (Table::Tcp6, "TCP IPv6"),
        (Table::Udp4, "Portas locais UDP IPv4"),
        (Table::Udp6, "Portas locais UDP IPv6"),
    ] {
        let _ = write!(out, "\n{title}   ·   ");
        match table.read() {
            Ok(buf) => table.display(&mut out, &buf),
            Err(error) => {
                let _ = writeln!(out, "{error}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_history_and_restarts_on_decrease() {
        let mut h = History::default();
        for n in 1..=45 {
            assert!(!h.record([n, 0], [n + 1, 0], 1.0));
        }
        assert_eq!(h.last[0] - h.base[0], 45);
        assert_eq!(h.chart(0), "█".repeat(KEEP));
        assert_eq!(h.chart(1), "·".repeat(KEEP));
        assert!(h.record([46, 0], [1, 0], 1.0));
        assert!(h.samples.is_empty());
        assert_eq!(h.base, [1, 0]);
        assert!(h.record([0, 0], [2, 0], 1.0));
    }

    #[test]
    fn forgets_disconnected_adapter() {
        let mut data = BTreeMap::from([(42, History::default())]);
        let mut output = String::new();
        disconnect(&mut data, &BTreeMap::new(), &BTreeMap::new(), &mut output);
        assert!(data.is_empty() && output.contains("Desconexão"));
    }
    #[test]
    fn counter_reset_is_not_a_traffic_spike() {
        assert_eq!(rate(4096, 1, 0.5), "—");
        assert_eq!(rate(1024, 2048, 0.5), "2.0 KiB/s");
    }
    #[test]
    fn owner_and_network_byte_order() {
        let mut out = String::new();
        Table::Tcp4.display(&mut out, &[1, 2, 0x0100007f, 0x5000, 0, 0, 42]);
        assert!(out.contains("PID 42  ·  127.0.0.1:80  ·  LISTEN"));
        assert_eq!(v6(Ipv6Addr::LOCALHOST.octets(), 0, 0xbb01), "[::1]:443");
    }
    #[test]
    fn rejects_inconsistent_count() {
        let mut out = String::new();
        Table::Udp6.display(&mut out, &[u32::MAX]);
        assert!(out.contains("incompleta"));
    }
}
