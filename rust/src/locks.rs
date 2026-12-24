//! Read-only Restart Manager query. Never request shutdown or restart.
use std::{
    fmt::Write,
    os::windows::{ffi::OsStrExt, fs::MetadataExt},
    path::{Component, Path, Prefix},
    ptr::null,
};

#[repr(C)]
#[derive(Clone, Copy)]
struct App {
    pid: u32,
    started: [u32; 2],
    name: [u16; 256],
    service: [u16; 64],
    kind: i32,
    status: u32,
    session: u32,
    restartable: i32,
}

// The import library is already linked by windows-sys on GNU targets.
#[cfg_attr(target_env = "msvc", link(name = "rstrtmgr"))]
unsafe extern "system" {
    fn RmStartSession(id: *mut u32, flags: u32, key: *mut u16) -> u32;
    fn RmRegisterResources(
        id: u32,
        n: u32,
        files: *const *const u16,
        apps: u32,
        processes: *const std::ffi::c_void,
        services: u32,
        names: *const *const u16,
    ) -> u32;
    fn RmGetList(
        id: u32,
        needed: *mut u32,
        count: *mut u32,
        apps: *mut App,
        reasons: *mut u32,
    ) -> u32;
    fn RmEndSession(id: u32) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}
struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            RmEndSession(self.0);
        }
    }
}

fn local(path: &Path) -> bool {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if parts.next() != Some(Component::RootDir) {
        return false;
    }
    let root = [letter as u16, 58, 92, 0];
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3 | 6) {
        return false;
    }
    let mut cursor = Path::new(&format!("{}:\\", letter as char)).to_path_buf();
    let mut file = false;
    for part in parts {
        let Component::Normal(name) = part else {
            return false;
        };
        let text = name.to_string_lossy();
        if file || text.contains([':', '\0']) || text.ends_with(['.', ' ']) {
            return false;
        }
        cursor.push(name);
        let Ok(meta) = cursor.symlink_metadata() else {
            return false;
        };
        // Reparse point, offline, recall-on-open, recall-on-data-access.
        if meta.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x400000) != 0 {
            return false;
        }
        file = meta.is_file();
    }
    file
}

pub fn report(path: &Path) -> String {
    match query(path) {
        Err(message) => message,
        Ok(apps) => {
            let mut out = format!("Processos identificados pelo Windows   ·   {}\nA lista pode ser parcial. Nenhum processo foi encerrado.\n\n", apps.len());
            for (pid, name) in apps {
                let _ = writeln!(out, "PID {pid}   ·   {name}");
            }
            out
        }
    }
}
/// Names of the processes that keep a local file open now, when Windows can tell.
pub(crate) fn holders(path: &Path) -> Option<Vec<String>> {
    let apps = query(path).ok()?;
    let row = |(pid, name): (u32, String)| format!("{name} (PID {pid})");
    Some(apps.into_iter().take(5).map(row).collect())
}
fn query(path: &Path) -> Result<Vec<(u32, String)>, String> {
    if !local(path) {
        return Err(
            "Escolha um arquivo local acessível, sem links ou conteúdo sob demanda.".into(),
        );
    }
    let file: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut id = 0;
    let mut key = [0u16; 33];
    // SAFETY: the key includes space for its terminator. The session is
    // owned exactly once and the path is alive throughout registration.
    let status = unsafe { RmStartSession(&mut id, 0, key.as_mut_ptr()) };
    if status != 0 {
        return Err(format!("Consulta indisponível (Windows {status})."));
    }
    let session = Session(id);
    let status = unsafe { RmRegisterResources(session.0, 1, &file.as_ptr(), 0, null(), 0, null()) };
    if status != 0 {
        return Err(format!("Falha ao consultar o arquivo (Windows {status})."));
    }
    let mut size = 8;
    for _ in 0..5 {
        // SAFETY: App contains only integers. The buffer length is supplied
        // in records, and a growing result is retried with a bounded capacity.
        let mut apps = vec![unsafe { std::mem::zeroed::<App>() }; size as usize];
        let (mut needed, mut count, mut reasons) = (0, size, 0);
        let status = unsafe {
            RmGetList(
                session.0,
                &mut needed,
                &mut count,
                apps.as_mut_ptr(),
                &mut reasons,
            )
        };
        if status == 234 && needed <= 4096 && needed > size {
            size = needed;
            continue;
        }
        if status != 0 || count > size {
            return Err(format!("Lista indisponível (Windows {status})."));
        }
        let mut out = Vec::new();
        for app in apps.iter().take(count as usize) {
            let len = app
                .name
                .iter()
                .position(|&v| v == 0)
                .unwrap_or(app.name.len());
            let name = String::from_utf16_lossy(&app.name[..len]).replace(char::is_control, " ");
            out.push((app.pid, name));
        }
        return Ok(out);
    }
    Err("A lista mudou durante a consulta. Tente atualizar.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_nonlocal_or_ambiguous_paths() {
        for path in [
            r"\\host\share\file",
            r"\\?\C:\data",
            r"C:relative",
            r"C:\..\file",
            r"C:\file:stream",
            r"C:\",
        ] {
            assert!(!local(Path::new(path)));
        }
        assert_eq!(std::mem::size_of::<App>(), 668);
    }
    #[test]
    #[ignore = "Requer Restart Manager local"]
    fn local_restart_manager() {
        let path = std::env::current_exe().unwrap();
        let result = report(&path);
        assert!(result.contains("Processos identificados"), "{result}");
    }
}
