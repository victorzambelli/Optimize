#![windows_subsystem = "windows"]
mod apps;
mod audit;
mod autoruns;
mod bench;
mod broker;
mod chart;
mod cleaner;
mod cleanui;
mod diagnostics;
mod diskbench;
mod duplicates;
mod export;
mod facts;
mod frame;
mod gpu;
mod hardware;
mod hint;
mod i18n;
mod locks;
mod maintenance;
mod navigation;
mod nettest;
mod network;
mod ntfs;
mod nvme;
mod power;
mod prefs;
mod process;
mod sensors;
mod service;
mod signature;
mod smart;
mod software;
mod space;
mod startreg;
mod startup;
mod storage;
mod strip;
mod surface;
mod thermal;
mod transfer;
mod tray;
mod treemap;
mod vault;
mod widget;
mod workspace;
use std::{path::PathBuf, ptr::null_mut as nil, sync::Mutex};
use vault::login;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::DwmSetWindowAttribute, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::*, WindowsAndMessaging::*},
};
use workspace::layout;
const MENU: [&str; 74] = [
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
    "Conferir integridade",
    "Prévia de migração",
    "Limpeza",
    "Limpar componentes",
    "Limpeza de Disco",
    "Otimizar unidade C",
    "Limpar cache DNS",
    "Limpar selecionados",
    "Detalhar espaço",
    "Abrir no Explorer",
    "Ler índice NTFS",
    "Reiniciar app",
    "Prioridade baixa",
    "Prioridade normal",
    "Prioridade alta",
    "Assinaturas",
    "Criar ponto",
    "Restaurar sistema",
    "Proteção do sistema",
    "Planos de energia",
    "Aplicar plano",
    "Testar conexão",
    "Tráfego por app",
    "Histórico de rede",
    "Medir GPU",
    "Limites térmicos",
    "Widget",
    "SMART completo",
    "Preferências",
    "Idioma",
    "Ocultar módulo",
    "Mostrar todos",
    "Texto maior",
];
/// Panel of the local interface choices.
const PREFS: usize = 69;
const ORDER: [usize; 24] = [
    0, 16, 9, 8, 11, 4, 5, 17, 10, 43, 1, 19, 21, 6, 7, 2, 3, 18, 20, 13, 14, 15, 12, PREFS,
];
static RESULT: Mutex<Option<(String, Option<facts::Facts>)>> = Mutex::new(None);
/// Real Windows folder. Never taken from the environment, which the user can change.
fn windows_dir() -> PathBuf {
    let mut buf = [0u16; 261];
    // SAFETY: writable buffer with its exact length.
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(
            buf.as_mut_ptr(),
            260,
        )
    } as usize;
    PathBuf::from(String::from_utf16_lossy(&buf[..n.min(260)]))
}
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn run(id: usize, path: PathBuf) -> String {
    match id {
        43 => cleaner::clean::analyze(),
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
        5 => format!(
            "{}{}{}",
            login::inventory(),
            startreg::inventory(),
            startup::report()
        ),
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
        60 => power::report(),
        64 => nettest::history(),
        66 => thermal::report(),
        PREFS => strip::preferences(),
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
        w(&i18n::tr(s).replace("\r\n", "\n").replace('\n', "\r\n")).as_ptr(),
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
fn protected(id: usize) -> bool {
    matches!(
        id,
        14 | 15 | 18 | 23 | 24 | 26 | 30 | 31 | 35 | 40 | 44..=48 | 52..=55 | 57..=59 | 61
    )
}

fn wait_before_close(state: isize) -> bool {
    if state >= 0 {
        return false;
    }
    let id = state.unsigned_abs() - 1;
    protected(id) || matches!(id, 2 | 12 | 28 | 29 | 38 | 65)
}

#[test]
fn close_guard_releases_after_result() {
    for id in 0..MENU.len() {
        let state = (id + 1) as isize;
        assert!(!wait_before_close(state));
        assert_eq!(
            wait_before_close(-state),
            protected(id) || matches!(id, 2 | 12 | 28 | 29 | 38 | 65)
        );
    }
    assert!(wait_before_close(-19));
    assert!(!wait_before_close(0));
}

fn copy_prompt(source: &std::path::Path, target: &std::path::Path) -> String {
    format!("Origem: {}\n\nDestino: {}\n\nCriar uma cópia com as permissões da pasta de destino? O original permanece intacto. Arquivos existentes não serão substituídos.", source.display(), target.display())
}

#[test]
fn verify_protected_actions() {
    let names: Vec<_> = MENU
        .iter()
        .enumerate()
        .filter(|(id, _)| protected(*id))
        .map(|(_, name)| *name)
        .collect();
    assert_eq!(
        names,
        [
            "Isolar cache",
            "Restaurar cache",
            "Cópia verificada",
            "Isolar lote",
            "Desfazer lote",
            "Excluir item",
            "Reparar SFC",
            "Reparar DISM",
            "Aplicar alteração",
            "Solicitar saída",
            "Limpar componentes",
            "Limpeza de Disco",
            "Otimizar unidade C",
            "Limpar cache DNS",
            "Limpar selecionados",
            "Reiniciar app",
            "Prioridade baixa",
            "Prioridade normal",
            "Prioridade alta",
            "Criar ponto",
            "Restaurar sistema",
            "Proteção do sistema",
            "Aplicar plano"
        ]
    );
    assert!(!protected(28) && !protected(29));
}

#[test]
fn copy_preview_includes_both_locations() {
    let a = PathBuf::from(r"C:\dados teste\a.bin");
    let b = PathBuf::from(r"D:\pasta\b.bin");
    let msg = copy_prompt(&a, &b);
    assert!(msg.contains(a.to_str().unwrap()) && msg.contains(b.to_str().unwrap()));
}

const PREVIEW_INVALID: &str =
    "Prévia cancelada ou desatualizada. Execute a prévia novamente para recalcular.";

fn invalidation(state: isize) -> Option<&'static str> {
    match state.unsigned_abs() {
        43 => Some(PREVIEW_INVALID),
        42 => Some("Verificação cancelada ou desatualizada. Verifique novamente as duas pastas."),
        22 => Some("Comparação cancelada ou desatualizada. Compare novamente as duas pastas."),
        _ => None,
    }
}

fn discard_preview(state: isize, cancelled: bool) -> Option<&'static str> {
    if state < 0 && cancelled {
        invalidation(state)
    } else {
        None
    }
}

