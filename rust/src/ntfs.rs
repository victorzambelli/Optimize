//! NTFS index and change journal through documented read-only controls.
//! Runs in the elevated helper. The journal is never created, resized or removed.
use crate::storage::size;
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
    fs::{File, OpenOptions},
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::{Ioctl::*, IO::DeviceIoControl};

const BUFFER: usize = 1 << 17;
const TAIL: i64 = 32 << 20;
const BUDGET: Duration = Duration::from_secs(60);

fn control<I, O>(f: &File, code: u32, input: Option<&I>, out: &mut [O]) -> std::io::Result<usize> {
    let mut used = 0;
    // SAFETY: plain-data records with exact sizes, synchronous call.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            code,
            input.map_or(std::ptr::null(), |i| (i as *const I).cast()),
            input.map_or(0, |_| std::mem::size_of::<I>() as u32),
            out.as_mut_ptr().cast(),
            std::mem::size_of_val(out) as u32,
            &mut used,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(used as usize)
    }
}

#[derive(Debug, PartialEq)]
struct Change {
    id: u64,
    parent: u64,
    time: i64,
    reason: u32,
    folder: bool,
    name: String,
}
/// USN_RECORD_V2 entries after the leading 8-byte cursor.
fn records(b: &[u8]) -> Vec<Change> {
    let mut out = Vec::new();
    let mut at = 8;
    let int = |at: usize, n: usize| -> Option<u64> {
        Some(
            b.get(at..at + n)?
                .iter()
                .rev()
                .fold(0, |v, x| v << 8 | u64::from(*x)),
        )
    };
    while let Some(len) = int(at, 4).map(|n| n as usize) {
        let end = at + len;
        if len < 60 || len % 8 != 0 || end > b.len() {
            break;
        }
        let row = (|| {
            let (n, off) = (int(at + 56, 2)? as usize, int(at + 58, 2)? as usize);
            if int(at + 4, 2)? != 2 || off < 60 || off + n > len {
                return None;
            }
            let units: Vec<u16> = b[at + off..at + off + n]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            Some(Change {
                id: int(at + 8, 8)?,
                parent: int(at + 16, 8)?,
                time: int(at + 32, 8)? as i64,
                reason: int(at + 40, 4)? as u32,
                folder: int(at + 52, 4)? & 0x10 != 0,
                name: String::from_utf16_lossy(&units).replace(char::is_control, " "),
            })
        })();
        out.extend(row);
        at = end;
    }
    out
}

type Folders = HashMap<u64, (u64, Box<str>)>;
fn path(folders: &Folders, mut id: u64) -> Option<String> {
    let mut parts = Vec::new();
    // Record 5 is the root of every NTFS volume.
    while id & 0xFFFF_FFFF_FFFF != 5 {
        let (parent, name) = folders.get(&id)?;
        parts.push(&**name);
        id = *parent;
        if parts.len() > 128 {
            return None;
        }
    }
    parts.reverse();
    Some(format!("\\{}", parts.join("\\")))
}
fn seconds(filetime: i64) -> u64 {
    (filetime / 10_000_000 - 11_644_473_600).max(0) as u64
}

#[derive(Default)]
struct Activity {
    created: u64,
    deleted: u64,
    grown: u64,
    names: BTreeMap<String, u64>,
}
const CREATED: u32 = 0x100;
const DELETED: u32 = 0x200;
const GROWN: u32 = 0x2;
/// The same operation repeats its reasons until the file is closed.
const CLOSED: u32 = 0x8000_0000;

