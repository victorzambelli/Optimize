use super::*;
use std::io::Write;
use windows_sys::Win32::UI::Controls::Dialogs::*;
fn encode(s: &str, json: bool) -> String {
    let mut out = if json {
        "[\n".to_owned()
    } else {
        "\u{feff}linha;texto\r\n".to_owned()
    };
    for (i, line) in s.lines().enumerate() {
        if json {
            if i > 0 {
                out.push_str(",\n")
            }
            out.push('"');
            for c in line.chars() {
                match c {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
                    _ => out.push(c),
                }
            }
            out.push('"');
        } else {
            let guard = if line.trim_start().starts_with(['=', '+', '-', '@']) {
                "'"
            } else {
                ""
            };
            out.push_str(&format!(
                "{};\"{}{}\"\r\n",
                i + 1,
                guard,
                line.replace('"', "\"\"")
            ));
        }
    }
    if json {
        out.push_str("\n]\n")
    }
    out
}
pub unsafe fn save(h: HWND, s: &str, json: bool) {
    let ext = w(if json { "json" } else { "csv" });
    let filter = w(if json {
        "JSON\0*.json\0"
    } else {
        "CSV\0*.csv\0"
    });
    let mut buf = [0u16; 1024];
    let mut of = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: h,
        lpstrFilter: filter.as_ptr(),
        lpstrDefExt: ext.as_ptr(),
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: 1024,
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER,
        ..std::mem::zeroed()
    };
    if GetSaveFileNameW(&mut of) == 0 {
        return;
    }
    let path = PathBuf::from(String::from_utf16_lossy(
        &buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)],
    ));
    let expected = if json { "json" } else { "csv" };
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(expected))
        || path.to_string_lossy().matches(':').count() != 1
    {
        set(
            h,
            19,
            "Escolha um nome local com a extensão do formato selecionado.",
        );
        return;
    }
    match std::fs::File::create_new(&path).and_then(|mut f| f.write_all(encode(s, json).as_bytes()))
    {
        Ok(_) => set(h, 19, "Relatório salvo."),
        Err(e) => set(
            h,
            19,
            &format!("Não foi possível salvar. Escolha um novo nome. {e}"),
        ),
    }
}
#[test]
fn escapes() {
    assert_eq!(encode("\"\\\t", true), "[\n\"\\\"\\\\\\u0009\"\n]\n");
    assert!(encode(" =1+2", false).contains("' =1+2"));
}
