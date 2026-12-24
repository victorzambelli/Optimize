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
            // Spreadsheet importers may ignore control characters or a leading BOM.
            let visible = line.trim_start_matches(|c: char| {
                c.is_whitespace()
                    || c.is_control()
                    || matches!(c, '\u{feff}' | '\u{200b}' | '\u{2060}')
            });
            let guard = if visible.starts_with([
                '=', '+', '-', '@', '\u{ff1d}', '\u{ff0b}', '\u{ff0d}', '\u{ff20}',
            ]) {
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
        Flags: OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_EXPLORER | OFN_NOTESTFILECREATE,
        ..std::mem::zeroed()
    };
    if GetSaveFileNameW(&mut of) == 0 {
        return;
    }
    let Ok(name) = String::from_utf16(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(0)]) else {
        set(h, 19, "Nome inválido.");
        return;
    };
    let path = PathBuf::from(name);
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
    match transfer::save_report(&path, |f| f.write_all(encode(s, json).as_bytes())) {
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

#[test]
fn csv_invisible_prefixes() {
    for prefix in ["\u{feff}", " \u{200b}\t", "\u{2060}", "\r", "\0"] {
        for sign in [
            "=", "+", "-", "@", "\u{ff1d}", "\u{ff0b}", "\u{ff0d}", "\u{ff20}",
        ] {
            let input = format!("{prefix}{sign}1");
            assert!(encode(&input, false).ends_with(&format!("1;\"'{input}\"\r\n")));
        }
    }
    assert!(encode("a;\"b\"\n20%", false).ends_with("1;\"a;\"\"b\"\"\"\r\n2;\"20%\"\r\n"));
    assert_eq!(encode("\u{feff}=1", true), "[\n\"\u{feff}=1\"\n]\n");
}
