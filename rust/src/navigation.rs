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
        0xfcf7f3
    } else {
        0x12100d
    }
}
pub fn card() -> u32 {
    if let Some(c) = system(COLOR_WINDOW) {
        return c;
    }
    if LIGHT.load(Relaxed) {
        0xffffff
    } else {
        0x1d1916
    }
}
pub fn ink() -> u32 {
    if let Some(c) = system(COLOR_WINDOWTEXT) {
        return c;
    }
    if LIGHT.load(Relaxed) {
        0x2f2011
    } else {
        0xf3f3ed
    }
}
pub fn accent() -> u32 {
    if let Some(c) = system(COLOR_HIGHLIGHT) {
        return c;
    }
    let i = COLOR.load(Relaxed) % 4;
    if LIGHT.load(Relaxed) {
        [0x536c00, 0xdf5819, 0x983973, 0x906218][i]
    } else {
        [0xbbe47a, 0xffc891, 0xe9aefa, 0xddd080][i]
    }
}
pub fn alt() -> u32 {
    if let Some(c) = system(COLOR_HOTLIGHT) {
        return c;
    }
    if LIGHT.load(Relaxed) {
        0x7f7700
    } else {
        0xffb693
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
    surface::settings();
    repaint(h);
}
unsafe fn repaint(h: HWND) {
    let theme = w(if light() || contrast() {
        ""
    } else {
        "DarkMode_Explorer"
    });
    for id in [12, 85] {
        SetWindowTheme(GetDlgItem(h, id), theme.as_ptr(), nil());
    }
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
static EXPANDED: AtomicBool = AtomicBool::new(false);

pub fn menu_label() -> &'static str {
    if EXPANDED.load(Relaxed) {
        "Menu simples"
    } else {
        "Todas as ferramentas"
    }
}
pub unsafe fn toggle_menu(h: HWND) {
    EXPANDED.fetch_xor(true, Relaxed);
    set(h, 70, "");
    arrange(h);
    InvalidateRect(GetDlgItem(h, 191), nil(), 0);
}
fn basic(i: usize) -> bool {
    matches!(i, 0 | 8 | 11 | 43 | 1 | 19 | 7 | PREFS)
}

fn matches_query(i: usize, q: &str) -> bool {
    let keywords = match i {
        0 => "cpu ram painel dashboard widget overlay computador lento travando desempenho uso memória",
        1 => "espaco armazenamento o que ocupa espaco pastas grandes arquivos pesados storage extensao tipos alocado ntfs mft usn explorer",
        2 => "espaco monitor alerta historico",
        43 => "limpar cache temporarios lixeira liberar espaco faxina disco cheio limpar computador pc lixo arquivos inuteis falta de espaco free space clean up",
        3 => "limpeza cache temporarios desenvolvimento",
        4 => "pid exe assinatura arquivo em uso prioridade reiniciar aplicativo",
        5 => "startup atalhos login registro run",
        6 => "treemap",
        7 => "arquivos duplicatas repetidos iguais repetidas copias",
        19=>"encontrar arquivo procurar localizar nome",
        8 => "ssd hd nvme smart sata",
        9 => "hardware bios programas drivers energia plano",
        10 => "windows sfc dism historico dns trim desfragmentar componentes limpeza disco ponto restauracao",
        11 => "internet lenta sem conexao wifi tcp udp ping conexao teste trafego historico",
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
    let expanded = EXPANDED.load(Relaxed);
    let current = surface::parent(
        GetWindowLongPtrW(h, GWLP_USERDATA)
            .unsigned_abs()
            .saturating_sub(1),
    );
    let shown = |i: usize| {
        if !q.trim().is_empty() {
            matches_query(i, &q)
        } else {
            !hidden.contains(&i) && (expanded || basic(i) || i == current)
        }
    };
    use surface::{place, units};
    let width = workspace::rail(units(area.right));
    let bottom = units(area.bottom);
    let mut groups = [false; 3];
    let mut rows = 0;
    for (pos, id) in ORDER.iter().enumerate() {
        if shown(*id) {
            groups[(pos / 9).min(2)] = true;
            rows += 1;
        }
    }
    let count = groups.iter().filter(|g| **g).count() as i32;
    let room = bottom - 91 - 84;
    let heading = if room > rows * 23 + count * 24 {
        24
    } else {
        18
    };
    // Short windows keep the complete menu legible by using compact headings.
    let heading = if expanded && room < rows * 18 + count * heading {
        14
    } else {
        heading
    };
    let space = (room - count * heading).min(rows * if expanded { 36 } else { 44 });
    let mut row = 0;
    let mut y = 91;
    for (i, on) in groups.iter().enumerate() {
        if !on {
            ShowWindow(GetDlgItem(h, 97 + i as i32), SW_HIDE);
        }
    }
    for (pos, i) in ORDER.into_iter().enumerate() {
        let id = 101 + i as i32;
        let group = (pos / 9).min(2);
        if !shown(i) {
            ShowWindow(GetDlgItem(h, id), SW_HIDE);
            continue;
        }
        if groups[group] {
            place(h, 97 + group as i32, 18, y + 1, width - 26, heading - 1);
            y += heading;
            groups[group] = false;
        }
        let height = (row + 1) * space / rows - row * space / rows;
        place(h, id, 9, y, width - 18, height);
        y += height;
        row += 1;
    }
    if row == 0 {
        place(h, 73, 18, 108, width - 24, 26);
        y = 140;
    } else {
        ShowWindow(GetDlgItem(h, 73), SW_HIDE);
    }
    place(h, 9, 45, 9, 95, 33);
    place(h, 13, 145, 16, width - 146, 22);
    place(h, 70, 18, 57, width - 36, 19);
    set(h, 191, menu_label());
    place(h, 191, 10, (y + 8).min(bottom - 78), width - 20, 33);
    place(h, 71, 10, bottom - 38, width / 2 - 13, 30);
    place(h, 72, width / 2 + 3, bottom - 38, width / 2 - 13, 30);
    InvalidateRect(h, nil(), 1);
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
    if msg.wParam == 0x0d && msg.hwnd == GetDlgItem(h, 70) {
        let mut matches = ORDER
            .into_iter()
            .filter(|&i| IsWindowVisible(GetDlgItem(h, 101 + i as i32)) != 0);
        if let Some(i) = matches.next() {
            if matches.next().is_none()
                && matches!(i, 0 | 4 | 5 | 8 | 9 | 11 | 13 | 16 | 17 | 20 | 43 | PREFS)
            {
                set(h, 70, "");
                workspace::select(h, i);
            } else {
                SetFocus(GetDlgItem(h, 101 + i as i32));
            }
        }
        return true;
    }
    if msg.wParam == 0x1b && msg.hwnd == GetDlgItem(h, 70) {
        set(h, 70, "");
        return true;
    }
    if GetKeyState(0x11) >= 0 {
        return false;
    }
    match msg.wParam {
        0x54 => {
            SendMessageW(h, WM_COMMAND, 71, 0);
        }
        0x4b => {
            let field = GetDlgItem(h, 70);
            SetFocus(field);
            SendMessageW(field, EM_SETSEL, 0, -1);
        }
        0x31..=0x39 => {
            let i = ORDER[msg.wParam - 0x31];
            set(h, 70, "");
            workspace::select(h, i);
        }
        _ => return false,
    }
    true
}
#[test]
fn search() {
    assert!(matches_query(43, "disco cheio"));
    assert!(matches_query(11, "internet lenta"));
    assert!(matches_query(7, "arquivos repetidos"));
    assert!(matches_query(5, "INICIALIZACAO"));
    assert!(matches_query(8, "smart SSD"));
    assert!(!matches_query(3, "BIOS"));
    assert!(matches_query(3, "limpeza"))
}
