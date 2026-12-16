#![windows_subsystem = "windows"]
mod apps;
mod audit;
mod autoruns;
mod bench;
mod chart;
mod cleaner;
mod diagnostics;
mod diskbench;
mod duplicates;
mod export;
mod hardware;
mod locks;
mod maintenance;
mod navigation;
mod network;
mod nvme;
mod process;
mod sensors;
mod signature;
mod software;
mod startup;
mod storage;
mod transfer;
mod tray;
mod treemap;
mod vault;
use std::{path::PathBuf, ptr::null_mut as nil, sync::Mutex};
use vault::login;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, WindowsAndMessaging::*},
};
const MENU: [&str; 41] = [
    "Visão geral",
    "Explorar pasta",
    "Registrar snapshot",
    "Smart Cleaner",
    "Processos",
    "Inicialização",
    "Mapa de espaço",
    "Duplicados",
    "Saúde dos discos",
    "Sistema",
    "Manutenção",
    "Rede",
    "Benchmark",
    "Verificar arquivo",
    "Isolar cache",
    "Restaurar cache",
    "Sensores",
    "Serviços e tarefas",
    "Cópia verificada",
    "Buscar arquivos",
    "Quarentena",
    "Comparar pastas",
    "Prévia do lote",
    "Isolar lote",
    "Desfazer lote",
    "Revisar exclusão",
    "Excluir item",
    "Histórico",
    "Verificar SFC",
    "Verificar DISM",
    "Reparar SFC",
    "Reparar DISM",
    "Assinatura digital",
    "Arquivo em uso",
    "Revisar atalho",
    "Aplicar alteração",
    "Programas e drivers",
    "Caches extras",
    "Comparar discos",
    "Revisar aplicativo",
    "Solicitar saída",
];
const ORDER: [usize; 22] = [
    0, 16, 9, 8, 11, 4, 5, 17, 10, 1, 19, 21, 6, 7, 2, 3, 18, 20, 13, 14, 15, 12,
];
static RESULT: Mutex<Option<String>> = Mutex::new(None);
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn run(id: usize, path: PathBuf) -> String {
    match id {
        36 => software::report(),
        37 => cleaner::custom(),
        39 | 40 => {
            let pid = path.to_string_lossy().parse().unwrap_or(0);
            if id == 39 {
                apps::preview(pid)
            } else {
                apps::close(pid)
            }
        }
        0 => hardware::report(),
        1 => storage::explore(&path),
        2 => match std::env::var_os("LOCALAPPDATA") {
            Some(p) => storage::report(&path, &PathBuf::from(p).join("Optimize4").join("History")),
            None => "Histórico local indisponível.".into(),
        },
        3 => cleaner::report(),
        4 => process::report(),
        5 => format!("{}{}", login::inventory(), startup::report()),
        34 | 35 => login::operation(&path.to_string_lossy(), id == 35),
        6 => treemap::show(&path),
        7 => duplicates::report(&path),
        8 => format!("{}\n{}", nvme::report(), diagnostics::disk()),
        9 => diagnostics::system(),
        10 => diagnostics::maintenance(),
        11 => annotate(&network::report(), &process::names()),
        12 => bench::report(),
        13 => vault::preview(&path),
        14 => vault::quarantine(&path),
        15 => vault::restore(&path),
        16 => sensors::report(),
        17 => autoruns::report(),
        20 => vault::list(),
        22 => vault::plan(),

        24 => vault::apply(true, 0),
        25 => vault::deletion(&path, false),
        26 => vault::deletion(&path, true),
        27 => audit::report(),
        32 | 33 => {
            let target = if let Ok(pid) = path.to_string_lossy().parse::<u32>() {
                match process::image(pid) {
                    Ok(p) => p,
                    Err(e) => return format!("PID {pid} indisponível. {e}"),
                }
            } else {
                path
            };
            if id == 32 {
                signature::report(&target)
            } else {
                locks::report(&target)
            }
        }
        _ => String::new(),
    }
}
unsafe fn set(h: HWND, id: i32, s: &str) {
    SetWindowTextW(
        GetDlgItem(h, id),
        w(&s.replace("\r\n", "\n").replace('\n', "\r\n")).as_ptr(),
    );
}

