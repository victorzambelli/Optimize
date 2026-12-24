use super::*;
use windows_sys::Win32::UI::Shell::*;
pub const CALLBACK: u32 = WM_APP + 2;
pub unsafe fn update(h: HWND, action: u32, status: &str) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: CALLBACK,
        hIcon: LoadIconW(nil(), IDI_APPLICATION),
        ..std::mem::zeroed()
    };
    for (slot, c) in data
        .szTip
        .iter_mut()
        .take(127)
        .zip(i18n::tr(status).encode_utf16())
    {
        *slot = c;
    }
    Shell_NotifyIconW(action, &data) != 0
}
pub unsafe fn stop(h: HWND) {
    *LAST.lock().unwrap() = 0;
    KillTimer(h, 2);
    update(h, NIM_DELETE, "");
    SendMessageW(GetDlgItem(h, 23), BM_SETCHECK, 0, 0);
}

pub const MINUTES: [u32; 4] = [15, 30, 60, 120];
static LAST: Mutex<u8> = Mutex::new(0);
pub(crate) fn warnings(s: &str) -> (u8, String) {
    changes(s, 0)
}
fn changes(s: &str, previous: u8) -> (u8, String) {
    let mut flags = 0;
    let mut lines = vec![];
    for line in s.lines() {
        let flag = if line.starts_with("ALERTA • menos de 10%") {
            1
        } else if line.starts_with("ALERTA • O espaço livre da unidade caiu") {
            2
        } else {
            continue;
        };
        if flags & flag == 0 {
            flags |= flag;
            if newly_active(previous, flag) != 0 {
                lines.push(line)
            }
        }
    }
    (flags, lines.join("\n"))
}
pub unsafe fn publish(h: HWND, s: &str) {
    let Some(free) = s.lines().find(|l| l.starts_with("Disponível na unidade")) else {
        return;
    };
    let tip = format!("Optimize • {free}");
    if !update(h, NIM_MODIFY, &tip) && !update(h, NIM_ADD, &tip) {
        set(
            h,
            19,
            "Não foi possível exibir o ícone na bandeja. Confira o relatório.",
        );
        return;
    }
    let mut previous = LAST.lock().unwrap();
    let (flags, body) = changes(s, *previous);
    if !body.is_empty() {
        if !balloon(h, "Optimize \u{2022} Armazenamento", &body, NIIF_WARNING) {
            set(
                h,
                19,
                "O Windows não aceitou a notificação. Confira o relatório.",
            );
            return;
        }
    }
    *previous = flags;
}
unsafe fn balloon(h: HWND, title: &str, body: &str, kind: u32) -> bool {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: kind,
        ..std::mem::zeroed()
    };
    for (slot, c) in data
        .szInfoTitle
        .iter_mut()
        .take(63)
        .zip(i18n::tr(title).encode_utf16())
    {
        *slot = c
    }
    for (slot, c) in data
        .szInfo
        .iter_mut()
        .take(255)
        .zip(i18n::tr(body).encode_utf16())
    {
        *slot = c
    }
    Shell_NotifyIconW(NIM_MODIFY, &data) != 0
}

pub fn feedback(event: u32) -> Option<&'static str> {
    match event {
        NIN_BALLOONSHOW => Some("O Windows informou que exibiu o alerta."),
        NIN_BALLOONUSERCLICK => Some("Alerta aberto. Consulte o relatório."),
        _ => None,
    }
}

#[test]
fn tray_events_require_explicit_evidence() {
    for event in [0, WM_LBUTTONUP, NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT] {
        assert!(feedback(event).is_none());
    }
    assert!(feedback(NIN_BALLOONSHOW).is_some());
    assert!(feedback(NIN_BALLOONUSERCLICK).is_some());
}

