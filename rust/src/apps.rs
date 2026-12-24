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

/// An ordinary application of this logon, not elevated and not part of Windows.
fn eligible(pid: u32, access: u32) -> Option<(u64, String, Handle)> {
    if pid <= 4 || pid == std::process::id() {
        return None;
    }
    // SAFETY: checked API results and caller-owned buffers.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | access, 0, pid);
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
        let mut t: [FILETIME; 4] = zeroed();
        let [created, exited, kernel, user] = &mut t;
        if GetProcessTimes(raw, created, exited, kernel, user) == 0 {
            return None;
        }
        let born = ((t[0].dwHighDateTime as u64) << 32) | t[0].dwLowDateTime as u64;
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
        Some((born, image, process))
    }
}

fn inspect(pid: u32) -> Option<(Target, Handle)> {
    // SYNCHRONIZE lets close_for_cleaning observe the real exit.
    let (born, image, process) = eligible(pid, 0x0010_0000)?;
    let mut search = Search {
        pid,
        windows: Vec::new(),
    };
    // SAFETY: the callback only runs during this call.
    if unsafe { EnumWindows(Some(visit), (&mut search as *mut Search) as isize) } == 0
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

/// Why a process cannot be used here, in words for the user.
pub fn refusal(pid: u32, one_window: bool) -> &'static str {
    if pid == 0 {
        return "Digite no campo o PID do aplicativo, só o número.";
    }
    if pid <= 4 || pid == std::process::id() {
        return "Recusado: este processo não pode ser alterado pelo Optimize.";
    }
    if inspect_birth(pid).is_none() {
        return "Nenhum processo acessível com esse PID. Atualize a lista e confira o número.";
    }
    if eligible(pid, 0).is_none() {
        return "Recusado: é um programa do Windows, de outra sessão ou aberto como administrador. O Optimize só altera aplicativos comuns.";
    }
    if one_window {
        "Recusado: o aplicativo precisa ter uma única janela principal visível."
    } else {
        "O aplicativo já usa essa prioridade."
    }
}

const UNAVAILABLE: &str = "Indisponível. Escolha um aplicativo comum da sua sessão, sem elevação e com uma única janela principal visível.";

