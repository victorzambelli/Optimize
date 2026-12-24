//! Windows power plans: list and explicit selection. Plan settings are never edited.
use std::{
    fmt::Write,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{Foundation::LocalFree, System::Power::*},
};

/// The plan confirmed by the user, by identifier and not only by its number.
static CHOSEN: std::sync::Mutex<Option<(u32, u16, u16, [u8; 8])>> = std::sync::Mutex::new(None);

struct Plan {
    id: GUID,
    name: String,
    active: bool,
}
fn key(g: &GUID) -> (u32, u16, u16, [u8; 8]) {
    (g.data1, g.data2, g.data3, g.data4)
}
fn name(id: &GUID) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut bytes = 1024u32;
    // SAFETY: writable buffer and its exact size in bytes.
    let status = unsafe {
        PowerReadFriendlyName(
            null_mut(),
            id,
            null(),
            null(),
            buf.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    let n = buf.iter().position(|&c| c == 0)?;
    let text = String::from_utf16_lossy(&buf[..n]).replace(char::is_control, " ");
    (status == 0 && !text.trim().is_empty()).then_some(text)
}
fn active() -> Option<GUID> {
    let mut raw: *mut GUID = null_mut();
    // SAFETY: Windows allocates the GUID, copied before the single LocalFree.
    unsafe {
        if PowerGetActiveScheme(null_mut(), &mut raw) != 0 || raw.is_null() {
            return None;
        }
        let id = *raw;
        LocalFree(raw.cast());
        Some(id)
    }
}
fn number(g: &GUID) -> u128 {
    let tail = u64::from_be_bytes(g.data4);
    (u128::from(g.data1) << 96)
        | (u128::from(g.data2) << 80)
        | (u128::from(g.data3) << 64)
        | u128::from(tail)
}
fn enumerated() -> Vec<GUID> {
    let mut out = Vec::new();
    for index in 0..32 {
        let mut id = GUID::from_u128(0);
        let mut bytes = std::mem::size_of::<GUID>() as u32;
        // SAFETY: one GUID-sized output per index.
        let status = unsafe {
            PowerEnumerate(
                null_mut(),
                null(),
                null(),
                ACCESS_SCHEME,
                index,
                (&mut id as *mut GUID).cast(),
                &mut bytes,
            )
        };
        if status != 0 {
            break;
        }
        out.push(id);
    }
    out
}
/// Known plans first, so that the numbers stay the same after a switch.
fn merge(known: &[u128], now: impl Iterator<Item = u128>) -> Vec<u128> {
    let mut out = Vec::new();
    for id in known.iter().copied().chain(now) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    out
}
/// With Modern Standby, Windows and powercfg leave out plans that are not active, although they
/// still exist and can be applied. The plans seen at a switch are remembered for the way back.
fn plans() -> Vec<Plan> {
    let current = active();
    // A remembered plan that was deleted no longer has a name in Windows.
    let known: Vec<u128> = crate::prefs::get()
        .plans
        .into_iter()
        .filter(|id| name(&GUID::from_u128(*id)).is_some())
        .collect();
    let now = enumerated().into_iter().chain(current);
    let current = current.map(|g| key(&g));
    merge(&known, now.map(|g| number(&g)))
        .into_iter()
        .map(GUID::from_u128)
        .map(|id| Plan {
            name: name(&id).unwrap_or_else(|| "Plano sem nome".into()),
            active: current == Some(key(&id)),
            id,
        })
        .collect()
}
pub fn active_name() -> Option<String> {
    name(&active()?)
}
pub fn report() -> String {
    let plans = plans();
    if plans.is_empty() {
        return "Planos de energia indisponíveis.".into();
    }
    let mut out = String::from("PLANOS DE ENERGIA\nDigite o número, desmarque Bloquear alterações e escolha Aplicar plano. O Optimize não altera as configurações internas dos planos.\n\n");
    for (i, p) in plans.iter().enumerate() {
        let _ = writeln!(
            out,
            "{}   {}{}",
            i + 1,
            p.name,
            if p.active { "   •   ativo" } else { "" }
        );
    }
    if plans.len() == 1 {
        out.push_str("\nO Windows mostra um único plano agora. Em notebooks com Modern Standby, use o modo de energia nas Configurações do Windows.\n");
    }
    out
}
fn pick(plans: &[Plan], text: &str) -> Option<usize> {
    let i = text.trim().parse::<usize>().ok()?.checked_sub(1)?;
    (i < plans.len() && !plans[i].active).then_some(i)
}
pub fn question(text: &str) -> Option<String> {
    let plans = plans();
    let i = pick(&plans, text)?;
    let from = plans
        .iter()
        .find(|p| p.active)
        .map_or("indisponível", |p| &p.name);
    *CHOSEN.lock().unwrap_or_else(|e| e.into_inner()) = Some(key(&plans[i].id));
    Some(format!(
        "Trocar o plano de energia do Windows?\n\nAtual: {from}\nNovo: {}\n\nVale para todo o computador até uma nova troca. Para desfazer, aplique o plano atual novamente.",
        plans[i].name
    ))
}
pub fn apply(text: &str) -> String {
    let chosen = CHOSEN.lock().unwrap_or_else(|e| e.into_inner()).take();
    let plans = plans();
    let Some(i) = pick(&plans, text) else {
        return "Recusado: informe o número de um plano que não esteja ativo.".into();
    };
    if chosen != Some(key(&plans[i].id)) {
        return "Recusado: os planos mudaram após a confirmação.".into();
    }
    let before = plans.iter().position(|p| p.active);
    // Before the switch: afterwards Windows may hide the previous plan.
    let ids: Vec<u128> = plans.iter().map(|p| number(&p.id)).collect();
    let saved = crate::prefs::edit(|p| p.plans = ids).is_ok();
    // SAFETY: an identifier of a plan that Windows has just named.
    let status = unsafe { PowerSetActiveScheme(null_mut(), &plans[i].id) };
    if status != 0 || active().map(|g| key(&g)) != Some(key(&plans[i].id)) {
        return format!("Falha: o Windows não aplicou o plano (código {status}).");
    }
    let mut out = format!("Plano aplicado   {}\n", plans[i].name);
    if let Some(n) = before {
        let _ = writeln!(
            out,
            "Para desfazer, aplique o número   {}   {}",
            n + 1,
            plans[n].name
        );
    }
    if !saved && !cfg!(test) {
        out.push_str("O plano anterior não foi salvo. Desfaça antes de fechar o Optimize.\n");
    }
    format!("{out}\n{}", report())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choice_is_explicit() {
        let make = |active| Plan {
            id: GUID::from_u128(1),
            name: "x".into(),
            active,
        };
        let list = [make(true), make(false)];
        assert_eq!(pick(&list, " 2 "), Some(1));
        for bad in ["1", "0", "3", "", "-1", "dois"] {
            assert_eq!(pick(&list, bad), None, "{bad}");
        }
    }
    #[test]
    fn hidden_plan_keeps_its_number() {
        // Windows showed 1 and 2, then only 1 after the switch.
        assert_eq!(merge(&[1, 2], [1].into_iter()), [1, 2]);
        assert_eq!(merge(&[1, 2], [3, 2, 1, 3].into_iter()), [1, 2, 3]);
        assert_eq!(merge(&[], [2, 2].into_iter()), [2]);
        let id = 0x60699155_be25_4402_871a_309cf6a645a3;
        assert_eq!(number(&GUID::from_u128(id)), id);
        // A plan that does not exist has no name, so it is not offered.
        assert!(name(&GUID::from_u128(0x0a11_dead_0000_4000_8000_0000_0000_0001)).is_none());
    }
    #[test]
    fn nothing_is_applied_without_its_confirmation() {
        let plans = plans();
        assert_eq!(plans.iter().filter(|p| p.active).count(), 1);
        *CHOSEN.lock().unwrap() = None;
        for n in 1..=plans.len() {
            assert!(apply(&n.to_string()).starts_with("Recusado"));
        }
    }
    #[test]
    fn reads_without_changing() {
        let before = active().map(|g| key(&g));
        assert!(!report().is_empty());
        assert_eq!(active().map(|g| key(&g)), before);
    }
}
