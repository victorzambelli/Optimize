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
    for (slot, c) in data.szTip.iter_mut().take(127).zip(status.encode_utf16()) {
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
            lines.push(line)
        }
    }
    (flags, lines.join("\n"))
}
pub unsafe fn publish(h: HWND, s: &str) {
    let Some(free) = s.lines().find(|l| l.starts_with("Disponível na unidade")) else {
        return;
    };
    let (flags, body) = warnings(s);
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
    if newly_active(*previous, flags) != 0 {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: h,
            uID: 1,
            uFlags: NIF_INFO,
            dwInfoFlags: NIIF_WARNING,
            ..std::mem::zeroed()
        };
        for (slot, c) in data
            .szInfoTitle
            .iter_mut()
            .take(63)
            .zip("Optimize • Armazenamento".encode_utf16())
        {
            *slot = c
        }
        for (slot, c) in data.szInfo.iter_mut().take(255).zip(body.encode_utf16()) {
            *slot = c
        }
        if Shell_NotifyIconW(NIM_MODIFY, &data) == 0 {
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
pub unsafe fn enable(h: HWND) {
    if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
        let i = SendMessageW(GetDlgItem(h, 43), CB_GETCURSEL, 0, 0);
        let minutes = MINUTES.get(i as usize).copied().unwrap_or(60);
        if SetTimer(h, 2, minutes * 60000, None) != 0 {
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
