//! Single-use, short-lived request to a single visible desktop window.
use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::*,
    System::{SystemInformation::GetWindowsDirectoryW, Threading::*},
    UI::WindowsAndMessaging::*,
};

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

// Compare the logon identity as well as the Terminal Services session.
fn identity(process: HANDLE) -> Option<(i32, u32, u32)> {
    unsafe {
        let mut raw = null_mut();
        if OpenProcessToken(process, TOKEN_QUERY, &mut raw) == 0 {
            return None;
        }
        let token = Handle(raw);
        let mut stats: TOKEN_STATISTICS = zeroed();
        let mut session = 0u32;
        let mut elevation = 0u32;
        let mut n = 0;
        // SAFETY: all three outputs are fixed-size, correctly aligned Windows records.
        if GetTokenInformation(
            token.0,
            TokenStatistics,
            (&mut stats as *mut TOKEN_STATISTICS).cast(),
            size_of::<TOKEN_STATISTICS>() as u32,
            &mut n,
        ) == 0
            || GetTokenInformation(
                token.0,
                TokenSessionId,
                (&mut session as *mut u32).cast(),
                4,
                &mut n,
            ) == 0
            || GetTokenInformation(
                token.0,
                TokenElevation,
                (&mut elevation as *mut u32).cast(),
                4,
                &mut n,
            ) == 0
            || session == 0
            || elevation != 0
        {
            return None;
        }
        Some((
            stats.AuthenticationId.HighPart,
            stats.AuthenticationId.LowPart,
            session,
        ))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Target {
    pid: u32,
    born: u64,
    window: usize,
    thread: u32,
    image: String,
}
struct Pending {
    target: Target,
    time: Instant,
    armed: bool,
}
static PENDING: Mutex<Option<Pending>> = Mutex::new(None);

struct Search {
    pid: u32,
    windows: Vec<(usize, u32)>,
}
unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
    // SAFETY: EnumWindows invokes this callback synchronously with our Search.
    let list = unsafe { &mut *(data as *mut Search) };
    let mut pid = 0;
    unsafe {
        let thread = GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == list.pid
            && thread != 0
            && IsWindowVisible(hwnd) != 0
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_DISABLED == 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_SYSMENU != 0
            && GetWindowTextLengthW(hwnd) > 0
        {
            list.windows.push((hwnd as usize, thread));
        }
    }
    1
}

fn ordinary(path: &str, windows: &str) -> bool {
    let p = path.to_lowercase();
    let name = p.rsplit('\\').next().unwrap_or("");
    p.as_bytes().get(1..3) == Some(b":\\")
        && !windows.is_empty()
        && !p.starts_with(&format!("{}\\", windows.to_lowercase()))
        && name.ends_with(".exe")
        && !matches!(
            name,
            "explorer.exe"
                | "taskmgr.exe"
                | "winlogon.exe"
                | "services.exe"
                | "lsass.exe"
                | "svchost.exe"
                | "csrss.exe"
                | "dwm.exe"
                | "conhost.exe"
                | "cmd.exe"
                | "powershell.exe"
                | "pwsh.exe"
                | "windowsterminal.exe"
                | "openconsole.exe"
                | "shellexperiencehost.exe"
                | "startmenuexperiencehost.exe"
        )
        && !p
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn inspect(pid: u32) -> Option<(Target, Handle)> {
    if pid <= 4 || pid == std::process::id() {
        return None;
    }
    // SAFETY: only query rights, checked API results and caller-owned buffers.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return None;
        }
        let process = Handle(raw);
        let mut critical = 1;
        if IsProcessCritical(raw, &mut critical) == 0
            || critical != 0
            || identity(raw)? != identity(GetCurrentProcess())?
        {
            return None;
        }
        let (mut created, mut exited, mut kernel, mut user): (
            FILETIME,
            FILETIME,
            FILETIME,
            FILETIME,
        ) = zeroed();
        if GetProcessTimes(raw, &mut created, &mut exited, &mut kernel, &mut user) == 0 {
            return None;
        }
        let born = ((created.dwHighDateTime as u64) << 32) | created.dwLowDateTime as u64;
        let mut buf = vec![0u16; 32768];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(raw, 0, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        let image = String::from_utf16(&buf[..len as usize]).ok()?;
        let n = GetWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) as usize;
        if n == 0 || n >= buf.len() || !ordinary(&image, &String::from_utf16(&buf[..n]).ok()?) {
            return None;
        }
        let mut search = Search {
            pid,
            windows: Vec::new(),
        };
        if EnumWindows(Some(visit), (&mut search as *mut Search) as isize) == 0
            || search.windows.len() != 1
        {
            return None;
        }
        let (window, thread) = search.windows[0];
        Some((
            Target {
                pid,
                born,
                window,
                thread,
                image,
            },
            process,
        ))
    }
}

