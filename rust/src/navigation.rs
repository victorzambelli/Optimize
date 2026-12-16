use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
static LIGHT: AtomicBool = AtomicBool::new(false);
static COLOR: AtomicUsize = AtomicUsize::new(0);
pub fn bg() -> u32 {
    if LIGHT.load(Relaxed) {
        0xf6f4f1
    } else {
        0x201b16
    }
}
pub fn card() -> u32 {
    if LIGHT.load(Relaxed) {
        0xffffff
    } else {
        0x2c2621
    }
}
pub fn ink() -> u32 {
    if LIGHT.load(Relaxed) {
        0x30251a
    } else {
        0xf6f3ed
    }
}
pub fn accent() -> u32 {
    let i = COLOR.load(Relaxed) % 4;
    if LIGHT.load(Relaxed) {
        [0x536c00, 0xad540d, 0x983973, 0x1a4294][i]
    } else {
        [0xbbe47a, 0xffc891, 0xe9aefa, 0x84c3ff][i]
    }
}
pub fn alt() -> u32 {
    if LIGHT.load(Relaxed) {
        0x954630
    } else {
        0xffbf83
    }
}
pub unsafe fn theme(h: HWND, toggle: bool) {
    if toggle {
        LIGHT.fetch_xor(true, Relaxed);
    } else {
        COLOR.fetch_add(1, Relaxed);
    }
    let dark = (!LIGHT.load(Relaxed)) as i32;
    DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
    RedrawWindow(
        h,
        nil(),
        nil(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'ã' | 'á' | 'à' | 'â' => 'a',
            'é' | 'ê' => 'e',
            'í' => 'i',
            'õ' | 'ô' | 'ó' => 'o',
            'ú' => 'u',
            'ç' => 'c',
            x => x,
        })
        .collect()
}
fn matches_query(i: usize, q: &str) -> bool {
    let keywords = match i {
        0 => "cpu ram painel dashboard",
        1 => "espaco armazenamento storage",
        2 => "espaco monitor alerta historico",
        3 => "limpeza cache temporarios desenvolvimento",
        4 => "pid exe assinatura arquivo em uso",
        5 => "startup atalhos login",
        6 => "treemap",
        7 => "duplicatas",
        8 => "ssd hd nvme smart",
        9 => "hardware bios programas drivers",
        10 => "windows sfc dism historico",
        11 => "internet wifi tcp udp",
        12 => "velocidade desempenho",
        16 => "temperatura gpu",
        17 => "agendador servicos",
        18 => "transferencia",
        20 => "restauracao exclusao",
        _ => "",
    };
    let key = format!("{} {keywords}", fold(MENU[i]));
    fold(q).split_whitespace().all(|token| key.contains(token))
}
pub unsafe fn arrange(h: HWND) {
    let mut area: RECT = std::mem::zeroed();
    GetClientRect(h, &mut area);
    let mut b = [0; 129];
    let n = GetWindowTextW(GetDlgItem(h, 70), b.as_mut_ptr(), 129);
    let q = String::from_utf16_lossy(&b[..n as usize]);
    let step = ((area.bottom - 134) / 22).clamp(22, 36);
    let mut row = 0;
    for i in ORDER {
        let c = GetDlgItem(h, 101 + i as i32);
        if matches_query(i, &q) {
            let gap = if q.trim().is_empty() {
                if row >= 17 {
                    12
                } else if row >= 9 {
                    6
                } else {
                    0
                }
            } else {
                0
            };
            MoveWindow(c, 18, 88 + step * row + gap, 195, step - 1, 1);
            ShowWindow(c, SW_SHOWNA);
            row += 1;
        } else {
            ShowWindow(c, SW_HIDE);
        }
    }
    ShowWindow(
        GetDlgItem(h, 73),
        if row == 0 { SW_SHOWNA } else { SW_HIDE },
    );
    for (id, x, width) in [(71, 18, 96), (72, 119, 94)] {
        MoveWindow(GetDlgItem(h, id), x, area.bottom - 34, width, 27, 1);
    }
}
#[link(name = "user32")]
extern "system" {
    fn GetKeyState(key: i32) -> i16;
    fn SetFocus(hwnd: HWND) -> HWND;
}
pub unsafe fn shortcut(h: HWND, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    if msg.wParam == 0x1b && msg.hwnd == GetDlgItem(h, 70) {
        set(h, 70, "");
        return true;
    }
    if GetKeyState(0x11) >= 0 {
        return false;
    }
    match msg.wParam {
        0x4b => {
            let field = GetDlgItem(h, 70);
            SetFocus(field);
            SendMessageW(field, EM_SETSEL, 0, -1);
        }
        0x31..=0x39 => {
            let i = ORDER[msg.wParam - 0x31];
            set(h, 70, "");
            start(h, i);
        }
        _ => return false,
    }
    true
}
#[test]
fn search() {
    assert!(matches_query(5, "INICIALIZACAO"));
    assert!(matches_query(8, "smart SSD"));
    assert!(!matches_query(3, "BIOS"));
    assert!(matches_query(3, "limpeza"))
}