fn annotate(s: &str, names: &std::collections::BTreeMap<u32, String>) -> String {
    let mut out = String::with_capacity(s.len());
    for line in s.lines() {
        let owner = line
            .trim_start()
            .strip_prefix("PID ")
            .and_then(|t| t.split_whitespace().next())
            .and_then(|n| n.parse::<u32>().ok())
            .and_then(|pid| names.get(&pid));
        if let Some(name) = owner {
            out.push_str(name);
            out.push_str("    ")
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}
const RATES: [u32; 4] = [2, 5, 10, 30];
static LIVE: Mutex<String> = Mutex::new(String::new());
fn filtered(text: &str, query: &str) -> String {
    let key = query.trim().to_lowercase();
    if key.is_empty() {
        return text.to_owned();
    }
    let rows: Vec<_> = text
        .lines()
        .filter(|line| line.to_lowercase().contains(&key))
        .collect();
    format!("{} linhas encontradas\n\n{}", rows.len(), rows.join("\n"))
}
unsafe fn render_live(h: HWND) {
    let mut buf = [0u16; 257];
    let len = GetWindowTextW(GetDlgItem(h, 39), buf.as_mut_ptr(), 257);
    let query = String::from_utf16_lossy(&buf[..len as usize]);
    let report = if GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs() == 5 {
        process::filters::apply(&query)
    } else {
        None
    }
    .unwrap_or_else(|| filtered(&LIVE.lock().unwrap(), &query));
    let field = GetDlgItem(h, 12);
    let scroll = SendMessageW(field, EM_GETFIRSTVISIBLELINE, 0, 0);
    set(h, 12, &format!("\n{report}"));
    if query.is_empty() {
        SendMessageW(field, EM_LINESCROLL, 0, scroll);
    }
}
#[test]
fn matches_owner_and_unicode() {
    let report = annotate(
        "TCP\nPID 123  :80\nPID 1234  :20",
        &[(123, "Aplicação.exe".into())].into(),
    );
    assert!(filtered(&report, "APLICAÇÃO").contains("PID 123 "));
    assert!(!filtered(&report, "exe").contains("1234"));
    assert_eq!(filtered(&report, ""), report);
}
unsafe fn start(h: HWND, id: usize) {
    if GetWindowLongPtrW(h, GWLP_USERDATA) < 0 {
        return;
    }
    let same = GetWindowLongPtrW(h, GWLP_USERDATA) == id as isize + 1;
    if !same {
        LIVE.lock().unwrap().clear();
        set(h, 39, "");
    }
    let mut b = vec![0u16; 32768];
    let n = GetWindowTextW(
        GetDlgItem(
            h,
            if matches!(id, 32 | 33 | 39 | 40) {
                62
            } else if matches!(id, 34 | 35) {
                66
            } else {
                11
            },
        ),
        b.as_mut_ptr(),
        32768,
    );
    let path = PathBuf::from(
        String::from_utf16_lossy(&b[..n as usize])
            .trim()
            .trim_matches('"'),
    );
    if matches!(id, 1 | 2 | 6 | 7 | 13..=15) && !path.is_absolute() {
        set(
            h,
            12,
            "Informe o caminho completo local da pasta ou do arquivo de cache.",
        );
        return;
    }
    let mut dest = None;
    let mut mask = 0u16;
    if id == 22 {
        for i in 0..12 {
            SendMessageW(GetDlgItem(h, 50 + i), BM_SETCHECK, 0, 0);
        }
    }
    if matches!(id, 1 | 2 | 19 | 21) {
        storage::CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    if matches!(id, 14 | 15 | 18 | 23 | 24 | 26 | 30 | 31 | 35 | 40)
        && SendMessageW(GetDlgItem(h, 21), BM_GETCHECK, 0, 0) == 1
    {
        set(
            h,
            19,
            "Proteção ativa. Desmarque Bloquear alterações para esta operação.",
        );
        return;
    }
    if id == 18
        && MessageBoxW(
            h,
            w(&format!(
                "Copiar {}? O novo arquivo herdará as permissões da pasta de destino.",
                path.display()
            ))
            .as_ptr(),
            w("Cópia verificada").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2,
        ) != IDYES
    {
        return;
    }
    if id == 18 {
        if !path.is_absolute() || path.file_name().is_none() {
            set(h, 19, "Cole o caminho completo de um arquivo de origem.");
            return;
        }
        use windows_sys::Win32::UI::Controls::Dialogs::*;
        let title = w("Novo arquivo • A cópia herdará as permissões do destino");
        let mut name = [0u16; 1024];
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: h,
            lpstrTitle: title.as_ptr(),
            lpstrFile: name.as_mut_ptr(),
            nMaxFile: 1024,
            Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER,
            ..std::mem::zeroed()
        };
        if GetSaveFileNameW(&mut dialog) == 0 {
            return;
        }
        dest = Some(PathBuf::from(String::from_utf16_lossy(
            &name[..name.iter().position(|&c| c == 0).unwrap_or(0)],
        )));
    }
    if matches!(id, 28..=31) {
        if MessageBoxW(
            h,
            w(&maintenance::prompt(id)).as_ptr(),
            w("Optimize • Manutenção do Windows").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
    }
    if id == 40 {
        let pid = path.to_string_lossy().parse().unwrap_or(0);
        let Some(msg) = apps::question(pid).filter(|_| GetWindowLongPtrW(h, GWLP_USERDATA) == 40)
        else {
            set(h, 19, "Revise novamente o PID do aplicativo.");
            return;
        };
        if MessageBoxW(
            h,
            w(&msg).as_ptr(),
            w("Optimize • Solicitar saída").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
        {
            return;
        }
    }
    if id == 35 {
        let Some(msg) = login::confirm(&path.to_string_lossy())
            .filter(|_| GetWindowLongPtrW(h, GWLP_USERDATA) == 35)
        else {
            set(h, 19, "Revise o atalho antes de confirmar.");
            return;
        };
        if MessageBoxW(
            h,
            w(&msg).as_ptr(),
            w("Optimize • Inicialização").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
        {
            return;
        }
    }
    if id == 26 {
        if GetWindowLongPtrW(h, GWLP_USERDATA) != 26 || !vault::ready(&path) {
            set(
                h,
                19,
                "Revise primeiro este item da quarentena. A prévia dura 60 segundos.",
            );
            return;
        }
        let msg=format!("Apagar definitivamente a cópia isolada de {}?\n\nEsta ação não pode ser desfeita. O arquivo no caminho original será preservado.",path.display());
        if MessageBoxW(
            h,
            w(&msg).as_ptr(),
            w("Optimize • Exclusão definitiva").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
    }
    if matches!(id, 23 | 24) {
        let undo = id == 24;
        let n = vault::count(undo);
        if n == 0 || (!undo && GetWindowLongPtrW(h, GWLP_USERDATA) != 23) {
            set(
                h,
                19,
                if undo {
                    "Nenhum lote desta sessão para restaurar."
                } else {
                    "Refaça a prévia do lote antes de confirmar."
                },
            );
            return;
        }
        if !undo {
            for i in 0..n {
                if SendMessageW(GetDlgItem(h, 50 + i as i32), BM_GETCHECK, 0, 0) == 1 {
                    mask |= 1 << i;
                }
            }
        }
        let Some(names) = vault::confirmation(undo, mask) else {
            set(h, 19, "Marque pelo menos um item de uma prévia válida.");
            return;
        };
        let msg=format!("{} • {} arquivo(s)\n\n{}\n\nContinuar? A operação não libera espaço. Itens alterados ou em uso serão ignorados.",MENU[id],names.lines().count(),names);
        if MessageBoxW(
            h,
            w(&msg).as_ptr(),
            w("Optimize").as_ptr(),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
        {
            return;
        }
    }
    if matches!(id, 14 | 15) {
        let question=format!("{}?\n\n{}\n\nA ação renomeia um arquivo no cache. O isolamento move o arquivo para a quarentena local. A restauração depende de o nome original continuar livre.",MENU[id],path.display());
        if MessageBoxW(
            h,
            w(&question).as_ptr(),
            w("Optimize • Confirmar alteração").as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
    }
    if id != 2 && SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
        tray::stop(h);
    }
    set(h, 16, MENU[id]);
    if matches!(id, 14 | 15 | 18 | 23 | 24 | 26 | 30 | 31 | 35 | 40) {
        SendMessageW(GetDlgItem(h, 21), BM_SETCHECK, 1, 0);
    }

    SetWindowLongPtrW(h, GWLP_USERDATA, -(id as isize + 1));
    layout(h);
    for i in 101..=122 {
        InvalidateRect(GetDlgItem(h, i), nil(), 0);
    }
    set(
        h,
        19,
        match id {
            21=>"Cole o segundo caminho no campo abaixo da pasta principal.",22=>"Marque os números desejados, desbloqueie as alterações e escolha Isolar lote.",23..=24=>"Desfazer lote restaura o último lote desta sessão. Itens anteriores ficam em Quarentena.",19 => "Exemplo de busca por nome, MiB e idade    .zip min:100 dias:30",
            20|25|26=>"Cole o caminho original. Revise um item antes de autorizar a exclusão.",
13..=15 => "Informe o caminho original do arquivo. Verifique antes de isolar.",
            12|38 => "Para comparar, informe duas pastas locais. Teste temporário de 8 MiB por pasta.",

            4=>"RAM>=512 GPU>=5 escrita>=1 ordem:ram  •  MiB, %, MiB/s  •  ? mostra ajuda",
0 | 11 | 16 => "Ao vivo atualiza apenas esta tela. CSV e JSON exportam as linhas filtradas.",
            2 => "Repita na mesma pasta para comparar. Histórico salvo em LocalAppData.",
            6 => "Feche a janela do mapa para voltar ao painel.",
            _ => "CSV e JSON exportam as linhas do relatório.",
        },
    );
    if !same || !matches!(id, 0 | 4 | 11 | 16) {
        set(h, 12, "Aguarde…");
    }
    let n = GetWindowTextW(
        GetDlgItem(h, if matches!(id, 21 | 38) { 29 } else { 24 }),
        b.as_mut_ptr(),
        32768,
    );
    let query = String::from_utf16_lossy(&b[..n as usize]);
    if matches!(id, 28..=31) {
        set(h,12,"Aguardando o Windows. Confira a solicitação de administrador e a janela do utilitário.");
    }
    let handle = h as usize;
    std::thread::spawn(move || {
        let mut s = match dest {
            None if id == 23 => vault::apply(false, mask),
            None if matches!(id, 28..=31) => maintenance::launch(id, handle),
            Some(target) => transfer::copy(&path, &target),
            None if id == 38 => {
                diskbench::compare(&path, std::path::Path::new(query.trim().trim_matches('"')))
            }
            None if id == 21 => {
                storage::compare(&path, std::path::Path::new(query.trim().trim_matches('"')))
            }
            None if id == 19 => storage::search(&path, &query),
            None => run(id, path),
        };
        if matches!(
            id,
            2 | 10 | 12 | 14 | 15 | 18 | 23 | 24 | 26 | 28..=31 | 35 | 40
        ) {
            if let Err(reason) = audit::record(MENU[id], &s) {
                s.push_str(&format!("\n\nHistórico não atualizado. {reason}"));
            }
        }
        *RESULT.lock().unwrap() = Some(s);
        PostMessageW(handle as HWND, WM_APP, 0, 0);
    });
}
unsafe fn font(size: i32, bold: bool) -> HFONT {
    CreateFontW(
        -size,
        0,
        0,
        0,
        if bold { 650 } else { 400 },
        0,
        0,
        0,
        1,
        0,
        0,
        5,
        0,
        w("Segoe UI").as_ptr(),
    )
}
unsafe fn control(h: HWND, id: i32, class: &str, label: &str, style: u32, r: [i32; 4], f: HFONT) {
    let child = CreateWindowExW(
        0,
        w(class).as_ptr(),
        w(label).as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        r[0],
        r[1],
        r[2],
        r[3],
        h,
        id as HMENU,
        GetModuleHandleW(nil()),
        nil(),
    );
    SendMessageW(child, WM_SETFONT, f as usize, 1);
}
unsafe fn layout(h: HWND) {
    let mut r: RECT = std::mem::zeroed();
    GetClientRect(h, &mut r);
    let width = r.right - 260;
    let current = GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs();
    let dashboard = current == 1;
    let live = matches!(current, 1 | 5 | 12 | 17);
    for id in [10, 11, 21] {
        ShowWindow(
            GetDlgItem(h, id),
            if live || matches!(current, 33 | 34) {
                SW_HIDE
            } else {
                SW_SHOWNA
            },
        );
    }
    for id in 38..=42 {
        ShowWindow(GetDlgItem(h, id), if live { SW_SHOWNA } else { SW_HIDE });
    }
    MoveWindow(GetDlgItem(h, 38), 238, 62, width - 300, 22, 1);
    MoveWindow(GetDlgItem(h, 39), 238, 86, width - 280, 29, 1);
    MoveWindow(GetDlgItem(h, 40), 238 + width - 270, 85, 118, 200, 1);
    MoveWindow(GetDlgItem(h, 41), 238 + width - 142, 85, 142, 30, 1);
    MoveWindow(GetDlgItem(h, 42), 238 + width - 270, 62, 260, 22, 1);
    ShowWindow(
        GetDlgItem(h, 23),
        if current == 3 { SW_SHOWNA } else { SW_HIDE },
    );
    ShowWindow(
        GetDlgItem(h, 15),
        if matches!(current, 1 | 5 | 12 | 17) {
            SW_SHOWNA
        } else {
            SW_HIDE
        },
    );
    MoveWindow(GetDlgItem(h, 23), 238 + width - 289, 20, 145, 30, 1);
    let busy = matches!(
        GetWindowLongPtrW(h, GWLP_USERDATA),
        -2 | -3 | -20 | -22 | -13 | -39
    );
    ShowWindow(
        GetDlgItem(h, 14),
        if busy || live || matches!(current, 33 | 34) {
            SW_HIDE
        } else {
            SW_SHOWNA
        },
    );
    ShowWindow(GetDlgItem(h, 22), if busy { SW_SHOWNA } else { SW_HIDE });
    MoveWindow(GetDlgItem(h, 22), 238 + width - 100, 86, 100, 29, 1);
    ShowWindow(
        GetDlgItem(h, 20),
        if dashboard { SW_SHOWNA } else { SW_HIDE },
    );
    MoveWindow(GetDlgItem(h, 20), 238, 130, width, 120, 1);
    MoveWindow(GetDlgItem(h, 21), 238 + width - 180, 58, 180, 25, 1);
    MoveWindow(GetDlgItem(h, 11), 238, 86, width - 110, 29, 1);
    MoveWindow(GetDlgItem(h, 14), 238 + width - 100, 86, 100, 29, 1);
    for id in [24, 25] {
        ShowWindow(
            GetDlgItem(h, id),
            if current == 20 { SW_SHOWNA } else { SW_HIDE },
        );
    }
    MoveWindow(GetDlgItem(h, 24), 238, 130, width - 110, 29, 1);
    MoveWindow(GetDlgItem(h, 25), 238 + width - 100, 130, 100, 29, 1);
    for id in [29, 30] {
        ShowWindow(
            GetDlgItem(h, id),
            if current == 22 || (id == 29 && matches!(current, 13 | 39)) {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
    }
    MoveWindow(GetDlgItem(h, 29), 238, 130, width - 119, 30, 1);
    MoveWindow(GetDlgItem(h, 30), 238 + width - 110, 130, 110, 30, 1);
    for id in 26..=28 {
        ShowWindow(
            GetDlgItem(h, id),
            if matches!(current, 4 | 23..=25) {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
        MoveWindow(GetDlgItem(h, id), 238 + (id - 26) * 167, 130, 160, 30, 1);
    }
    for id in 31..=32 {
        ShowWindow(
            GetDlgItem(h, id),
            if matches!(current, 21 | 26 | 27) {
                SW_SHOWNA
            } else {
                SW_HIDE
            },
        );
        MoveWindow(GetDlgItem(h, id), 238 + (id - 31) * 192, 130, 183, 30, 1);
    }
    for id in 33..=37 {
        let maintenance = matches!(current, 11 | 28..=32);
        let visible = maintenance || (id == 33 && matches!(current, 21 | 26 | 27));
        ShowWindow(GetDlgItem(h, id), if visible { SW_SHOWNA } else { SW_HIDE });
        let step = width / 5;
        if maintenance {
            MoveWindow(
                GetDlgItem(h, id),
                238 + (id - 33) * step,
                130,
                step - 4,
                30,
                1,
            );
        } else if id == 33 {
            MoveWindow(GetDlgItem(h, id), 622, 130, 149, 30, 1);
        }
    }
    let choices = if GetWindowLongPtrW(h, GWLP_USERDATA) == 23 {
        vault::count(false) as i32
    } else {
        0
    };
    for i in 0..12 {
        let c = GetDlgItem(h, 50 + i);
        ShowWindow(c, if i < choices { SW_SHOWNA } else { SW_HIDE });
        MoveWindow(c, 238 + i * (width / 12), 165, width / 12, 28, 1);
    }
    for id in 43..=44 {
        ShowWindow(
            GetDlgItem(h, id),
            if current == 3 { SW_SHOWNA } else { SW_HIDE },
        );
    }
    MoveWindow(GetDlgItem(h, 43), 238, 130, 130, 200, 1);
    MoveWindow(GetDlgItem(h, 44), 384, 136, width - 146, 28, 1);
    let inspect = matches!(current, 5 | 33 | 34 | 40 | 41);
    for id in 62..=65 {
        ShowWindow(GetDlgItem(h, id), if inspect { SW_SHOWNA } else { SW_HIDE });
    }
    MoveWindow(GetDlgItem(h, 65), 238, 126, width, 20, 1);
    MoveWindow(GetDlgItem(h, 62), 238, 148, width - 308, 30, 1);
    MoveWindow(GetDlgItem(h, 63), 238 + width - 300, 148, 147, 30, 1);
    MoveWindow(GetDlgItem(h, 64), 238 + width - 148, 148, 148, 30, 1);
    let startup = matches!(current, 6 | 35 | 36);
    for i in 66..=69 {
        ShowWindow(GetDlgItem(h, i), if startup { SW_SHOWNA } else { SW_HIDE });
    }
    for i in [10, 11, 14] {
        if startup {
            ShowWindow(GetDlgItem(h, i), SW_HIDE);
        }
    }
    MoveWindow(GetDlgItem(h, 69), 238, 62, width - 190, 22, 1);
    MoveWindow(GetDlgItem(h, 66), 238, 86, width - 306, 29, 1);
    MoveWindow(GetDlgItem(h, 67), 238 + width - 298, 86, 140, 29, 1);
    MoveWindow(GetDlgItem(h, 68), 238 + width - 150, 86, 150, 29, 1);
    for (id, visible, x, y, size) in [
        (74, matches!(current, 10 | 37), 0, 130, 198),
        (75, matches!(current, 4 | 38), 0, 166, 170),
        (76, matches!(current, 13 | 39), width - 110, 130, 110),
        (77, inspect, 0, 184, 180),
        (78, inspect, 190, 184, 170),
    ] {
        ShowWindow(GetDlgItem(h, id), if visible { SW_SHOWNA } else { SW_HIDE });
        MoveWindow(GetDlgItem(h, id), 238 + x, y, size, 30, 1);
    }
    let top = if inspect {
        226
    } else if matches!(current, 4 | 38) {
        205
    } else if matches!(current, 10 | 37 | 13 | 39) {
        175
    } else if choices > 0 {
        200
    } else if dashboard {
        264
    } else if matches!(current, 3 | 4 | 11 | 20..=32) {
        175
    } else {
        132
    };
    MoveWindow(GetDlgItem(h, 12), 238, top, width, r.bottom - 44 - top, 1);
    MoveWindow(GetDlgItem(h, 19), 238, r.bottom - 33, width, 24, 1);
    for (id, offset, sz) in [(15, 278, 132), (17, 136, 64), (18, 68, 68)] {
        MoveWindow(GetDlgItem(h, id), 238 + width - offset, 20, sz, 30, 1);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_ERASEBKGND => {
            let dc = a as HDC;
            let mut r: RECT = std::mem::zeroed();
            GetClientRect(h, &mut r);
            SetDCBrushColor(dc, navigation::bg());
            FillRect(dc, &r, GetStockObject(DC_BRUSH));
            return 1;
        }
        WM_CREATE => {
            let dark = 1i32;
            DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
            let normal = font(16, false);
            let small = font(14, true);
            control(
                h,
                9,
                "STATIC",
                "Optimize",
                0,
                [18, 5, 137, 40],
                font(26, true),
            );
            control(
                h,
                10,
                "STATIC",
                "PASTA LOCAL   /   ARQUIVO DE CACHE",
                0,
                [238, 64, 375, 21],
                small,
            );
            control(
                h,
                16,
                "STATIC",
                "Visão geral",
                0,
                [238, 14, 335, 42],
                font(27, true),
            );
            control(
                h,
                11,
                "EDIT",
                &std::env::var("USERPROFILE").unwrap_or_default(),
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [238, 86, 510, 29],
                normal,
            );
            control(
                h,
                12,
                "EDIT",
                "",
                WS_VSCROLL | WS_TABSTOP | (ES_MULTILINE | ES_READONLY | ES_AUTOVSCROLL) as u32,
                [238, 135, 610, 400],
                font(17, false),
            );
            SendMessageW(GetDlgItem(h, 12), EM_SETMARGINS as u32, 3, 20 | (20 << 16));
            for (row, &i) in ORDER.iter().enumerate() {
                let y = 62
                    + row as i32 * 23
                    + if row >= 16 {
                        20
                    } else if row >= 9 {
                        10
                    } else {
                        0
                    };
                control(
                    h,
                    101 + i as i32,
                    "BUTTON",
                    MENU[i],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [18, y, 195, 22],
                    normal,
                );
            }
            control(h, 13, "STATIC", "4.0 α13", 0, [153, 14, 65, 24], small);
            control(
                h,
                14,
                "BUTTON",
                "Pasta…",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [760, 86, 96, 29],
                normal,
            );
            control(
                h,
                15,
                "BUTTON",
                "Ao vivo",
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                [580, 21, 140, 26],
                small,
            );
            control(
                h,
                17,
                "BUTTON",
                "CSV",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [735, 20, 62, 30],
                small,
            );
            control(
                h,
                18,
                "BUTTON",
                "JSON",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [801, 20, 62, 30],
                small,
            );
            control(
                h,
                19,
                "STATIC",
                "Os relatórios ficam neste computador.",
                0,
                [238, 600, 540, 25],
                font(14, false),
            );
            control(h, 20, "STATIC", "", 0xD, [238, 64, 600, 120], small);
            control(
                h,
                21,
                "BUTTON",
                "Bloquear alterações",
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                [235, 60, 170, 25],
                small,
            );
            SendMessageW(GetDlgItem(h, 21), BM_SETCHECK, 1, 0);
            control(
                h,
                22,
                "BUTTON",
                "Cancelar",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 100, 29],
                small,
            );
            ShowWindow(GetDlgItem(h, 22), SW_HIDE);
            control(
                h,
                23,
                "BUTTON",
                "Monitorar",
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                [0, 0, 145, 30],
                small,
            );
            control(
                h,
                24,
                "EDIT",
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [0, 0, 160, 29],
                normal,
            );
            control(
                h,
                25,
                "BUTTON",
                "Buscar",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 100, 29],
                normal,
            );
            for id in 26..=28 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 4) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 150, 30],
                    normal,
                );
            }
            control(
                h,
                29,
                "EDIT",
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [0, 0, 100, 30],
                normal,
            );
            control(
                h,
                30,
                "BUTTON",
                "Comparar",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 110, 30],
                normal,
            );
            for id in 31..=32 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 6) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 180, 30],
                    normal,
                );
            }
            for id in 33..=37 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 6) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 110, 30],
                    small,
                );
            }
            control(h, 38, "STATIC", "FILTRAR LINHAS", 0, [0, 0, 200, 24], small);
            control(
                h,
                39,
                "EDIT",
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [0, 0, 200, 28],
                normal,
            );
            SendMessageW(GetDlgItem(h, 39), EM_SETLIMITTEXT, 256, 0);
            control(
                h,
                40,
                "COMBOBOX",
                "",
                WS_TABSTOP | CBS_DROPDOWNLIST as u32,
                [0, 0, 118, 200],
                small,
            );
            let combo = GetDlgItem(h, 40);
            for rate in RATES {
                SendMessageW(
                    combo,
                    CB_ADDSTRING,
                    0,
                    w(&format!("{rate} segundos")).as_ptr() as isize,
                );
            }
            SendMessageW(combo, CB_SETCURSEL, 1, 0);
            control(
                h,
                41,
                "BUTTON",
                "Zerar amostras",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 140, 30],
                small,
            );
            control(h, 42, "STATIC", "INTERVALO", 0, [0, 0, 180, 22], small);
            for i in 0..12 {
                control(
                    h,
                    50 + i,
                    "BUTTON",
                    &format!("{}", i + 1),
                    WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                    [0, 0, 40, 24],
                    small,
                );
            }
            control(
                h,
                43,
                "COMBOBOX",
                "",
                WS_TABSTOP | CBS_DROPDOWNLIST as u32,
                [0, 0, 130, 200],
                small,
            );
            for rate in tray::MINUTES {
                SendMessageW(
                    GetDlgItem(h, 43),
                    CB_ADDSTRING,
                    0,
                    w(&format!("{rate} minutos")).as_ptr() as isize,
                );
            }
            SendMessageW(GetDlgItem(h, 43), CB_SETCURSEL, 2, 0);
            control(
                h,
                44,
                "STATIC",
                "Alertas    •    menos de 10% livre ou queda de 2 GiB em até 24 h",
                0,
                [0, 0, 400, 24],
                small,
            );
            control(
                h,
                65,
                "STATIC",
                "PID OU CAMINHO COMPLETO DE UM ARQUIVO LOCAL",
                0,
                [0, 0, 350, 20],
                small,
            );
            control(
                h,
                62,
                "EDIT",
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [0, 0, 300, 30],
                normal,
            );
            for id in 63..=64 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 31) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 140, 30],
                    small,
                );
            }
            control(
                h,
                69,
                "STATIC",
                "NOME DO ATALHO    •    INCLUA .LNK",
                0,
                [0, 0, 280, 20],
                small,
            );
            control(
                h,
                66,
                "EDIT",
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [0, 0, 250, 30],
                normal,
            );
            for id in 67..=68 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 33) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 140, 30],
                    small,
                );
            }
            for id in 74..=78 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 38) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 120, 30],
                    small,
                );
            }
            control(
                h,
                70,
                "EDIT",
                "",
                WS_TABSTOP | WS_BORDER | ES_AUTOHSCROLL as u32,
                [18, 49, 195, 29],
                normal,
            );
            SendMessageW(GetDlgItem(h, 70), EM_SETLIMITTEXT, 128, 0);
            SendMessageW(
                GetDlgItem(h, 70),
                0x1501,
                1,
                w("Buscar    Ctrl+K").as_ptr() as isize,
            );
            for (id, label) in [(71, "Tema"), (72, "Cor")] {
                control(
                    h,
                    id,
                    "BUTTON",
                    label,
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 90, 27],
                    small,
                );
            }
            control(
                h,
                73,
                "STATIC",
                "Nenhum resultado",
                0,
                [20, 102, 191, 28],
                small,
            );
            navigation::arrange(h);
            SetTimer(h, 1, 5000, None);
            start(h, 0);
        }
        WM_GETMINMAXINFO => {
            (*(b as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 888, y: 676 };
        }
        WM_COMMAND if (74..=78).contains(&a) => start(h, a - 38),
        WM_COMMAND if a & 65535 == 70 && a >> 16 == EN_CHANGE as usize => navigation::arrange(h),
        WM_COMMAND if matches!(a, 71 | 72) => navigation::theme(h, a == 71),
        WM_SIZE if a != SIZE_MINIMIZED as usize => {
            navigation::arrange(h);
            layout(h);
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let dc = a as HDC;
            let id = GetDlgCtrlID(b as HWND);
            let color = if id == 11
                || id == 12
                || id == 24
                || id == 29
                || id == 39
                || id == 62
                || id == 66
                || id == 70
            {
                navigation::card()
            } else {
                navigation::bg()
            };
            SetTextColor(
                dc,
                if id == 9 || id == 10 {
                    navigation::accent()
                } else {
                    navigation::ink()
                },
            );
            SetBkColor(dc, color);
            SetDCBrushColor(dc, color);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DRAWITEM if a == 20 => {
            chart::paint(&*(b as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_DRAWITEM => {
            let d = &*(b as *const DRAWITEMSTRUCT);
            let active = GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs() + 100 == a;
            let mut r = d.rcItem;
            SetDCBrushColor(
                d.hDC,
                if active || d.itemState & ODS_SELECTED != 0 {
                    navigation::accent()
                } else {
                    navigation::card()
                },
            );
            FillRect(d.hDC, &r, GetStockObject(DC_BRUSH));
            SetTextColor(
                d.hDC,
                if active || d.itemState & ODS_SELECTED != 0 {
                    navigation::bg()
                } else {
                    navigation::ink()
                },
            );
            SetBkMode(d.hDC, TRANSPARENT as i32);
            if d.itemState & ODS_FOCUS != 0 {
                DrawFocusRect(d.hDC, &r);
            }
            r.left += 14;
            DrawTextW(
                d.hDC,
                w(match a {
                    14 => "Pasta…",
                    26..=28 => MENU[a - 4],
                    67 | 68 => MENU[a - 33],
                    63 | 64 => MENU[a - 31],
                    76 => "Medir A/B",
                    74..=78 => MENU[a - 38],
                    71 => "Tema",
                    72 => "Cor",
                    41 => "Zerar amostras",
                    31..=37 => MENU[a - 6],
                    30 => "Comparar",
                    25 => "Buscar",
                    22 => "Cancelar",
                    17 => "CSV",
                    18 => "JSON",
                    101..=122 => MENU[a - 101],
                    _ => "",
                })
                .as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_VCENTER,
            );
            return 1;
        }

        WM_COMMAND if a & 65535 == 40 && a >> 16 == CBN_SELCHANGE as usize => {
            let i = SendMessageW(GetDlgItem(h, 40), CB_GETCURSEL, 0, 0);
            if let Some(rate) = RATES.get(i as usize) {
                SetTimer(h, 1, rate * 1000, None);
                set(
                    h,
                    19,
                    &format!("Intervalo de {rate} segundos. Ative Ao vivo para atualizar."),
                );
            }
        }
        WM_COMMAND if a & 65535 == 39 && a >> 16 == EN_CHANGE as usize => {
            if matches!(
                GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs(),
                1 | 5 | 12 | 17
            ) {
                render_live(h);
            }
        }
        WM_COMMAND if a == 41 => {
            let current = GetWindowLongPtrW(h, GWLP_USERDATA);
            match current {
                1 => chart::reset(),
                5 => process::reset(),
                12 => network::reset(),
                17 => sensors::reset(),
                _ => return 0,
            }
            start(h, current as usize - 1);
        }
        WM_COMMAND if a & 65535 == 43 && a >> 16 == CBN_SELCHANGE as usize => {
            if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
                tray::enable(h);
            }
        }
        WM_COMMAND if a == 23 => tray::enable(h),
        WM_COMMAND if (a & 65535) == 11 && (a >> 16) == EN_CHANGE as usize => {
            if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
                tray::stop(h);
                set(h, 19, "Caminho alterado. Monitoramento desligado.");
            }
        }
        tray::CALLBACK if b as u32 == WM_LBUTTONUP => {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
        WM_TIMER
            if a == 2
                && GetWindowLongPtrW(h, GWLP_USERDATA) == 3
                && SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 =>
        {
            start(h, 2)
        }
        WM_TIMER if a == 1 => {
            let current = GetWindowLongPtrW(h, GWLP_USERDATA);
            if matches!(current, 1 | 5 | 12 | 17)
                && SendMessageW(GetDlgItem(h, 15), BM_GETCHECK, 0, 0) == 1
            {
                start(h, current as usize - 1);
            }
        }
        WM_COMMAND if matches!(a, 31..=37) => start(h, a - 6),
        WM_COMMAND if matches!(a, 67 | 68) => start(h, a - 33),
        WM_COMMAND if matches!(a, 63 | 64) => start(h, a - 31),
        WM_COMMAND if a == 30 => start(h, 21),
        WM_COMMAND if (26..=28).contains(&a) => start(h, a - 4),
        WM_COMMAND if a == 25 => start(h, 19),
        WM_COMMAND if a == 22 => {
            bench::cancel();
            diskbench::cancel();
            storage::CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        WM_COMMAND if a == 14 => {
            use windows_sys::Win32::{System::Com::*, UI::Shell::*};
            let mut buf = [0u16; 260];
            let caption = w("Escolha uma pasta local");
            let info = BROWSEINFOW {
                hwndOwner: h,
                pszDisplayName: buf.as_mut_ptr(),
                lpszTitle: caption.as_ptr(),
                ulFlags: 0x41,
                ..std::mem::zeroed()
            };
            let item = SHBrowseForFolderW(&info);
            if !item.is_null() {
                if SHGetPathFromIDListW(item, buf.as_mut_ptr()) != 0 {
                    SetWindowTextW(GetDlgItem(h, 11), buf.as_ptr());
                }
                CoTaskMemFree(item.cast());
            }
        }
        WM_COMMAND if (101..=122).contains(&a) => start(h, a - 101),
        WM_COMMAND if matches!(a, 17 | 18) && GetWindowLongPtrW(h, GWLP_USERDATA) > 0 => {
            let field = GetDlgItem(h, 12);
            let mut buf = vec![0u16; GetWindowTextLengthW(field) as usize + 1];
            let n = GetWindowTextW(field, buf.as_mut_ptr(), buf.len() as i32);
            export::save(h, &String::from_utf16_lossy(&buf[..n as usize]), a == 18);
        }
        WM_APP => {
            if let Some(s) = RESULT.lock().unwrap().take() {
                InvalidateRect(GetDlgItem(h, 20), nil(), 0);
                if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
                    tray::publish(h, &s);
                }
                if matches!(
                    GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs(),
                    1 | 5 | 12 | 17
                ) {
                    *LIVE.lock().unwrap() = s;
                    render_live(h);
                } else {
                    set(h, 12, &format!("\n{s}"));
                }
                SetWindowLongPtrW(h, GWLP_USERDATA, GetWindowLongPtrW(h, GWLP_USERDATA).abs());
                layout(h);
            }
        }
        WM_CLOSE if matches!(GetWindowLongPtrW(h, GWLP_USERDATA), -32..=-29) => {
            set(
                h,
                19,
                "Aguarde o utilitário do Windows terminar antes de fechar.",
            );
        }
        WM_DESTROY => {
            tray::stop(h);
            PostQuitMessage(0)
        }
        _ => return DefWindowProcW(h, m, a, b),
    }
    0
}
mod endurance;
fn main() {
    let mut args = std::env::args_os().skip(1);
    let mode = args.next();
    if let Some(m @ ("--monitor-24h" | "--monitor-check")) = mode.as_ref().and_then(|s| s.to_str())
    {
        if args.next().is_some() || endurance::run(m == "--monitor-check").is_err() {
            std::process::exit(2)
        }
        return;
    }
    if mode.as_deref() == Some(std::ffi::OsStr::new("--monitor-fixture")) {
        let Some(dir) = args.next() else {
            std::process::exit(2)
        };
        if args.next().is_some() || storage::fixture(std::path::Path::new(&dir)).is_err() {
            std::process::exit(2)
        }
        return;
    }
    unsafe {
        SetProcessDPIAware();
        windows_sys::Win32::System::Com::CoInitializeEx(nil(), 2);
        let class = w("OptimizeAlpha");
        let instance = GetModuleHandleW(nil());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hCursor: LoadCursorW(nil(), IDC_ARROW),
            hbrBackground: nil(),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            w("Optimize 4.0   /   System Management & Optimization Suite").as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            1080,
            725,
            nil(),
            nil(),
            instance,
            nil(),
        );
        assert!(!h.is_null());
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, nil(), 0, 0) > 0 {
            if navigation::shortcut(h, &msg) {
                continue;
            }
            if IsDialogMessageW(h, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
