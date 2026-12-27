//! Checkbox list for the cleaning panel. Holds no plan of its own: rows and
//! masks always refer to the current preview kept by cleaner::clean.
use super::*;
use cleaner::clean;

pub const LIST: i32 = 85;
pub const REOPEN: i32 = 88;
const EXTENDED: usize =
    (LVS_EX_CHECKBOXES | LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_INFOTIP) as usize;

pub fn panel(current: usize) -> bool {
    matches!(current, 44 | 49)
}

pub unsafe fn create(h: HWND, normal: HFONT, small: HFONT) {
    InitCommonControlsEx(&INITCOMMONCONTROLSEX {
        dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
        dwICC: ICC_LISTVIEW_CLASSES,
    });
    control(
        h,
        LIST,
        "SysListView32",
        "",
        WS_TABSTOP | LVS_REPORT | LVS_NOCOLUMNHEADER | LVS_SINGLESEL | LVS_SHOWSELALWAYS,
        [0, 0, 100, 100],
        normal,
    );
    for (i, label) in ["Grupo", "Tamanho", "Itens", "Observação"]
        .into_iter()
        .enumerate()
    {
        control(h, 180 + i as i32, "STATIC", label, 0, [0, 0, 1, 1], small);
    }
    let list = GetDlgItem(h, LIST);
    SendMessageW(
        list,
        LVM_SETEXTENDEDLISTVIEWSTYLE,
        EXTENDED,
        EXTENDED as isize,
    );
    for i in 0..4usize {
        let column = LVCOLUMNW {
            mask: LVCF_WIDTH,
            cx: 100,
            ..std::mem::zeroed()
        };
        SendMessageW(
            list,
            LVM_INSERTCOLUMNW,
            i,
            (&column as *const LVCOLUMNW) as isize,
        );
    }
    for (id, label) in [(86, "Analisar"), (87, "Limpar selecionados")] {
        control(
            h,
            id,
            "BUTTON",
            label,
            WS_TABSTOP | BS_OWNERDRAW as u32,
            [0, 0, 110, 30],
            normal,
        );
    }
    control(
        h,
        REOPEN,
        "BUTTON",
        "Fechar e reabrir apps",
        WS_TABSTOP | BS_AUTOCHECKBOX as u32,
        [0, 0, 180, 30],
        small,
    );
}

pub unsafe fn colors(h: HWND) {
    let list = GetDlgItem(h, LIST);
    SendMessageW(list, LVM_SETBKCOLOR, 0, navigation::card() as isize);
    SendMessageW(list, LVM_SETTEXTBKCOLOR, 0, navigation::card() as isize);
    SendMessageW(list, LVM_SETTEXTCOLOR, 0, navigation::ink() as isize);
}

/// Places the controls and returns the top of the text report.
pub unsafe fn layout(
    h: HWND,
    state: isize,
    left: i32,
    width: i32,
    top: i32,
    bottom: i32,
) -> Option<i32> {
    use surface::{place, px};
    let panel = panel(state.unsigned_abs());
    let list = GetDlgItem(h, LIST);
    if !panel || state != 44 {
        ShowWindow(GetDlgItem(h, 192), SW_HIDE);
    }
    let filled = state == 44 && SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) > 0;
    for id in [86, 87, REOPEN] {
        if !panel || state <= 0 {
            ShowWindow(GetDlgItem(h, id), SW_HIDE);
        }
    }
    if !filled {
        for id in [LIST, 180, 181, 182, 183] {
            ShowWindow(GetDlgItem(h, id), SW_HIDE);
        }
    }
    if !panel {
        return None;
    }
    if state <= 0 {
        return Some(top);
    }
    let top = if state == 44 {
        place(h, 192, left, top, width, 25);
        top + 32
    } else {
        top
    };
    place(h, 86, left, top, 108, 33);
    place(h, REOPEN, left + 121, top + 3, width - 312, 28);
    place(h, 87, left + width - 182, top, 182, 33);
    if !filled {
        refresh_action(h);
        return Some(top + 42);
    }
    let y = top + 81;
    let rows = SendMessageW(list, LVM_GETITEMCOUNT, 0, 0) as i32;
    let height = ((bottom - y - 24) * 53 / 100).min((rows * 28 + 24).max(110));
    place(h, LIST, left + 8, y, width - 16, height);
    let usable = width - 16 - 24;
    let mut x = 0;
    for (i, share) in [33, 16, 16, 35].into_iter().enumerate() {
        let n = usable * share / 100;
        SendMessageW(list, LVM_SETCOLUMNWIDTH, i, px(n) as isize);
        place(h, 180 + i as i32, left + 12 + x, y - 31, n, 21);
        x += n;
    }
    colors(h);
    refresh_action(h);
    Some(y + height + 19)
}
/// The list is being built, so its changes are not choices of the user.
static FILLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub unsafe fn fill(h: HWND) {
    FILLING.store(true, std::sync::atomic::Ordering::Relaxed);
    fill_rows(h);
    FILLING.store(false, std::sync::atomic::Ordering::Relaxed);
}
unsafe fn fill_rows(h: HWND) {
    let list = GetDlgItem(h, LIST);
    SendMessageW(list, LVM_DELETEALLITEMS, 0, 0);
    for (row, data) in clean::rows().into_iter().enumerate() {
        for (column, text) in data.columns.iter().enumerate() {
            let mut text = w(&i18n::tr(text));
            let item = LVITEMW {
                mask: LVIF_TEXT,
                iItem: row as i32,
                iSubItem: column as i32,
                pszText: text.as_mut_ptr(),
                ..std::mem::zeroed()
            };
            let message = if column == 0 {
                LVM_INSERTITEMW
            } else {
                LVM_SETITEMW
            };
            SendMessageW(list, message, 0, (&item as *const LVITEMW) as isize);
        }
        // State image 2 is checked, 1 is unchecked.
        let item = LVITEMW {
            stateMask: LVIS_STATEIMAGEMASK,
            state: if data.marked { 2 << 12 } else { 1 << 12 },
            ..std::mem::zeroed()
        };
        SendMessageW(
            list,
            LVM_SETITEMSTATE,
            row,
            (&item as *const LVITEMW) as isize,
        );
    }
}