/// Confirmation for closing one window and starting the same image again.
pub fn restart_question(pid: u32) -> Option<String> {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *pending = None;
    let (target, _) = inspect(pid)?;
    let text = format!("Reiniciar este aplicativo?\n\nPID {pid}\n{}\n\nO Optimize pede o fechamento normal e abre o mesmo executável depois da saída. Se o aplicativo não fechar em 12 segundos, nada é forçado nem reaberto. Argumentos da abertura original não são repetidos. Salve seu trabalho.", target.image);
    *pending = Some(Pending {
        target,
        time: Instant::now(),
        armed: true,
    });
    Some(text)
}
pub fn restart(pid: u32) -> String {
    let Some(p) = PENDING
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .filter(|p| p.armed && p.target.pid == pid && p.time.elapsed() < Duration::from_secs(120))
    else {
        return format!("Recusado: {UNAVAILABLE}");
    };
    let plan = Restart(p.target);
    if let Err(reason) = close_for_cleaning(&plan, &|| false) {
        return format!("Falha: {reason}");
    }
    let name = plan.label().to_owned();
    // Helper processes leave shortly after the main window.
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5)
        && crate::process::checked_names().is_some_and(|n| matching(&n, &[&name]).next().is_some())
    {
        std::thread::sleep(Duration::from_millis(250));
    }
    format!(
        "Aplicativo encerrado normalmente\n\n{}",
        reopen(&plan, &[&name])
    )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Low,
    Normal,
    High,
}
impl Level {
    fn class(self) -> u32 {
        match self {
            Self::Low => BELOW_NORMAL_PRIORITY_CLASS,
            Self::Normal => NORMAL_PRIORITY_CLASS,
            Self::High => ABOVE_NORMAL_PRIORITY_CLASS,
        }
    }
}
fn class_name(class: u32) -> &'static str {
    match class {
        IDLE_PRIORITY_CLASS => "Baixa",
        BELOW_NORMAL_PRIORITY_CLASS => "Abaixo do normal",
        NORMAL_PRIORITY_CLASS => "Normal",
        ABOVE_NORMAL_PRIORITY_CLASS => "Acima do normal",
        HIGH_PRIORITY_CLASS => "Alta",
        REALTIME_PRIORITY_CLASS => "Tempo real",
        _ => "desconhecida",
    }
}
const PRIORITY: &str = "Informe o PID de um aplicativo comum da sua sessão, sem elevação. Processos do Windows não são alterados.";
/// The process confirmed by the user, by creation time and not only by PID.
static CHOSEN: Mutex<Option<(u32, u64, Instant)>> = Mutex::new(None);
pub fn priority_question(pid: u32, level: Level) -> Option<String> {
    let (born, image, handle) = eligible(pid, 0)?;
    // SAFETY: live query handle.
    let current = unsafe { GetPriorityClass(handle.0) };
    if current == 0 || current == level.class() {
        return None;
    }
    *CHOSEN.lock().ok()? = Some((pid, born, Instant::now()));
    Some(format!("Alterar a prioridade deste processo?\n\nPID {pid}\n{image}\n\nDe {} para {}. Vale até o processo encerrar. Para desfazer, aplique a prioridade anterior.", class_name(current), class_name(level.class())))
}
pub fn priority(pid: u32, level: Level) -> String {
    let chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).take();
    // PROCESS_SET_INFORMATION
    let Some((born, image, handle)) = eligible(pid, 0x0200) else {
        return format!("Recusado: {PRIORITY}");
    };
    if !chosen.is_some_and(|(p, b, t)| p == pid && b == born && t.elapsed().as_secs() < 120) {
        return "Recusado: o processo mudou após a confirmação.".into();
    }
    // SAFETY: the handle pins the confirmed process.
    unsafe {
        let before = GetPriorityClass(handle.0);
        if SetPriorityClass(handle.0, level.class()) == 0 {
            return "Falha: o Windows recusou a alteração.".into();
        }
        format!("Prioridade alterada\n\nPID {pid}\n{image}\n{} → {}\n\nA mudança não persiste após o encerramento. O ganho depende da carga do sistema.", class_name(before), class_name(GetPriorityClass(handle.0)))
    }
}

