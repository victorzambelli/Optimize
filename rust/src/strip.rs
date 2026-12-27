//! Second row of actions, chosen by the panel in use. Each action keeps its own
//! MENU entry and is shown inside the panel to which it belongs.
use super::*;
use std::{ops::RangeInclusive, path::Path, sync::atomic::Ordering::Relaxed};

pub const FIELD: i32 = 90;
pub const BUTTONS: RangeInclusive<usize> = 91..=96;

/// Panel that hosts an action. Older ids are panels of their own.
fn home(id: usize) -> usize {
    match id {
        49..=51 => 1,
        52..=56 => 4,
        57..=59 => 10,
        60 | 61 => 9,
        62..=64 => 11,
        65 | 66 => 12,
        67 => 0,
        68 => 8,
        70..=73 => PREFS,
        _ => id,
    }
}
/// Window state translated to the panel that must be drawn.
pub fn view(state: isize) -> usize {
    match state.unsigned_abs() {
        0 => 0,
        n => home(n - 1) + 1,
    }
}
fn actions(current: usize) -> (&'static str, &'static [usize]) {
    match current.wrapping_sub(1) {
        0 | 16 => ("", &[67]),
        1 => ("Filtro: .ext ou nome", &[49, 50, 51]),
        4 | 32 | 33 | 39 | 40 => ("", &[52, 53, 54, 55, 56]),
        8 => ("", &[68]),
        9 | 36 => ("Número do plano", &[60, 61]),
        10 | 28..=31 | 44..=47 => ("", &[57, 58, 59]),
        11 => ("Servidor ou IP", &[62, 63, 64]),
        12 | 38 => ("", &[65, 66]),
        PREFS => ("Nome do módulo", &[70, 71, 72, 73]),
        _ => ("", &[]),
    }
}
fn action(current: usize, control: usize) -> Option<usize> {
    actions(current).1.get(control.checked_sub(91)?).copied()
}
pub fn is_protected(current: usize, control: usize) -> bool {
    action(current, control).is_some_and(protected)
}
pub fn name(current: usize, control: usize) -> &'static str {
    action(current, control).map_or("", |id| MENU[id])
}
pub unsafe fn create(h: HWND, normal: HFONT, small: HFONT) {
    let style = WS_TABSTOP | ES_AUTOHSCROLL as u32;
    control(h, FIELD, "EDIT", "", style, [0, 0, 100, 30], normal);
    SendMessageW(GetDlgItem(h, FIELD), EM_SETLIMITTEXT, 256, 0);
    for id in BUTTONS {
        let style = WS_TABSTOP | BS_OWNERDRAW as u32;
        control(h, id as i32, "BUTTON", "", style, [0, 0, 100, 30], small);
    }
    text_size(h);
}
pub unsafe fn text(h: HWND) -> String {
    let mut buf = [0u16; 257];
    let n = GetWindowTextW(GetDlgItem(h, FIELD), buf.as_mut_ptr(), 257);
    String::from_utf16_lossy(&buf[..n as usize])
        .trim()
        .to_owned()
}
/// Places the row at `top` and returns where the report starts.
pub unsafe fn layout(h: HWND, current: usize, left: i32, width: i32, top: i32) -> i32 {
    static SHOWN: Mutex<usize> = Mutex::new(0);
    let (hint, list) = actions(current);
    {
        // The field has another meaning in each panel.
        let mut shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner());
        if *shown != current {
            *shown = current;
            SetWindowTextW(GetDlgItem(h, FIELD), w("").as_ptr());
            hint::set(GetDlgItem(h, FIELD), &i18n::tr(hint));
            for id in BUTTONS {
                SetWindowTextW(
                    GetDlgItem(h, id as i32),
                    w(&i18n::tr(name(current, id))).as_ptr(),
                );
            }
        }
    }
    use surface::place;
    let n = list.len() as i32;
    let with_field = !hint.is_empty();
    let stack = with_field && width < n * 136 + 176;
    let tools = if with_field && !stack {
        (n * 153).min(width - 172)
    } else {
        width
    };
    let indent = width - tools;
    if with_field {
        place(
            h,
            FIELD,
            left + 7,
            top + 7,
            if stack { width - 14 } else { indent - 24 },
            20,
        );
    } else {
        ShowWindow(GetDlgItem(h, FIELD), SW_HIDE);
    }
    let mut y = top + if stack { 44 } else { 0 };
    let columns = if n > 3 && tools / n < 124 {
        (n + 1) / 2
    } else {
        n.max(1)
    };
    let step = if n <= 1 { 193 } else { (tools + 8) / columns };
    for (i, id) in BUTTONS.enumerate() {
        let i = i as i32;
        if i < n {
            if i != 0 && i % columns == 0 {
                y += 41;
            }
            place(
                h,
                id as i32,
                left + indent + (i % columns) * step,
                y,
                step - 8,
                33,
            );
        } else {
            ShowWindow(GetDlgItem(h, id as i32), SW_HIDE);
        }
    }
    if n == 0 {
        top
    } else {
        y + 41
    }
}

