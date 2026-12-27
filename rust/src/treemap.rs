//! Bounded, read-only logical-size treemap. Navigation uses the snapshot only.
use crate::{i18n::tr, navigation};
use std::{
    fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, Prefix},
    ptr::null_mut,
    sync::{
        atomic::{AtomicIsize, Ordering::Relaxed},
        mpsc::{channel, Sender},
    },
};
use windows_sys::Win32::{
    Foundation::*, Graphics::Gdi::*, System::LibraryLoader::GetModuleHandleW,
    UI::WindowsAndMessaging::*,
};

#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

#[derive(Default)]
struct Node {
    name: String,
    bytes: u64,
    children: Vec<usize>,
}
#[derive(Default)]
struct Map {
    arena: Vec<Node>,
    skipped: usize,
    truncated: bool,
    trail: Vec<usize>,
    tiles: Vec<(usize, RECT)>,
    focus: Option<usize>,
}
fn valid(path: &Path) -> bool {
    if !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    let drive = [letter as u16, 58, 92, 0];
    matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3 | 6) && path.ancestors().all(plain)
}
fn plain(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x441400 == 0)
}
fn collect(root: &Path) -> Result<Map, String> {
    if !valid(root) {
        return Err("Escolha uma pasta local sem links ou redirecionamentos.".into());
    }
    let mut map = Map::default();
    map.arena.push(Node {
        name: root.display().to_string(),
        ..Default::default()
    });
    map.trail.push(0);
    let mut pending = vec![(root.to_owned(), 0)];
    let mut budget = 300_000usize;
    'scan: while let Some((path, parent)) = pending.pop() {
        if !plain(&path) {
            map.skipped += 1;
            continue;
        }
        let Ok(list) = fs::read_dir(&path) else {
            map.skipped += 1;
            continue;
        };
        for item in list {
            if budget == 0 || pending.len() > 20_000 {
                map.truncated = true;
                break 'scan;
            }
            budget -= 1;
            let Ok(item) = item else {
                map.skipped += 1;
                continue;
            };
            let Ok(m) = item.metadata() else {
                map.skipped += 1;
                continue;
            };
            if m.file_attributes() & 0x441400 != 0 {
                map.skipped += 1;
                continue;
            }
            let id = map.arena.len();
            let bytes = if m.is_dir() {
                pending.push((item.path(), id));
                0
            } else if m.is_file() && m.len() > 0 {
                m.len()
            } else {
                continue;
            };
            map.arena.push(Node {
                name: item.file_name().to_string_lossy().into_owned(),
                bytes,
                children: Vec::new(),
            });
            map.arena[parent].children.push(id);
        }
    }
    // Children always have greater indices than their parent.
    for i in (0..map.arena.len()).rev() {
        let mut children = std::mem::take(&mut map.arena[i].children);
        children.retain(|&c| map.arena[c].bytes > 0);
        children.sort_unstable_by_key(|&c| std::cmp::Reverse(map.arena[c].bytes));
        if children.len() > 80 {
            let rest = children.split_off(79);
            let bytes = rest
                .iter()
                .fold(0u64, |n, &c| n.saturating_add(map.arena[c].bytes));
            children.push(map.arena.len());
            map.arena.push(Node {
                name: format!("Outros • {} itens", rest.len()),
                bytes,
                children: vec![],
            });
            children.sort_unstable_by_key(|&c| std::cmp::Reverse(map.arena[c].bytes));
        }
        for &c in &children {
            map.arena[i].bytes = map.arena[i].bytes.saturating_add(map.arena[c].bytes)
        }
        map.arena[i].children = children;
    }
    Ok(map)
}
fn layout(nodes: &[Node], ids: &[usize], r: RECT, out: &mut Vec<(usize, RECT)>) {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    if ids.is_empty() || w <= 0 || h <= 0 {
        return;
    }
    if ids.len() == 1 {
        out.push((ids[0], r));
        return;
    }
    let sum = ids.iter().map(|&i| nodes[i].bytes as f64).sum::<f64>();
    if sum == 0.0 {
        return;
    }
    let mut left = nodes[ids[0]].bytes as f64;
    let mut k = 1;
    while k < ids.len() - 1 && left < sum / 2.0 {
        left += nodes[ids[k]].bytes as f64;
        k += 1
    }
    let (mut a, mut b) = (r, r);
    if w >= h {
        a.right = r.left + (w as f64 * left / sum).round() as i32;
        b.left = a.right
    } else {
        a.bottom = r.top + (h as f64 * left / sum).round() as i32;
        b.top = a.bottom
    }
    layout(nodes, &ids[..k], a, out);
    layout(nodes, &ids[k..], b, out);
}
fn size(n: u64) -> String {
    let mut v = n as f64;
    for u in ["B", "KiB", "MiB", "GiB", "TiB", "PiB"] {
        if v < 1024.0 {
            return format!("{v:.1} {u}");
        }
        v /= 1024.0;
    }
    format!("{v:.1} EiB")
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn label(dc: HDC, r: RECT, text: &str, color: u32) {
    let mut r = r;
    SetTextColor(dc, color);
    DrawTextW(
        dc,
        wide(text).as_ptr(),
        -1,
        &mut r,
        DT_NOPREFIX | DT_SINGLELINE | DT_END_ELLIPSIS | DT_VCENTER,
    );
}
unsafe fn fill(dc: HDC, r: &RECT, c: u32) {
    SetDCBrushColor(dc, c);
    FillRect(dc, r, GetStockObject(DC_BRUSH));
}
impl Map {
    fn current(&self) -> usize {
        *self.trail.last().unwrap_or(&0)
    }
    fn status(&self) -> String {
        format!(
            "{}   •   {} ignorados{}",
            size(self.arena[0].bytes),
            self.skipped,
            if self.truncated {
                "   •   Mapa parcial por limite de memória. Escolha uma subpasta."
            } else {
                ""
            }
        )
    }
    unsafe fn draw(&mut self, dc: HDC, r: RECT) {
        let (bg, ink) = (navigation::bg(), navigation::ink());
        let contrast = navigation::contrast();
        fill(dc, &r, bg);
        SetBkMode(dc, TRANSPARENT as i32);
        let face = crate::font(14, false);
        let old = SelectObject(dc, face);
        let id = self.current();
        let n = &self.arena[id];
        let head = |top: i32| RECT {
            left: 18,
            top,
            right: r.right - 16,
            bottom: top + 24,
        };
        let accent = navigation::accent();
        let trail = self
            .trail
            .iter()
            .map(|&i| self.arena[i].name.as_str())
            .collect::<Vec<_>>()
            .join("  /  ");
        label(
            dc,
            head(8),
            &format!("‹   {}      |      {trail}", tr("Voltar")),
            accent,
        );
        let info = if let Some(i) = self.focus {
            let f = &self.arena[i];
            format!(
                "{}    •    {}    •    {:.1}%",
                f.name,
                size(f.bytes),
                100.0 * f.bytes as f64 / n.bytes.max(1) as f64
            )
        } else {
            format!(
                "{}     •     {}",
                size(n.bytes),
                tr("Abra pastas com um clique. Botão direito volta. Esc fecha.")
            )
        };
        label(dc, head(36), &info, ink);
        self.tiles.clear();
        layout(
            &self.arena,
            &n.children,
            RECT {
                left: 14,
                top: 68,
                right: r.right - 14,
                bottom: r.bottom - 40,
            },
            &mut self.tiles,
        );
        if n.children.is_empty() {
            label(
                dc,
                head(85),
                &tr("Nenhum arquivo acessível com tamanho positivo."),
                ink,
            )
        }
        for (index, &(i, mut tile)) in self.tiles.iter().enumerate() {
            tile.left += 1;
            tile.top += 1;
            tile.right -= 1;
            tile.bottom -= 1;
            if tile.right <= tile.left || tile.bottom <= tile.top {
                continue;
            }
            let shade = if index % 2 == 0 {
                accent
            } else {
                navigation::alt()
            };
            let c =
                crate::surface::mix(navigation::card(), shade, 12 + ((index / 2) % 4) as u32 * 5);
            let focus = self.focus == Some(i);
            let color = match (focus, contrast) {
                (true, _) => accent,
                (_, true) => bg,
                _ => c,
            };
            crate::surface::box_at(dc, tile, color, color, 4);
            if contrast {
                SetDCBrushColor(dc, ink);
                FrameRect(dc, &tile, GetStockObject(DC_BRUSH));
            }
            let f = &self.arena[i];
            let fg = if focus && contrast {
                GetSysColor(COLOR_HIGHLIGHTTEXT)
            } else if focus {
                bg
            } else {
                ink
            };
            if tile.right - tile.left > 50 && tile.bottom - tile.top > 20 {
                tile.left += 7;
                tile.right -= 5;
                let mut row = tile;
                row.bottom = (row.top + 26).min(tile.bottom);
                let prefix = if f.children.is_empty() { "" } else { "▸ " };
                label(dc, row, &format!("{prefix}{}", f.name), fg);
                if tile.bottom - tile.top > 48 {
                    row.top += 22;
                    row.bottom += 22;
                    label(dc, row, &size(f.bytes), fg)
                }
            }
        }
        label(dc, head(r.bottom - 33), &tr(&self.status()), accent);
        SelectObject(dc, old);
        DeleteObject(face);
    }
}
unsafe extern "system" fn window(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    let ptr = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Map;
    if ptr.is_null() {
        return DefWindowProcW(h, msg, a, b);
    }
    match msg {
        WM_PAINT => {
            let mut ps = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let mut r = std::mem::zeroed();
            GetClientRect(h, &mut r);
            if !dc.is_null() {
                (*ptr).draw(dc, r)
            }
            EndPaint(h, &ps);
        }
        WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_KEYDOWN => {
            if msg == WM_KEYDOWN && a == 27 {
                DestroyWindow(h);
                return 0;
            }
            let x = b as i16 as i32;
            let y = (b >> 16) as i16 as i32;
            let map = &mut *ptr;
            let hovered = map
                .tiles
                .iter()
                .find(|(_, r)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
                .map(|&(i, _)| i);
            if msg == WM_KEYDOWN && matches!(a, 0x25..=0x28 | 9) {
                if !map.tiles.is_empty() {
                    let n = map.tiles.len();
                    let at = map.tiles.iter().position(|(id, _)| Some(*id) == map.focus);
                    let next = if matches!(a, 0x25 | 0x26) {
                        (at.unwrap_or(0) + n - 1) % n
                    } else {
                        at.map_or(0, |i| (i + 1) % n)
                    };
                    map.focus = Some(map.tiles[next].0);
                    InvalidateRect(h, null_mut(), 0);
                }
                return 0;
            }
            let keyboard = msg == WM_KEYDOWN && matches!(a, 13 | 32);
            let hovered = if keyboard { map.focus } else { hovered };
            if msg == WM_RBUTTONDOWN
                || (msg == WM_KEYDOWN && a == 8)
                || (msg == WM_LBUTTONDOWN && y < 34)
            {
                if map.trail.len() > 1 {
                    map.trail.pop();
                }
            } else if msg == WM_LBUTTONDOWN || keyboard {
                if let Some(i) = hovered {
                    if !map.arena[i].children.is_empty() {
                        map.trail.push(i)
                    } else {
                        return 0;
                    }
                }
            } else if msg == WM_MOUSEMOVE {
                if map.focus == hovered {
                    return 0;
                }
                map.focus = hovered;
            } else {
                return DefWindowProcW(h, msg, a, b);
            }
            if msg != WM_MOUSEMOVE {
                map.focus = None;
                map.tiles.clear()
            }
            InvalidateRect(h, null_mut(), 0);
        }
        WM_APP => dress(h),
        WM_SIZE => {
            InvalidateRect(h, null_mut(), 0);
        }
        WM_DESTROY => {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            let _ = OPEN.compare_exchange(h as isize, 0, Relaxed, Relaxed);
            PostQuitMessage(0);
        }
        _ => return DefWindowProcW(h, msg, a, b),
    }
    0
}
/// Handle of the map on screen. A new map takes the place of the previous one.
static OPEN: AtomicIsize = AtomicIsize::new(0);
/// Applies the current theme and language to an open map.
pub fn refresh() {
    let h = OPEN.load(Relaxed);
    if h != 0 {
        // SAFETY: posting to a window that has just closed fails without effect.
        unsafe { PostMessageW(h as HWND, WM_APP, 0, 0) };
    }
}
unsafe fn dress(h: HWND) {
    let title = tr("Mapa de armazenamento");
    SetWindowTextW(h, wide(&format!("Optimize   /   {title}")).as_ptr());
    navigation::caption(h);
    InvalidateRect(h, null_mut(), 0);
}
unsafe fn create() -> Result<HWND, String> {
    let inst = GetModuleHandleW(null_mut());
    let class = wide("Optimize4Tree");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(window),
        hInstance: inst,
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..std::mem::zeroed()
    };
    if RegisterClassW(&wc) == 0 && GetLastError() != 1410 {
        return Err("Falha ao registrar a janela.".into());
    }
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        wide("Optimize").as_ptr(),
        WS_OVERLAPPEDWINDOW,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        960,
        660,
        null_mut(),
        null_mut(),
        inst,
        null_mut(),
    );
    if h.is_null() {
        return Err("Falha ao abrir o mapa.".into());
    }
    Ok(h)
}
/// Runs the window on its own thread, so the other screens stay available.
unsafe fn serve(mut map: Map, ready: Sender<Result<(), String>>) {
    let h = match create() {
        Ok(h) => h,
        Err(e) => {
            let _ = ready.send(Err(e));
            return;
        }
    };
    // The window cannot outlive this stack-owned snapshot on its thread.
    SetWindowLongPtrW(h, GWLP_USERDATA, (&mut map as *mut Map) as isize);
    let old = OPEN.swap(h as isize, Relaxed);
    if old != 0 {
        PostMessageW(old as HWND, WM_CLOSE, 0, 0);
    }
    dress(h);
    ShowWindow(h, SW_SHOW);
    let _ = ready.send(Ok(()));
    let mut msg = std::mem::zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }
    if IsWindow(h) != 0 {
        DestroyWindow(h);
    }
}
pub fn show(path: &Path) -> String {
    let map = match collect(path) {
        Ok(m) => m,
        Err(e) => return e,
    };
    let status = map.status();
    crate::facts::stage([
        ("Espaço mapeado", size(map.arena[0].bytes)),
        ("Blocos na raiz", map.arena[0].children.len().to_string()),
        ("Ignorados", map.skipped.to_string()),
    ]);
    let (ready, opened) = channel();
    std::thread::spawn(move || unsafe { serve(map, ready) });
    match opened.recv() {
        Ok(Ok(())) => format!(
            "Mapa aberto em outra janela    •    {}\n{status}\n\nAs demais telas continuam disponíveis. Um novo mapa substitui o anterior.",
            path.display()
        ),
        Ok(Err(e)) => e,
        Err(_) => "Falha ao abrir o mapa.".into(),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proportional_tiles() {
        let nodes = [3, 1].map(|bytes| Node {
            bytes,
            ..Default::default()
        });
        let mut tiles = vec![];
        layout(
            &nodes,
            &[0, 1],
            RECT {
                left: 0,
                right: 100,
                top: 0,
                bottom: 50,
            },
            &mut tiles,
        );
        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[0].1.right, 75);
        assert_eq!(tiles[1].1.left, 75);
    }
    #[test]
    fn no_remote_or_relative_paths() {
        for p in [r"\\remote\x", r".", r"C:\a\..\b"] {
            assert!(!valid(Path::new(p)))
        }
    }
}