pub fn preview(pid: u32) -> String {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *pending = None;
    let Some((target, _)) = inspect(pid) else {
        return "Indisponível. Escolha um aplicativo comum da sua sessão com uma única janela principal visível e sem elevação.".into();
    };
    let text=format!("PID {pid}   ·   {}\n\nSalve o trabalho antes de solicitar o fechamento. A seleção vale por dois minutos.",target.image);
    *pending = Some(Pending {
        target,
        time: Instant::now(),
        armed: false,
    });
    text
}

fn valid(p: &Pending, t: &Target) -> bool {
    p.target == *t && p.time.elapsed() < Duration::from_secs(120)
}

pub fn question(pid: u32) -> Option<String> {
    let mut pending = PENDING.lock().ok()?;
    let mut p = pending.take()?;
    let (target, _) = inspect(pid)?;
    if !valid(&p, &target) {
        return None;
    }
    p.armed = true;
    *pending = Some(p);
    Some(format!("Solicitar o fechamento deste aplicativo?\n\nPID {pid}\n{}\n\nSalve seu trabalho. O aplicativo pode fechar sem perguntar ou ignorar o pedido.", target.image))
}

pub fn close(pid: u32) -> String {
    let blocked = "Seleção expirada ou alterada. Confira o PID novamente.";
    let Some(p) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return blocked.into();
    };
    if !p.armed || p.target.pid != pid {
        return blocked.into();
    }
    let Some((target, _handle)) = inspect(pid) else {
        return blocked.into();
    };
    if !valid(&p, &target) {
        return blocked.into();
    }
    let hwnd = target.window as HWND;
    let mut owner = 0;
    // Keep the process handle alive while checking ownership and posting.
    unsafe {
        if GetWindowThreadProcessId(hwnd, &mut owner) != target.thread || owner != pid {
            return blocked.into();
        }
        if PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0 {
            return "O Windows recusou o pedido.".into();
        }
    }
    format!("Pedido enviado ao PID {pid}. O aplicativo decide se fecha. Atualize a lista para conferir.")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protects_windows_self_and_shell() {
        assert!(inspect(std::process::id()).is_none());
        assert!(inspect(4).is_none());
        assert!(!ordinary(r"C:\WINDOWS\System32\demo.exe", r"C:\Windows"));
        assert!(!ordinary(r"C:\Apps\Explorer.exe", r"C:\Windows"));
        assert!(ordinary(r"C:\Apps\Demo.exe", r"C:\Windows"));
    }
    #[test]
    fn rejects_reused_pid_or_changed_window() {
        let mut t = Target {
            pid: 8,
            born: 1,
            window: 3,
            thread: 2,
            image: "demo.exe".into(),
        };
        let p = Pending {
            target: t.clone(),
            time: Instant::now(),
            armed: false,
        };
        assert!(valid(&p, &t));
        t.born = 2;
        assert!(!valid(&p, &t));
        t.born = 1;
        t.window = 4;
        assert!(!valid(&p, &t));
    }
}