fn activity(changes: &[Change], since: u64) -> HashMap<u64, Activity> {
    let mut out: HashMap<u64, Activity> = HashMap::new();
    for c in changes
        .iter()
        .filter(|c| !c.folder && c.reason & CLOSED != 0 && seconds(c.time) >= since)
    {
        if c.reason & (CREATED | DELETED | GROWN) == 0 {
            continue;
        }
        let a = out.entry(c.parent).or_default();
        a.created += u64::from(c.reason & CREATED != 0);
        a.deleted += u64::from(c.reason & DELETED != 0);
        a.grown += u64::from(c.reason & GROWN != 0 && c.reason & DELETED == 0);
        if a.names.len() < 64 || a.names.contains_key(&c.name) {
            *a.names.entry(c.name.clone()).or_default() += 1;
        }
    }
    out
}
/// Temporary folders come and go. Their activity belongs to the nearest folder still on the disk.
fn settle(all: HashMap<u64, Activity>, live: &Folders, gone: &Folders) -> HashMap<u64, Activity> {
    const UNKNOWN: u64 = 0;
    let mut out: HashMap<u64, Activity> = HashMap::new();
    for (mut id, a) in all {
        for _ in 0..128 {
            if id == UNKNOWN || id & 0xFFFF_FFFF_FFFF == 5 || live.contains_key(&id) {
                break;
            }
            id = gone.get(&id).map_or(UNKNOWN, |f| f.0);
        }
        if path(live, id).is_none() {
            id = UNKNOWN;
        }
        let t = out.entry(id).or_default();
        t.created += a.created;
        t.deleted += a.deleted;
        t.grown += a.grown;
        for (name, n) in a.names {
            if t.names.len() < 256 || t.names.contains_key(&name) {
                *t.names.entry(name).or_default() += n;
            }
        }
    }
    out
}

