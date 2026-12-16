use super::*;
use std::collections::VecDeque;
static SAMPLES: Mutex<VecDeque<[Option<f64>; 2]>> = Mutex::new(VecDeque::new());
pub fn sample(cpu: Option<f64>, ram: Option<f64>) {
    let mut values = SAMPLES.lock().unwrap();
    if values.len() >= 60 {
        values.pop_front();
    }
    values.push_back([cpu, ram]);
}
unsafe fn fill(dc: HDC, x: i32, y: i32, r: i32, b: i32, color: u32) {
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
}
unsafe fn label(dc: HDC, x: i32, y: i32, s: &str, size: i32, color: u32) {
    let f = font(size, true);
    let prev = SelectObject(dc, f);
    SetTextColor(dc, color);
    let t = w(s);
    TextOutW(dc, x, y, t.as_ptr(), t.len() as i32 - 1);
    SelectObject(dc, prev);
    DeleteObject(f);
}
pub unsafe fn paint(d: &DRAWITEMSTRUCT) {
    let dc = d.hDC;
    let width = d.rcItem.right;
    let history = SAMPLES.lock().unwrap();
    SetBkMode(dc, TRANSPARENT as i32);
    fill(dc, 0, 0, width, 120, navigation::bg());
    for i in 0..2 {
        let left = i as i32 * ((width + 12) / 2);
        let right = left + (width - 12) / 2;
        let color = if i == 0 {
            navigation::accent()
        } else {
            navigation::alt()
        };
        fill(dc, left, 0, right, 120, navigation::card());
        label(
            dc,
            left + 16,
            10,
            if i == 0 { "CPU" } else { "MEMÓRIA" },
            14,
            color,
        );
        let value = history
            .back()
            .and_then(|x| x[i])
            .map_or_else(|| "—".to_owned(), |n| format!("{n:.1}%"));
        label(dc, left + 14, 32, &value, 29, navigation::ink());
        let vals: Vec<_> = history.iter().filter_map(|s| s[i]).collect();
        if !vals.is_empty() {
            let avg = vals.iter().sum::<f64>() / vals.len() as f64;
            let lo = vals.iter().copied().fold(100., f64::min);
            let hi = vals.iter().copied().fold(0., f64::max);
            label(
                dc,
                left + 16,
                89,
                &format!("Mín {lo:.0}%     Média {avg:.0}%     Máx {hi:.0}%"),
                14,
                navigation::ink(),
            );
        }
        let start = left + 122;
        let step = (right - start - 15) as f64 / 60.;
        for (n, v) in history.iter().rev().enumerate() {
            if let Some(num) = v[i] {
                let x = right - 15 - (step * n as f64) as i32;
                fill(
                    dc,
                    x - (step as i32 - 1).max(2),
                    73 - (num * 0.57) as i32,
                    x,
                    75,
                    color,
                );
            }
        }
        fill(dc, start, 76, right - 15, 77, 0x534c43);
    }
}

pub fn reset() {
    SAMPLES.lock().unwrap().clear()
}
