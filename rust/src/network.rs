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
    NetworkManagement::{
        IpHelper::*,
        Ndis::{IfOperStatusUp, MediaConnectStateDisconnected, NET_IF_ADMIN_STATUS_DOWN},
    },
    Networking::WinSock::{AF_INET, AF_INET6, AF_UNSPEC},
};

struct Adapter {
    name: String,
    received: u64,
    sent: u64,
    link: [u64; 2],
    faults: [u64; 4],
    hardware: bool,
}

/// Counters of physical Wi-Fi and Ethernet adapters, without the filter layers
/// that Windows lists with the same traffic.
pub fn hardware() -> Result<BTreeMap<u64, [u64; 2]>, u32> {
    Ok(adapters()?
        .active
        .into_iter()
        .filter(|(_, a)| a.hardware)
        .map(|(id, a)| (id, [a.received, a.sent]))
        .collect())
}

#[derive(Default)]
struct Snapshot {
    active: BTreeMap<u64, Adapter>,
    inactive: Vec<String>,
    filters: usize,
}

// Each bit records a configured /0 route, never proof of Internet access.
#[derive(Default)]
struct Routes(BTreeMap<u64, u8>);

impl Routes {
    fn add(&mut self, id: u64, family: u16, prefix: u8, lifetime: u32, loopback: bool) {
        if prefix != 0 || lifetime == 0 || loopback {
            return;
        }
        let bit = match family {
            AF_INET => 1,
            AF_INET6 => 2,
            _ => return,
        };
        *self.0.entry(id).or_default() |= bit;
    }

    fn read() -> Result<Self, u32> {
        let mut table = ptr::null_mut();
        let mut routes = Self::default();
        // SAFETY: IP Helper owns NumEntries contiguous rows until FreeMibTable.
        // Only copy scalar fields. si_family is common to both address variants.
        unsafe {
            let status = GetIpForwardTable2(AF_UNSPEC, &mut table);
            if status != ERROR_SUCCESS {
                return Err(status);
            }
            let rows = std::slice::from_raw_parts(
                ptr::addr_of!((*table).Table).cast::<MIB_IPFORWARD_ROW2>(),
                (*table).NumEntries as usize,
            );
            for row in rows {
                routes.add(
                    row.InterfaceLuid.Value,
                    row.DestinationPrefix.Prefix.si_family,
                    row.DestinationPrefix.PrefixLength,
                    row.ValidLifetime,
                    row.Loopback != 0,
                );
            }
            FreeMibTable(table.cast());
        }
        Ok(routes)
    }
}

fn route_summary(routes: Option<&Routes>, id: u64) -> &'static str {
    match routes.map(|r| r.0.get(&id).copied().unwrap_or(0)) {
        None => "consulta indisponível",
        Some(0) => "nenhuma observada nesta interface",
        Some(1) => "IPv4",
        Some(2) => "IPv6",
        Some(_) => "IPv4 e IPv6",
    }
}

fn inactive_reason(admin: i32, media: i32) -> &'static str {
    if admin == NET_IF_ADMIN_STATUS_DOWN {
        "desativado administrativamente"
    } else if media == MediaConnectStateDisconnected {
        "sem conexão com a rede local"
    } else {
        "sem estado operacional ativo"
    }
}

