//! Per-user Run entries, switched through the same marker used by Task Manager
//! (StartupApproved). The entry and its command are never edited or removed.
use std::{
    ptr::{null, null_mut},
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::System::Registry::*;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: only keys opened by this module are wrapped.
        unsafe { RegCloseKey(self.0) };
    }
}
fn open(path: &str, write: bool) -> Result<Option<Key>, String> {
    let mut raw = null_mut();
    let path = wide(path);
    // SAFETY: predefined root, terminated path, writable handle output.
    let code = unsafe {
        if write {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                null(),
                0,
                KEY_QUERY_VALUE | KEY_SET_VALUE,
                null(),
                &mut raw,
                null_mut(),
            )
        } else {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                KEY_QUERY_VALUE,
                &mut raw,
            )
        }
    };
    match code {
        0 => Ok(Some(Key(raw))),
        2 => Ok(None),
        code => Err(format!("Registro indisponível (Windows {code})")),
    }
}
fn read(key: &Key, name: &str) -> Result<Option<(u32, Vec<u8>)>, String> {
    let mut buf = vec![0u8; 65536];
    let (mut kind, mut len) = (0, buf.len() as u32);
    // SAFETY: terminated name and a buffer with its exact size.
    let code = unsafe {
        RegQueryValueExW(
            key.0,
            wide(name).as_ptr(),
            null(),
            &mut kind,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    match code {
        0 => {
            buf.truncate(len as usize);
            Ok(Some((kind, buf)))
        }
        2 => Ok(None),
        code => Err(format!("Entrada ilegível (Windows {code})")),
    }
}
fn names(key: &Key) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = vec![0u16; 16384];
    for i in 0..1024 {
        let mut len = buf.len() as u32;
        // SAFETY: length in UTF-16 units, optional outputs are null.
        if unsafe {
            RegEnumValueW(
                key.0,
                i,
                buf.as_mut_ptr(),
                &mut len,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            )
        } != 0
        {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}
/// Even first byte: enabled. Odd: disabled. A missing marker means enabled.
fn enabled(marker: Option<&(u32, Vec<u8>)>) -> Option<bool> {
    match marker {
        None => Some(true),
        Some((REG_BINARY, b)) if b.len() == 12 => Some(b[0] & 1 == 0),
        _ => None,
    }
}
fn marker(enable: bool, now: SystemTime) -> [u8; 12] {
    let mut b = [0u8; 12];
    b[0] = if enable { 2 } else { 3 };
    if !enable {
        let since = now.duration_since(UNIX_EPOCH).unwrap_or_default();
        let ticks = (since.as_nanos() / 100) as u64 + 116_444_736_000_000_000;
        b[4..].copy_from_slice(&ticks.to_le_bytes());
    }
    b
}
fn plain(name: &str) -> bool {
    !name.trim().is_empty()
        && name.chars().count() <= 255
        && !name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

#[derive(PartialEq, Clone)]
struct State {
    command: (u32, Vec<u8>),
    marker: Option<(u32, Vec<u8>)>,
    enabled: bool,
}
fn state(run: &str, approved: &str, name: &str) -> Result<State, String> {
    if !plain(name) {
        return Err("Informe o nome exato de uma entrada listada.".into());
    }
    let command = match open(run, false)? {
        Some(key) => read(&key, name)?,
        None => None,
    }
    .ok_or("Entrada ausente em Usuário / Run. Atualize a lista.")?;
    let marker = match open(approved, false)? {
        Some(key) => read(&key, name)?,
        None => None,
    };
    let enabled =
        enabled(marker.as_ref()).ok_or("Estado desconhecido. Use o Gerenciador de Tarefas.")?;
    Ok(State {
        command,
        marker,
        enabled,
    })
}
fn switch(run: &str, approved: &str, name: &str, seen: &State) -> Result<(), String> {
    if state(run, approved, name)? != *seen {
        return Err("Entrada alterada após a revisão.".into());
    }
    let key = open(approved, true)?.ok_or("Registro indisponível")?;
    let data = marker(!seen.enabled, SystemTime::now());
    // SAFETY: terminated name and a 12-byte value.
    let code =
        unsafe { RegSetValueExW(key.0, wide(name).as_ptr(), 0, REG_BINARY, data.as_ptr(), 12) };
    if code != 0 {
        return Err(format!("O Windows recusou a gravação (código {code})"));
    }
    if state(run, approved, name)?.enabled == seen.enabled {
        return Err("O novo estado não foi confirmado.".into());
    }
    Ok(())
}

pub fn inventory() -> String {
    let list = || -> Result<String, String> {
        let Some(key) = open(RUN, false)? else {
            return Ok("Nenhuma entrada.\n".into());
        };
        let mut rows: Vec<_> = names(&key)
            .into_iter()
            .filter(|n| plain(n))
            .map(|n| {
                let status = match state(RUN, APPROVED, &n) {
                    Ok(s) if s.enabled => "ativada",
                    Ok(_) => "desativada",
                    Err(_) => "estado desconhecido",
                };
                format!("{n}   •   {status}\n")
            })
            .collect();
        rows.sort_by_key(|r| r.to_lowercase());
        Ok(if rows.is_empty() {
            "Nenhuma entrada.\n".into()
        } else {
            rows.concat()
        })
    };
    format!("REGISTRO DA CONTA ATUAL   •   Usuário / Run\nCole o nome da entrada para ativar ou desativar no próximo login. Usa a mesma marca do Gerenciador de Tarefas, sem apagar a entrada.\n\n{}\n", list().unwrap_or_else(|e| format!("{e}\n")))
}

struct Plan {
    name: String,
    seen: State,
    at: Instant,
}
static PLAN: Mutex<Option<Plan>> = Mutex::new(None);
fn plan() -> std::sync::MutexGuard<'static, Option<Plan>> {
    PLAN.lock().unwrap_or_else(|e| e.into_inner())
}
fn verb(enabled: bool) -> &'static str {
    if enabled {
        "Desativar"
    } else {
        "Ativar"
    }
}
pub fn confirm(name: &str) -> Option<String> {
    let guard = plan();
    let p = guard.as_ref()?;
    (p.name == name && p.at.elapsed().as_secs() < 120).then(|| {
        format!(
            "{} a entrada {name} no próximo login?",
            verb(p.seen.enabled)
        )
    })
}
pub fn operation(name: &str, commit: bool) -> String {
    let old = plan().take();
    let result = (|| {
        if !commit {
            let seen = state(RUN, APPROVED, name)?;
            let text = format!("PRÉVIA    •    {} {name}\n\nLocal    Usuário / Run\nO comando cadastrado permanece intacto. O programa em execução não é encerrado.\nConfirme em até 120 segundos.", verb(seen.enabled));
            *plan() = Some(Plan {
                name: name.into(),
                seen,
                at: Instant::now(),
            });
            return Ok(text);
        }
        let p = old
            .filter(|p| p.name == name && p.at.elapsed().as_secs() < 120)
            .ok_or("Prévia ausente, vencida ou divergente")?;
        switch(RUN, APPROVED, name, &p.seen)?;
        Ok(format!("{}    •    {name}\nOperação concluída. Para desfazer, revise e aplique a mesma entrada.", verb(p.seen.enabled)))
    })();
    result.unwrap_or_else(|e: String| format!("Recusado    •    {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn markers() {
        assert_eq!(enabled(None), Some(true));
        let on = marker(true, SystemTime::now());
        let off = marker(false, SystemTime::now());
        assert_eq!(enabled(Some(&(REG_BINARY, on.to_vec()))), Some(true));
        assert_eq!(enabled(Some(&(REG_BINARY, off.to_vec()))), Some(false));
        assert_eq!(enabled(Some(&(REG_BINARY, vec![2]))), None);
        assert_eq!(enabled(Some(&(REG_SZ, on.to_vec()))), None);
        assert!(off[4..].iter().any(|b| *b != 0) && on[1..].iter().all(|b| *b == 0));
    }
    /// Uses a disposable key of its own, never the real Run entries.
    #[test]
    fn switch_and_revert() {
        let base = format!(r"Software\Optimize-test-{}", std::process::id());
        let (run, approved) = (format!(r"{base}\Run"), format!(r"{base}\Approved"));
        let key = open(&run, true).unwrap().unwrap();
        let set = |text: &str| {
            let data = wide(text);
            // SAFETY: terminated strings with their size in bytes.
            unsafe {
                RegSetValueExW(
                    key.0,
                    wide("Demo").as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    data.len() as u32 * 2,
                )
            }
        };
        assert_eq!(set(r"C:\demo.exe"), 0);
        let first = state(&run, &approved, "Demo").unwrap();
        assert!(first.enabled);
        switch(&run, &approved, "Demo", &first).unwrap();
        let second = state(&run, &approved, "Demo").unwrap();
        assert!(!second.enabled && second.command == first.command);
        assert!(switch(&run, &approved, "Demo", &first).is_err());
        assert_eq!(set(r"C:\other.exe"), 0);
        assert!(switch(&run, &approved, "Demo", &second).is_err());
        let third = state(&run, &approved, "Demo").unwrap();
        switch(&run, &approved, "Demo", &third).unwrap();
        assert!(state(&run, &approved, "Demo").unwrap().enabled);
        assert!(state(&run, &approved, "Ausente").is_err());
        assert_eq!(names(&key), ["Demo"]);
        drop(key);
        // SAFETY: only the subtree created above, with the process id in its name.
        assert_eq!(
            unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&base).as_ptr()) },
            0
        );
    }
}
