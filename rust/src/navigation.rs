use super::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
static LIGHT: AtomicBool = AtomicBool::new(false);
static COLOR: AtomicUsize = AtomicUsize::new(0);
/// Windows high contrast replaces the palette with the user's system colours.
static CONTRAST: AtomicBool = AtomicBool::new(false);
fn system(index: i32) -> Option<u32> {
    // SAFETY: the function accepts any index and has no side effect.
    CONTRAST
        .load(Relaxed)
        .then(|| unsafe { GetSysColor(index) })
}
pub fn light() -> bool {
    LIGHT.load(Relaxed)
}
pub fn contrast() -> bool {
    CONTRAST.load(Relaxed)
}
/// Title bar in the colour of the theme.
pub unsafe fn caption(h: HWND) {
    let dark = (!light()) as i32;
    DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
    // Windows 10 only redraws the bar when the window changes between active and inactive.
    let active = (GetForegroundWindow() == h) as usize;
    SendMessageW(h, WM_NCACTIVATE, 1 - active, 0);
    SendMessageW(h, WM_NCACTIVATE, active, 0);
}
pub fn bg() -> u32 {
    if let Some(c) = system(COLOR_WINDOW) {
        return c;
    }
    if LIGHT.load(Relaxed) {
        0xf6f4f1
    } else {
        0x201b16
    }
}
pub fn card() -> u32 {
    if let Some(c) = system(COLOR_WINDOW) {
        return c;
    }
    if LIGHT.load(Relaxed) {
        0xffffff
    } else {
        0x2c2621
    }
}
pub fn ink() -> u32 {
    if let Some(c) = system(COLOR_WINDOWTEXT) {
        return c;
    }
    if LIGHT.load(Relaxed) {
        0x30251a
    } else {
        0xf6f3ed
    }
}
pub fn accent() -> u32 {
    if let Some(c) = system(COLOR_HIGHLIGHT) {
        return c;
    }
    let i = COLOR.load(Relaxed) % 4;
    if LIGHT.load(Relaxed) {
        [0x536c00, 0xad540d, 0x983973, 0x1a4294][i]
    } else {
        [0xbbe47a, 0xffc891, 0xe9aefa, 0x84c3ff][i]
    }
}
pub fn alt() -> u32 {
    if let Some(c) = system(COLOR_HOTLIGHT) {
        return c;
    }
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
    let _ = prefs::edit(|p| {
        p.light = LIGHT.load(Relaxed);
        p.color = COLOR.load(Relaxed) % 4;
    });
    repaint(h);
}
/// Applies the saved choices and the current accessibility settings of Windows.
pub unsafe fn restore(h: HWND) {
    let p = prefs::get();
    LIGHT.store(p.light, Relaxed);
    COLOR.store(p.color, Relaxed);
    let mut info: HIGHCONTRASTW = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<HIGHCONTRASTW>() as u32;
    let ok = SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        info.cbSize,
        (&mut info as *mut HIGHCONTRASTW).cast(),
        0,
    );
    CONTRAST.store(ok != 0 && info.dwFlags & HCF_HIGHCONTRASTON != 0, Relaxed);
    repaint(h);
}
unsafe fn repaint(h: HWND) {
    cleanui::colors(h);
    caption(h);
    treemap::refresh();
    RedrawWindow(
        h,
        nil(),
        nil(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN | RDW_UPDATENOW,
    );
}
pub fn fold(s: &str) -> String {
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
        0 => "cpu ram painel dashboard widget overlay",
        1 => "espaco armazenamento storage extensao tipos alocado ntfs mft usn explorer",
        2 => "espaco monitor alerta historico",
        43 => "limpar cache temporarios lixeira liberar espaco faxina",
        3 => "limpeza cache temporarios desenvolvimento",
        4 => "pid exe assinatura arquivo em uso prioridade reiniciar aplicativo",
        5 => "startup atalhos login registro run",
        6 => "treemap",
        7 => "duplicatas",
        8 => "ssd hd nvme smart sata",
        9 => "hardware bios programas drivers energia plano",
        10 => "windows sfc dism historico dns trim desfragmentar componentes limpeza disco ponto restauracao",
        11 => "internet wifi tcp udp ping conexao teste trafego historico",
        12 => "velocidade desempenho gpu termico throttling",
        16 => "temperatura gpu widget overlay",
        17 => "agendador servicos",
        18 => "transferencia",
        20 => "restauracao exclusao",
        21 => "integridade transferencia storage manager verificar copia migracao cache previa",
        PREFS => "tema cor idioma ingles english language texto widget ocultar modulo personalizar acessibilidade",
        _ => "",
    };
    let key = format!("{} {} {keywords}", fold(MENU[i]), fold(&i18n::tr(MENU[i])));
    fold(q).split_whitespace().all(|token| key.contains(token))
}
pub unsafe fn arrange(h: HWND) {
    let mut area: RECT = std::mem::zeroed();
    GetClientRect(h, &mut area);
    let mut b = [0; 129];
    let n = GetWindowTextW(GetDlgItem(h, 70), b.as_mut_ptr(), 129);
    let q = String::from_utf16_lossy(&b[..n as usize]);
    let hidden = prefs::get().hidden;
    // A search always reaches every module, hidden or not.
    let shown = |i: usize| matches_query(i, &q) && (!q.trim().is_empty() || !hidden.contains(&i));
    let rows = ORDER.iter().filter(|i| shown(**i)).count().max(1) as i32;
    let step = ((area.bottom - 138) / rows).clamp(20, 36);
    let mut row = 0;
    for i in ORDER {
        let c = GetDlgItem(h, 101 + i as i32);
        if shown(i) {
            let gap = if q.trim().is_empty() {
                if row >= 18 {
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
    // The multiline report consumes Tab even though it is read-only.
    if msg.wParam == 0x09 && msg.hwnd == GetDlgItem(h, 12) && GetKeyState(0x11) >= 0 {
        let next = GetNextDlgTabItem(h, msg.hwnd, (GetKeyState(0x10) < 0) as i32);
        if !next.is_null() && next != msg.hwnd {
            SetFocus(next);
            return true;
        }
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