fn pid(path: &str) -> u32 {
    path.trim().parse().unwrap_or(0)
}
fn level(id: usize) -> apps::Level {
    match id {
        53 => apps::Level::Low,
        54 => apps::Level::Normal,
        _ => apps::Level::High,
    }
}
/// None: no question. Some(None): refused. Some(Some(text)): ask first.
pub unsafe fn question(h: HWND, id: usize, path: &str) -> Option<Option<String>> {
    match id {
        52 => Some(apps::restart_question(pid(path))),
        53..=55 => Some(apps::priority_question(pid(path), level(id))),
        61 => Some(power::question(&text(h))),
        _ => None,
    }
}
pub fn refusal(id: usize, path: &str) -> &'static str {
    match id {
        61 => "Informe o número de um plano que não esteja ativo.",
        _ => apps::refusal(pid(path), id == 52),
    }
}
pub fn owns(id: usize) -> bool {
    matches!(id, 49 | 51..=56 | 61..=63 | 65 | 68)
}
pub fn run(id: usize, path: &Path, extra: &str, owner: usize) -> String {
    let stop = || storage::CANCEL.load(Relaxed);
    let target = path.to_string_lossy();
    match id {
        49 => space::report(path, extra),
        51 => {
            let system = windows_dir();
            let drive = [&*target, &*system.to_string_lossy()]
                .iter()
                .filter(|p| p.get(1..3) == Some(":\\"))
                .find_map(|p| p.chars().next())
                .unwrap_or('C');
            broker::ask(owner, &format!("ntfs:{}", drive.to_ascii_uppercase()))
        }
        52 => apps::restart(pid(&target)),
        53..=55 => apps::priority(pid(&target), level(id)),
        56 => signature::running(&stop),
        61 => power::apply(extra),
        62 => nettest::connection(extra, &stop),
        63 => annotate(&broker::ask(owner, "net"), &process::names()),
        65 => gpu::report(&stop),
        68 => broker::ask(owner, "smart"),
        _ => String::new(),
    }
}

