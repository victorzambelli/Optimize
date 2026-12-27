//! One elevated helper per explicit request. The helper is this same program,
//! accepts only the tasks below and answers through a private one-way pipe.
//! No service, scheduled task or permanent elevation is created.
use crate::w;
use std::{
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    sync::Mutex,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND},
    System::{Pipes::*, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::SW_HIDE},
};

const PREFIX: &str = r"\\.\pipe\optimize-";
const LIMIT: usize = 4 << 20;
const LOST: &str = "O auxiliar encerrou antes de concluir.";

/// Written by the helper. A failed write means that the window was cancelled.
pub struct Report(Mutex<File>);
impl Report {
    fn send(&self, kind: char, text: &str) -> bool {
        let mut f = self.0.lock().unwrap_or_else(|e| e.into_inner());
        text.lines()
            .all(|line| f.write_all(format!("{kind}{line}\n").as_bytes()).is_ok())
    }
    pub fn text(&self, s: &str) {
        self.send('R', s);
    }
    pub fn status(&self, s: &str) {
        self.send('S', s);
    }
    pub fn total(&self, values: [u64; 3]) {
        self.send('T', &values.map(|v| v.to_string()).join(" "));
    }
    pub fn stopped(&self) -> bool {
        !self.send('.', "x")
    }
}

#[derive(Default, Debug, PartialEq)]
pub struct Answer {
    pub text: String,
    pub totals: [u64; 3],
}

fn allowed(task: &str) -> bool {
    match task.split_once(':') {
        None => matches!(task, "net" | "smart"),
        Some(("ntfs", d)) => d.len() == 1 && d.as_bytes()[0].is_ascii_uppercase(),
        Some(("clean", keys)) => crate::cleaner::clean::valid_system_requests(keys),
        _ => false,
    }
}

/// Entry point of the elevated process.
pub fn worker(task: &str, pipe: &str) -> Result<(), String> {
    let suffix = pipe.strip_prefix(PREFIX).unwrap_or("");
    if !allowed(task)
        || suffix.is_empty()
        || !suffix.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return Err("tarefa não autorizada".into());
    }
    let file = OpenOptions::new()
        .write(true)
        // The server may identify this process but never act in its name.
        .security_qos_flags(0x0001_0000)
        .open(pipe)
        .map_err(|e| e.to_string())?;
    // An internal failure reaches the window instead of closing the channel in silence.
    if let Ok(copy) = file.try_clone() {
        let copy = Mutex::new(copy);
        std::panic::set_hook(Box::new(move |info| {
            let place = info.location().map_or(0, |l| l.line());
            let what = info.to_string().replace(['\r', '\n'], " ");
            if let Ok(mut f) = copy.try_lock() {
                let _ = f.write_all(format!("RFalha interna {place}   {what}\n").as_bytes());
                let _ = f.sync_all();
            }
        }));
    }
    let out = Report(Mutex::new(file));
    match task.split_once(':') {
        Some(("clean", keys)) => crate::cleaner::clean::system(keys, &out),
        Some((_, drive)) => crate::ntfs::report(drive.as_bytes()[0], &out),
        None if task == "net" => crate::nettest::usage(&out),
        None => crate::smart::report(&out),
    }
    out.send('E', "ok");
    // Returns when the window has read everything or closed its end.
    let _ = out.0.lock().unwrap_or_else(|e| e.into_inner()).sync_all();
    Ok(())
}

struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: handles created by this module.
        unsafe { CloseHandle(self.0) };
    }
}
fn listen(name: &str) -> Result<File, String> {
    // SAFETY: terminated name. Remote clients are rejected and the name is new.
    unsafe {
        let raw = CreateNamedPipeW(
            w(name).as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            65536,
            0,
            std::ptr::null(),
        );
        if raw == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(File::from_raw_handle(raw))
    }
}
/// Reads until the helper finishes, disappears or the user cancels.
fn receive(
    mut pipe: File,
    pid: u32,
    alive: &dyn Fn() -> bool,
    stop: &dyn Fn() -> bool,
    status: &dyn Fn(&str),
) -> Result<Answer, String> {
    const CANCELLED: &str =
        "Operação cancelada. A etapa em andamento termina antes de o auxiliar encerrar.";
    let started = Instant::now();
    loop {
        // SAFETY: live server handle in non-blocking mode.
        let ok = unsafe { ConnectNamedPipe(pipe.as_raw_handle(), std::ptr::null_mut()) };
        // A successful non-blocking call only makes the instance available.
        // ERROR_NO_DATA: a fast helper already answered and left, the data remains readable.
        if ok == 0
            && matches!(
                unsafe { GetLastError() },
                ERROR_PIPE_CONNECTED | ERROR_NO_DATA
            )
        {
            break;
        }
        if stop() {
            return Err(CANCELLED.into());
        }
        if !alive() || started.elapsed() > Duration::from_secs(60) {
            return Err("O auxiliar não respondeu.".into());
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let mut client = 0;
    // SAFETY: connected server handle and a writable output.
    if unsafe { GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut client) } == 0
        || client != pid
    {
        return Err("Resposta recusada: processo inesperado.".into());
    }
    let (mut data, mut buf) = (Vec::new(), [0u8; 16384]);
    let (mut seen, mut lost) = (0, false);
    let mut answer = Answer::default();
    loop {
        if stop() {
            return Err(CANCELLED.into());
        }
        // An empty read does not tell an idle pipe from a closed one, so the pipe is asked first.
        // Checked before the data: a helper that ends right after writing is read to the end.
        let running = alive();
        let mut ready = 0;
        // SAFETY: connected server handle and one writable counter.
        let open = unsafe {
            PeekNamedPipe(
                pipe.as_raw_handle(),
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                &mut ready,
                std::ptr::null_mut(),
            )
        } != 0;
        if open && ready > 0 {
            match pipe.read(&mut buf) {
                Ok(n) => data.extend_from_slice(&buf[..n]),
                Err(_) => lost = true,
            }
        } else if !open || !running {
            lost = true;
        } else {
            std::thread::sleep(Duration::from_millis(30));
        }
        while let Some(n) = data[seen..].iter().position(|b| *b == b'\n') {
            let line = String::from_utf8_lossy(&data[seen..seen + n]).into_owned();
            seen += n + 1;
            let body = line.get(1..).unwrap_or("");
            match line.as_bytes().first() {
                Some(b'R') => {
                    answer.text.push_str(body);
                    answer.text.push('\n');
                }
                Some(b'S') => status(body),
                Some(b'T') => {
                    for (t, v) in answer.totals.iter_mut().zip(body.split(' ')) {
                        *t = t.saturating_add(v.parse().unwrap_or(0));
                    }
                }
                Some(b'E') => return Ok(answer),
                _ => (),
            }
        }
        data.drain(..seen);
        seen = 0;
        if data.len() + answer.text.len() > LIMIT {
            return Err("Resposta acima do limite.".into());
        }
        if lost {
            return Err(format!("{LOST} Resultado parcial:\n{}", answer.text));
        }
    }
}

fn nonce() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Keys of RandomState come from the system generator.
    let part = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!(
        "{PREFIX}{:x}-{:016x}{:016x}",
        std::process::id(),
        part(),
        part()
    )
}