pub fn preview(pid: u32) -> String {
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    *pending = None;
    let Some((target, _)) = inspect(pid) else {
        return UNAVAILABLE.into();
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

/// Applications that may be closed and reopened around a cleaning, only when they
/// run from their usual installation folder. Same list as AppRestart.cs, plus Brave.
fn known_install(image: &str, var: &dyn Fn(&str) -> Option<String>) -> bool {
    let image = image.to_lowercase();
    let under = |base: &str| {
        let base = var(base)?.to_lowercase();
        image.strip_prefix(&format!("{base}\\")).map(str::to_owned)
    };
    let version = |s: &str| {
        let parts: Vec<_> = s.split('.').collect();
        (3..=5).contains(&parts.len())
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    };
    let versioned = |tail: &str, folder: &str, prefix: &str, exe: &str| {
        tail.strip_prefix(folder)
            .and_then(|t| t.strip_prefix(prefix))
            .and_then(|t| t.strip_suffix(exe))
            .is_some_and(version)
    };
    let machine = [under("ProgramFiles"), under("ProgramFiles(x86)")];
    let user = under("LOCALAPPDATA");
    let fixed = |tail: &str| {
        matches!(
            tail,
            r"google\chrome\application\chrome.exe"
                | r"bravesoftware\brave-browser\application\brave.exe"
        )
    };
    machine.iter().flatten().any(|t| {
        fixed(t)
            || t == r"microsoft\edge\application\msedge.exe"
            || versioned(t, r"opera gx\", "", r"\opera.exe")
    }) || user.is_some_and(|t| {
        fixed(&t)
            || versioned(&t, r"programs\opera gx\", "", r"\opera.exe")
            || versioned(&t, r"discord\", "app-", r"\discord.exe")
            || versioned(&t, r"githubdesktop\", "app-", r"\githubdesktop.exe")
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Restart(Target);
impl Restart {
    pub(crate) fn label(&self) -> &str {
        self.0.image.rsplit('\\').next().unwrap_or("")
    }
}
type Names = std::collections::BTreeMap<u32, String>;
fn matching<'a>(names: &'a Names, images: &'a [&str]) -> impl Iterator<Item = u32> + 'a {
    names
        .iter()
        .filter(|(_, n)| images.iter().any(|i| n.eq_ignore_ascii_case(i)))
        .map(|(pid, _)| *pid)
}
/// Exactly one ordinary window among all processes of the application.
pub(crate) fn restartable(names: &Names, images: &[&str]) -> Option<Restart> {
    let mut found = matching(names, images).filter_map(|pid| inspect(pid).map(|(t, _)| t));
    let target = found.next()?;
    if found.next().is_some() || !known_install(&target.image, &|v| std::env::var(v).ok()) {
        return None;
    }
    Some(Restart(target))
}
/// Ordinary WM_CLOSE to the confirmed window. Never terminates a process.
pub(crate) fn close_for_cleaning(plan: &Restart, stop: &dyn Fn() -> bool) -> Result<(), String> {
    let label = plan.label();
    let Some((current, handle)) = inspect(plan.0.pid).filter(|(t, _)| *t == plan.0) else {
        return Err(format!(
            "{label}: mudou após a confirmação, não foi fechado"
        ));
    };
    // SAFETY: the process handle pins the PID while its window is addressed.
    unsafe {
        let hwnd = current.window as HWND;
        let mut owner = 0;
        if GetWindowThreadProcessId(hwnd, &mut owner) != current.thread
            || owner != current.pid
            || PostMessageW(hwnd, WM_CLOSE, 0, 0) == 0
        {
            return Err(format!("{label}: pedido de fechamento recusado"));
        }
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(12) && !stop() {
            if WaitForSingleObject(handle.0, 200) == 0 {
                return Ok(());
            }
        }
    }
    Err(format!(
        "{label}: não encerrou normalmente em 12 s, segue aberto"
    ))
}
fn alive(target: &Target) -> bool {
    inspect_birth(target.pid) == Some(target.born)
}
fn inspect_birth(pid: u32) -> Option<u64> {
    // SAFETY: query-only handle and fixed output records.
    unsafe {
        let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if raw.is_null() {
            return None;
        }
        let process = Handle(raw);
        let mut t: [FILETIME; 4] = zeroed();
        let [a, b, c, d] = &mut t;
        let mut code = 0;
        if GetProcessTimes(process.0, a, b, c, d) == 0
            || GetExitCodeProcess(process.0, &mut code) == 0
            || code != STILL_ACTIVE as u32
        {
            return None;
        }
        Some(((t[0].dwHighDateTime as u64) << 32) | t[0].dwLowDateTime as u64)
    }
}
/// Reopens the exact image that was closed, unless it is already back.
pub(crate) fn reopen(plan: &Restart, images: &[&str]) -> String {
    let label = plan.label();
    if alive(&plan.0) {
        return format!("{label}: ainda ativo. Restaure a janela manualmente se necessário.");
    }
    let running = crate::process::checked_names()
        .is_none_or(|names| matching(&names, images).next().is_some());
    if running {
        return format!("{label}: já aberto ou não verificado. Nenhuma nova instância iniciada.");
    }
    let image = std::path::Path::new(&plan.0.image);
    let started = image.is_file()
        && image.parent().is_some_and(|dir| {
            std::process::Command::new(image)
                .current_dir(dir)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .is_ok()
        });
    if started {
        format!("{label}: reabertura solicitada. Confira a janela.")
    } else {
        format!("{label}: não foi possível reabrir. Abra manualmente.")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn priority_needs_an_ordinary_confirmed_process() {
        use super::{priority, priority_question, restart, restart_question, Level};
        for pid in [0, 4, std::process::id()] {
            assert!(priority_question(pid, Level::Low).is_none());
            assert!(restart_question(pid).is_none());
            assert!(priority(pid, Level::High).starts_with("Recusado"));
            assert!(restart(pid).starts_with("Recusado"));
        }
        // No level reaches High or Realtime.
        for level in [Level::Low, Level::Normal, Level::High] {
            assert!(!matches!(
                super::class_name(level.class()),
                "Alta" | "Tempo real"
            ));
        }
    }
    #[test]
    fn restart_only_from_usual_folders() {
        let var = |name: &str| {
            Some(
                match name {
                    "ProgramFiles" => r"C:\Program Files",
                    "ProgramFiles(x86)" => r"C:\Program Files (x86)",
                    "LOCALAPPDATA" => r"C:\Users\A\AppData\Local",
                    _ => return None,
                }
                .to_string(),
            )
        };
        for ok in [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
            r"C:\Users\A\AppData\Local\Discord\app-1.0.9175\Discord.exe",
            r"C:\Users\A\AppData\Local\Programs\Opera GX\114.0.5282.123\opera.exe",
        ] {
            assert!(known_install(ok, &var), "{ok}");
        }
        for bad in [
            r"C:\Users\A\Downloads\chrome.exe",
            r"C:\Users\A\AppData\Local\Microsoft\Edge\Application\msedge.exe",
            r"C:\Users\A\AppData\Local\Discord\app-1\Discord.exe",
            r"C:\Users\A\AppData\Local\Discord\app-1.0.0\x\Discord.exe",
            r"C:\Program Files\Google\Chrome\Application\other.exe",
        ] {
            assert!(!known_install(bad, &var), "{bad}");
        }
        assert!(!known_install(
            r"C:\Program Files\Opera GX\1.2.3\opera.exe",
            &|_| None
        ));
    }
    /// Real window, run on a private desktop with OPTIMIZE_RESTART_LAB=<portable exe>.
    #[test]
    #[ignore = "precisa de um executável de laboratório e de um desktop isolado"]
    fn close_and_reopen_round_trip() {
        let exe = std::env::var("OPTIMIZE_RESTART_LAB").unwrap();
        let image = std::path::Path::new(&exe)
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        let find = |not: u32| {
            for _ in 0..100 {
                std::thread::sleep(Duration::from_millis(100));
                let names = crate::process::checked_names().unwrap();
                let hit = matching(&names, &[image])
                    .filter(|pid| *pid != not)
                    .find_map(|pid| inspect(pid));
                if let Some(t) = hit {
                    return Restart(t.0);
                }
            }
            panic!("window not found");
        };
        let mut child = std::process::Command::new(&exe).spawn().unwrap();
        let first = find(0);
        assert_eq!(first.0.pid, child.id());
        assert!(reopen(&first, &[image]).contains("ainda ativo"));
        // The first report must finish, a busy window postpones closing.
        std::thread::sleep(Duration::from_secs(3));
        close_for_cleaning(&first, &|| false).unwrap();
        assert!(child.try_wait().unwrap().unwrap().success());
        assert!(close_for_cleaning(&first, &|| false).is_err());
        assert!(reopen(&first, &[image]).contains("reabertura solicitada"));
        let second = find(first.0.pid);
        assert_eq!(second.0.image, first.0.image);
        std::thread::sleep(Duration::from_secs(3));
        assert!(reopen(&first, &[image]).contains("já aberto"));
        close_for_cleaning(&second, &|| false).unwrap();
    }
    #[test]
    fn restart_refuses_unknown_or_changed_processes() {
        assert!(restartable(&Names::new(), &["chrome.exe"]).is_none());
        let own: Names = [(std::process::id(), "chrome.exe".to_string())].into();
        assert!(restartable(&own, &["chrome.exe"]).is_none());
        let gone = Restart(Target {
            pid: std::process::id(),
            born: 1,
            window: 0,
            thread: 0,
            image: r"C:\missing\demo.exe".into(),
        });
        assert!(close_for_cleaning(&gone, &|| false)
            .unwrap_err()
            .contains("mudou"));
        assert!(!alive(&gone.0));
        assert!(inspect_birth(std::process::id()).is_some());
        assert!(reopen(&gone, &["no-such-image.exe"]).contains("não foi possível reabrir"));
    }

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
#[test]
fn refusals_say_why() {
    assert!(refusal(0, false).contains("Digite"));
    assert!(refusal(4, false).contains("este processo"));
    assert!(refusal(std::process::id(), true).contains("este processo"));
    assert!(refusal(u32::MAX - 3, false).contains("Nenhum processo"));
    let root = std::env::var("SystemRoot").unwrap();
    let mut child =
        std::process::Command::new(std::path::Path::new(&root).join(r"System32\ping.exe"))
            .args(["-n", "20", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
    let text = refusal(child.id(), false);
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(text.contains("programa do Windows"), "{text}");
}
