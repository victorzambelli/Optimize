use std::{
    fs::{self, OpenOptions},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, Prefix},
};
use windows_sys::Win32::Security::WinTrust::*;
fn status(code: i32) -> &'static str {
    match code as u32 {
        0 => "Assinatura aceita pela política local do Windows.",
        0x800b0100 => {
            "Nenhuma assinatura incorporada reconhecida. O arquivo pode usar um catálogo separado."
        }
        0x80096010 => "A assinatura não corresponde ao conteúdo do arquivo.",
        0x800b0109 => "A cadeia termina em uma autoridade sem confiança local.",
        0x800b0101 => "Certificado fora do período de validade.",
        0x800b010c => "Certificado revogado.",
        _ => "A confiança não pôde ser confirmada.",
    }
}
fn local(path: &Path) -> bool {
    let Some(Component::Prefix(p)) = path.components().next() else {
        return false;
    };
    let Prefix::Disk(letter) = p.kind() else {
        return false;
    };
    if !path.is_absolute()
        || path.components().any(|c| matches!(c, Component::ParentDir))
        || path.to_string_lossy().matches(':').count() != 1
    {
        return false;
    }
    let root = [letter as u16, 58, 92, 0];
    unsafe { windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(root.as_ptr()) == 3 }
}
fn verify(path: &Path) -> Result<i32, String> {
    if !local(path)
        || !path.extension().is_some_and(|e| {
            ["exe", "dll", "sys", "ocx", "scr"]
                .iter()
                .any(|x| e.eq_ignore_ascii_case(x))
        })
    {
        return Err("Escolha um EXE, DLL, SYS, OCX ou SCR em unidade fixa local.".into());
    }
    const BLOCK: u32 = 0x400 | 0x1000 | 0x40000 | 0x400000;
    for dir in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        if !fs::symlink_metadata(dir).is_ok_and(|m| m.is_dir() && m.file_attributes() & BLOCK == 0)
        {
            return Err("Pasta inacessível ou redirecionada.".into());
        }
    }
    if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && m.file_attributes() & BLOCK == 0) {
        return Err("Arquivo ausente, redirecionado ou sob demanda.".into());
    }
    let file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(path)
        .map_err(|e| e.to_string())?;
    if file
        .metadata()
        .map_err(|e| e.to_string())?
        .file_attributes()
        & BLOCK
        != 0
    {
        return Err("Arquivo indisponível.".into());
    }
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: file.as_raw_handle(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    // Both the file and string stay alive through verification and state cleanup.
    unsafe {
        let mut data: WINTRUST_DATA = std::mem::zeroed();
        data.cbStruct = std::mem::size_of::<WINTRUST_DATA>() as u32;
        data.dwUIChoice = WTD_UI_NONE;
        data.fdwRevocationChecks = WTD_REVOKE_NONE;
        data.dwProvFlags = WTD_CACHE_ONLY_URL_RETRIEVAL | WTD_REVOCATION_CHECK_NONE;
        data.dwUnionChoice = WTD_CHOICE_FILE;
        data.Anonymous.pFile = &mut info;
        data.dwStateAction = WTD_STATEACTION_VERIFY;
        let mut guid = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let code = WinVerifyTrust(
            std::ptr::null_mut(),
            &mut guid,
            std::ptr::addr_of_mut!(data).cast(),
        );
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            std::ptr::null_mut(),
            &mut guid,
            std::ptr::addr_of_mut!(data).cast(),
        );
        Ok(code)
    }
}
pub fn report(path: &Path) -> String {
    let result = match verify(path) {
        Ok(code) => format!(
            "{}\nCódigo do Windows   0x{:08X}",
            status(code),
            code as u32
        ),
        Err(e) => format!("Consulta indisponível    •    {e}"),
    };
    format!("AUTHENTICODE    •    Assinatura incorporada\n\n{}\n\n{result}\n\nConsulta local do arquivo em disco, sem consulta online de revogação. Não verifica catálogos externos nem determina se o programa é seguro.",path.display())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_paths() {
        for p in [
            r"\\server\share\x.exe",
            r"C:\a.exe:other.exe",
            r"..\x.exe",
            r"C:\foo\..\x.exe",
            r"C:\data.txt",
        ] {
            assert!(verify(Path::new(p)).is_err())
        }
    }
    #[test]
    fn only_zero_is_trusted() {
        for code in [1, -1, 0x800b0100u32 as i32] {
            assert_ne!(status(code), status(0))
        }
    }
    #[test]
    fn local_unsigned() {
        let p = std::env::current_exe().unwrap();
        assert_ne!(verify(&p).unwrap(), 0)
    }
}