fn adapters() -> Result<Snapshot, u32> {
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
        let mut result = Snapshot::default();
        for row in rows {
            if row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            // Bit 1: filter layer, which repeats the traffic of the adapter below it.
            if row.InterfaceAndOperStatusFlags._bitfield & 2 != 0 {
                result.filters += 1;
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
            if row.OperStatus != IfOperStatusUp {
                if matches!(row.Type, IF_TYPE_IEEE80211 | IF_TYPE_ETHERNET_CSMACD) {
                    result.inactive.push(format!(
                        "{alias} ({kind})   •   {}",
                        inactive_reason(row.AdminStatus, row.MediaConnectState)
                    ));
                }
                continue;
            }
            result.active.insert(
                row.InterfaceLuid.Value,
                Adapter {
                    name: format!("{alias} ({kind})"),
                    received: row.InOctets,
                    sent: row.OutOctets,
                    link: [row.ReceiveLinkSpeed, row.TransmitLinkSpeed],
                    faults: [row.InErrors, row.OutErrors, row.InDiscards, row.OutDiscards],
                    // Bit 0: hardware interface. Bit 1: filter interface.
                    hardware: row.InterfaceAndOperStatusFlags._bitfield & 3 == 1 && kind != "Outro",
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

fn link_speed(bits: u64) -> String {
    match bits {
        0 | u64::MAX => "indisponível".into(),
        1..=999_999 => format!("{bits} bit/s"),
        _ => format!("{:.1} Mbit/s", bits as f64 / 1_000_000.0),
    }
}

fn fault_delta(start: [u64; 4], end: [u64; 4]) -> String {
    let [rx, tx, dropped_rx, dropped_tx] = std::array::from_fn(|i| {
        end[i]
            .checked_sub(start[i])
            .map_or_else(|| "-".into(), |n| n.to_string())
    });
    let notice = match (
        end[0] > start[0] || end[1] > start[1],
        end[2] > start[2] || end[3] > start[3],
    ) {
        (true, true) => "ATENÇÃO · Aumento de erros e descartes locais. ",
        (true, false) => "ATENÇÃO · Aumento de erros locais. ",
        (false, true) => "ATENÇÃO · Aumento de descartes locais. ",
        (false, false) => "",
    };
    format!("{notice}Erros RX/TX {rx}/{tx}   Descartes RX/TX {dropped_rx}/{dropped_tx}")
}

fn traffic(out: &mut String) -> Result<(), u32> {
    let start = adapters()?.active;
    let time = Instant::now();
    thread::sleep(Duration::from_millis(600));
    let Snapshot {
        active: end,
        inactive,
        filters,
    } = adapters()?;
    let seconds = time.elapsed().as_secs_f64();
    let routes = Routes::read();
    out.push_str("Diagnóstico passivo. Rotas padrão (/0) são configurações locais. Acesso à Internet e DNS não testados.\n");
    if let Err(code) = &routes {
        let _ = writeln!(out, "Tabela de rotas indisponível (Windows {code}).");
    }
    if end.is_empty() {
        out.push_str("Nenhum adaptador ativo.\n");
    }
    let mut history = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    disconnect(&mut history, &start, &end, out);
    out.push_str("Gráficos por consulta, até 32 amostras. Escalas independentes por direção.\n");
    if !end.is_empty() {
        let _ = writeln!(out, "{} adaptador(es) · RX/TX = recepção/envio. Erros e descartes locais em {seconds:.2} s (- indica reinício do contador).", end.len());
    }
    let mut end: Vec<_> = end.into_iter().collect();
    // Physical adapters first, then the ones that carry a default route.
    end.sort_by_key(|(id, a)| {
        let route = route_summary(routes.as_ref().ok(), *id);
        (!a.hardware, !route.starts_with("IPv"))
    });
    for (id, adapter) in end {
        let _ = writeln!(out, "{}", adapter.name);
        let _ = writeln!(
            out,
            "    Rota padrão   {}",
            route_summary(routes.as_ref().ok(), id)
        );
        let _ = writeln!(
            out,
            "    Link RX/TX   {} / {}",
            link_speed(adapter.link[0]),
            link_speed(adapter.link[1])
        );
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
            let _ = writeln!(out, "    {}", fault_delta(prev.faults, adapter.faults));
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
    if !inactive.is_empty() {
        let _ = writeln!(
            out,
            "Wi-Fi e Ethernet sem atividade operacional: {}",
            inactive.len()
        );
        for line in inactive.iter().take(32) {
            let _ = writeln!(out, "    {line}");
        }
        if inactive.len() > 32 {
            out.push_str("    Exibindo os primeiros 32.\n");
        }
    }
    if filters > 0 {
        let _ = writeln!(
            out,
            "Camadas internas do Windows omitidas, com tráfego repetido: {filters}"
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

    fn display(self, out: &mut String, buf: &[u32]) -> Option<usize> {
        // SAFETY: the header is one DWORD. These four repr(C) rows contain
        // only DWORD and byte fields, with no invalid bit patterns.
        macro_rules! rows {
            ($ty:ty, $fmt:expr) => {{
                let count = buf[0] as usize;
                if count > std::mem::size_of_val(&buf[1..]) / size_of::<$ty>() {
                    out.push_str("Tabela incompleta.\n");
                    return None;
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
                Some(count)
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

type Links<T> = Vec<(u32, T)>;
/// Established TCP connections with their owner, for the elevated traffic sample.
pub fn established() -> (Links<MIB_TCPROW_LH>, Links<MIB_TCP6ROW>) {
    const ESTABLISHED: u32 = 5;
    macro_rules! read {
        ($table:expr, $ty:ty) => {{
            let buf = $table.read().unwrap_or_default();
            let count = buf.first().copied().unwrap_or(0) as usize;
            let room = buf.len().saturating_sub(1) * 4 / size_of::<$ty>();
            // SAFETY: DWORD-aligned plain rows after the count, bounded by the allocation.
            unsafe {
                std::slice::from_raw_parts(
                    buf[buf.len().min(1)..].as_ptr().cast::<$ty>(),
                    count.min(room),
                )
            }
            .to_vec()
        }};
    }
    let v4 = read!(Table::Tcp4, MIB_TCPROW_OWNER_PID)
        .into_iter()
        .filter(|r| r.dwState == ESTABLISHED)
        .map(|r| {
            let row = MIB_TCPROW_LH {
                Anonymous: MIB_TCPROW_LH_0 { dwState: r.dwState },
                dwLocalAddr: r.dwLocalAddr,
                dwLocalPort: r.dwLocalPort,
                dwRemoteAddr: r.dwRemoteAddr,
                dwRemotePort: r.dwRemotePort,
            };
            (r.dwOwningPid, row)
        })
        .collect();
    let v6 = read!(Table::Tcp6, MIB_TCP6ROW_OWNER_PID)
        .into_iter()
        .filter(|r| r.dwState == ESTABLISHED)
        .map(|r| {
            // SAFETY: plain-data record. Addresses are copied in network order.
            let mut row: MIB_TCP6ROW = unsafe { std::mem::zeroed() };
            row.State = r.dwState as i32;
            row.LocalAddr.u.Byte = r.ucLocalAddr;
            row.dwLocalScopeId = r.dwLocalScopeId;
            row.dwLocalPort = r.dwLocalPort;
            row.RemoteAddr.u.Byte = r.ucRemoteAddr;
            row.dwRemoteScopeId = r.dwRemoteScopeId;
            row.dwRemotePort = r.dwRemotePort;
            (r.dwOwningPid, row)
        })
        .collect();
    (v4, v6)
}

pub fn report() -> String {
    crate::nettest::tick();
    let mut out = String::from("Rede   ·   Amostra local por adaptador ativo\n\n");
    if let Err(code) = traffic(&mut out) {
        let _ = writeln!(out, "Adaptadores indisponíveis (Windows {code})");
    }
    let mut counts = [None; 4];
    for (table, title) in [
        (Table::Tcp4, "TCP IPv4"),
        (Table::Tcp6, "TCP IPv6"),
        (Table::Udp4, "Portas locais UDP IPv4"),
        (Table::Udp6, "Portas locais UDP IPv6"),
    ] {
        let _ = write!(out, "\n{title}   ·   ");
        match table.read() {
            Ok(buf) => counts[table as usize] = table.display(&mut out, &buf),
            Err(error) => {
                let _ = writeln!(out, "{error}");
            }
        }
    }
    let count = |v: Option<usize>| v.map_or_else(|| "—".into(), |n| n.to_string());
    crate::facts::stage([
        ("TCP IPv4", count(counts[0])),
        ("TCP IPv6", count(counts[1])),
        (
            "Portas UDP",
            count(counts[2].zip(counts[3]).map(|(a, b)| a + b)),
        ),
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes_by_interface_and_family() {
        let mut r = Routes::default();
        r.add(1, AF_INET, 0, 10, false);
        r.add(1, AF_INET, 0, 10, false);
        r.add(2, AF_INET6, 0, u32::MAX, false);
        assert_eq!(route_summary(Some(&r), 1), "IPv4");
        assert_eq!(route_summary(Some(&r), 2), "IPv6");
        r.add(1, AF_INET6, 0, 2, false);
        assert_eq!(route_summary(Some(&r), 1), "IPv4 e IPv6");
    }
    #[test]
    fn missing_route_differs_from_failed_query() {
        let mut r = Routes::default();
        r.add(3, AF_INET, 1, 1, false);
        r.add(3, AF_INET6, 0, 0, false);
        r.add(3, AF_INET, 0, 123, true);
        r.add(3, AF_UNSPEC, 0, 123, false);
        assert!(r.0.is_empty());
        assert!(route_summary(Some(&r), 3).starts_with("nenhuma"));
        assert!(route_summary(None, 3).contains("indisponível"));
    }
    #[test]
    fn inactive_adapter_reasons() {
        assert!(
            inactive_reason(NET_IF_ADMIN_STATUS_DOWN, MediaConnectStateDisconnected)
                .starts_with("desativado")
        );
        assert!(inactive_reason(1, MediaConnectStateDisconnected).starts_with("sem conexão"));
        assert!(inactive_reason(1, 0).contains("operacional"));
    }
    #[test]
    fn windows_passive_routes_and_interfaces() {
        let sample = adapters().expect("GetIfTable2");
        let routes = Routes::read().expect("GetIpForwardTable2");
        assert!(routes.0.values().all(|bits| (1..=3).contains(bits)));
        let routed = sample
            .active
            .keys()
            .filter(|id| routes.0.contains_key(*id))
            .count();
        println!(
            "active={} inactive_wifi_ethernet={} active_with_default_route={routed}",
            sample.active.len(),
            sample.inactive.len()
        );
    }
    #[test]
    fn faults_keep_zero_distinct_from_counter_reset() {
        assert_eq!(
            fault_delta([5, 4, 2, 6], [5, 1, 4, 9]),
            "ATENÇÃO · Aumento de descartes locais. Erros RX/TX 0/-   Descartes RX/TX 2/3"
        );
    }
    #[test]
    fn local_fault_notice_requires_positive_change() {
        assert!(!fault_delta([8; 4], [8; 4]).contains("ATENÇÃO"));
        assert!(!fault_delta([8; 4], [0; 4]).contains("ATENÇÃO"));
        assert!(fault_delta([0; 4], [0, 1, 0, 0]).contains("erros locais"));
        assert!(fault_delta([0; 4], [1, 0, 1, 0]).contains("erros e descartes locais"));
    }
    #[test]
    fn history_starts_fresh_after_one_direction_resets() {
        let mut h = History::default();
        assert!(!h.record([1, 2], [21, 12], 0.5));
        assert_eq!(h.samples[0], [40., 20.]);
        assert!(h.record([21, 12], [31, 0], 1.0));
        assert!(h.samples.is_empty());
        assert_eq!(h.base, [31, 0]);
        assert!(!h.record([35, 1], [35, 11], 2.0));
        assert_eq!(h.samples[0], [0., 5.]);
        assert_eq!(h.base, [31, 0]);
        assert_eq!(h.last, [35, 11]);
    }
    #[test]
    fn link_capacity_excludes_unknown() {
        assert_eq!(link_speed(0), "indisponível");
        assert_eq!(link_speed(u64::MAX), "indisponível");
        assert_eq!(link_speed(2_500_000_000), "2500.0 Mbit/s");
    }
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