#[test]
#[ignore = "manual Windows notification on an interactive desktop"]
fn interactive_balloon() {
    unsafe extern "system" fn probe(h: HWND, msg: u32, a: usize, b: isize) -> isize {
        if msg == CALLBACK && a == 1 {
            println!("shell event {} {:?}", b, feedback(b as u32));
            return 0;
        }
        DefWindowProcW(h, msg, a, b)
    }
    unsafe {
        let name = w("OptimizeNotificationProbe");
        let class = WNDCLASSW {
            lpfnWndProc: Some(probe),
            hInstance: GetModuleHandleW(nil()),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        assert_ne!(RegisterClassW(&class), 0);
        let h = CreateWindowExW(
            0,
            name.as_ptr(),
            name.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            nil(),
            nil(),
            class.hInstance,
            nil(),
        );
        assert!(!h.is_null());
        let registered = update(h, NIM_ADD, "Optimize - Teste");
        let accepted = registered
            && balloon(
                h,
                "Optimize - Teste",
                "Teste de notificação. Nenhuma ação necessária.",
                NIIF_INFO,
            );
        println!("registered={registered} accepted={accepted}");
        let start = std::time::Instant::now();
        while accepted && start.elapsed().as_secs() < 20 {
            let mut m = std::mem::zeroed();
            while PeekMessageW(&mut m, nil(), 0, 0, PM_REMOVE) != 0 {
                DispatchMessageW(&m);
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        if registered {
            update(h, NIM_DELETE, "");
        }
        DestroyWindow(h);
        UnregisterClassW(name.as_ptr(), class.hInstance);
        assert!(accepted);
    }
}
pub unsafe fn enable(h: HWND) {
    if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
        let i = SendMessageW(GetDlgItem(h, 43), CB_GETCURSEL, 0, 0);
        let minutes = MINUTES.get(i as usize).copied().unwrap_or(60);
        let period = minutes * 60000;
        #[cfg(debug_assertions)]
        let period = if std::env::var("OPTIMIZE_TIMER_FIXTURE").as_deref() == Ok("short-test") {
            3000
        } else {
            period
        };
        if SetTimer(h, 2, period, None) != 0 {
            let label = format!("Optimize • Snapshot a cada {minutes} minutos");
            if !update(h, NIM_ADD, &label) && !update(h, NIM_MODIFY, &label) {
                set(
                    h,
                    19,
                    &format!(
                        "Ativo a cada {minutes} min. Bandeja indisponível. Consulte o relatório."
                    ),
                );
                return;
            }
            if period == 3000 {
                set(h, 19, "Teste de agenda: 3 s");
                return;
            }
            {
                set(h,19,&format!("Ativo a cada {minutes} min enquanto este painel estiver aberto. Pode minimizar."));
                return;
            }
        }
        stop(h);
        set(h, 19, "Falha ao iniciar o temporizador do Windows.");
        return;
    }
    stop(h);
    set(h, 19, "Monitoramento desligado.");
}
#[test]
fn warning_types() {
    let a = "ALERTA • menos de 10% disponível\n";
    let b = "ALERTA • O espaço livre da unidade caiu 2.0 GiB";
    assert_eq!(warnings("ALERTA falso").0, 0);
    assert_eq!(warnings(a).0, 1);
    assert_eq!(warnings(b).0, 2);
    let (flags, body) = warnings(&format!("{a}{a}{b}"));
    assert_eq!(flags, 3);
    assert_eq!(body.lines().count(), 2);
}

pub(crate) fn newly_active(previous: u8, current: u8) -> u8 {
    current & !previous
}
#[test]
fn dedup_rearms_after_recovery() {
    let mut previous = 0;
    let events = [1, 1, 3, 3, 2, 0, 2].map(|current| {
        let event = newly_active(previous, current);
        previous = current;
        event
    });
    assert_eq!(events, [1, 0, 2, 0, 0, 0, 2]);
}

#[test]
fn combined_warning_only_includes_new_lines() {
    let a = "ALERTA • menos de 10% disponível";
    let b = "ALERTA • O espaço livre da unidade caiu 3 GiB";
    let both = format!("{a}\n{b}\n{b}");
    assert_eq!(changes(&both, 1), (3, b.into()));
    assert_eq!(changes(&both, 2), (3, a.into()));
    assert_eq!(changes(&both, 3), (3, String::new()));
    assert_eq!(changes(a, 3), (1, String::new()));
    assert_eq!(changes("", 1), (0, String::new()));
    assert_eq!(changes(b, 0), (2, b.into()));
}
