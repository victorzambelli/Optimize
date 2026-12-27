//! Display translation. Reports are always produced in Portuguese, and only the
//! text shown on screen (and exported from it) passes through this table.
//! Paths are never translated.
use super::*;
use std::{borrow::Cow, collections::HashMap, sync::OnceLock};

const TABLE: &str = include_str!("en.tsv");
struct Table {
    whole: HashMap<&'static str, &'static str>,
    /// Phrases by their first word, longest first.
    phrases: HashMap<&'static str, Vec<(&'static str, &'static str)>>,
}
fn table() -> &'static Table {
    static T: OnceLock<Table> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Table {
            whole: HashMap::new(),
            phrases: HashMap::new(),
        };
        for (pt, en) in TABLE.lines().filter_map(|l| l.split_once('\t')) {
            t.whole.insert(pt, en);
            t.phrases.entry(&pt[..word(pt)]).or_default().push((pt, en));
        }
        for list in t.phrases.values_mut() {
            list.sort_by_key(|(pt, _)| std::cmp::Reverse(pt.len()));
        }
        t
    })
}
/// Length of the first word, or of the first character when it is not a letter.
fn word(s: &str) -> usize {
    let n = s
        .char_indices()
        .find(|(_, c)| !c.is_alphanumeric())
        .map_or(s.len(), |(i, _)| i);
    if n > 0 {
        n
    } else {
        s.chars().next().map_or(0, char::len_utf8)
    }
}
fn chunk(text: &str, out: &mut String) {
    let t = table();
    // A path runs to the end of its column.
    let limit = text
        .find(":\\")
        .map(|i| i.saturating_sub(1))
        .or_else(|| text.find('\\'))
        .unwrap_or(text.len());
    let limit = (0..=limit)
        .rev()
        .find(|i| text.is_char_boundary(*i))
        .unwrap_or(0);
    let mut at = 0;
    // Inside a name that is not in the table, such as an adapter or a program.
    let mut name = false;
    while at < limit {
        let rest = &text[at..limit];
        let n = word(rest);
        let first = &rest[..n];
        let found = t.phrases.get(first).and_then(|list| {
            list.iter().find(|(pt, _)| {
                rest.strip_prefix(pt).is_some_and(|tail| {
                    // Never the beginning of a longer word.
                    !(pt.ends_with(char::is_alphanumeric)
                        && tail.starts_with(char::is_alphanumeric))
                        && !(name && pt.len() == n && pt.starts_with(char::is_uppercase))
                })
            })
        });
        if let Some((pt, en)) = found {
            out.push_str(en);
            at += pt.len();
            name = false;
            continue;
        }
        let number = rest[n..]
            .strip_prefix(' ')
            .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()));
        out.push_str(match first {
            "em" if number => "in",
            "de" if number => "of",
            "há" if number => "for",
            "até" if number => "up to",
            "e" if number => "and",
            _ => first,
        });
        if first != " " {
            name = first.starts_with(char::is_alphabetic);
        }
        at += n;
    }
    out.push_str(&text[limit..]);
}
pub fn english(s: &str) -> String {
    if let Some(en) = table().whole.get(s) {
        return (*en).into();
    }
    let mut out = String::with_capacity(s.len());
    for line in s.split_inclusive('\n') {
        let mut rest = line;
        while let Some(i) = rest.find("   ") {
            chunk(&rest[..i], &mut out);
            out.push_str("   ");
            rest = &rest[i + 3..];
        }
        chunk(rest, &mut out);
    }
    out
}
pub fn tr(s: &str) -> Cow<'_, str> {
    if prefs::get().english {
        Cow::Owned(english(s))
    } else {
        Cow::Borrowed(s)
    }
}

static LABELS: Mutex<Vec<(i32, String)>> = Mutex::new(Vec::new());
/// Text of a new control, remembered so that the language can change at any time.
pub fn label<'a>(id: i32, class: &str, text: &'a str) -> Cow<'a, str> {
    if matches!(class, "EDIT" | "COMBOBOX") || text.is_empty() {
        return Cow::Borrowed(text);
    }
    if !matches!(id, 16 | 19) {
        let mut list = LABELS.lock().unwrap_or_else(|e| e.into_inner());
        list.push((id, text.to_owned()));
    }
    tr(text)
}
pub unsafe fn relabel(h: HWND) {
    let list = LABELS.lock().unwrap_or_else(|e| e.into_inner()).clone();
    for (id, text) in list {
        SetWindowTextW(GetDlgItem(h, id), w(&tr(&text)).as_ptr());
    }
    search_hint(h);
    field_hints(h);
    choices(h);
    treemap::refresh();
    RedrawWindow(
        h,
        nil(),
        nil(),
        RDW_INVALIDATE | RDW_ERASE | RDW_ALLCHILDREN,
    );
}
/// Fills the interval lists in the current language, keeping the selection.
pub unsafe fn choices(h: HWND) {
    let seconds = RATES.map(|r| format!("{r} segundos"));
    let minutes = tray::MINUTES.map(|m| format!("{m} minutos"));
    for (id, items, first) in [(40, &seconds[..], 1), (43, &minutes[..], 2)] {
        let combo = GetDlgItem(h, id);
        let now = SendMessageW(combo, CB_GETCURSEL, 0, 0);
        SendMessageW(combo, CB_RESETCONTENT, 0, 0);
        for text in items {
            SendMessageW(combo, CB_ADDSTRING, 0, w(&tr(text)).as_ptr() as isize);
        }
        let pick = if now < 0 { first } else { now as usize };
        SendMessageW(combo, CB_SETCURSEL, pick, 0);
    }
}
pub unsafe fn field_hints(h: HWND) {
    for (id, label) in [
        (39, "Localizar no relatório"),
        (24, "Nome ou extensão"),
        (29, "Caminho de destino"),
    ] {
        hint::set(GetDlgItem(h, id), &tr(label));
    }
}
pub unsafe fn search_hint(h: HWND) {
    hint::set(GetDlgItem(h, 70), &format!("{}    Ctrl+K", tr("Buscar")));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn table_is_sound() {
        let mut seen = std::collections::HashSet::new();
        for line in TABLE.lines() {
            let cols: Vec<_> = line.split('\t').collect();
            assert_eq!(cols.len(), 2, "{line}");
            assert!(
                cols.iter().all(|c| !c.is_empty() && c.trim() == *c),
                "{line}"
            );
            assert!(!cols[0].contains("   "), "{line}");
            assert!(seen.insert(cols[0]), "repetida: {line}");
        }
    }
    #[test]
    fn every_command_has_a_translation() {
        for name in MENU {
            assert!(table().whole.contains_key(name), "{name}");
        }
    }
    #[test]
    fn keeps_values_and_paths() {
        assert_eq!(
            english("Pastas inacessíveis   3"),
            "Inaccessible folders   3"
        );
        let path = r"1.0 GiB   C:\Users\A\Limpeza\Processos.txt";
        assert_eq!(english(path), path);
        assert_eq!(english("Processosx"), "Processosx");
        assert!(english("Rede\nProcessos\n").ends_with("Processes\n"));
        assert_eq!(english("2 GiB de 4 GiB"), "2 GiB of 4 GiB");
        assert_eq!(english("çã ú"), "çã ú");
        assert_eq!(
            english("Conexão de Rede Bluetooth"),
            "Conexão de Rede Bluetooth"
        );
    }
}
