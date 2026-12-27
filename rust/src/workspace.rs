//! Shared responsive shell. Child IDs and the worker state remain Win32-compatible.
use super::*;
use surface::{place, units};

pub fn rail(width: i32) -> i32 {
    (width / 5).clamp(206, 244)
}

struct Page {
    h: HWND,
    x: i32,
    y: i32,
    width: i32,
    shown: [bool; 97],
}
impl Page {
    unsafe fn at(&mut self, id: i32, offset: i32, top: i32, width: i32, height: i32) {
        self.shown[id as usize] = true;
        place(self.h, id, self.x + offset, top, width, height);
    }
    unsafe fn field(&mut self, id: i32, width: i32) {
        self.at(id, 7, self.y + 7, width - 14, 20);
    }
    unsafe fn row(&mut self, ids: &[i32]) {
        let n = ids.len() as i32;
        let cols = if n > 3 && self.width / n < 158 {
            (n + 1) / 2
        } else {
            n
        };
        for row in ids.chunks(cols as usize) {
            let step = (self.width + 8) / row.len() as i32;
            for (i, id) in row.iter().enumerate() {
                self.at(*id, i as i32 * step, self.y, step - 8, 33);
            }
            self.y += 41;
        }
    }
    unsafe fn end(&self) {
        for id in 10..=96 {
            if !self.shown[id] && !matches!(id,13|70..=73|85..=88|90..=96) {
                let child = GetDlgItem(self.h, id as i32);
                if !child.is_null() {
                    ShowWindow(child, SW_HIDE);
                }
            }
        }
    }
}
pub unsafe fn layout(h: HWND) {
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(h, &mut client);
    if client.right < 1 || client.bottom < 1 {
        return;
    }
    let changed = surface::scale(h, client.right, client.bottom);
    navigation::arrange(h);
    let (width, bottom) = (units(client.right), units(client.bottom));
    let pad = (width / 50).clamp(15, 30);
    let x = rail(width) + pad;
    let w = width - x - pad;
    let state = GetWindowLongPtrW(h, GWLP_USERDATA);
    let current = strip::view(state);
    let active = current.saturating_sub(1);
    let home = surface::parent(active);
    let mut p = Page {
        h,
        x,
        y: 68,
        width: w,
        shown: [false; 97],
    };
    let compact = READING.get();
    let dashboard = active == 0 && !compact;
    let live = matches!(active, 0 | 4 | 11 | 16);
    let busy = state < 0 && cancellable(state.unsigned_abs() - 1);
    let cleaning = cleanui::panel(current);
    let lock = matches!(home, 3 | 4 | 5 | 9 | 10 | 14 | 15 | 18 | 20 | 43);
    let path = matches!(home,1|2|3|6|7|12..=15|18..=21);
    let right = if busy {
        112
    } else if live || active == 2 {
        108
    } else {
        0
    };
    let tools = w - frame::buttons(h, width, pad);
    p.at(16, 0, 15, tools - 164 - right, 41);
    if !dashboard {
        p.at(17, tools - 151, 16, 70, 33);
        p.at(18, tools - 74, 16, 74, 33);
    }
    if busy {
        p.at(22, tools - 263, 16, 104, 33);
    } else if live {
        p.at(15, tools - 254, 20, 96, 26);
    } else if active == 2 {
        p.at(23, tools - 258, 20, 104, 26);
    }
    if lock {
        p.at(21, w - 171, bottom - 42, 171, 27);
    }
    if live && !dashboard {
        let input = w - 274;
        p.at(38, 0, p.y, input, 21);
        p.at(42, input + 10, p.y, 122, 21);
        p.y += 24;
        p.field(39, input);
        p.at(40, input + 10, p.y + 3, 118, 205);
        p.at(41, w - 137, p.y, 137, 33);
        p.y += 47;
    }
    if dashboard {
        let size = (bottom * 39 / 100).clamp(212, 320);
        p.at(20, 0, p.y, w, size);
        InvalidateRect(GetDlgItem(h, 20), nil(), 1);
        p.y += size + 12;
    }
    if !matches!(home, 13 | 14 | 18) {
        ShowWindow(GetDlgItem(h, 187), SW_HIDE);
    }
    if path {
        set(
            h,
            10,
            match home {
                13..=15 | 18 | 20 => "Arquivo local",
                21 => "Origem",
                _ => "Pasta local",
            },
        );
        p.at(10, 0, p.y, w, 21);
        p.y += 23;
        let action = action_label(home);
        let reserve = if !action.is_empty() && state > 0 {
            set(h, 89, action);
            p.at(89, w - 159, p.y, 159, 33);
            168
        } else {
            0
        };
        let browse = !matches!(home, 13..=15 | 18 | 20);
        let file = matches!(home, 13 | 14 | 18);
        if file {
            set(h, 187, "Arquivo…");
            place(h, 187, x + w - reserve - 102, p.y, 102, 33);
        }
        if browse {
            p.at(14, w - reserve - 102, p.y, 102, 33);
        }
        p.field(11, w - reserve - if browse || file { 112 } else { 0 });
        p.y += 44;
    }
    match home {
        2 => {
            p.at(43, 0, p.y, 132, 210);
            p.at(44, 144, p.y + 2, w - 144, 39);
            p.y += 46;
        }
        3 => {
            p.row(&[26, 27, 28]);
            if state == 23 {
                let n = vault::count(false).min(12) as i32;
                let step = w / 12;
                for i in 0..n {
                    p.at(50 + i, i * step, p.y, step, 26);
                }
                if n > 0 {
                    p.y += 35;
                }
            }
            p.at(75, 0, p.y, 176, 33);
            p.y += 41;
        }
        4 => {
            p.at(65, 0, p.y, w, 22);
            p.y += 23;
            p.field(62, w - 310);
            p.at(63, w - 300, p.y, 147, 33);
            p.at(64, w - 146, p.y, 146, 33);
            p.y += 43;
            p.at(77, 0, p.y, 185, 33);
            p.at(78, 193, p.y, 178, 33);
            p.y += 41;
        }
        5 => {
            p.at(69, 0, p.y, w, 22);
            p.y += 23;
            p.field(66, w - 319);
            p.at(67, w - 309, p.y, 151, 33);
            p.at(68, w - 150, p.y, 150, 33);
            p.y += 43;
        }
        9 => {
            p.at(74, 0, p.y, 207, 33);
            p.y += 41;
        }
        10 => {
            p.row(&[33, 34, 35, 36, 37]);
            p.row(&[81, 82, 83, 84]);
        }
        12 => {
            p.field(29, w - 133);
            p.at(76, w - 123, p.y, 123, 33);
            p.y += 43;
        }
        19 => {
            p.field(24, w - 112);
            p.at(25, w - 102, p.y, 102, 33);
            p.y += 43;
        }
        20 => p.row(&[31, 32, 33]),
        21 => {
            if w < 730 {
                p.field(29, w);
                p.y += 43;
                p.row(&[80, 79, 30]);
            } else {
                p.field(29, w - 405);
                for (i, id) in [80, 79, 30].into_iter().enumerate() {
                    p.at(id, w - 395 + i as i32 * 134, p.y, 127, 33);
                }
                p.y += 43;
            }
        }
        _ => {}
    }
    let report_bottom = bottom - 58;
    if let Some(top) = cleanui::layout(h, state, x, w, p.y, report_bottom) {
        p.y = top;
    }
    p.y = strip::layout(h, if dashboard { 0 } else { current }, x, w, p.y);
    for id in 188..=190 {
        if !dashboard || prefs::get().hidden.contains(&task(id).2) {
            ShowWindow(GetDlgItem(h, id as i32), SW_HIDE);
        }
    }
    if dashboard {
        ShowWindow(GetDlgItem(h, facts::ID), SW_HIDE);
        set(h, 186, toggle_label(h));
        place(h, 186, x + tools - 151, 16, 151, 33);
        let hidden = prefs::get().hidden;
        let choices: Vec<_> = (188..=190)
            .filter(|&id| !hidden.contains(&task(id).2))
            .collect();
        let count = choices.len() as i32;
        p.y += 6;
        set(
            h,
            185,
            if count > 0 {
                "O que você quer fazer?"
            } else {
                "Você pode mostrar mais opções em Preferências."
            },
        );
        place(h, 185, x, p.y, w, 30);
        p.y += 37;
        if count > 0 {
            let tiled = count == 3 && w >= 675 && report_bottom - p.y >= 160;
            let gap = if tiled { 14 } else { 9 };
            let step = ((report_bottom - p.y + gap) / count).min(100);
            for (i, id) in choices.into_iter().enumerate() {
                let (title, desc, _) = task(id);
                set(
                    h,
                    id as i32,
                    &format!("{} • {}", i18n::tr(title), i18n::tr(desc)),
                );
                if tiled {
                    let stride = (w + gap) / count;
                    place(
                        h,
                        id as i32,
                        x + i as i32 * stride,
                        p.y,
                        stride - gap,
                        (report_bottom - p.y - 4).min(234),
                    );
                } else {
                    place(h, id as i32, x, p.y + i as i32 * step, w, step - gap);
                }
            }
        }
        p.at(19, 0, bottom - 43, w, 42);
        p.end();
        InvalidateRect(h, nil(), 1);
        return;
    }
    if compact {
        ShowWindow(GetDlgItem(h, facts::ID), SW_HIDE);
    } else {
        p.y = facts::layout(h, state, x, p.y, w);
    }
    let toggle = compact || IsWindowVisible(GetDlgItem(h, facts::ID)) != 0;
    if report_bottom - p.y > 114 {
        let title = match home {
            0 => "Detalhes do computador",
            43 => "Detalhes da análise",
            13..=15 | 18 => "Orientações e resultado",
            20 => "Itens em quarentena",
            PREFS => "Configuração atual",
            _ => "Relatório detalhado",
        };
        set(
            h,
            185,
            if state < 0 && !live {
                "Em andamento"
            } else {
                title
            },
        );
        place(h, 185, x + 2, p.y, w - 156, 30);
        if toggle {
            set(h, 186, toggle_label(h));
            place(h, 186, x + w - 146, p.y, 146, 29);
        } else {
            ShowWindow(GetDlgItem(h, 186), SW_HIDE);
        }
        p.y += 36;
    } else {
        for id in [185, 186] {
            ShowWindow(GetDlgItem(h, id), SW_HIDE);
        }
    }
    p.y += 12;
    p.at(12, 8, p.y, w - 16, (report_bottom - p.y).max(60));
    p.at(19, 0, bottom - 43, w - if lock { 181 } else { 0 }, 42);
    p.end();
    if cleaning {
        InvalidateRect(GetDlgItem(h, 85), nil(), 1);
    }
    if changed {
        RedrawWindow(
            h,
            nil(),
            nil(),
            RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN,
        );
    } else {
        InvalidateRect(h, nil(), 1);
    }
}

