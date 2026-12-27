//! Three short measurements travel with the report. Never infer them from translated text.
use super::*;
use std::cell::RefCell;
use surface::{box_at, edge, fill, muted, px, rect, text, units};
pub const ID: i32 = 184;
pub fn size(bytes: u64) -> String {
    let mut n = bytes as f64;
    for unit in ["B", "KiB", "MiB", "GiB", "TiB"] {
        if n < 1024. || unit == "TiB" {
            return if unit == "B" {
                format!("{bytes} B")
            } else {
                format!("{n:.1} {unit}")
            };
        }
        n /= 1024.;
    }
    unreachable!()
}
pub fn guide(id: usize) -> Option<Facts> {
    let steps = match id {
        13 => ["Arquivo de cache", "Verificar arquivo", "Revisar resultado"],
        14 => ["Verificar arquivo", "Desbloquear", "Confirmar isolamento"],
        15 => ["Caminho original", "Desbloquear", "Confirmar retorno"],
        18 => ["Escolher origem", "Desbloquear", "Salvar nova cópia"],
        _ => return None,
    };
    Some([
        ("01", steps[0].into()),
        ("02", steps[1].into()),
        ("03", steps[2].into()),
    ])
}
pub type Facts = [(&'static str, String); 3];
thread_local! {
    // Each run has its own worker thread. Only the UI thread holds a displayed result.
    static PENDING:RefCell<Option<Facts>>=const{RefCell::new(None)};
    static VISIBLE:RefCell<Option<(isize,Facts)>>=const{RefCell::new(None)};
}
pub fn stage(values: Facts) {
    PENDING.replace(Some(values));
}
pub fn take() -> Option<Facts> {
    PENDING.take()
}
pub unsafe fn update(h: HWND, state: isize, values: Option<Facts>) {
    let title = values
        .as_ref()
        .map(|v| {
            v.iter()
                .map(|(name, value)| format!("{}   {}", i18n::tr(name), i18n::tr(value)))
                .collect::<Vec<_>>()
                .join("   •   ")
        })
        .unwrap_or_default();
    VISIBLE.replace(values.map(|v| (state, v)));
    let field = GetDlgItem(h, ID);
    SetWindowTextW(field, w(&title).as_ptr());
    InvalidateRect(field, nil(), 1);
}
pub unsafe fn layout(h: HWND, state: isize, x: i32, y: i32, width: i32) -> i32 {
    let on = VISIBLE.with_borrow(|v| {
        v.as_ref()
            .is_some_and(|(s, _)| *s == state || (*s == -state && matches!(*s, 5 | 12 | 17)))
    });
    if on {
        surface::place(h, ID, x, y, width, 65);
        InvalidateRect(GetDlgItem(h, ID), nil(), 1);
        y + 75
    } else {
        ShowWindow(GetDlgItem(h, ID), SW_HIDE);
        y
    }
}
pub unsafe fn paint(d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    fill(dc, d.rcItem, navigation::bg());
    let width = units(d.rcItem.right);
    VISIBLE.with_borrow(|v| {
        if let Some((_, items)) = v {
            for (i, (label, value)) in items.iter().enumerate() {
                let l = px(i as i32 * (width + 10) / 3);
                let r = px((i as i32 + 1) * (width + 10) / 3 - 10);
                box_at(
                    dc,
                    rect(l, 0, r, d.rcItem.bottom),
                    navigation::card(),
                    edge(),
                    9,
                );
                text(
                    dc,
                    rect(l + px(13), px(6), r - px(8), px(26)),
                    &i18n::tr(label),
                    13,
                    false,
                    muted(),
                    DT_LEFT,
                );
                text(
                    dc,
                    rect(l + px(13), px(26), r - px(8), px(58)),
                    &i18n::tr(value),
                    if label.starts_with('0') || i18n::tr(value).chars().count() > 14 {
                        14
                    } else {
                        19
                    },
                    true,
                    if i == 0 && !navigation::contrast() {
                        navigation::accent()
                    } else {
                        navigation::ink()
                    },
                    DT_LEFT,
                );
            }
        }
    });
}
#[test]
fn results_belong_to_one_worker() {
    stage([
        ("RAM", "—".into()),
        ("CPU", "0%".into()),
        ("PID", "7".into()),
    ]);
    assert!(std::thread::spawn(take).join().unwrap().is_none());
    assert_eq!(take().unwrap()[1].1, "0%");
    assert!(take().is_none());
}
