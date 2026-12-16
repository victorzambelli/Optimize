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
        _ => return None,
    };
    Some(Tool { exe, args, repair })
}
pub fn prompt(id: usize) -> String {
    let Some(t) = tool(id) else {
        return String::new();
    };
    let effect = if t.repair {
        "O Windows poderá alterar arquivos do sistema. Salve seu trabalho. O Optimize não oferece reversão deste reparo."
    } else {
        "Verificação sem solicitar reparos. O Windows pode gravar logs."
    };
    format!("{} {}\n\n{effect}\n\nO Windows solicitará privilégios administrativos se necessário. Aguarde a conclusão na janela da ferramenta. Continuar?",t.exe,t.args)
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
            assert!(!t.args.contains(['&', '|', '>', '%']));
            if t.exe == "Dism.exe" {
                assert!(t.args.contains("/NoRestart"))
            }
        }
        assert!(tool(31).unwrap().args.contains("/LimitAccess"));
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
        for id in 28..=31 {
            assert!(root.join(tool(id).unwrap().exe).is_file())
        }
    }
}