pub fn action_label(home: usize) -> &'static str {
    match home {
        1 => "Explorar pasta",
        2 => "Registrar snapshot",
        6 => "Mapa de espaço",
        7 => "Duplicados",
        13..=15 | 18 => MENU[home],
        _ => "",
    }
}
/// These actions require a path and an explicit unlock. The sidebar only opens
/// their form, never a file picker, a confirmation or a worker.
pub unsafe fn select(h: HWND, id: usize) {
    let state = GetWindowLongPtrW(h, GWLP_USERDATA);
    if state >= 0 && surface::parent((state as usize).saturating_sub(1)) != id {
        SendMessageW(GetDlgItem(h, 21), BM_SETCHECK, 1, 0);
        cleanui::refresh_action(h);
    }
    if !matches!(id, 14 | 15 | 18) || state < 0 {
        return start(h, id);
    }
    form(h, id);
}
pub unsafe fn form(h: HWND, id: usize) {
    reset(h, id);
    if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
        tray::stop(h);
    }
    SendMessageW(GetDlgItem(h, 21), BM_SETCHECK, 1, 0);
    SetWindowLongPtrW(h, GWLP_USERDATA, id as isize + 1);
    facts::update(h, id as isize + 1, facts::guide(id));
    set(h, 16, MENU[id]);
    set(h,12,match id{
        14=>"Informe o caminho original do arquivo. Verifique antes de isolar.",
        15=>"Cole o caminho original do arquivo isolado. A restauração exige que o nome esteja livre.",
        _=>"Cole o caminho completo de um arquivo de origem."
    });
    if protected(id) {
        set(
            h,
            19,
            "Proteção ativa. Desmarque Bloquear alterações para esta operação.",
        );
    }
    layout(h);
    RedrawWindow(
        h,
        nil(),
        nil(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
}

thread_local! { static READING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)}; }
pub fn toggle_label(h: HWND) -> &'static str {
    if unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) }.unsigned_abs() == 1 {
        return if READING.get() {
            "Voltar ao início"
        } else {
            "Ver detalhes"
        };
    }
    if READING.get() {
        "Mostrar resumo"
    } else {
        "Ampliar relatório"
    }
}
pub unsafe fn toggle(h: HWND) {
    if READING.get() && GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs() == 1 {
        set(h, 39, "");
    }
    READING.set(!READING.get());
    layout(h);
}
pub unsafe fn reset(h: HWND, id: usize) {
    READING.set(false);
    surface::transition(h, surface::parent(id));
}
pub unsafe fn choose_file(h: HWND) {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    if !matches!(GetWindowLongPtrW(h, GWLP_USERDATA), 14 | 15 | 19) {
        return;
    }
    let mut name = vec![0u16; 32768];
    let title = w(&i18n::tr("Escolha um arquivo local"));
    let mut dialog = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrTitle: title.as_ptr(),
        lpstrFile: name.as_mut_ptr(),
        nMaxFile: name.len() as u32,
        Flags: OFN_NOCHANGEDIR
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_EXPLORER
            | OFN_DONTADDTORECENT,
        ..std::mem::zeroed()
    };
    if GetOpenFileNameW(&mut dialog) != 0 {
        SetWindowTextW(GetDlgItem(h, 11), name.as_ptr());
    }
}

