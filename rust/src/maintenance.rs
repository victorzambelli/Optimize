use super::*;
use windows_sys::Win32::{
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{GetExitCodeProcess, WaitForSingleObject},
    },
    UI::Shell::*,
};
struct Tool {
    exe: &'static str,
    args: &'static str,
    repair: bool,
}
pub fn handles(id: usize) -> bool {
    tool(id).is_some()
}
fn tool(id: usize) -> Option<Tool> {
    let (exe, args, repair) = match id {
        28 => ("sfc.exe", "/verifyonly", false),
        29 => (
            "Dism.exe",
            "/Online /Cleanup-Image /CheckHealth /NoRestart",
            false,
        ),
        30 => ("sfc.exe", "/scannow", true),
        31 => (
            "Dism.exe",
            "/Online /Cleanup-Image /RestoreHealth /LimitAccess /NoRestart",
            true,
        ),
        44 => (
            "Dism.exe",
            "/Online /Cleanup-Image /StartComponentCleanup /NoRestart",
            true,
        ),
        // Interactive on purpose: the user picks the categories in the Windows dialog.
        45 => ("cleanmgr.exe", "/d C:", true),
        46 => ("defrag.exe", "C: /O /U", true),
        47 => ("ipconfig.exe", "/flushdns", true),
        57 => (
            "WindowsPowerShell\\v1.0\\powershell.exe",
            "-NoProfile -NonInteractive -Command \"Checkpoint-Computer -Description 'Optimize' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop -WarningAction Stop\"",
            true,
        ),
        // Windows dialogs. Nothing is restored or changed until the user decides there.
        58 => ("rstrui.exe", "", true),
        59 => ("SystemPropertiesProtection.exe", "", true),
        _ => return None,
    };
    Some(Tool { exe, args, repair })
}
/// Windows keeps 0 here while no drive is protected. None when the value cannot be read.
fn protection() -> Option<bool> {
    use windows_sys::Win32::System::Registry::{
        RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD,
    };
    let (mut value, mut bytes) = (0u32, 4u32);
    // SAFETY: terminated names and one DWORD output with its size.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore").as_ptr(),
            w("RPSessionInterval").as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut bytes,
        )
    };
    (status == 0).then_some(value != 0)
}
const OFF: &str = "ATENÇÃO: a Proteção do Sistema parece desligada, e o Windows deve recusar o ponto. Escolha Não e ligue antes em Proteção do sistema.\n\n";
pub fn prompt(id: usize) -> String {
    let Some(t) = tool(id) else {
        return String::new();
    };
    let effect = match id {
        44 => "Remove versões substituídas de componentes do Windows. Pode levar de 5 a 15 minutos e não tem reversão. A opção /ResetBase não é usada, então as atualizações atuais continuam desinstaláveis.",
        45 => "Abre a Limpeza de Disco do próprio Windows como administrador, com as categorias do sistema (Windows Update, Otimização de Entrega, relatórios de erro). Você escolhe na janela. Downloads e Windows.old só entram se você marcar.",
        46 => "O Windows escolhe a operação: TRIM em SSD, desfragmentação em HD. Em HD pode demorar bastante. Prefira depois de uma limpeza.",
        47 => "Descarta os endereços guardados. As próximas consultas voltam a ser feitas. Nenhum arquivo é removido.",
        57 => "Cria um ponto de restauração chamado Optimize. Pode levar alguns minutos. O Windows aceita um ponto novo por dia, em geral, e exige a Proteção do Sistema ativada. Pontos antigos podem ser removidos pelo próprio Windows por falta de espaço.",
        58 => "Abre a Restauração do Sistema do Windows, com a lista de pontos. Você escolhe o ponto e confirma na própria janela. Restaurar reinicia o computador.",
        59 => "Abre a janela Proteção do Sistema, para ativar, definir o espaço ou apagar pontos. As mudanças só ocorrem se você confirmar na janela.",
        _ if t.repair => "O Windows poderá alterar arquivos do sistema. Salve seu trabalho. O Optimize não oferece reversão deste reparo.",
        _ => "Verificação sem solicitar reparos. O Windows pode gravar logs.",
    };
    let warning = if id == 57 && protection() == Some(false) {
        OFF
    } else {
        ""
    };
    format!("{warning}{} {}\n\n{effect}\n\nO Windows solicitará privilégios administrativos se necessário. Aguarde a conclusão na janela da ferramenta. Continuar?",t.exe,t.args)
}
fn system_dir() -> Option<String> {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), 1024) } as usize;
    if n == 0 || n >= buf.len() {
        return None;
    }
    String::from_utf16(&buf[..n]).ok()
}
fn result(t: &Tool, code: u32) -> String {
    if t.exe.ends_with("powershell.exe") {
        return if code == 0 {
            "Ponto de restauração criado   •   Optimize\n\nConfira em Restaurar sistema.".into()
        } else {
            format!("Falha: ponto não criado, código não zero ({code}).\n\nCausas comuns: Proteção do Sistema desativada nesta unidade ou outro ponto criado nas últimas 24 horas. Confira em Proteção do sistema.")
        };
    }
    if t.args.is_empty() {
        return "Janela do Windows encerrada. Atualize Manutenção para conferir a proteção e a última criação.".into();
    }
    let status = match code {
        0 => "Comando concluído. O código de saída sozinho não confirma a integridade do Windows.",
        3010 => "Reinicialização necessária. Nenhuma reinicialização foi solicitada pelo Optimize.",
        _ => {
            "O Windows retornou um código não zero. Consulte o registro para verificar o resultado."
        }
    };
    format!("{} {}\n\nCódigo de saída    {code} (0x{code:08X})\n{status}\n\nRegistro    %SystemRoot%\\Logs\\{}",t.exe,t.args,if t.exe=="sfc.exe"{"CBS\\CBS.log"}else{"DISM\\dism.log"})
}
pub fn launch(id: usize, owner: usize) -> String {
    let Some(t) = tool(id) else {
        return "Recusado: ferramenta não autorizada.".into();
    };
    let Some(dir) = system_dir() else {
        return "Diretório de sistema indisponível.".into();
    };
    let exe = w(&format!(r"{}\{}", dir, t.exe));
    let (cwd, args, verb) = (w(&dir), w(t.args), w("runas"));
    // Only compiled-in verbs and arguments are used. No shell interpreter or user path.
    unsafe {
        use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize};
        let com = CoInitializeEx(nil(), 2);
        let mut si = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            hwnd: owner as HWND,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: verb.as_ptr(),
            lpFile: exe.as_ptr(),
            lpDirectory: cwd.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..std::mem::zeroed()
        };
        let ok = ShellExecuteExW(&mut si);
        let error = std::io::Error::last_os_error();
        if com >= 0 {
            CoUninitialize()
        }
        if ok == 0 {
            return format!("Não iniciado: {error}");
        }
        if si.hProcess.is_null() {
            return "Iniciado sem identificador de processo. Confira a janela do Windows.".into();
        }
        let mut code = 0;
        let finished = WaitForSingleObject(si.hProcess, u32::MAX) == 0
            && GetExitCodeProcess(si.hProcess, &mut code) != 0;
        CloseHandle(si.hProcess);
        if finished {
            result(&t, code)
        } else {
            "Não foi possível obter o resultado do Windows.".into()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn allowlist() {
        assert!(tool(27).is_none() && tool(32).is_none());
        for id in 28..=31 {
            let t = tool(id).unwrap();
            assert_eq!(t.repair, id >= 30);
            assert!(matches!(t.exe, "sfc.exe" | "Dism.exe"));
            assert!(handles(id));
            assert!(!t.args.contains(['&', '|', '>', '%']));
            if t.exe == "Dism.exe" {
                assert!(t.args.contains("/NoRestart"))
            }
        }
        assert!(!handles(27) && !handles(43) && !handles(48));
        assert!(!handles(56) && !handles(60));
        for id in 57..=59 {
            let t = tool(id).unwrap();
            assert!(t.repair && !t.args.contains(['&', '|', '>', '%']));
            assert!(prompt(id).contains("Continuar?"));
        }
        assert!(result(&tool(57).unwrap(), 1).starts_with("Falha"));
        assert!(result(&tool(57).unwrap(), 0).contains("criado"));
        for id in 44..=47 {
            let t = tool(id).unwrap();
            assert!(t.repair && !t.args.contains(['&', '|', '>', '%']));
            // Nothing silent, persistent or impossible to undo through updates.
            let args = t.args.to_lowercase();
            assert!(!args.contains("sagerun") && !args.contains("sageset"));
            assert!(!args.contains("resetbase"));
            assert!(prompt(id).contains("Continuar?"));
        }
        assert!(tool(31).unwrap().args.contains("/LimitAccess"));
    }
    #[test]
    fn restore_point_warns_when_protection_is_off() {
        assert_eq!(prompt(57).starts_with(OFF), protection() == Some(false));
        assert!(!prompt(58).contains(OFF) && !prompt(47).contains(OFF));
    }
    #[test]
    fn exit_codes() {
        let t = tool(29).unwrap();
        assert!(result(&t, 3010).contains("Reinicialização necessária"));
        assert!(result(&t, 5).contains("0x00000005"));
        assert!(result(&t, 0).contains("sozinho"));
    }
    #[test]
    fn binaries() {
        let root = PathBuf::from(system_dir().unwrap());
        assert!(root.is_absolute());
        for id in (28..=31).chain(44..=47).chain(57..=59) {
            assert!(root.join(tool(id).unwrap().exe).is_file())
        }
    }
}