pub unsafe fn mask(h: HWND) -> u64 {
    let list = GetDlgItem(h, LIST);
    let n = SendMessageW(list, LVM_GETITEMCOUNT, 0, 0).clamp(0, 64) as usize;
    (0..n)
        .filter(|&i| {
            SendMessageW(list, LVM_GETITEMSTATE, i, LVIS_STATEIMAGEMASK as isize) >> 12 == 2
        })
        .fold(0, |m, i| m | (1 << i))
}

/// Keep the running total visible while boxes are toggled.
pub unsafe fn notify(h: HWND, data: isize) {
    let header = &*(data as *const NMHDR);
    if header.idFrom == LIST as usize
        && header.code == LVN_ITEMCHANGED
        && GetWindowLongPtrW(h, GWLP_USERDATA) == 44
    {
        let change = &*(data as *const NMLISTVIEW);
        if (change.uNewState ^ change.uOldState) & LVIS_STATEIMAGEMASK != 0 {
            if !FILLING.load(std::sync::atomic::Ordering::Relaxed) && change.iItem >= 0 {
                let on = (change.uNewState & LVIS_STATEIMAGEMASK) >> 12 == 2;
                clean::mark(change.iItem as usize, on);
            }
            set(h, 19, &clean::selected(mask(h)));
            if !FILLING.load(std::sync::atomic::Ordering::Relaxed) {
                refresh_action(h);
            }
        }
    }
}

/// UI hint only. The worker independently revalidates the exact plan and row mask.
pub unsafe fn refresh_action(h: HWND) {
    let button = GetDlgItem(h, 87);
    let preview = GetWindowLongPtrW(h, GWLP_USERDATA) == 44;
    let valid = preview && clean::valid_preview();
    let selected = valid && mask(h) != 0;
    let unlocked = SendMessageW(GetDlgItem(h, 21), BM_GETCHECK, 0, 0) == 0;
    let ready = selected && unlocked;
    if preview {
        set(
            h,
            192,
            if !valid {
                "Confira o relatório abaixo antes de analisar novamente."
            } else if !selected {
                "1 de 3   •   Marque apenas os grupos que deseja limpar."
            } else if !unlocked {
                "2 de 3   •   Confira a seleção e desmarque Bloquear alterações."
            } else {
                "3 de 3   •   Clique em Limpar selecionados para revisar e confirmar."
            },
        );
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnableWindow(h: HWND, on: i32) -> i32;
    }
    EnableWindow(button, ready as i32);
    InvalidateRect(button, nil(), 0);
}
pub unsafe fn expire(h: HWND) {
    let field = GetDlgItem(h, LIST);
    if SendMessageW(field, LVM_GETITEMCOUNT, 0, 0) > 0 && !clean::valid_preview() {
        fill(h);
        crate::facts::update(h, 0, None);
        refresh_action(h);
        crate::workspace::layout(h);
        set(h, 19, "Prévia expirada. Analise novamente.");
    }
}