#[test]
fn late_preview_cancel() {
    for state in [22, 42, 43] {
        assert_eq!(invalidation(state), invalidation(-state));
        assert!(discard_preview(-state, true)
            .unwrap()
            .contains("desatualizada"));
        assert!(discard_preview(-state, false).is_none());
        assert!(discard_preview(state, true).is_none());
    }
    for state in [0, 3, 13, 19, 39] {
        assert!(invalidation(state).is_none());
        assert!(discard_preview(-state, true).is_none());
    }
}

/// Operations that show the Cancelar button.
fn cancellable(id: usize) -> bool {
    matches!(
        id,
        1 | 2 | 12 | 19 | 21 | 38 | 41..=43 | 48 | 49 | 51 | 56 | 62 | 63 | 65 | 68
    )
}

/// Screen asked for while another one was loading, stored as id + 1.
static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Quick readings that may be left behind without losing a result. The map keeps its own window.
fn quick(id: usize) -> bool {
    matches!(id, 0 | 4..=6 | 8..=11 | 16 | 17 | 43 | PREFS)
}
/// Only screens that read, show no dialog and change nothing may open later by themselves.
fn queueable(running: usize, asked: usize) -> bool {
    quick(running)
        && (quick(asked) || matches!(asked, 1 | 3 | 7))
        && (running != asked || asked == PREFS)
}
unsafe fn postpone(h: HWND, running: usize, asked: usize) {
    if queueable(running, asked) {
        NEXT.store(asked + 1, std::sync::atomic::Ordering::Relaxed);
        set(
            h,
            19,
            &format!(
                "Carregando {}. Em seguida abre {}.",
                MENU[running], MENU[asked]
            ),
        );
    } else if running != asked {
        set(h, 19, "Aguarde a conclusão da operação atual.");
    }
}
#[test]
fn only_harmless_screens_wait_in_line() {
    assert!(queueable(8, 11) && queueable(17, 10) && queueable(PREFS, PREFS) && queueable(6, 11));
    assert!(!queueable(8, 8));
    for id in 0..MENU.len() {
        if protected(id) || maintenance::handles(id) || matches!(id, 2 | 12 | 18 | 48) {
            assert!(!queueable(0, id) && !queueable(id, 0), "{}", MENU[id]);
        }
    }
}

