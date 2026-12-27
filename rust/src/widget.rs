//! Small always-on-top panel. Reads local counters only, moves by dragging and
//! closes with a right click.
use super::*;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

static WINDOW: AtomicIsize = AtomicIsize::new(0);
const SIZE: (i32, i32) = (216, 116);
#[derive(Default, Clone, Copy)]
struct State {
    times: Option<[u64; 3]>,
    net: Option<([u64; 2], std::time::Instant)>,
    cpu: Option<f64>,
    ram: Option<u32>,
    disk: Option<(u64, u64)>,
    rate: Option<[f64; 2]>,
}
static STATE: Mutex<State> = Mutex::new(State {
    times: None,
    net: None,
    cpu: None,
    ram: None,
    disk: None,
    rate: None,
});

pub fn open() -> bool {
    WINDOW.load(Relaxed) != 0
}
/// Keeps the panel reachable when a monitor was removed.
fn visible(place: Option<(i32, i32)>, screen: [i32; 4]) -> (i32, i32) {
    let [x, y, width, height] = screen;
    match place {
        Some((a, b)) if a >= x && b >= y && a + SIZE.0 <= x + width && b + SIZE.1 <= y + height => {
            (a, b)
        }
        // The bottom corner keeps the buttons of a maximized window free.
        _ => (x + width - SIZE.0 - 24, y + height - SIZE.1 - 24),
    }
}
pub unsafe fn toggle() -> Result<bool, String> {
    if open() {
        close();
        return prefs::edit(|p| p.widget = false).map(|()| false);
    }
    show()?;
    prefs::edit(|p| p.widget = true).map(|()| true)
}
pub unsafe fn close() {
    let h = WINDOW.swap(0, Relaxed);
    if h != 0 {
        DestroyWindow(h as HWND);
    }
}
pub unsafe fn show() -> Result<(), String> {
    if open() {
        return Ok(());
    }
    let class = w("OptimizeWidget");
    let instance = GetModuleHandleW(nil());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(nil(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    // Registering again after the first opening fails harmlessly.
    RegisterClassW(&wc);
    let place = prefs::get().place;
    let all = [
        SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
        SM_CXVIRTUALSCREEN,
        SM_CYVIRTUALSCREEN,
    ]
    .map(|i| GetSystemMetrics(i));
    // Main monitor without the taskbar.
    let mut r = RECT {
        left: 0,
        top: 0,
        right: GetSystemMetrics(SM_CXSCREEN),
        bottom: GetSystemMetrics(SM_CYSCREEN),
    };
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
    let main = [r.left, r.top, r.right - r.left, r.bottom - r.top];
    let (x, y) = match place {
        Some(p) if visible(place, all) == p => p,
        _ => visible(None, main),
    };
    // No owner, so the panel stays visible while the main window is minimized.
    let h = CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE,
        class.as_ptr(),
        w("Optimize • Widget").as_ptr(),
        WS_POPUP,
        x,
        y,
        SIZE.0,
        SIZE.1,
        nil(),
        nil(),
        instance,
        nil(),
    );
    if h.is_null() {
        return Err("O Windows não criou o widget.".into());
    }
    SetLayeredWindowAttributes(h, 0, 232, LWA_ALPHA);
    WINDOW.store(h as isize, Relaxed);
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = State::default();
    sample();
    SetTimer(h, 1, 2000, None);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    Ok(())
}
fn sample() {
    let mut s = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let times = hardware::times();
    s.cpu = s.times.zip(times).and_then(|(a, b)| hardware::usage(a, b));
    s.times = times;
    s.ram = hardware::ram_load();
    s.disk = std::env::var_os("SystemDrive")
        .and_then(|d| storage::free_space(&PathBuf::from(d).join("\\")));
    let now = std::time::Instant::now();
    let net = network::hardware().ok().map(|m| {
        m.values()
            .fold([0u64; 2], |a, v| [a[0] + v[0], a[1] + v[1]])
    });
    s.rate = s.net.zip(net).and_then(|((old, t), new)| {
        let seconds = (now - t).as_secs_f64().max(0.1);
        let part = |i: usize| Some(new[i].checked_sub(old[i])? as f64 / seconds);
        Some([part(0)?, part(1)?])
    });
    s.net = net.map(|n| (n, now));
}
fn speed(bytes: f64) -> String {
    if bytes >= 1048576.0 {
        format!("{:.1} MB/s", bytes / 1048576.0)
    } else {
        format!("{:.0} KB/s", bytes / 1024.0)
    }
}
fn lines(s: &State) -> [(String, Option<f64>); 4] {
    let none = || "—".to_owned();
    [
        (
            format!("CPU   {}", s.cpu.map_or_else(none, |v| format!("{v:.0}%"))),
            s.cpu,
        ),
        (
            format!("RAM   {}", s.ram.map_or_else(none, |v| format!("{v}%"))),
            s.ram.map(f64::from),
        ),
        (
            format!(
                "Disco   {}",
                s.disk
                    .map_or_else(none, |(f, _)| format!("{} livres", storage::size(f)))
            ),
            s.disk.map(|(f, t)| 100.0 - f as f64 * 100.0 / t as f64),
        ),
        (
            s.rate.map_or_else(
                || "↓ —   ↑ —".to_owned(),
                |r| format!("↓ {}   ↑ {}", speed(r[0]), speed(r[1])),
            ),
            None,
        ),
    ]
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_PAINT => {
            let mut p: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut p);
            let fill = |x: i32, y: i32, r: i32, b: i32, color: u32| {
                SetDCBrushColor(dc, color);
                FillRect(
                    dc,
                    &RECT {
                        left: x,
                        top: y,
                        right: r,
                        bottom: b,
                    },
                    GetStockObject(DC_BRUSH),
                );
            };
            fill(0, 0, SIZE.0, SIZE.1, navigation::bg());
            surface::box_at(
                dc,
                surface::rect(0, 0, SIZE.0, SIZE.1),
                navigation::card(),
                surface::edge(),
                8,
            );

            let f = font(15, true);
            let old = SelectObject(dc, f);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, navigation::ink());
            let s = *STATE.lock().unwrap_or_else(|e| e.into_inner());
            for (i, (text, level)) in lines(&s).into_iter().enumerate() {
                let y = 8 + i as i32 * 26;
                let t = w(&i18n::tr(&text));
                TextOutW(dc, 14, y, t.as_ptr(), t.len() as i32 - 1);
                if let Some(v) = level {
                    let full = SIZE.0 - 28;
                    fill(14, y + 20, 14 + full, y + 22, navigation::bg());
                    let color = if v >= 90.0 {
                        if navigation::contrast() {
                            navigation::accent()
                        } else {
                            surface::tone(0xaaa2ff, 0x4331ad)
                        }
                    } else {
                        navigation::accent()
                    };
                    fill(
                        14,
                        y + 20,
                        14 + (f64::from(full) * v / 100.0) as i32,
                        y + 22,
                        color,
                    );
                }
            }
            SelectObject(dc, old);
            DeleteObject(f);
            EndPaint(h, &p);
        }
        WM_TIMER => {
            sample();
            InvalidateRect(h, nil(), 0);
        }
        // The whole surface works as a title bar.
        WM_NCHITTEST => return HTCAPTION as isize,
        WM_NCLBUTTONDBLCLK => (),
        WM_EXITSIZEMOVE => {
            let mut r: RECT = std::mem::zeroed();
            if GetWindowRect(h, &mut r) != 0 {
                let _ = prefs::edit(|p| p.place = Some((r.left, r.top)));
            }
        }
        WM_NCRBUTTONUP => {
            close();
            let _ = prefs::edit(|p| p.widget = false);
        }
        WM_DESTROY => {
            KillTimer(h, 1);
            WINDOW.store(0, Relaxed);
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
#[test]
fn stays_on_screen_and_marks_missing_values() {
    let screen = [-1920, 0, 3840, 1080];
    assert_eq!(visible(Some((-1900, 10)), screen), (-1900, 10));
    for out in [None, Some((5000, 10)), Some((1900, 10)), Some((0, 1079))] {
        assert_eq!(visible(out, screen), (1680, 940));
    }
    let empty = lines(&State::default());
    assert!(empty.iter().all(|(t, v)| t.contains('—') && v.is_none()));
    assert_eq!(speed(2048.0), "2 KB/s");
    assert_eq!(speed(3145728.0), "3.0 MB/s");
}
