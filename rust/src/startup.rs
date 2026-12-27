//! Startup inventory. Never read command arguments or resolve shortcuts.
use std::{ffi::OsString, fmt::Write, fs, os::windows::ffi::OsStringExt, path::PathBuf, ptr};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, ERROR_SUCCESS},
    System::Registry::*,
};

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetFolderPathW(
        window: isize,
        folder: i32,
        token: isize,
        flags: u32,
        path: *mut u16,
    ) -> i32;
}

fn label(name: &str) -> String {
    if name.trim().is_empty() {
        return "(sem nome)".into();
    }
    name.replace(
        |c: char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'),
        "�",
    )
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: only opened subkeys are wrapped here.
        unsafe { RegCloseKey(self.0) };
    }
}

fn values(root: HKEY, subkey: &str, view: u32) -> Result<Vec<String>, String> {
    let path: Vec<_> = format!(r"Software\Microsoft\Windows\CurrentVersion\{subkey}")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut raw = ptr::null_mut();
    // SAFETY: predefined root, terminated path and writable output handle.
    let status = unsafe { RegOpenKeyExW(root, path.as_ptr(), 0, KEY_QUERY_VALUE | view, &mut raw) };
    match status {
        ERROR_SUCCESS => (),
        ERROR_FILE_NOT_FOUND => return Ok(Vec::new()),
        code => return Err(format!("Falha ao abrir a chave (Windows {code})")),
    }
    let key = Key(raw);
    let mut names = Vec::new();
    let mut buffer = vec![0u16; 16384];
    for index in 0..4096 {
        let mut len = buffer.len() as u32;
        // SAFETY: len is in UTF-16 units. All optional data outputs are null.
        let code = unsafe {
            RegEnumValueW(
                key.0,
                index,
                buffer.as_mut_ptr(),
                &mut len,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        match code {
            ERROR_NO_MORE_ITEMS => return Ok(names),
            ERROR_SUCCESS => names.push(label(&String::from_utf16_lossy(&buffer[..len as usize]))),
            code => return Err(format!("Falha na enumeração (Windows {code})")),
        }
    }
    Err("Limite de entradas do registro atingido".into())
}

fn folder(id: i32) -> Result<Vec<String>, String> {
    let mut path = [0u16; 260];
    // SAFETY: MAX_PATH output buffer, current user, without CSIDL_FLAG_CREATE.
    let hr = unsafe { SHGetFolderPathW(0, id, 0, 0, path.as_mut_ptr()) };
    if hr != 0 {
        return Err(format!("Pasta indisponível (0x{hr:08X})"));
    }
    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    let path = PathBuf::from(OsString::from_wide(&path[..end]));
    let mut names = Vec::new();
    for item in fs::read_dir(path).map_err(|e| e.to_string())? {
        let item = item.map_err(|e| e.to_string())?;
        let file = item.file_name();
        let name = file.to_string_lossy();
        if !name.eq_ignore_ascii_case("desktop.ini")
            && !item.file_type().map_err(|e| e.to_string())?.is_dir()
        {
            names.push(label(&name));
        }
    }
    Ok(names)
}

fn section(out: &mut String, title: &str, result: Result<Vec<String>, String>) {
    match result {
        Err(error) => {
            let _ = writeln!(out, "\n{title}   ·   {error}");
        }
        Ok(mut names) => {
            names.sort_by_cached_key(|name| name.to_lowercase());
            let _ = writeln!(out, "\n{title}   ·   {}", names.len());
            for name in names {
                let _ = writeln!(out, "    •  {name}");
            }
        }
    }
}

pub fn report() -> String {
    let mut out = String::from("Inicialização   ·   Somente leitura\nEntradas cadastradas podem estar desativadas. RunOnce indica execução única.\n");
    let mut counts = [Some(0usize); 3];
    let mut add = |group: usize, items: Result<Vec<String>, String>| {
        counts[group] = counts[group]
            .zip(items.as_ref().ok())
            .map(|(n, v)| n + v.len());
        items
    };
    for (root, title, view) in [
        (HKEY_CURRENT_USER, "Usuário", 0),
        (HKEY_LOCAL_MACHINE, "Computador (64 bits)", KEY_WOW64_64KEY),
        (HKEY_LOCAL_MACHINE, "Computador (32 bits)", KEY_WOW64_32KEY),
    ] {
        for key in ["Run", "RunOnce"] {
            section(
                &mut out,
                &format!("{title}   /   {key}"),
                add((key == "RunOnce") as usize, values(root, key, view)),
            );
        }
    }
    section(
        &mut out,
        "Pasta Inicializar   /   Usuário",
        add(2, folder(7)),
    );
    section(
        &mut out,
        "Pasta Inicializar   /   Todos",
        add(2, folder(24)),
    );
    let [run, once, folder] = counts.map(|n| n.map_or_else(|| "—".into(), |v| v.to_string()));
    crate::facts::stage([
        ("Run", run),
        ("RunOnce", once),
        ("Pasta Inicializar", folder),
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_cannot_insert_headings() {
        assert_eq!(label("a\r\nb\u{202e}"), "a��b�");
        assert_eq!(label(""), "(sem nome)");
    }

    #[test]
    fn separates_empty_and_unavailable() {
        let mut text = String::new();
        section(&mut text, "Run", Ok(vec![]));
        section(&mut text, "RunOnce", Err("Acesso negado".into()));
        assert!(text.contains("Run   ·   0"));
        assert!(text.contains("RunOnce   ·   Acesso negado"));
    }
}
