//! Local interface preferences. A missing or damaged file means the defaults.
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::Mutex,
};

const HEADER: &str = "OPTIMIZE-PREFS-1";
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub light: bool,
    pub color: usize,
    pub english: bool,
    pub large: bool,
    pub widget: bool,
    pub place: Option<(i32, i32)>,
    pub hidden: BTreeSet<usize>,
    /// Cleaning groups marked in the last confirmed run.
    pub clean: Option<BTreeSet<String>>,
    /// Power plans seen at the last switch, in the order shown.
    pub plans: Vec<u128>,
}
impl Prefs {
    const fn new() -> Self {
        Self {
            light: false,
            color: 0,
            english: false,
            large: false,
            widget: false,
            place: None,
            hidden: BTreeSet::new(),
            clean: None,
            plans: Vec::new(),
        }
    }
    fn write(&self) -> String {
        let flag = |b: bool| if b { "1" } else { "0" };
        let mut s = format!(
            "{HEADER}\nlight={}\ncolor={}\nenglish={}\nlarge={}\nwidget={}\n",
            flag(self.light),
            self.color,
            flag(self.english),
            flag(self.large),
            flag(self.widget)
        );
        if let Some((x, y)) = self.place {
            s.push_str(&format!("place={x},{y}\n"));
        }
        for id in &self.hidden {
            s.push_str(&format!("hide={id}\n"));
        }
        for id in &self.plans {
            s.push_str(&format!("plan={id:032x}\n"));
        }
        if let Some(clean) = &self.clean {
            s.push_str("clean=\n");
            for label in clean {
                s.push_str(&format!("clean={label}\n"));
            }
        }
        s
    }
    fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next()? != HEADER {
            return None;
        }
        let mut p = Self::new();
        for (key, v) in lines.filter_map(|l| l.split_once('=')) {
            match key {
                "light" => p.light = v == "1",
                "color" => p.color = v.parse::<usize>().ok()? % 4,
                "english" => p.english = v == "1",
                "large" => p.large = v == "1",
                "widget" => p.widget = v == "1",
                "place" => {
                    p.place = v
                        .split_once(',')
                        .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)))
                }
                "hide" => {
                    p.hidden
                        .extend(v.parse::<usize>().ok().filter(|i| can_hide(*i)));
                }
                "clean" => {
                    let set = p.clean.get_or_insert_with(BTreeSet::new);
                    if !v.is_empty() && set.len() < 64 {
                        set.insert(v.into());
                    }
                }
                "plan" => {
                    if let Ok(id) = u128::from_str_radix(v, 16) {
                        if p.plans.len() < 32 {
                            p.plans.push(id);
                        }
                    }
                }
                _ => (),
            }
        }
        Some(p)
    }
}
pub fn can_hide(id: usize) -> bool {
    crate::ORDER.contains(&id) && !matches!(id, 0 | crate::PREFS)
}

static STATE: Mutex<Prefs> = Mutex::new(Prefs::new());
fn state() -> std::sync::MutexGuard<'static, Prefs> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn get() -> Prefs {
    state().clone()
}
/// Changes the current session and saves. The session keeps the choice even if saving fails.
pub fn edit(change: impl FnOnce(&mut Prefs)) -> Result<(), String> {
    let text = {
        let mut p = state();
        change(&mut p);
        p.write()
    };
    let file = folder()
        .ok_or("pasta local indisponível")?
        .join("preferences.txt");
    replace(&file, &text)
}
pub fn load() {
    let read = || {
        let file = folder()?.join("preferences.txt");
        (file.metadata().ok()?.len() < 65536).then_some(())?;
        Prefs::parse(&std::fs::read_to_string(file).ok()?)
    };
    if let Some(p) = read() {
        *state() = p;
    }
}

/// `%LOCALAPPDATA%\Optimize4`, created when missing.
pub fn folder() -> Option<PathBuf> {
    // Unit tests never touch the real profile.
    if cfg!(test) {
        return None;
    }
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("OPTIMIZE_PREFS_DIR").map(PathBuf::from) {
        return p.is_dir().then_some(p);
    }
    crate::storage::checked_dir(&crate::cleaner::custom_root()?.join("Optimize4"), true).ok()
}
/// Writes a complete new file before replacing the previous one.
pub fn replace(file: &Path, text: &str) -> Result<(), String> {
    let temp = file.with_extension(format!("{}.new", std::process::id()));
    let result = std::fs::write(&temp, text).and_then(|()| std::fs::rename(&temp, file));
    result.map_err(|e| {
        let _ = std::fs::remove_file(&temp);
        e.to_string()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip_and_damage() {
        let mut p = Prefs::new();
        assert_eq!(Prefs::parse(&p.write()), Some(p.clone()));
        p.light = true;
        p.color = 3;
        p.english = true;
        p.place = Some((-1200, 40));
        p.hidden = [12, 18].into();
        p.clean = Some(BTreeSet::new());
        p.plans = vec![7, u128::MAX];
        assert_eq!(Prefs::parse(&p.write()), Some(p.clone()));
        p.clean = Some(["Chrome".into(), "Opera GX".into()].into());
        assert_eq!(Prefs::parse(&p.write()), Some(p));
        assert_eq!(Prefs::parse("x\nlight=1"), None);
        assert_eq!(Prefs::parse("OPTIMIZE-PREFS-1\ncolor=x"), None);
        // The overview and this panel always stay reachable.
        let text = format!(
            "OPTIMIZE-PREFS-1\nhide=0\nhide={}\nhide=9999\nhide=5\nplace=1\nnew=1",
            crate::PREFS
        );
        assert_eq!(Prefs::parse(&text).unwrap().hidden, [5].into());
    }
    #[test]
    fn replaces_the_whole_file() {
        let file = std::env::temp_dir().join(format!("opt-prefs-{}.txt", std::process::id()));
        replace(&file, "um texto longo").unwrap();
        replace(&file, "dois").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "dois");
        std::fs::remove_file(&file).unwrap();
        assert!(folder().is_none());
    }
}
