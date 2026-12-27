//! Integrated title row. Keep WS_OVERLAPPEDWINDOW so Windows still owns
//! system commands, keyboard movement, drag-to-snap and maximize/restore.
use super::*;
use std::cell::Cell;
use surface::{place, px};

thread_local! {
    static CUSTOM: Cell<bool> = const {Cell::new(false)};
    static NATIVE_CORNERS: Cell<bool> = const {Cell::new(false)};
    static CLIP: Cell<Option<(i32,i32,i32)>> = const {Cell::new(None)};
}
pub fn enabled() -> bool {
    CUSTOM.get()
}
pub unsafe fn refresh(h: HWND) {
    if CUSTOM.replace(!navigation::contrast()) != enabled() {
        let preference: i32 = if enabled() { 2 } else { 0 };
        NATIVE_CORNERS
            .set(DwmSetWindowAttribute(h, 33, (&preference as *const i32).cast(), 4) >= 0);
        SetWindowPos(
            h,
            nil(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
        corners(h);
        layout(h);
    }
}
pub unsafe fn corners(h: HWND) {
    if IsIconic(h) != 0 {
        return;
    }
    let mut r = std::mem::zeroed();
    GetWindowRect(h, &mut r);
    let key = (enabled() && !NATIVE_CORNERS.get() && IsZoomed(h) == 0)
        .then(|| (r.right - r.left, r.bottom - r.top, px(26)));
    if CLIP.replace(key) == key {
        return;
    }
    // On Windows 10 a normal window has no native rounded-corner preference.
    // USER owns the region only after a successful call.
    let region = match key {
        None => nil(),
        Some((w, h, d)) => CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d),
    };
    if SetWindowRgn(h, region, 1) == 0 && !region.is_null() {
        DeleteObject(region);
    }
}
pub unsafe fn buttons(h: HWND, width: i32, pad: i32) -> i32 {
    if !enabled() {
        for id in 193..=195 {
            ShowWindow(GetDlgItem(h, id), SW_HIDE);
        }
        return 0;
    }
    for (i, name) in [
        "Minimizar",
        if IsZoomed(h) != 0 {
            "Restaurar"
        } else {
            "Maximizar"
        },
        "Fechar",
    ]
    .iter()
    .enumerate()
    {
        let id = 193 + i as i32;
        set(h, id, name);
        place(h, id, width - pad - 108 + i as i32 * 38, 17, 32, 32);
    }
    124
}
pub unsafe fn command(h: HWND, id: usize) {
    let cmd = match id {
        193 => SC_MINIMIZE,
        194 if IsZoomed(h) != 0 => SC_RESTORE,
        194 => SC_MAXIMIZE,
        195 => SC_CLOSE,
        _ => return,
    };
    PostMessageW(h, WM_SYSCOMMAND, cmd as usize, 0);
}
pub unsafe fn client(h: HWND, b: isize) {
    // Both forms of WM_NCCALCSIZE start with the prospective RECT.
    if IsZoomed(h) != 0 {
        let r = &mut *(b as *mut RECT);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST), &mut info) != 0 {
            *r = info.rcWork;
        }
    }
}
pub unsafe fn hit(h: HWND, b: isize) -> isize {
    let mut pt = POINT {
        x: b as i16 as i32,
        y: (b >> 16) as i16 as i32,
    };
    ScreenToClient(h, &mut pt);
    let mut r = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let zone = if IsZoomed(h) != 0 { 0 } else { px(7) };
    let child = ChildWindowFromPointEx(h, pt, CWP_SKIPINVISIBLE);
    let id = if child == h || child.is_null() {
        0
    } else {
        GetDlgCtrlID(child)
    };
    hit_area(pt, r, zone, px(49), matches!(id, 0 | 9 | 13 | 16)) as isize
}
fn hit_area(p: POINT, r: RECT, z: i32, header: i32, draggable: bool) -> u32 {
    if z > 0 {
        let (l, t, rr, b) = (p.x < z, p.y < z, p.x >= r.right - z, p.y >= r.bottom - z);
        match (l, t, rr, b) {
            (true, true, _, _) => return HTTOPLEFT,
            (_, true, true, _) => return HTTOPRIGHT,
            (true, _, _, true) => return HTBOTTOMLEFT,
            (_, _, true, true) => return HTBOTTOMRIGHT,
            (true, _, _, _) => return HTLEFT,
            (_, _, true, _) => return HTRIGHT,
            (_, true, _, _) => return HTTOP,
            (_, _, _, true) => return HTBOTTOM,
            _ => {}
        }
    }
    if p.y < header && draggable {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_edges_and_excludes_controls() {
        let area =
            |x, y, z, drag| hit_area(POINT { x, y }, surface::rect(0, 0, 810, 650), z, 49, drag);
        for (x, y, code) in [
            (0, 0, HTTOPLEFT),
            (809, 0, HTTOPRIGHT),
            (0, 649, HTBOTTOMLEFT),
            (809, 649, HTBOTTOMRIGHT),
            (400, 0, HTTOP),
            (0, 40, HTLEFT),
            (809, 40, HTRIGHT),
            (400, 649, HTBOTTOM),
        ] {
            assert_eq!(area(x, y, 7, true), code);
        }
        assert_eq!(area(50, 20, 7, true), HTCAPTION);
        assert_eq!(area(780, 20, 7, false), HTCLIENT);
        assert_eq!(area(400, 120, 7, true), HTCLIENT);
        assert_eq!(area(3, 210, 0, true), HTCLIENT);
    }
}