pub fn request(owner: usize, task: &str) -> Result<Answer, String> {
    if !allowed(task) {
        return Err("Recusado: tarefa não autorizada.".into());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let name = nonce();
    let pipe = listen(&name)?;
    let file = w(&exe.to_string_lossy());
    let args = w(&format!("--admin-task {task} {name}"));
    let verb = w("runas");
    // SAFETY: terminated strings that outlive the call. Both arguments come from fixed sets.
    let child = unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize};
        let com = CoInitializeEx(std::ptr::null(), 2);
        let mut si = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            hwnd: owner as HWND,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: verb.as_ptr(),
            lpFile: file.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_HIDE,
            ..std::mem::zeroed()
        };
        let ok = ShellExecuteExW(&mut si);
        let error = GetLastError();
        if com >= 0 {
            CoUninitialize();
        }
        if ok == 0 || si.hProcess.is_null() {
            return Err(if error == ERROR_CANCELLED {
                "Cancelado: a permissão de administrador não foi concedida.".into()
            } else {
                format!("Não iniciado: o Windows retornou o código {error}.")
            });
        }
        Owned(si.hProcess)
    };
    // SAFETY: process handle owned by this function.
    let (pid, alive) = unsafe {
        (GetProcessId(child.0), || {
            WaitForSingleObject(child.0, 0) != 0
        })
    };
    let started = Instant::now();
    let answer = receive(
        pipe,
        pid,
        &alive,
        &|| crate::storage::CANCEL.load(std::sync::atomic::Ordering::Relaxed),
        // SAFETY: SetWindowText only sends a message to the owner's thread.
        &|s| unsafe { crate::set(owner as HWND, 19, s) },
    );
    answer.map_err(|e| {
        if !e.starts_with(LOST) {
            return e;
        }
        let mut code = 0;
        // SAFETY: process handle still owned here. The wait only lets the exit code settle.
        let known = unsafe {
            WaitForSingleObject(child.0, 2000);
            GetExitCodeProcess(child.0, &mut code) != 0
        };
        let code = if known {
            format!("{code:X}")
        } else {
            "?".into()
        };
        format!(
            "{e}\nCódigo de saída   {code}   •   {:.1} s",
            started.elapsed().as_secs_f64()
        )
    })
}
/// Same as `request`, with any failure as the text of the report.
pub fn ask(owner: usize, task: &str) -> String {
    let answer = request(owner, task);
    let end = if answer.is_ok() {
        "Leitura concluída. O auxiliar de administrador já encerrou."
    } else {
        "Leitura não concluída."
    };
    // SAFETY: SetWindowText only sends a message to the owner's thread.
    unsafe { crate::set(owner as HWND, 19, end) };
    answer.map_or_else(|e| e, |a| a.text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_tasks() {
        for ok in [
            "net",
            "smart",
            "ntfs:C",
            "clean:dns",
            "clean:reports=1111111111111111111111111111111111111111111111111111111111111111,dns",
        ] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in [
            "",
            "net:x",
            "ntfs:",
            "ntfs:c",
            r"ntfs:C:\",
            "clean:",
            "clean:x",
            "clean:update",
            "clean:reports,dns",
            "clean:reports=123",
            "clean:dns=",
            "clean:dns,dns",
            "clean:update,",
            "clean:update dns",
            "run:cmd",
        ] {
            assert!(!allowed(bad), "{bad}");
        }
        assert!(worker("net", r"\\server\pipe\optimize-1").is_err());
        assert!(worker("net", r"\\.\pipe\optimize-..\x").is_err());
        assert!(worker("cmd", &nonce()).is_err());
        assert_ne!(nonce(), nonce());
    }
    fn client(name: String, body: fn(&Report)) -> std::thread::JoinHandle<()> {
        std::thread::spawn(move || {
            let f = OpenOptions::new().write(true).open(name).unwrap();
            body(&Report(Mutex::new(f)));
        })
    }
    #[test]
    fn full_round_trip() {
        let name = nonce();
        let pipe = listen(&name).unwrap();
        assert!(listen(&name).is_err());
        let t = client(name, |r| {
            r.status("etapa");
            // A pause with the pipe open and empty is not the end.
            std::thread::sleep(Duration::from_millis(250));
            for i in 0..3000 {
                r.text(&format!("linha {i} ção"));
            }
            r.total([1, 2, 3]);
            r.total([1, 0, 0]);
            assert!(!r.stopped());
            r.send('E', "ok");
            std::thread::sleep(Duration::from_millis(200));
        });
        let steps = Mutex::new(Vec::new());
        let a = receive(pipe, std::process::id(), &|| true, &|| false, &|s| {
            steps.lock().unwrap().push(s.to_owned())
        })
        .unwrap();
        t.join().unwrap();
        assert_eq!(a.totals, [2, 2, 3]);
        assert_eq!(a.text.lines().count(), 3000);
        assert!(a.text.ends_with("linha 2999 ção\n"));
        assert_eq!(*steps.lock().unwrap(), ["etapa"]);
    }
    #[test]
    fn failures_are_not_success() {
        let run = |pid, body: fn(&Report)| {
            let name = nonce();
            let pipe = listen(&name).unwrap();
            let t = client(name, body);
            let r = receive(pipe, pid, &|| true, &|| false, &|_| ());
            t.join().unwrap();
            r.unwrap_err()
        };
        assert!(run(std::process::id(), |r| r.text("metade")).contains("metade"));
        assert!(run(1, |r| r.text("x")).contains("inesperado"));
        let idle = |alive: bool, stop: bool| {
            receive(listen(&nonce()).unwrap(), 1, &|| alive, &|| stop, &|_| ()).unwrap_err()
        };
        assert!(idle(false, false).contains("não respondeu"));
        assert!(idle(true, true).contains("cancelada"));
    }
    #[test]
    fn helper_sees_cancellation() {
        let name = nonce();
        let pipe = listen(&name).unwrap();
        let t = client(name, |r| {
            let start = Instant::now();
            while !r.stopped() {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let start = Instant::now();
        let r = receive(
            pipe,
            std::process::id(),
            &|| true,
            &|| start.elapsed().as_millis() > 200,
            &|_| (),
        );
        assert!(r.is_err());
        t.join().unwrap();
    }
    #[test]
    #[ignore = "needs OPTIMIZE_EXE"]
    fn real_process() {
        let exe = std::env::var("OPTIMIZE_EXE").unwrap();
        for task in ["net", "smart", "ntfs:C"] {
            let name = nonce();
            let pipe = listen(&name).unwrap();
            let mut child = std::process::Command::new(&exe)
                .args(["--admin-task", task, &name])
                .spawn()
                .unwrap();
            let h = child.as_raw_handle();
            let start = Instant::now();
            // SAFETY: live child handle.
            let alive = || unsafe { WaitForSingleObject(h, 0) != 0 };
            let r = receive(pipe, child.id(), &alive, &|| false, &|s| {
                println!("status {s}")
            });
            println!("{task} {:?} {r:?}", start.elapsed());
            println!("exit {:?}", child.wait());
            assert!(r.is_ok());
        }
    }
}