unsafe fn start(h: HWND, id: usize) {
    let state = GetWindowLongPtrW(h, GWLP_USERDATA);
    if state < 0 {
        postpone(h, (-state) as usize - 1, id);
        return;
    }
    NEXT.store(0, std::sync::atomic::Ordering::Relaxed);
    if protected(id) {
        let lock = GetDlgItem(h, 21);
        if lock.is_null() || SendMessageW(lock, BM_GETCHECK, 0, 0) != 0 {
            set(
                h,
                19,
                "Proteção ativa. Desmarque Bloquear alterações para esta operação.",
            );
            return;
        }
        // Consume the unlock before validation and before entering a modal message loop.
        SendMessageW(lock, BM_SETCHECK, 1, 0);
        cleanui::refresh_action(h);
        if SendMessageW(lock, BM_GETCHECK, 0, 0) != 1 {
            set(h, 19, "Falha ao reativar a proteção. Operação cancelada.");
            return;
        }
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
            if matches!(id, 32 | 33 | 39 | 40 | 52..=55) {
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
    if matches!(id, 1 | 2 | 6 | 7 | 13..=15 | 49) && !path.is_absolute() {
        facts::update(h, state, facts::guide(id));
        layout(h);
        set(
            h,
            19,
            "Informe o caminho completo local da pasta ou do arquivo de cache.",
        );
        if !same {
            workspace::form(h, id);
        }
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
    if cancellable(id) {
        storage::CANCEL.store(false, std::sync::atomic::Ordering::Relaxed);
    }

    if id == 18 {
        if !path.is_absolute() || path.file_name().is_none() {
            set(h, 19, "Cole o caminho completo de um arquivo de origem.");
            return;
        }
        use windows_sys::Win32::UI::Controls::Dialogs::*;
        let title = w(&i18n::tr(
            "Novo arquivo • A cópia herdará as permissões do destino",
        ));
        let mut name = [0u16; 1024];
        let mut dialog = OPENFILENAMEW {
            lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: h,
            lpstrTitle: title.as_ptr(),
            lpstrFile: name.as_mut_ptr(),
            nMaxFile: 1024,
            Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOTESTFILECREATE,
            ..std::mem::zeroed()
        };
        if GetSaveFileNameW(&mut dialog) == 0 {
            return;
        }
        let Ok(selected) =
            String::from_utf16(&name[..name.iter().position(|&c| c == 0).unwrap_or(0)])
        else {
            set(h, 19, "Destino inválido.");
            return;
        };
        let target = PathBuf::from(selected);
        if MessageBoxW(
            h,
            w(&i18n::tr(&copy_prompt(&path, &target))).as_ptr(),
            w(&i18n::tr("Cópia verificada")).as_ptr(),
            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        dest = Some(target);
    }
    let mut marks = 0u64;
    let extra = strip::text(h);
    if id == 48 {
        let reopen = SendMessageW(GetDlgItem(h, cleanui::REOPEN), BM_GETCHECK, 0, 0) == 1;
        marks = cleanui::mask(h);
        let Some(msg) = cleaner::clean::confirmation(marks, reopen)
            .filter(|_| GetWindowLongPtrW(h, GWLP_USERDATA) == 44)
        else {
            set(h, 19, "Analise novamente e marque pelo menos um grupo.");
            return;
        };
        if MessageBoxW(
            h,
            w(&i18n::tr(&msg)).as_ptr(),
            w(&i18n::tr("Optimize • Limpeza")).as_ptr(),
            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
        cleaner::clean::remember(marks);
    }
    if let Some(question) = strip::question(h, id, &path.to_string_lossy()) {
        let Some(msg) = question else {
            let why = strip::refusal(id, &path.to_string_lossy());
            set(h, 19, why);
            // Clearing the filter of a live panel leaves only a line break in the report.
            if GetWindowTextLengthW(GetDlgItem(h, 12)) <= 2 {
                set(h, 12, &format!("\n{why}"));
            }
            return;
        };
        if MessageBoxW(
            h,
            w(&i18n::tr(&msg)).as_ptr(),
            w(&i18n::tr(&format!("Optimize • {}", MENU[id]))).as_ptr(),
            MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
        {
            return;
        }
    }
    if maintenance::handles(id) {
        if MessageBoxW(
            h,
            w(&i18n::tr(&maintenance::prompt(id))).as_ptr(),
            w(&i18n::tr("Optimize • Manutenção do Windows")).as_ptr(),
            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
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
            w(&i18n::tr(&msg)).as_ptr(),
            w(&i18n::tr("Optimize • Solicitar saída")).as_ptr(),
            MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
        {
            return;
        }
    }
    if id == 35 {
        let Some(msg) = login::confirm(&path.to_string_lossy())
            .filter(|_| GetWindowLongPtrW(h, GWLP_USERDATA) == 35)
        else {
            set(h, 19, "Revise a entrada antes de confirmar.");
            return;
        };
        if MessageBoxW(
            h,
            w(&i18n::tr(&msg)).as_ptr(),
            w(&i18n::tr("Optimize • Inicialização")).as_ptr(),
            MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING,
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
            w(&i18n::tr(&msg)).as_ptr(),
            w(&i18n::tr("Optimize • Exclusão definitiva")).as_ptr(),
            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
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
            w(&i18n::tr(&msg)).as_ptr(),
            w("Optimize").as_ptr(),
            MB_YESNOCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
        {
            return;
        }
    }
    if matches!(id, 14 | 15) {
        let question=format!("{}?\n\n{}\n\nA ação renomeia um arquivo no cache. O isolamento move o arquivo para a quarentena local. A restauração depende de o nome original continuar livre.",MENU[id],path.display());
        if MessageBoxW(
            h,
            w(&i18n::tr(&question)).as_ptr(),
            w(&i18n::tr("Optimize • Confirmar alteração")).as_ptr(),
            MB_YESNOCANCEL | MB_ICONWARNING | MB_DEFBUTTON2,
        ) != IDYES
        {
            return;
        }
    }
    if id != 2 && SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
        tray::stop(h);
    }
    if !same {
        workspace::reset(h, id);
    }
    set(h, 16, MENU[id]);

    SetWindowLongPtrW(h, GWLP_USERDATA, -(id as isize + 1));
    layout(h);
    for i in ORDER {
        InvalidateRect(GetDlgItem(h, 101 + i as i32), nil(), 0);
    }
    set(
        h,
        19,
        match id {
            43=>"Somente leitura. Mede o que pode ser removido, sem apagar nada.",48=>"Cancelar interrompe antes do próximo arquivo. O que já foi removido não volta.",
            42=>"Somente leitura. Cache acima, pasta-base de destino abaixo.",21|41=>"Origem acima, destino abaixo. Integridade lê até 128 MiB por lado.",22=>"Marque os números desejados, desbloqueie as alterações e escolha Isolar lote.",23..=24=>"Desfazer lote restaura o último lote desta sessão. Itens anteriores ficam em Quarentena.",19 => "Exemplo de busca por nome, MiB e idade    .zip min:100 dias:30",
            20|25|26=>"Cole o caminho original. Revise um item antes de autorizar a exclusão.",
13..=15 => "Informe o caminho original do arquivo. Verifique antes de isolar.",
            12|38 => "Para comparar, informe duas pastas locais. Teste temporário de 8 MiB por pasta.",

            4=>"RAM>=512 GPU>=5 escrita>=1 ordem:ram  •  MiB, %, MiB/s  •  ? mostra ajuda",
0 => "Escolha uma tarefa. Nada será apagado sem a sua confirmação.",
11 | 16 => "Ao vivo atualiza apenas esta tela. CSV e JSON exportam as linhas filtradas.",
            2 => "Repita na mesma pasta para comparar. Histórico salvo em LocalAppData.",
            49 => "Conta o espaço alocado e cada arquivo com vários nomes uma única vez.",
            51 | 63 | 68 => "Confirme a permissão de administrador. O auxiliar só lê e encerra ao terminar.",
            62 => "Servidor ou IP no campo ao lado dos botões, com porta opcional.",
            60 | 61 => "O número do plano vai no campo ao lado dos botões.",
            PREFS => "As escolhas ficam salvas neste computador.",
            6 => "O mapa abre em outra janela. As demais telas continuam disponíveis.",
            _ => "CSV e JSON exportam as linhas do relatório.",
        },
    );
    if !same || !matches!(id, 0 | 4 | 11 | 16) {
        set(h, 12, "Aguarde…");
        // Paint the whole new screen at once, before the reading competes for the CPU.
        RedrawWindow(h, nil(), nil(), RDW_UPDATENOW | RDW_ALLCHILDREN);
    }
    let n = GetWindowTextW(
        GetDlgItem(
            h,
            if matches!(id, 21 | 38 | 41 | 42) {
                29
            } else {
                24
            },
        ),
        b.as_mut_ptr(),
        32768,
    );
    let query = String::from_utf16_lossy(&b[..n as usize]);
    if maintenance::handles(id) {
        set(h,12,"Aguardando o Windows. Confira a solicitação de administrador e a janela do utilitário.");
    }
    let handle = h as usize;
    std::thread::spawn(move || {
        let mut s = match dest {
            None if id == 23 => vault::apply(false, mask),
            None if id == 48 => cleaner::clean::execute(marks, handle),
            None if maintenance::handles(id) => maintenance::launch(id, handle),
            Some(target) => transfer::copy(&path, &target),
            None if id == 42 => transfer::migration::report(
                &path,
                std::path::Path::new(query.trim().trim_matches('"')),
            ),
            None if id == 41 => transfer::integrity::report(
                &path,
                std::path::Path::new(query.trim().trim_matches('"')),
            ),
            None if id == 38 => {
                diskbench::compare(&path, std::path::Path::new(query.trim().trim_matches('"')))
            }
            None if id == 21 => {
                storage::compare(&path, std::path::Path::new(query.trim().trim_matches('"')))
            }
            None if id == 19 => storage::search(&path, &query),
            None if strip::owns(id) => strip::run(id, &path, &extra, handle),
            None => run(id, path),
        };
        if matches!(
            id,
            2 | 10 | 12 | 14 | 15 | 18 | 23 | 24 | 26 | 28..=31 | 35 | 40 | 44..=48 | 52..=55 | 57..=59 | 61
        ) {
            if let Err(reason) = audit::record(MENU[id], &s) {
                s.push_str(&format!("\n\nHistórico não atualizado. {reason}"));
            }
        }
        *RESULT.lock().unwrap() = Some((s, facts::take()));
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
        w(&i18n::label(id, class, label)).as_ptr(),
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
    surface::skin(child, id);
}
unsafe extern "system" fn proc(h: HWND, m: u32, a: usize, b: isize) -> isize {
    match m {
        WM_NCCALCSIZE if frame::enabled() => {
            frame::client(h, b);
            return 0;
        }
        WM_NCHITTEST if frame::enabled() => return frame::hit(h, b),
        WM_NCACTIVATE if frame::enabled() => return DefWindowProcW(h, m, a, -1),
        WM_COMMAND if (193..=195).contains(&a) => frame::command(h, a),
        WM_ERASEBKGND => {
            surface::background(h, a as HDC);
            return 1;
        }
        WM_TIMER if a == surface::ANIMATION => surface::animate(h),
        WM_DPICHANGED => {
            let r = &*(b as *const RECT);
            SetWindowPos(
                h,
                nil(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            layout(h);
        }
        WM_COMMAND
            if matches!(a >> 16, 0x100 | 0x200)
                && matches!(a & 65535, 11 | 12 | 24 | 29 | 39 | 62 | 66 | 70 | 90) =>
        {
            InvalidateRect(h, nil(), 1);
        }
        WM_CREATE => {
            let dark = 1i32;
            DwmSetWindowAttribute(h, 20, (&dark as *const i32).cast(), 4);
            let normal = font(15, false);
            let small = font(14, true);
            control(
                h,
                9,
                "STATIC",
                "Optimize",
                0,
                [18, 5, 137, 40],
                font(20, true),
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
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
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
                font(16, false),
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
            control(
                h,
                13,
                "STATIC",
                env!("CARGO_PKG_VERSION"),
                0,
                [153, 14, 65, 24],
                small,
            );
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
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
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
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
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
            control(
                h,
                79,
                "BUTTON",
                "Integridade",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 128, 30],
                normal,
            );
            control(
                h,
                80,
                "BUTTON",
                "Prévia cache",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 130, 30],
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
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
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
            i18n::choices(h);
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
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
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
                "NOME DO ATALHO .LNK OU DA ENTRADA DO REGISTRO",
                0,
                [0, 0, 280, 20],
                small,
            );
            control(
                h,
                66,
                "EDIT",
                "",
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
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
                WS_TABSTOP | ES_AUTOHSCROLL as u32,
                [18, 49, 195, 29],
                normal,
            );
            SendMessageW(GetDlgItem(h, 70), EM_SETLIMITTEXT, 128, 0);
            i18n::search_hint(h);
            i18n::field_hints(h);
            control(
                h,
                71,
                "BUTTON",
                "Tema (Ctrl+T)",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 180, 27],
                small,
            );
            control(
                h,
                73,
                "STATIC",
                "Nenhum resultado",
                0,
                [20, 102, 191, 28],
                small,
            );
            for id in 81..=84 {
                control(
                    h,
                    id,
                    "BUTTON",
                    MENU[(id - 37) as usize],
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 140, 30],
                    small,
                );
            }
            let group = font(11, true);
            for (i, label) in ["COMPUTADOR", "ARQUIVOS E ESPAÇO", "SEGURANÇA E AJUSTES"]
                .iter()
                .enumerate()
            {
                control(
                    h,
                    97 + i as i32,
                    "STATIC",
                    label,
                    0x200, // SS_CENTERIMAGE
                    [0, 0, 1, 1],
                    group,
                );
            }
            control(h, facts::ID, "STATIC", "", 0xD, [0, 0, 1, 1], small);
            control(
                h,
                89,
                "BUTTON",
                "",
                WS_TABSTOP | BS_OWNERDRAW as u32,
                [0, 0, 1, 1],
                small,
            );
            control(h, 185, "STATIC", "", 0x200, [0, 0, 1, 1], small);
            control(h, 192, "STATIC", "", 0x200, [0, 0, 1, 1], small);
            for id in [186, 187, 188, 189, 190, 191, 193, 194, 195] {
                control(
                    h,
                    id,
                    "BUTTON",
                    "",
                    WS_TABSTOP | BS_OWNERDRAW as u32,
                    [0, 0, 1, 1],
                    small,
                );
            }
            cleanui::create(h, normal, small);
            strip::create(h, normal, small);
            navigation::restore(h);
            navigation::arrange(h);
            SetTimer(h, 1, 5000, None);
            start(h, 0);
            if prefs::get().widget {
                let _ = widget::show();
            }
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => navigation::restore(h),
        WM_COMMAND if strip::BUTTONS.contains(&a) => strip::click(h, a),
        WM_GETMINMAXINFO => {
            (*(b as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: 810, y: 650 };
        }
        WM_NOTIFY => cleanui::notify(h, b),
        WM_COMMAND if (81..=84).contains(&a) => start(h, a - 37),
        WM_COMMAND if a == 15 || a == cleanui::REOPEN as usize => {
            InvalidateRect(GetDlgItem(h, a as i32), nil(), 0);
        }
        WM_COMMAND if a == 21 => {
            cleanui::refresh_action(h);
        }
        WM_COMMAND if a == 86 => start(h, 43),
        WM_COMMAND if a == 87 => start(h, 48),
        WM_COMMAND if (74..=78).contains(&a) => start(h, a - 38),
        WM_COMMAND if a & 65535 == 70 && a >> 16 == EN_CHANGE as usize => navigation::arrange(h),
        WM_COMMAND if a == 71 => {
            navigation::theme(h);
            if GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs() == PREFS + 1 {
                start(h, PREFS);
            }
        }
        WM_SIZE if a != SIZE_MINIMIZED as usize => {
            layout(h);
            frame::corners(h);
            RedrawWindow(
                h,
                nil(),
                nil(),
                RDW_ERASE | RDW_INVALIDATE | RDW_ALLCHILDREN,
            );
        }
        // Without this Windows clears each button in white before it is drawn.
        WM_CTLCOLORBTN => {
            SetDCBrushColor(a as HDC, navigation::card());
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC | WM_CTLCOLORLISTBOX => {
            let dc = a as HDC;
            let id = GetDlgCtrlID(b as HWND);
            let color = if m == WM_CTLCOLORLISTBOX
                || id == 11
                || id == 12
                || id == 24
                || id == 29
                || id == 39
                || id == 62
                || id == 66
                || id == 70
                || id == strip::FIELD
            {
                navigation::card()
            } else {
                if matches!(id, 9 | 13 | 73 | 97..=99) {
                    surface::side()
                } else {
                    navigation::bg()
                }
            };
            SetTextColor(
                dc,
                if matches!(id,10|13|19|38|42|44|65|69|97..=99|180..=183) {
                    surface::muted()
                } else {
                    navigation::ink()
                },
            );
            SetBkColor(dc, color);
            SetDCBrushColor(dc, color);
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DRAWITEM if a == facts::ID as usize => {
            facts::paint(&*(b as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_DRAWITEM if a == 20 => {
            chart::paint(&*(b as *const DRAWITEMSTRUCT));
            return 1;
        }
        WM_DRAWITEM => {
            let d = &*(b as *const DRAWITEMSTRUCT);
            let panel = strip::view(GetWindowLongPtrW(h, GWLP_USERDATA));
            let label = i18n::tr(match a {
                14 => "Pasta…",
                186 => workspace::toggle_label(h),
                188..=190 => workspace::task(a).0,
                191 => navigation::menu_label(),
                187 => "Arquivo…",
                26..=28 => MENU[a - 4],
                67 | 68 => MENU[a - 33],
                63 | 64 => MENU[a - 31],
                76 => "Medir A/B",
                74..=78 => MENU[a - 38],
                71 => "Tema (Ctrl+T)",
                41 => "Zerar amostras",
                31..=37 => MENU[a - 6],
                30 => "Comparar",
                79 => "Integridade",
                80 => "Prévia cache",
                25 => "Buscar",
                22 => "Cancelar",
                17 => "CSV",
                18 => "JSON",
                81..=84 => MENU[a - 37],
                89 => workspace::action_label(surface::parent(panel.saturating_sub(1))),
                86 => "Analisar",
                87 => "Limpar selecionados",
                91..=96 => strip::name(panel, a),
                a if a > 100 && ORDER.contains(&(a - 101)) => MENU[a - 101],
                _ => "",
            });
            surface::button(h, a, d, &label);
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
                strip::view(GetWindowLongPtrW(h, GWLP_USERDATA)),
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
        WM_COMMAND if matches!(a & 65535, 11 | 29) && (a >> 16) == EN_CHANGE as usize => {
            let state = GetWindowLongPtrW(h, GWLP_USERDATA);
            if a & 65535 == 11 && matches!(state, 14..=16 | 19) {
                if state != 14 {
                    SendMessageW(GetDlgItem(h, 21), BM_SETCHECK, 1, 0);
                }
                facts::update(h, state, facts::guide(state as usize - 1));
                set(
                    h,
                    12,
                    "Caminho alterado. Revise o arquivo antes de continuar.",
                );
                layout(h);
            }
            if let Some(message) = invalidation(state) {
                if state < 0 {
                    storage::CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                facts::update(h, 0, None);
                layout(h);
                set(h, 12, message);
            }
            if a & 65535 == 29 {
                return 0;
            }
            if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
                tray::stop(h);
                set(h, 19, "Caminho alterado. Monitoramento desligado.");
            }
        }
        tray::CALLBACK if b as u32 == WM_LBUTTONUP => {
            ShowWindow(h, SW_RESTORE);
            SetForegroundWindow(h);
        }
        tray::CALLBACK
            if a == 1
                && GetWindowLongPtrW(h, GWLP_USERDATA) == 3
                && SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 =>
        {
            if let Some(status) = tray::feedback(b as u32) {
                set(h, 19, status);
            }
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
            if current == 44 {
                cleanui::expire(h);
            }
            if matches!(current, 1 | 5 | 12 | 17)
                && SendMessageW(GetDlgItem(h, 15), BM_GETCHECK, 0, 0) == 1
            {
                start(h, current as usize - 1);
            }
        }
        WM_COMMAND if matches!(a, 31..=37) => start(h, a - 6),
        WM_COMMAND if matches!(a, 67 | 68) => start(h, a - 33),
        WM_COMMAND if matches!(a, 63 | 64) => start(h, a - 31),
        WM_COMMAND if a == 80 => start(h, 42),
        WM_COMMAND if a == 79 => start(h, 41),
        WM_COMMAND if a == 30 => start(h, 21),
        WM_COMMAND if (26..=28).contains(&a) => start(h, a - 4),
        WM_COMMAND if a == 25 => start(h, 19),
        WM_COMMAND if a == 22 => {
            NEXT.store(0, std::sync::atomic::Ordering::Relaxed);
            bench::cancel();
            diskbench::cancel();
            storage::CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        WM_COMMAND if a == 191 => navigation::toggle_menu(h),
        WM_COMMAND
            if (188..=190).contains(&a)
                && GetWindowLongPtrW(h, GWLP_USERDATA).unsigned_abs() == 1 =>
        {
            if IsWindowVisible(GetDlgItem(h, a as i32)) != 0 {
                let id = workspace::task(a).2;
                set(h, 70, "");
                if id == 1 {
                    if GetWindowLongPtrW(h, GWLP_USERDATA) == 1 && workspace::choose_folder(h) {
                        workspace::select(h, id);
                    }
                } else {
                    workspace::select(h, id);
                }
            }
        }
        WM_COMMAND if a == 186 => workspace::toggle(h),
        WM_COMMAND if a == 187 => workspace::choose_file(h),
        WM_COMMAND if a == 14 => {
            workspace::choose_folder(h);
        }
        WM_COMMAND if a == 89 => {
            let state = GetWindowLongPtrW(h, GWLP_USERDATA);
            if state > 0 {
                let id = surface::parent((state - 1) as usize);
                if !workspace::action_label(id).is_empty() {
                    start(h, id);
                }
            }
        }
        WM_COMMAND if a > 100 && ORDER.contains(&(a - 101)) => workspace::select(h, a - 101),
        WM_COMMAND if matches!(a, 17 | 18) && GetWindowLongPtrW(h, GWLP_USERDATA) > 0 => {
            let field = GetDlgItem(h, 12);
            let mut buf = vec![0u16; GetWindowTextLengthW(field) as usize + 1];
            let n = GetWindowTextW(field, buf.as_mut_ptr(), buf.len() as i32);
            export::save(h, &String::from_utf16_lossy(&buf[..n as usize]), a == 18);
        }
        WM_APP => {
            let result = RESULT.lock().unwrap().take();
            if let Some((mut s, mut data)) = result {
                if let Some(message) = discard_preview(
                    GetWindowLongPtrW(h, GWLP_USERDATA),
                    storage::CANCEL.load(std::sync::atomic::Ordering::Relaxed),
                ) {
                    s = message.into();
                    data = None;
                }
                InvalidateRect(GetDlgItem(h, 20), nil(), 0);
                if SendMessageW(GetDlgItem(h, 23), BM_GETCHECK, 0, 0) == 1 {
                    tray::publish(h, &s);
                }
                if matches!(
                    strip::view(GetWindowLongPtrW(h, GWLP_USERDATA)),
                    1 | 5 | 12 | 17
                ) {
                    *LIVE.lock().unwrap() = s;
                    render_live(h);
                } else {
                    set(h, 12, &format!("\n{s}"));
                }
                SetWindowLongPtrW(h, GWLP_USERDATA, GetWindowLongPtrW(h, GWLP_USERDATA).abs());
                let ready = GetWindowLongPtrW(h, GWLP_USERDATA);
                facts::update(h, ready, data.or_else(|| facts::guide(ready as usize - 1)));
                if GetWindowLongPtrW(h, GWLP_USERDATA) == 44 {
                    cleanui::fill(h);
                }
                layout(h);
                let next = NEXT.swap(0, std::sync::atomic::Ordering::Relaxed);
                if next > 0 {
                    workspace::select(h, next - 1);
                }
            }
        }
        WM_CLOSE if wait_before_close(GetWindowLongPtrW(h, GWLP_USERDATA)) => {
            set(h, 19, "Aguarde a conclusão da operação antes de fechar.");
        }
        WM_DESTROY => {
            tray::stop(h);
            widget::close();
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
    if mode.as_deref() == Some(std::ffi::OsStr::new("--admin-task")) {
        let task = args.next().and_then(|s| s.into_string().ok());
        let pipe = args.next().and_then(|s| s.into_string().ok());
        let ok = args.next().is_none()
            && task
                .zip(pipe)
                .is_some_and(|(t, p)| broker::worker(&t, &p).is_ok());
        std::process::exit(if ok { 0 } else { 2 });
    }
    if let Some(m @ ("--validate-short" | "--validate-24h")) =
        mode.as_ref().and_then(|s| s.to_str())
    {
        let Some(file) = args.next() else {
            std::process::exit(2)
        };
        if args.next().is_some()
            || endurance::validate(std::path::Path::new(&file), m == "--validate-short").is_err()
        {
            std::process::exit(2)
        }
        return;
    }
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
        surface::init_dpi();
        prefs::load();
        windows_sys::Win32::System::Com::CoInitializeEx(nil(), 2);
        let class = w("OptimizeAlpha");
        let instance = GetModuleHandleW(nil());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            hIcon: surface::icon(32),
            hCursor: LoadCursorW(nil(), IDC_ARROW),
            hbrBackground: nil(),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let mut work: RECT = std::mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let d = surface::dpi(GetDesktopWindow());
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            w(concat!(
                "Optimize ",
                env!("CARGO_PKG_VERSION"),
                "   /   System Management & Optimization Suite"
            ))
            .as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            (1140 * d / 96).min((work.right - work.left).max(810)),
            (810 * d / 96).min((work.bottom - work.top).max(650)),
            nil(),
            nil(),
            instance,
            nil(),
        );
        assert!(!h.is_null());
        SendMessageW(
            h,
            WM_SETICON,
            ICON_SMALL as usize,
            surface::icon(16) as isize,
        );
        let mut msg = std::mem::zeroed();
        while GetMessageW(&mut msg, nil(), 0, 0) > 0 {
            surface::hover(h, &msg);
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