pub fn task(id: usize) -> (&'static str, &'static str, usize) {
    match id {
        188 => (
            "Liberar espaço",
            "Veja o que pode ser removido e escolha o que limpar.",
            43,
        ),
        189 => (
            "Explorar uma pasta",
            "Escolha uma pasta para descobrir o que ocupa mais espaço.",
            1,
        ),
        190 => (
            "Ver minha conexão",
            "Confira o uso da rede e os dados da conexão.",
            11,
        ),
        _ => unreachable!(),
    }
}
#[test]
fn shortcuts_are_read_only() {
    for button in 188..=190 {
        let (_, _, id) = task(button);
        assert!(ORDER.contains(&id) && !protected(id) && !maintenance::handles(id));
    }
}
pub unsafe fn choose_folder(h: HWND) -> bool {
    use windows_sys::Win32::{System::Com::*, UI::Shell::*};
    let mut buf = [0u16; 260];
    let caption = w(&i18n::tr("Escolha uma pasta local"));
    let info = BROWSEINFOW {
        hwndOwner: h,
        pszDisplayName: buf.as_mut_ptr(),
        lpszTitle: caption.as_ptr(),
        ulFlags: 0x41,
        ..std::mem::zeroed()
    };
    let item = SHBrowseForFolderW(&info);
    let mut chosen = false;
    if !item.is_null() {
        if SHGetPathFromIDListW(item, buf.as_mut_ptr()) != 0 {
            chosen = SetWindowTextW(GetDlgItem(h, 11), buf.as_ptr()) != 0;
        }
        CoTaskMemFree(item.cast());
    }
    chosen
}