pub fn report(letter: u8, out: &crate::broker::Report) {
    let drive = letter as char;
    if let Err(e) = inspect(drive, out) {
        out.text(&format!("Leitura NTFS indisponível em {drive}: ({e}). O volume pode usar outro sistema de arquivos. Use Detalhar espaço, que não depende do índice."));
    }
}
fn inspect(drive: char, out: &crate::broker::Report) -> std::io::Result<()> {
    let start = Instant::now();
    let f = OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(format!(r"\\.\{drive}:"))?;
    // SAFETY: plain-data records for which zero is a valid value.
    let (mut volume, mut journal): ([NTFS_VOLUME_DATA_BUFFER; 1], [USN_JOURNAL_DATA_V0; 1]) =
        unsafe { std::mem::zeroed() };
    control::<(), _>(&f, FSCTL_GET_NTFS_VOLUME_DATA, None, &mut volume)?;
    let v = &volume[0];
    out.text(&format!(
        "ÍNDICE NTFS   •   {drive}:   •   somente leitura\n \nTabela de arquivos (MFT)   {}\nCluster   {}\nRegistro de arquivo   {} bytes",
        size(v.MftValidDataLength.max(0) as u64),
        size(v.BytesPerCluster.into()),
        v.BytesPerFileRecordSegment
    ));

    out.status("Lendo o índice de nomes");
    let mut folders = Folders::new();
    let mut types: HashMap<String, u64> = HashMap::new();
    let (mut files, mut complete) = (0u64, false);
    let mut input = MFT_ENUM_DATA_V0 {
        StartFileReferenceNumber: 0,
        LowUsn: 0,
        HighUsn: i64::MAX,
    };
    let mut buf = vec![0u64; BUFFER / 8];
    while start.elapsed() < BUDGET && !out.stopped() {
        let used = match control(&f, FSCTL_ENUM_USN_DATA, Some(&input), &mut buf) {
            Ok(n) => n,
            // ERROR_HANDLE_EOF
            Err(e) if e.raw_os_error() == Some(38) => {
                complete = true;
                break;
            }
            Err(e) => return Err(e),
        };
        // SAFETY: the same initialized allocation seen as bytes.
        let bytes = unsafe { std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), used) };
        if used <= 8 {
            complete = true;
            break;
        }
        input.StartFileReferenceNumber = buf[0];
        for c in records(bytes) {
            if c.folder {
                folders.insert(c.id, (c.parent, c.name.into()));
            } else {
                files += 1;
                let ext = match c.name.rsplit_once('.') {
                    Some((stem, e)) if !stem.is_empty() && e.len() <= 10 => {
                        format!(".{}", e.to_lowercase())
                    }
                    _ => "(sem extensão)".into(),
                };
                *types.entry(ext).or_default() += 1;
            }
        }
    }
    let note = if complete {
        ""
    } else {
        "   (leitura interrompida, números parciais)"
    };
    let mut text = format!(
        "Arquivos   {files}\nPastas   {}{note}\n \nEXTENSÕES MAIS NUMEROSAS\n",
        folders.len()
    );
    let mut types: Vec<_> = types.into_iter().collect();
    types.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for (ext, n) in types.iter().take(15) {
        let _ = writeln!(text, "{n}   {ext}");
    }
    out.text(&text);

    if let Err(e) = control::<(), _>(&f, FSCTL_QUERY_USN_JOURNAL, None, &mut journal) {
        out.text(&format!(
            " \nDIÁRIO DE ALTERAÇÕES\nInativo ou indisponível ({e}). O Optimize não o ativa."
        ));
        return Ok(());
    }
    out.status("Lendo as alterações recentes");
    let j = &journal[0];
    let mut read = READ_USN_JOURNAL_DATA_V0 {
        StartUsn: j.FirstUsn.max(j.NextUsn - TAIL),
        ReasonMask: u32::MAX,
        ReturnOnlyOnClose: 1,
        Timeout: 0,
        BytesToWaitFor: 0,
        UsnJournalID: j.UsnJournalID,
    };
    let mut changes = Vec::new();
    while start.elapsed() < BUDGET && !out.stopped() {
        let used = match control(&f, FSCTL_READ_USN_JOURNAL, Some(&read), &mut buf) {
            Ok(n) => n,
            // The tail start may fall inside a record or an already deleted range.
            Err(_) if changes.is_empty() && read.StartUsn != j.FirstUsn => {
                read.StartUsn = j.FirstUsn;
                continue;
            }
            Err(e) => {
                out.text(&format!("Leitura do diário interrompida ({e})."));
                break;
            }
        };
        let next = buf[0] as i64;
        if used <= 8 || next <= read.StartUsn {
            break;
        }
        read.StartUsn = next;
        // SAFETY: the same initialized allocation seen as bytes.
        changes.extend(records(unsafe {
            std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), used)
        }));
        if changes.len() > 1_000_000 {
            break;
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let since = now.saturating_sub(86400);
    let oldest = changes
        .iter()
        .map(|c| seconds(c.time))
        .filter(|t| *t > 0)
        .min()
        .unwrap_or(now);
    let hours = now.saturating_sub(oldest.max(since)) as f64 / 3600.0;
    let gone: Folders = changes
        .iter()
        .filter(|c| c.folder && !folders.contains_key(&c.id))
        .map(|c| (c.id, (c.parent, c.name.as_str().into())))
        .collect();
    let mut rows: Vec<_> = settle(activity(&changes, since), &folders, &gone)
        .into_iter()
        .collect();
    rows.sort_by_key(|(_, a)| std::cmp::Reverse(a.created + a.grown + a.deleted));
    let mut text = format!(
        " \nDIÁRIO DE ALTERAÇÕES   •   últimas {hours:.1} h disponíveis, até 24 h\nTamanho máximo do diário   {}\nMostra onde houve atividade, sem o tamanho e sem o programa responsável.\nPastas já apagadas contam na pasta que ainda existe acima delas.\n \nPASTAS COM MAIS ATIVIDADE\n",
        size(j.MaximumSize)
    );
    for (id, a) in rows.iter().take(25) {
        let place =
            path(&folders, *id).unwrap_or_else(|| "\\(pastas apagadas sem local conhecido)".into());
        let _ = writeln!(
            text,
            "{} criados   {} ampliados   {} removidos   {drive}:{place}",
            a.created, a.grown, a.deleted
        );
        let mut names: Vec<_> = a.names.iter().collect();
        names.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
        let list: Vec<_> = names.iter().take(3).map(|(n, _)| n.as_str()).collect();
        let _ = writeln!(text, "      {}", list.join("   •   "));
    }
    if rows.is_empty() {
        text.push_str("Nenhuma alteração concluída no período.\n");
    }
    out.text(&text);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn record(id: u64, parent: u64, reason: u32, attrs: u32, name: &str) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let len = (60 + units.len()).div_ceil(8) * 8;
        let mut b = vec![0u8; len];
        b[..4].copy_from_slice(&(len as u32).to_le_bytes());
        b[4] = 2;
        b[8..16].copy_from_slice(&id.to_le_bytes());
        b[16..24].copy_from_slice(&parent.to_le_bytes());
        b[32..40].copy_from_slice(&(11_644_473_600i64 * 10_000_000 + 50_000_000_000).to_le_bytes());
        b[40..44].copy_from_slice(&reason.to_le_bytes());
        b[52..56].copy_from_slice(&attrs.to_le_bytes());
        b[56..58].copy_from_slice(&(units.len() as u16).to_le_bytes());
        b[58] = 60;
        b[60..60 + units.len()].copy_from_slice(&units);
        b
    }
    #[test]
    fn parses_and_groups() {
        let root = 5u64 | 5 << 48;
        let mut b = vec![0u8; 8];
        b.extend(record(40, root, 0, 0x10, "Usuários"));
        b.extend(record(41, 40, 0, 0x10, "cache"));
        b.extend(record(50, 41, CREATED | GROWN | CLOSED, 0, "a.log"));
        b.extend(record(50, 41, CREATED | GROWN, 0, "a.log"));
        b.extend(record(51, 41, DELETED | GROWN | CLOSED, 0, "b.log"));
        let rows = records(&b);
        assert_eq!(rows.len(), 5);
        assert_eq!(rows[2].name, "a.log");
        let mut folders = Folders::new();
        for r in rows.iter().filter(|r| r.folder) {
            folders.insert(r.id, (r.parent, r.name.clone().into()));
        }
        assert_eq!(path(&folders, 41).unwrap(), r"\Usuários\cache");
        assert_eq!(path(&folders, root).unwrap(), "\\");
        assert!(path(&folders, 99).is_none());
        folders.insert(7, (7, "ciclo".into()));
        assert!(path(&folders, 7).is_none());
        let a = &activity(&rows, 0)[&41];
        assert_eq!((a.created, a.grown, a.deleted), (1, 1, 1));
        assert!(activity(&rows, 6000).is_empty());
        // 41 was deleted with its files, 40 still exists. 99 never had a name.
        let live = Folders::from([(40, (root, "Usuários".into()))]);
        let gone = Folders::from([(41, (40, "cache".into())), (8, (8, "ciclo".into()))]);
        let mut all = activity(&rows, 0);
        all.insert(
            99,
            Activity {
                created: 2,
                ..Default::default()
            },
        );
        all.insert(
            8,
            Activity {
                created: 3,
                ..Default::default()
            },
        );
        all.insert(
            40,
            Activity {
                created: 4,
                ..Default::default()
            },
        );
        let all = settle(all, &live, &gone);
        assert_eq!(all.len(), 2);
        assert_eq!((all[&40].created, all[&40].deleted), (5, 1));
        assert!(all[&40].names.contains_key("a.log"));
        assert_eq!(all[&0].created, 5);
    }
    #[test]
    fn damaged_records_stop_the_reading() {
        let good = record(1, 5, 1, 0, "x");
        for (at, value) in [(0, 7u8), (0, 255), (4, 3), (58, 200)] {
            let mut b = vec![0u8; 8];
            let mut bad = good.clone();
            bad[at] = value;
            b.extend(bad);
            assert!(records(&b).is_empty(), "{at}");
        }
        assert!(records(&[]).is_empty());
        let mut cut = vec![0u8; 8];
        cut.extend(&good[..good.len() - 1]);
        assert!(records(&cut).is_empty());
    }
}
