//! Shared painting primitives. Geometry is in logical pixels except WM_DRAWITEM.
use super::*;
use navigation::{accent, bg, card, ink};
use std::{
    cell::Cell,
    sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed},
    time::Instant,
};

static DPI: AtomicI32 = AtomicI32::new(96);
static MOTION: AtomicBool = AtomicBool::new(false);
pub const ANIMATION: usize = 17;
pub fn px(n: i32) -> i32 {
    (n * DPI.load(Relaxed) + 48) / 96
}
pub fn units(n: i32) -> i32 {
    n * 96 / DPI.load(Relaxed)
}
pub unsafe fn init_dpi() {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    let lib = GetModuleHandleW(w("user32.dll").as_ptr());
    if let Some(f) = GetProcAddress(lib, c"SetProcessDpiAwarenessContext".as_ptr().cast()) {
        let set: unsafe extern "system" fn(isize) -> i32 = std::mem::transmute(f);
        if set(-4) != 0 {
            return;
        }
    }
    SetProcessDPIAware();
}
pub unsafe fn dpi(h: HWND) -> i32 {
    use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
    let lib = GetModuleHandleW(w("user32.dll").as_ptr());
    if let Some(f) = GetProcAddress(lib, c"GetDpiForWindow".as_ptr().cast()) {
        let get: unsafe extern "system" fn(HWND) -> u32 = std::mem::transmute(f);
        let n = get(h);
        if n >= 96 {
            return n as i32;
        }
    }
    let dc = GetDC(nil());
    let d = GetDeviceCaps(dc, LOGPIXELSX as i32);
    ReleaseDC(nil(), dc);
    d.max(96)
}
pub unsafe fn settings() {
    let mut animate = 0i32;
    let ok = SystemParametersInfoW(
        SPI_GETCLIENTAREAANIMATION,
        0,
        (&mut animate as *mut i32).cast(),
        0,
    );
    MOTION.store(ok != 0 && animate != 0 && !navigation::contrast(), Relaxed);
}
pub fn fit(dpi: i32, width: i32, height: i32) -> i32 {
    dpi.min(width * 96 / 784)
        .min(height * 96 / 604)
        .clamp(96, 480)
}
pub unsafe fn scale(h: HWND, width: i32, height: i32) -> bool {
    let d = fit(dpi(h), width, height);
    if DPI.swap(d, Relaxed) == d {
        return false;
    }
    // Each original font may be shared by several HWNDs. Replace all references first.
    let mut fonts = std::collections::BTreeMap::new();
    for id in 9..=192 {
        let child = GetDlgItem(h, id);
        if child.is_null() {
            continue;
        }
        let f = SendMessageW(child, WM_GETFONT, 0, 0);
        if f == 0 {
            continue;
        }
        let replacement = fonts.entry(f).or_insert_with(|| {
            let (n, bold) = match id {
                9 => (20, true),
                16 => (27, true),
                12 => (if prefs::get().large { 22 } else { 16 }, false),
                19 => (14, false),
                97..=99 => (11, true),
                11 | 24 | 29 | 39 | 62 | 66 | 70 | 85 | 90 => (15, false),
                _ => (14, true),
            };
            font(px(n), bold)
        });
        SendMessageW(child, WM_SETFONT, *replacement as usize, 0);
    }
    for old in fonts.keys() {
        DeleteObject(*old as HGDIOBJ);
    }
    true
}
pub unsafe fn place(h: HWND, id: i32, x: i32, y: i32, width: i32, height: i32) {
    let c = GetDlgItem(h, id);
    MoveWindow(
        c,
        px(x),
        px(y),
        px(x + width) - px(x),
        px(y + height) - px(y),
        1,
    );
    ShowWindow(c, SW_SHOWNA);
}
pub fn tone(dark: u32, light: u32) -> u32 {
    if navigation::light() {
        light
    } else {
        dark
    }
}
pub fn side() -> u32 {
    if navigation::contrast() {
        bg()
    } else {
        tone(0x181411, 0xf8efe9)
    }
}
pub fn muted() -> u32 {
    if navigation::contrast() {
        ink()
    } else {
        tone(0xbcaea0, 0x785738)
    }
}
pub fn edge() -> u32 {
    if navigation::contrast() {
        ink()
    } else {
        tone(0x403731, 0xe4d4c7)
    }
}
pub fn mix(a: u32, b: u32, p: u32) -> u32 {
    let channel = |s: u32| ((((a >> s) & 255) * (100 - p) + ((b >> s) & 255) * p) / 100) << s;
    channel(0) | channel(8) | channel(16)
}
pub fn rect(x: i32, y: i32, r: i32, b: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: r,
        bottom: b,
    }
}
pub unsafe fn fill(dc: HDC, r: RECT, c: u32) {
    SetDCBrushColor(dc, c);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
}
pub unsafe fn box_at(dc: HDC, r: RECT, c: u32, border: u32, radius: i32) {
    let brush = SelectObject(dc, GetStockObject(DC_BRUSH));
    let pen = SelectObject(dc, GetStockObject(DC_PEN));
    SetDCBrushColor(dc, c);
    SetDCPenColor(dc, border);
    RoundRect(
        dc,
        r.left,
        r.top,
        r.right,
        r.bottom,
        px(radius * 2),
        px(radius * 2),
    );
    SelectObject(dc, brush);
    SelectObject(dc, pen);
}
pub unsafe fn text(dc: HDC, mut r: RECT, s: &str, n: i32, bold: bool, col: u32, align: u32) {
    let f = font(px(n), bold);
    let prev = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, col);
    DrawTextW(
        dc,
        w(s).as_ptr(),
        -1,
        &mut r,
        DT_NOPREFIX | DT_END_ELLIPSIS | DT_VCENTER | DT_SINGLELINE | align,
    );
    SelectObject(dc, prev);
    DeleteObject(f);
}
pub unsafe fn wrap(dc: HDC, mut r: RECT, s: &str, n: i32, col: u32) {
    let f = font(px(n), false);
    let old = SelectObject(dc, f);
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, col);
    DrawTextW(
        dc,
        w(s).as_ptr(),
        -1,
        &mut r,
        DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(dc, old);
    DeleteObject(f);
}
pub unsafe fn glyph(dc: HDC, mut r: RECT, code: u16, n: i32, col: u32) {
    let f = CreateFontW(
        -px(n),
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w("Segoe MDL2 Assets").as_ptr(),
    );
    let prev = SelectObject(dc, f);
    SetTextColor(dc, col);
    SetBkMode(dc, TRANSPARENT as i32);
    DrawTextW(dc, &code, 1, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    SelectObject(dc, prev);
    DeleteObject(f);
}
fn symbol(i: usize) -> u16 {
    match i {
        0 => 0xe7f4,
        16 => 0xe9d9,
        9 => 0xe950,
        8 => 0xeda2,
        11 => 0xe774,
        4 => 0xe9d2,
        5 => 0xe7e8,
        17 => 0xe90f,
        10 => 0xe90f,
        43 => 0xea99,
        1 => 0xe8b7,
        19 => 0xe721,
        21 => 0xe8ab,
        6 => 0xe80a,
        7 => 0xe8c8,
        2 => 0xe722,
        3 => 0xe945,
        18 => 0xe8c8,
        20 => 0xe72e,
        13 => 0xe8a5,
        14 => 0xe7b8,
        15 => 0xe777,
        12 => 0xec4a,
        _ => 0xe713,
    }
}
pub fn parent(id: usize) -> usize {
    match id {
        22..=24 | 37 => 3,
        25 | 26 => 20,
        27..=31 | 44..=47 | 57..=59 => 10,
        32 | 33 | 39 | 40 | 52..=56 => 4,
        34 | 35 => 5,
        36 | 60 | 61 => 9,
        38 | 65 | 66 => 12,
        41 | 42 => 21,
        48 => 43,
        49..=51 => 1,
        62..=64 => 11,
        67 => 0,
        68 => 8,
        70..=73 => PREFS,
        _ => id,
    }
}
thread_local! { static HOT:Cell<Option<(i32,Instant)>>=const{Cell::new(None)}; }
pub unsafe fn hover(h: HWND, msg: &MSG) {
    if !matches!(
        msg.message,
        WM_MOUSEMOVE | WM_NCMOUSEMOVE | WM_MOUSELEAVE | WM_ACTIVATEAPP
    ) {
        return;
    }
    let id = if msg.message == WM_MOUSEMOVE && GetParent(msg.hwnd) == h {
        GetDlgCtrlID(msg.hwnd)
    } else {
        0
    };
    let id = if matches!(id,14|17|18|22|25..=28|30..=37|41|63|64|67|68|71|72|74..=84|86|87|89|91..=96|101..=174|186..=191|193..=195)
    {
        id
    } else {
        0
    };
    let old = HOT.get().map_or(0, |v| v.0);
    if id == old {
        return;
    }
    HOT.set((id != 0).then(|| (id, Instant::now())));
    if old != 0 {
        InvalidateRect(GetDlgItem(h, old), nil(), 0);
    }
    if id != 0 {
        InvalidateRect(msg.hwnd, nil(), 0);
        if MOTION.load(Relaxed) {
            SetTimer(h, ANIMATION, 16, None);
        }
    }
}
thread_local! {static TAB:Cell<Option<(usize,Instant)>>=const{Cell::new(None)};}
pub unsafe fn transition(h: HWND, id: usize) {
    if MOTION.load(Relaxed) {
        TAB.set(Some((id, Instant::now())));
        SetTimer(h, ANIMATION, 16, None);
    }
}
pub unsafe fn animate(h: HWND) {
    let mut running = false;
    if let Some((i, t)) = TAB.get() {
        InvalidateRect(GetDlgItem(h, 101 + i as i32), nil(), 0);
        running = t.elapsed().as_millis() < 160 && MOTION.load(Relaxed);
        if !running {
            TAB.set(None);
        }
    }
    if let Some((id, t)) = HOT.get() {
        InvalidateRect(GetDlgItem(h, id), nil(), 0);
        if t.elapsed().as_millis() < 125 && MOTION.load(Relaxed) {
            return;
        }
    }
    if !running {
        KillTimer(h, ANIMATION);
    }
}
pub unsafe fn button(h: HWND, a: usize, d: &DRAWITEMSTRUCT, label: &str) {
    let dc = d.hDC;
    let nav = (101..=174).contains(&a);
    let selected = nav
        && parent(
            GetWindowLongPtrW(h, GWLP_USERDATA)
                .unsigned_abs()
                .saturating_sub(1),
        ) + 101
            == a;
    let down = d.itemState & ODS_SELECTED != 0;
    let disabled = d.itemState & ODS_DISABLED != 0;
    let focused = d.itemState & ODS_FOCUS != 0;
    let hover = HOT.get().filter(|v| v.0 == a as i32).map_or(0, |(_, t)| {
        if MOTION.load(Relaxed) {
            (t.elapsed().as_millis() * 100 / 120).min(100) as u32
        } else {
            100
        }
    });
    let base = if nav || matches!(a, 71 | 72 | 191) {
        side()
    } else {
        bg()
    };
    let mut r = d.rcItem;
    fill(dc, r, base);
    if matches!(a, 193..=195) {
        let active = hover > 0 || down || focused;
        let danger = a == 195 && active;
        let fg = if danger {
            0xffffff
        } else if active {
            ink()
        } else {
            muted()
        };
        if active {
            let face = if danger {
                0x4433c5
            } else {
                mix(base, ink(), if down { 22 } else { 11 })
            };
            box_at(dc, r, face, if focused { fg } else { face }, 16);
        }
        glyph(
            dc,
            r,
            match a {
                193 => 0xe921,
                194 if IsZoomed(h) != 0 => 0xe923,
                194 => 0xe922,
                _ => 0xe8bb,
            },
            12,
            fg,
        );
        return;
    }
    let state = GetWindowLongPtrW(h, GWLP_USERDATA);
    let danger = matches!(a, 27 | 28 | 32 | 36 | 37 | 68 | 78 | 81..=84 | 87)
        || (a == 89 && matches!(state, 15 | 16 | 19))
        || (strip::BUTTONS.contains(&a) && strip::is_protected(strip::view(state), a));
    let primary = matches!(a, 22 | 25 | 26 | 30 | 67 | 86);
    let hc = navigation::contrast();
    let tint = if danger && !hc {
        tone(0xaaa2ff, 0x4331ad)
    } else {
        accent()
    };
    let mut fg = if selected || danger { tint } else { ink() };
    let mut surface = if selected {
        mix(base, tint, 16)
    } else if nav {
        base
    } else {
        card()
    };
    if disabled {
        fg = muted();
        surface = base
    } else if down || primary || (hc && selected) {
        surface = tint;
        fg = if hc {
            GetSysColor(COLOR_HIGHLIGHTTEXT)
        } else if navigation::light() {
            0xffffff
        } else {
            0x14110c
        };
    } else if !hc {
        surface = mix(surface, tint, hover * 11 / 100);
    }
    if hc && !selected && !down && !primary {
        fg = ink();
        surface = bg()
    }
    let stroke = if focused {
        if hc {
            ink()
        } else {
            fg
        }
    } else if nav || primary {
        surface
    } else if danger && !disabled && !hc {
        mix(surface, tint, 47)
    } else {
        edge()
    };
    if nav {
        r.bottom -= px(1);
    }
    box_at(
        dc,
        r,
        surface,
        if (188..=190).contains(&a) && !focused && !hc {
            surface
        } else {
            stroke
        },
        if (188..=190).contains(&a) { 18 } else { 11 },
    );
    if focused {
        let mut f = r;
        InflateRect(&mut f, -2, -2);
        DrawFocusRect(dc, &f);
    }
    if (188..=190).contains(&a) {
        let (_, caption, id) = workspace::task(a);
        if units(r.bottom) >= 150 {
            let color = if hc || down {
                fg
            } else {
                match a {
                    189 => navigation::alt(),
                    190 => tone(0xe9babe, 0x934374),
                    _ => accent(),
                }
            };
            let pad = px(20);
            let y = px((units(r.bottom) / 9).min(24));
            let face = if hc { surface } else { mix(surface, color, 13) };
            let diameter = px(44);
            let badge = rect(pad, y, pad + diameter, y + diameter);
            box_at(dc, badge, face, face, 22);
            glyph(dc, badge, symbol(id), 21, color);
            glyph(
                dc,
                rect(r.right - pad - px(21), y, r.right - pad, y + px(24)),
                0xe8a7,
                16,
                color,
            );
            let top = (r.bottom / 2 - px(6)).max(y + diameter + px(6));
            text(
                dc,
                rect(pad, top, r.right - pad, top + px(24)),
                label,
                17,
                true,
                fg,
                DT_LEFT,
            );
            wrap(
                dc,
                rect(pad, top + px(29), r.right - pad, r.bottom - px(6)),
                &i18n::tr(caption),
                14,
                if hc || down { fg } else { muted() },
            );
            return;
        }
        let middle = r.bottom / 2;
        let icon = if units(r.bottom) < 61 { 17 } else { 21 };
        let half = px(icon);
        let color = if hc || down { fg } else { accent() };
        let left = px(15);
        box_at(
            dc,
            rect(left, middle - half, left + 2 * half, middle + half),
            if hc { surface } else { mix(surface, color, 11) },
            surface,
            10,
        );
        glyph(
            dc,
            rect(left, middle - half, left + 2 * half, middle + half),
            symbol(id),
            icon - 1,
            color,
        );
        let tx = left + 2 * half + px(13);
        text(
            dc,
            rect(tx, middle - px(23), r.right - px(40), middle),
            label,
            16,
            true,
            fg,
            DT_LEFT,
        );
        text(
            dc,
            rect(tx, middle, r.right - px(40), middle + px(22)),
            &i18n::tr(caption),
            13,
            false,
            if hc || down { fg } else { muted() },
            DT_LEFT,
        );
        let dx = px((hover * 3 / 100) as i32);
        glyph(
            dc,
            rect(r.right - px(45) + dx, 0, r.right - px(10) + dx, r.bottom),
            0xe76c,
            14,
            color,
        );
        return;
    }
    let mut size = 14;
    let mut align = DT_CENTER;
    if nav {
        if selected && !hc {
            let amount = TAB
                .get()
                .filter(|(id, _)| 101 + id == a && MOTION.load(Relaxed))
                .map_or(100, |(_, t)| {
                    (t.elapsed().as_millis() * 100 / 160).min(100) as i32
                });
            let height = (r.bottom - px(6)).max(1) * (35 + amount * 65 / 100) / 100;
            let top = (r.bottom - height) / 2;
            box_at(dc, rect(px(1), top, px(4), top + height), tint, tint, 2);
        }
        let n = units(r.bottom);
        glyph(
            dc,
            rect(0, 0, px(34), r.bottom),
            symbol(a - 101),
            if n < 21 { 13 } else { 15 },
            if selected || hc { fg } else { muted() },
        );
        r.left = px(34);
        r.right -= px(3);
        align = DT_LEFT;
        if n < 20 {
            size = 13
        }
    } else {
        if a == 71 {
            glyph(
                dc,
                rect(0, 0, px(30), r.bottom),
                if navigation::light() { 0xe708 } else { 0xe706 },
                15,
                if hc { fg } else { accent() },
            );
            r.left += px(22);
        }
        if units(r.right - r.left) < label.chars().count() as i32 * 8 + 16 {
            size = 13
        }
    }
    if !nav && !label.is_empty() {
        let chars = w(label);
        while size > 11 {
            let f = font(px(size), true);
            let old = SelectObject(dc, f);
            let mut measure: SIZE = std::mem::zeroed();
            GetTextExtentPoint32W(dc, chars.as_ptr(), chars.len() as i32 - 1, &mut measure);
            SelectObject(dc, old);
            DeleteObject(f);
            if measure.cx + px(12) <= r.right - r.left {
                break;
            }
            size -= 1;
        }
    }
    text(dc, r, label, size, selected || !nav, fg, align);
}
pub unsafe fn background(h: HWND, dc: HDC) {
    let mut r = std::mem::zeroed();
    GetClientRect(h, &mut r);
    fill(dc, r, bg());
    let rail = px(crate::workspace::rail(units(r.right)));
    fill(dc, rect(0, 0, rail, r.bottom), side());
    fill(dc, rect(rail, 0, rail + 1, r.bottom), edge());
    DrawIconEx(
        dc,
        px(11),
        px(9),
        icon(32),
        px(32),
        px(32),
        0,
        nil(),
        DI_NORMAL,
    );
    for id in [11, 12, 24, 29, 39, 62, 66, 70, 90, 85] {
        let child = GetDlgItem(h, id);
        if child.is_null() || GetWindowLongPtrW(child, GWL_STYLE) as u32 & WS_VISIBLE == 0 {
            continue;
        }
        let mut field: RECT = std::mem::zeroed();
        GetWindowRect(child, &mut field);
        MapWindowPoints(nil(), h, (&mut field as *mut RECT).cast(), 2);
        let pad = if id == 12 || id == 85 { 8 } else { 6 };
        InflateRect(&mut field, px(pad), px(pad));
        box_at(
            dc,
            field,
            card(),
            if GetFocus() == child {
                accent()
            } else {
                edge()
            },
            if pad == 8 { 13 } else { 12 },
        );
    }
}
#[link(name = "user32")]
extern "system" {
    fn GetFocus() -> HWND;
}
pub unsafe fn icon(size: i32) -> HICON {
    LoadImageW(
        GetModuleHandleW(nil()),
        1usize as *const u16,
        IMAGE_ICON,
        size,
        size,
        LR_SHARED,
    )
}

/// Preserve the system's checkbox/combo behavior, tab order and accessibility tree.
/// Only the face of the closed control is painted here.
pub unsafe fn skin(child: HWND, id: i32) {
    use windows_sys::Win32::UI::Shell::SetWindowSubclass;
    if matches!(id, 15 | 21 | 23 | 40 | 43 | 50..=61 | 88) {
        SetWindowSubclass(child, Some(face), id as usize, 0);
    }
}
unsafe extern "system" fn face(
    child: HWND,
    msg: u32,
    a: usize,
    b: isize,
    id: usize,
    _data: usize,
) -> isize {
    use windows_sys::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    if msg == WM_NCDESTROY {
        RemoveWindowSubclass(child, Some(face), id);
        return DefSubclassProc(child, msg, a, b);
    }
    if navigation::contrast() {
        return DefSubclassProc(child, msg, a, b);
    }
    if msg == WM_ERASEBKGND {
        return 1;
    }
    if matches!(msg, WM_PAINT | WM_PRINTCLIENT) {
        let mut p: PAINTSTRUCT = std::mem::zeroed();
        let dc = if msg == WM_PAINT {
            BeginPaint(child, &mut p)
        } else {
            a as HDC
        };
        let mut r: RECT = std::mem::zeroed();
        GetClientRect(child, &mut r);
        let saved = SaveDC(dc);
        fill(dc, r, bg());
        let mut buf = [0; 128];
        let len = GetWindowTextW(child, buf.as_mut_ptr(), 128);
        let title = String::from_utf16_lossy(&buf[..len as usize]);
        let focused = GetFocus() == child;
        let border = if focused { accent() } else { edge() };
        if matches!(id, 40 | 43) {
            box_at(dc, r, card(), border, 6);
            glyph(
                dc,
                rect(r.right - px(28), 0, r.right, r.bottom),
                0xe70d,
                11,
                muted(),
            );
            text(
                dc,
                rect(px(9), 0, r.right - px(22), r.bottom),
                &title,
                13,
                false,
                ink(),
                DT_LEFT,
            );
        } else {
            let checked = SendMessageW(child, BM_GETCHECK, 0, 0) == 1;
            let top = (r.bottom - px(16)) / 2;
            let mark = rect(px(3), top, px(19), top + px(16));
            if checked {
                box_at(dc, mark, accent(), accent(), 4);
                glyph(dc, mark, 0xe73e, 12, bg());
            } else {
                box_at(dc, mark, card(), muted(), 4);
            }
            text(
                dc,
                rect(px(25), 0, r.right, r.bottom),
                &title,
                14,
                false,
                ink(),
                DT_LEFT,
            );
            if focused {
                DrawFocusRect(dc, &r);
            }
        }
        RestoreDC(dc, saved);
        if msg == WM_PAINT {
            EndPaint(child, &p);
        }
        return 0;
    }
    let result = DefSubclassProc(child, msg, a, b);
    if matches!(
        msg,
        BM_SETCHECK
            | BM_SETSTATE
            | WM_LBUTTONUP
            | WM_KEYUP
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_SETTEXT
            | CB_SETCURSEL
    ) {
        InvalidateRect(child, nil(), 0);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_screen_has_a_selected_module() {
        for id in 0..MENU.len() {
            assert!(ORDER.contains(&parent(id)), "{id}");
        }
    }
    #[test]
    fn fit_preserves_space_for_actions() {
        for d in [96, 120, 144, 192] {
            for (w, h) in [(800, 610), (1064, 686), (1920, 1080), (2560, 1440)] {
                let actual = fit(d, w, h);
                assert!(actual <= d && w * 96 / actual >= 784 && h * 96 / actual >= 604);
            }
        }
    }
}
