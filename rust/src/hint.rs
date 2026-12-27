//! Hint inside an empty field. The native cue banner requires the version 6
//! controls, which would change the look of every other control.
use super::*;

type Field = (isize, isize, String);
static FIELDS: Mutex<Vec<Field>> = Mutex::new(Vec::new());
fn field(h: HWND) -> Option<Field> {
    let list = FIELDS.lock().unwrap_or_else(|e| e.into_inner());
    list.iter().find(|f| f.0 == h as isize).cloned()
}
/// Shows `text` while the field is empty. An empty text shows nothing.
pub unsafe fn set(field: HWND, text: &str) {
    if field.is_null() {
        return;
    }
    let mut list = FIELDS.lock().unwrap_or_else(|e| e.into_inner());
    match list.iter_mut().find(|f| f.0 == field as isize) {
        Some(f) => f.2 = text.into(),
        None => {
            let old = GetWindowLongPtrW(field, GWLP_WNDPROC);
            list.push((field as isize, old, text.into()));
            SetWindowLongPtrW(field, GWLP_WNDPROC, proc as *const () as isize);
        }
    }
    // Released first: painting reads the same list.
    drop(list);
    InvalidateRect(field, nil(), 1);
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    let Some((_, old, text)) = field(h) else {
        return DefWindowProcW(h, m, a, b);
    };
    // SAFETY: address returned by Windows for this same window.
    let old: WNDPROC = std::mem::transmute(old);
    if m == WM_NCDESTROY {
        let mut list = FIELDS.lock().unwrap_or_else(|e| e.into_inner());
        list.retain(|f| f.0 != h as isize);
        drop(list);
        return CallWindowProcW(old, h, m, a, b);
    }
    if matches!(m, WM_GETTEXTLENGTH | WM_GETTEXT) {
        return CallWindowProcW(old, h, m, a, b);
    }
    let empty = || GetWindowTextLengthW(h) == 0;
    let before = empty();
    let result = CallWindowProcW(old, h, m, a, b);
    if matches!(m, WM_PAINT | WM_PRINTCLIENT) && before && !text.is_empty() {
        let dc = if m == WM_PRINTCLIENT {
            a as HDC
        } else {
            GetDC(h)
        };
        let font = SelectObject(dc, SendMessageW(h, WM_GETFONT, 0, 0) as _);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, surface::muted());
        let mut r = std::mem::zeroed();
        GetClientRect(h, &mut r);
        r.left += surface::px(3);
        r.top += 1;
        let line = DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX;
        DrawTextW(dc, w(&text).as_ptr(), -1, &mut r, line);
        SelectObject(dc, font);
        if m == WM_PAINT {
            ReleaseDC(h, dc);
        }
    } else if m != WM_PAINT && before != empty() {
        InvalidateRect(h, nil(), 1);
    }
    result
}
