//! Latest measurements and the same 60-sample history used by the overview.
use super::*;
use navigation::{accent, alt, bg, card, ink};
use std::collections::VecDeque;
use surface::{box_at, edge, fill, glyph, muted, px, rect, text, units};

pub struct Volume {
    pub letter: char,
    pub free: f64,
    pub total: f64,
}
#[derive(Default)]
struct Dashboard {
    history: VecDeque<[Option<f64>; 2]>,
    cpu: Option<String>,
    ram: Option<(f64, f64)>,
    disk: Vec<Volume>,
}
static DATA: Mutex<Dashboard> = Mutex::new(Dashboard {
    history: VecDeque::new(),
    cpu: None,
    ram: None,
    disk: Vec::new(),
});
impl Dashboard {
    fn record(&mut self, values: [Option<f64>; 2]) {
        if self.history.len() >= 60 {
            self.history.pop_front();
        }
        self.history.push_back(values);
    }
    fn summary(&self, i: usize) -> String {
        let vals = self.history.iter().filter_map(|v| v[i]);
        let n = vals.clone().count();
        if n == 0 {
            return "—".into();
        }
        let lo = vals.clone().fold(100., f64::min);
        let hi = vals.clone().fold(0., f64::max);
        let mean = vals.sum::<f64>() / n as f64;
        format!("Mín {lo:.0}%    Média {mean:.0}%    Máx {hi:.0}%")
    }
}
pub fn sample(
    values: [Option<f64>; 2],
    cpu: Option<String>,
    ram: Option<(f64, f64)>,
    disk: Vec<Volume>,
) {
    let mut d = DATA.lock().unwrap();
    d.record(values);
    d.cpu = cpu;
    d.ram = ram;
    d.disk = disk;
}
pub fn reset() {
    *DATA.lock().unwrap() = Dashboard::default()
}
unsafe fn graph(dc: HDC, d: &Dashboard, i: usize, r: RECT, color: u32) {
    let (x, y, w, h) = (r.left, r.top, r.right - r.left, r.bottom - r.top);
    if d.history.len() < 2 {
        if let Some(value) = d.history.back().and_then(|v| v[i]) {
            let thickness = px(9).min(h);
            let top = y + (h - thickness) / 2;
            let track = |len| rect(x, top, x + len, top + thickness);
            box_at(dc, track(w), edge(), edge(), 4);
            let used = (w as f64 * value.clamp(0., 100.) / 100.).round() as i32;
            if used > 0 {
                box_at(dc, track(used), color, color, 4);
            }
        }
        return;
    }
    for step in 0..=2 {
        let pos = y + step * h / 2;
        fill(dc, rect(x, pos, x + w, pos + 1), edge());
    }
    let pen = CreatePen(PS_SOLID, px(2), color);
    let old = SelectObject(dc, pen);
    let mut last = false;
    for (n, row) in d.history.iter().rev().enumerate() {
        let Some(v) = row[i] else {
            last = false;
            continue;
        };
        let a = x + w - (n as i32 * w / 59);
        let b = y + h - (v.clamp(0., 100.) * h as f64 / 100.) as i32;
        if last {
            LineTo(dc, a, b);
        } else {
            MoveToEx(dc, a, b, nil());
        }
        if n == 0 || !last {
            fill(dc, rect(a - px(2), b - px(2), a + px(2), b + px(2)), color);
        }
        last = true;
    }
    SelectObject(dc, old);
    DeleteObject(pen);
}
/// Small antialiased circular meter. No timer or background sampling.
/// Only used for a single observed value; missing readings never draw a zero.
unsafe fn meter(dc: HDC, r: RECT, value: f64, base: u32, color: u32) {
    use std::f64::consts::TAU;
    let n = (r.right - r.left).min(512);
    if n < 12 {
        return;
    }
    let mid = n as f64 / 2.;
    let radius = mid * 0.90;
    let weight = mid * 0.085;
    let angle = TAU * value.clamp(0., 100.) / 100.;
    let end = (angle.sin() * radius, -angle.cos() * radius);
    let track = surface::mix(base, color, 17);
    let mut pixels = Vec::with_capacity((n * n) as usize);
    for j in 0..n {
        let y = j as f64 + 0.5 - mid;
        for i in 0..n {
            let x = i as f64 + 0.5 - mid;
            let d = ((x * x + y * y).sqrt() - radius).abs();
            let mut c = base;
            if d < weight + 0.5 {
                let mut dist = d;
                if angle == 0. {
                    dist = weight + 1.;
                } else if x.atan2(-y).rem_euclid(TAU) > angle {
                    dist = x.hypot(y + radius).min((x - end.0).hypot(y - end.1));
                }
                let opacity = |delta: f64| ((weight + 0.5 - delta).clamp(0., 1.) * 100.) as u32;
                c = surface::mix(surface::mix(base, track, opacity(d)), color, opacity(dist));
            }
            pixels.push(c.swap_bytes() >> 8);
        }
    }
    let mut bmp: BITMAPINFO = std::mem::zeroed();
    bmp.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    bmp.bmiHeader.biWidth = n;
    bmp.bmiHeader.biHeight = -n;
    bmp.bmiHeader.biPlanes = 1;
    bmp.bmiHeader.biBitCount = 32;
    StretchDIBits(
        dc,
        r.left,
        r.top,
        r.right - r.left,
        r.bottom - r.top,
        0,
        0,
        n,
        n,
        pixels.as_ptr().cast(),
        &bmp,
        DIB_RGB_COLORS,
        SRCCOPY,
    );
}
pub unsafe fn paint(d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let data = DATA.lock().unwrap();
    let width = units(d.rcItem.right);
    let height = units(d.rcItem.bottom);
    let wide = width >= 1110;
    let col = if wide {
        (width - 24) / 3
    } else {
        (width - 12) / 2
    };
    let bottom = if wide { height } else { height - 67 };
    fill(dc, d.rcItem, bg());
    for i in 0..2 {
        let left = i as i32 * (col + 12);
        let area = |l, t, r, b| rect(px(left + l), px(t), px(left + r), px(b));
        let c = if i == 0 { accent() } else { alt() };
        let hc = navigation::contrast();
        let base = if hc {
            card()
        } else {
            surface::mix(card(), c, if navigation::light() { 5 } else { 6 })
        };
        box_at(
            dc,
            area(0, 0, col, bottom),
            base,
            if hc { edge() } else { base },
            20,
        );
        if !hc && data.history.len() == 1 && bottom >= 157 {
            if let Some(v) = data.history[0][i].filter(|v| v.is_finite()) {
                let diameter = (bottom - 58).min(col * 40 / 100).clamp(96, 159);
                let x = col - 17 - diameter;
                let y = (bottom - diameter) / 2;
                let ring = area(x, y, x + diameter, y + diameter);
                meter(dc, ring, v, base, c);
                text(
                    dc,
                    ring,
                    &format!("{v:.1}%"),
                    diameter / 5,
                    true,
                    ink(),
                    DT_CENTER,
                );
                let sub = if i == 0 {
                    data.cpu.clone()
                } else {
                    data.ram.map(|(a, b)| format!("{a:.1} GiB / {b:.1} GiB"))
                };
                let top = (bottom / 2 - 64).max(11);
                let face = surface::mix(base, c, 13);
                let badge = area(18, top, 58, top + 40);
                box_at(dc, badge, face, face, 20);
                glyph(dc, badge, if i == 0 { 0xe950 } else { 0xeda2 }, 20, c);
                let title = if col < 365 {
                    if i == 0 {
                        "CPU"
                    } else {
                        "RAM"
                    }
                } else if i == 0 {
                    "Processador (CPU)"
                } else {
                    "Memória (RAM)"
                };
                text(
                    dc,
                    area(18, top + 50, x - 4, top + 80),
                    &i18n::tr(title),
                    if col >= 365 { 19 } else { 18 },
                    true,
                    ink(),
                    DT_LEFT,
                );
                surface::wrap(
                    dc,
                    area(18, top + 84, x - 5, bottom - 8),
                    sub.as_deref().unwrap_or("-"),
                    14,
                    muted(),
                );
                continue;
            }
        }
        glyph(
            dc,
            area(13, 9, 34, 33),
            if i == 0 { 0xe950 } else { 0xeda2 },
            16,
            c,
        );
        text(
            dc,
            area(40, 9, col - 12, 33),
            &i18n::tr(if i == 0 {
                "Processador (CPU)"
            } else {
                "Memória (RAM)"
            }),
            15,
            true,
            ink(),
            DT_LEFT,
        );
        let value = data
            .history
            .back()
            .and_then(|r| r[i])
            .map_or_else(|| "—".into(), |v| format!("{v:.1}%"));
        text(
            dc,
            area(14, 33, col - 12, 69),
            &value,
            29,
            true,
            ink(),
            DT_LEFT,
        );
        let sub = if i == 0 {
            data.cpu.clone()
        } else {
            data.ram.map(|(a, b)| format!("{a:.1} GiB / {b:.1} GiB"))
        };
        let tall = bottom >= 161;
        if tall {
            text(
                dc,
                area(15, 68, col - 14, 88),
                sub.as_deref().unwrap_or("—"),
                13,
                false,
                muted(),
                DT_LEFT,
            );
        }
        let top = if tall { 96 } else { 72 };
        let single = data.history.len() == 1 && data.history[0][i].is_some();
        let caption = if single {
            if i == 0 {
                "Uso do processador"
            } else {
                "Memória em uso"
            }
            .to_owned()
        } else {
            data.summary(i)
        };
        graph(dc, &data, i, area(16, top, col - 17, bottom - 34), c);
        text(
            dc,
            area(15, bottom - 28, col - 10, bottom - 6),
            &i18n::tr(&caption),
            13,
            false,
            muted(),
            DT_LEFT,
        );
    }
    let (left, top) = if wide {
        (2 * (col + 12), 0)
    } else {
        (0, bottom + 11)
    };
    let region = |l, t, r, b| rect(px(left + l), px(top + t), px(left + r), px(top + b));
    let span = width - left;
    box_at(
        dc,
        region(0, 0, span, height - top),
        card(),
        if navigation::contrast() {
            edge()
        } else {
            card()
        },
        17,
    );
    let cap = if wide {
        ((height - 44) / 43).clamp(1, 5)
    } else {
        (span / 178).clamp(1, 4)
    };
    let count = (data.disk.len() as i32).min(cap);
    let label = i18n::tr("Armazenamento");
    if wide || count <= 1 {
        glyph(dc, region(12, 8, 34, 31), 0xeda2, 16, accent());
        text(
            dc,
            region(40, 8, span - 60, 31),
            &label,
            15,
            true,
            ink(),
            DT_LEFT,
        );
    }
    if count == 0 {
        text(
            dc,
            region(20, 8, span - 16, 31),
            "—",
            16,
            true,
            muted(),
            DT_RIGHT,
        );
        return;
    }
    let more = data.disk.len() as i32 - count;
    if more > 0 {
        text(
            dc,
            region(span - 51, 8, span - 12, 31),
            &format!("+{more}"),
            13,
            true,
            muted(),
            DT_RIGHT,
        );
    }
    for (i, v) in data.disk.iter().take(count as usize).enumerate() {
        let i = i as i32;
        let step = (span - if more > 0 && !wide { 47 } else { 0 }) / count;
        let l = if wide { 16 } else { step * i + 16 };
        let r = if wide { span - 16 } else { step * (i + 1) - 16 };
        let y = if wide {
            38 + i * ((height - 40) / count).min(74)
        } else {
            6
        };
        let ratio = (1. - v.free / v.total).clamp(0., 1.);
        let low = v.free / v.total < 0.10;
        let color = if low && !navigation::contrast() {
            surface::tone(0xaaa2ff, 0x4331ad)
        } else {
            accent()
        };
        let drive = if low && (wide && count > 1 || !wide && count == 1) {
            format!("{}:  {}", v.letter, i18n::tr("Pouco espaço"))
        } else if low && !wide {
            format!("{}: !", v.letter)
        } else {
            format!("{}:", v.letter)
        };
        let stats = if count == 1 || wide {
            format!("{:.1} GiB livres de {:.1} GiB", v.free, v.total)
        } else {
            format!("{:.1} GiB livres", v.free)
        };
        text(
            dc,
            region(l + if count == 1 && !wide { 162 } else { 0 }, y, r, y + 24),
            &drive,
            15,
            true,
            color,
            DT_LEFT,
        );
        text(
            dc,
            region(
                l + if count == 1 && !wide {
                    195
                } else if low {
                    32
                } else {
                    24
                },
                y,
                r,
                y + 24,
            ),
            &i18n::tr(&stats),
            13,
            false,
            ink(),
            DT_RIGHT,
        );
        let track = y + 29;
        box_at(dc, region(l, track, r, track + 6), edge(), edge(), 3);
        let used = ((r - l) as f64 * ratio).round() as i32;
        if used > 0 {
            box_at(dc, region(l, track, l + used, track + 6), color, color, 3);
        }
        if wide && count == 1 {
            text(
                dc,
                region(l, track + 20, r, track + 62),
                &format!("{:.1}%", ratio * 100.),
                29,
                true,
                ink(),
                DT_LEFT,
            );
            text(
                dc,
                region(l, track + 62, r, track + 84),
                &i18n::tr(if low {
                    "Pouco espaço"
                } else {
                    "Espaço ocupado"
                }),
                14,
                false,
                muted(),
                DT_LEFT,
            );
        }
    }
}
#[test]
fn missing_samples_are_not_zero() {
    let mut d = Dashboard::default();
    for _ in 0..62 {
        d.record([Some(25.), None]);
    }
    d.record([None, Some(0.)]);
    assert_eq!(d.history.len(), 60);
    assert_eq!(d.summary(0), "Mín 25%    Média 25%    Máx 25%");
    assert_eq!(d.summary(1), "Mín 0%    Média 0%    Máx 0%");
    assert_eq!(Dashboard::default().summary(1), "—");
}