unsafe fn text_size(h: HWND) {
    let field = GetDlgItem(h, 12);
    let size = surface::px(if prefs::get().large { 22 } else { 16 });
    let old = SendMessageW(field, WM_GETFONT, 0, 0);
    SendMessageW(field, WM_SETFONT, font(size, false) as usize, 1);
    DeleteObject(old as HGDIOBJ);
}
/// Module by its visible name, in either language and without accents.
fn module(name: &str) -> Option<usize> {
    let key = navigation::fold(name.trim());
    let matches = |i: &usize| {
        [MENU[*i], &i18n::english(MENU[*i])]
            .iter()
            .any(|n| navigation::fold(n) == key)
    };
    ORDER
        .into_iter()
        .find(matches)
        .filter(|i| prefs::can_hide(*i))
}
pub unsafe fn click(h: HWND, control: usize) {
    let state = GetWindowLongPtrW(h, GWLP_USERDATA);
    let Some(id) = action(view(state), control) else {
        return;
    };
    if state <= 0 {
        set(h, 19, "Aguarde a conclusão da operação atual.");
        return;
    }
    let saved = match id {
        50 => {
            let mut buf = vec![0u16; 32768];
            let n = GetWindowTextW(GetDlgItem(h, 11), buf.as_mut_ptr(), 32768);
            let path = String::from_utf16_lossy(&buf[..n as usize]);
            let result = space::reveal(Path::new(path.trim().trim_matches('"')));
            set(h, 19, result.lines().next().unwrap_or(""));
            return;
        }
        67 => {
            let result = widget::toggle();
            set(
                h,
                19,
                match &result {
                    Ok(true) => "Widget aberto. Arraste para mover, botão direito para fechar.",
                    Ok(false) => "Widget fechado.",
                    Err(e) => e,
                },
            );
            return;
        }
        70 => {
            let saved = prefs::edit(|p| p.english = !p.english);
            i18n::relabel(h);
            let current = view(GetWindowLongPtrW(h, GWLP_USERDATA));
            hint::set(GetDlgItem(h, FIELD), &i18n::tr(actions(current).0));
            saved
        }
        71 => {
            let Some(module) = module(&text(h)) else {
                set(h, 19, "Digite o nome de um módulo do menu. Visão geral e Preferências ficam sempre visíveis.");
                return;
            };
            prefs::edit(|p| {
                if !p.hidden.remove(&module) {
                    p.hidden.insert(module);
                }
            })
        }
        72 => prefs::edit(|p| p.hidden.clear()),
        73 => {
            let saved = prefs::edit(|p| p.large = !p.large);
            text_size(h);
            saved
        }
        _ => return start(h, id),
    };
    navigation::arrange(h);
    start(h, PREFS);
    if let Err(e) = saved {
        set(
            h,
            19,
            &format!("Vale só nesta sessão. Não foi possível salvar: {e}"),
        );
    }
}
pub fn preferences() -> String {
    let p = prefs::get();
    facts::stage([
        (
            "Idioma",
            if p.english { "English" } else { "Português" }.into(),
        ),
        ("Tema", if p.light { "Claro" } else { "Escuro" }.into()),
        (
            "Módulos visíveis",
            format!("{} / {}", ORDER.len() - p.hidden.len(), ORDER.len()),
        ),
    ]);
    let yes = |b| if b { "sim" } else { "não" };
    let mut out = format!(
        "PREFERÊNCIAS\n\nIdioma   {}\nTema   {}\nCor de destaque   {} de 4\nTexto maior nos relatórios   {}\nWidget ao abrir   {}\nGrupos de limpeza lembrados   {}\n\nTema e Cor ficam no rodapé do menu. O alto contraste do Windows é seguido automaticamente.\nOcultar módulo alterna a visibilidade. A busca encontra também os módulos ocultos.\n\nMÓDULOS\n",
        if p.english { "English" } else { "Português" },
        if p.light { "claro" } else { "escuro" },
        p.color + 1,
        yes(p.large),
        yes(p.widget),
        p.clean.as_ref().map_or("padrão".into(), |c| c.len().to_string()),
    );
    for i in ORDER {
        let status = if p.hidden.contains(&i) {
            "oculto"
        } else {
            "visível"
        };
        out.push_str(&format!("{}   •   {status}\n", MENU[i]));
    }
    out
}

#[test]
fn every_action_has_one_reachable_place() {
    for id in 49..MENU.len() {
        if id == PREFS {
            continue;
        }
        let panel = view(id as isize + 1);
        let (_, list) = actions(panel);
        assert!(list.contains(&id), "{}", MENU[id]);
        assert!(list.len() <= BUTTONS.count());
        assert!(ORDER.contains(&(panel - 1)));
        let at = 91 + list.iter().position(|i| *i == id).unwrap();
        assert_eq!(name(panel, at), MENU[id]);
    }
    assert_eq!(view(0), 0);
    assert_eq!(view(-5), 5);
    assert_eq!(name(3, 91), "");
}
#[test]
fn modules_by_name() {
    assert_eq!(module(" inicializacao "), Some(5));
    assert_eq!(module("Network"), Some(11));
    for fixed in ["Visão geral", "Preferências", "Detalhar espaço", ""] {
        assert_eq!(module(fixed), None);
    }
}
