//! Test-only transaction. No user-selected roots and no path-based deletion.
use super::*;
use std::path::PathBuf;
const DELETE_ON_CLOSE: u32 = 0x04000000;
const MAX_BYTES: u64 = 1024 * 1024;

struct Lab {
    input: PathBuf,
    output: PathBuf,
    _pins: Vec<File>,
}
struct Entry {
    src: File,
    target: PathBuf,
    bytes: u64,
    _pins: Vec<File>,
}
struct Plan {
    rules: Vec<String>,
    files: Vec<Entry>,
    bytes: u64,
}
struct Run {
    copies: Vec<File>,
    plan: Plan,
}

impl Lab {
    fn fresh() -> io::Result<Self> {
        let root = std::env::temp_dir().join(format!(
            "OptimizeDiscard-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let mut pins = lock_parents(&root)?;
        fs::create_dir(&root)?;
        pins.extend(lock_parents(&root.join("probe"))?);
        let input = root.join("source/uv/cache");
        let output = root.join("target/OptimizeCaches/uv");
        for dir in [&input, &output] {
            for ancestor in dir
                .ancestors()
                .take(3)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
            {
                fs::create_dir(ancestor)?;
                pins.extend(lock_parents(&ancestor.join("probe"))?);
            }
            pins.extend(lock_parents(&dir.join("probe"))?);
            fs::create_dir(dir.join("nested"))?;
            pins.extend(lock_parents(&dir.join("nested/probe"))?);
        }
        let lab = Self {
            input,
            output,
            _pins: pins,
        };
        for (name, data) in [
            ("first.bin", vec![19; 65537]),
            ("nested/empty.bin", vec![]),
            ("nested/end.bin", vec![7; 8]),
        ] {
            File::create_new(lab.input.join(name))?.write_all(&data)?;
        }
        Ok(lab)
    }
    fn plan(&self, names: &[&str]) -> io::Result<Plan> {
        self.select(names, &[])
    }
    fn select(&self, names: &[&str], rules: &[String]) -> io::Result<Plan> {
        if names.is_empty() || names.len() > 32 {
            return Err(fail("invalid selection"));
        }
        let mut files = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut bytes = 0u64;
        for name in names {
            let rel = Path::new(name);
            if !rel.components().all(|c| matches!(c, Component::Normal(_)))
                || name
                    .split(['\\', '/'])
                    .any(|s| s.is_empty() || s == "." || s == "..")
            {
                return Err(fail("outside fixture"));
            }
            let path = self.input.join(rel);
            let target = self.output.join(rel);
            if crate::cleaner::excluded(rules, &path)
                || crate::cleaner::excluded(rules, &target)
                || rel
                    .iter()
                    .any(|n| crate::cleaner::protected(&n.to_string_lossy().to_lowercase()))
            {
                return Err(fail("excluded or protected"));
            }
            if !seen.insert(crate::cleaner::normalized(&target)) {
                return Err(fail("duplicate"));
            }
            let mut pins = lock_parents(&path)?;
            pins.extend(lock_parents(&target)?);
            if target.try_exists()? {
                return Err(fail("conflict"));
            }
            let src = source(&path)?;
            migration::single_link(&src)?;
            let meta = src.metadata()?;
            if crate::cleaner::blocked(meta.file_attributes()) {
                return Err(fail("attributes"));
            }
            let len = meta.len();
            bytes = bytes
                .checked_add(len)
                .filter(|&n| n <= MAX_BYTES)
                .ok_or_else(|| fail("budget"))?;
            files.push(Entry {
                src,
                target,
                bytes: len,
                _pins: pins,
            });
        }
        Ok(Plan {
            files,
            bytes,
            rules: rules.to_vec(),
        })
    }
}
impl Plan {
    fn execute(self, stop: impl FnMut(usize) -> bool) -> io::Result<Run> {
        let folder = self.files[0].target.parent().unwrap();
        let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                name.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        self.checked(&[], (ok != 0).then_some(free), stop)
    }
    fn checked(
        self,
        current: &[String],
        free: Option<u64>,
        mut stop: impl FnMut(usize) -> bool,
    ) -> io::Result<Run> {
        if self.rules != current {
            return Err(fail("rules changed"));
        }
        if free.ok_or_else(|| fail("space unknown"))? < self.bytes {
            return Err(fail("shortfall"));
        }
        let mut run = Run {
            copies: vec![],
            plan: self,
        };
        let mut total = 0;
        for (index, entry) in run.plan.files.iter_mut().enumerate() {
            if stop(index) {
                return Err(fail("cancelled"));
            }
            // No reopen by name. The kernel owns rollback even on an early return.
            let mut out = OpenOptions::new()
                .write(true)
                .read(true)
                .create_new(true)
                .access_mode(0xc0000000 | DELETE)
                .share_mode(0)
                .custom_flags(NO_FOLLOW | DELETE_ON_CLOSE)
                .open(&entry.target)?;
            migration::single_link(&out)?;
            let n = io::copy(&mut entry.src, &mut out)?;
            if n != entry.bytes {
                return Err(fail("length"));
            }
            total += n;
            out.sync_all()?;
            run.copies.push(out);
        }
        if stop(run.copies.len()) {
            return Err(fail("cancelled"));
        }
        if total != run.plan.bytes {
            return Err(fail("incomplete"));
        }
        run.verify()?;
        Ok(run)
    }
}
impl Run {
    fn verify(&mut self) -> io::Result<()> {
        if self.copies.len() != self.plan.files.len() {
            return Err(fail("incomplete"));
        }
        for (dst, e) in self.copies.iter_mut().zip(&mut self.plan.files) {
            migration::single_link(&e.src)?;
            migration::single_link(dst)?;
            if dst.metadata()?.len() != e.bytes || e.src.metadata()?.len() != e.bytes {
                return Err(fail("size"));
            }
            dst.rewind()?;
            e.src.rewind()?;
            let mut a = [0u8; 8192];
            let mut b = [0u8; 8192];
            let mut left = e.bytes;
            while left > 0 {
                let n = left.min(a.len() as u64) as usize;
                e.src.read_exact(&mut a[..n])?;
                dst.read_exact(&mut b[..n])?;
                if a[..n] != b[..n] {
                    return Err(fail("content"));
                }
                left -= n as u64;
            }
        }
        Ok(())
    }
    fn rollback(mut self) -> io::Result<()> {
        self.copies.clear();
        for e in &self.plan.files {
            if e.target.try_exists()? {
                return Err(fail("residual or replacement"));
            }
        }
        Ok(())
    }
}
const NAMES: &[&str] = &["first.bin", "nested/empty.bin", "nested/end.bin"];
#[test]
fn verified_rollback() -> io::Result<()> {
    let lab = Lab::fresh()?;
    let sentinel = lab.output.join("keep");
    File::create_new(&sentinel)?.write_all(b"keep")?;
    let plan = lab.plan(NAMES)?;
    assert_eq!(plan.bytes, 65545);
    assert!(!lab.output.join(NAMES[0]).exists());
    let mut run = plan.execute(|_| false)?;
    assert!(File::open(lab.output.join(NAMES[0])).is_err());
    run.copies[0].rewind()?;
    run.copies[0].write_all(&[77])?;
    assert_eq!(run.verify().unwrap_err().to_string(), "content");
    run.rollback()?;
    assert_eq!(fs::read(&sentinel)?, b"keep");
    assert_eq!(fs::read(lab.input.join(NAMES[0]))?, vec![19; 65537]);
    lab.plan(NAMES)?.execute(|_| false)?.rollback()
}
#[test]
fn interrupted_and_raced() -> io::Result<()> {
    let lab = Lab::fresh()?;
    for limit in 0..=NAMES.len() {
        assert!(
            matches!(lab.plan(NAMES)?.execute(|i|i==limit),Err(e) if e.to_string()=="cancelled")
        );
        for n in NAMES {
            assert!(!lab.output.join(n).try_exists()?);
        }
    }
    let plan = lab.plan(NAMES)?;
    let conflict = lab.output.join(NAMES[1]);
    File::create_new(&conflict)?.write_all(b"foreign")?;
    assert!(matches!(plan.execute(|_|false),Err(e) if e.kind()==io::ErrorKind::AlreadyExists));
    assert_eq!(fs::read(conflict)?, b"foreign");
    assert!(!lab.output.join(NAMES[0]).try_exists()?);
    assert!(lab.plan(NAMES).is_err());
    Ok(())
}
#[test]
fn reject_scope_and_links() -> io::Result<()> {
    let lab = Lab::fresh()?;
    for name in [
        "",
        "../source/first.bin",
        "nested/../first.bin",
        "./first.bin",
        "first.bin:stream",
        "NUL",
        r"C:\outside",
        r"\\server\share",
        "missing",
    ] {
        assert!(lab.plan(&[name]).is_err());
    }
    assert!(lab.plan(&["first.bin", "FIRST.bin"]).is_err());
    fs::hard_link(lab.input.join(NAMES[0]), lab.output.join("alias"))?;
    assert!(lab.plan(NAMES).is_err());
    assert_eq!(fs::read(lab.output.join("alias"))?, vec![19; 65537]);
    Ok(())
}

// Force an exit without Rust destructors. Only the child owns the copy handles.
#[test]
fn exit_with_live_handles() -> io::Result<()> {
    const KEY: &str = "OPTIMIZE_DISCARD_EXIT_TEST_40";
    if std::env::var_os(KEY).is_some() {
        let lab = Lab::fresh()?;
        File::create_new(lab.output.join("keep"))?.write_all(b"sentinel")?;
        let run = lab.plan(NAMES)?.execute(|_| false)?;
        assert_eq!(run.copies.len(), 3);
        let leaf = lab
            .input
            .ancestors()
            .nth(3)
            .unwrap()
            .file_name()
            .unwrap()
            .to_str()
            .unwrap();
        println!("LAB={leaf}");
        io::stdout().flush()?;
        std::process::exit(67);
    }
    let child = std::process::Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "transfer::migration_lab::exit_with_live_handles",
            "--nocapture",
        ])
        .env(KEY, "yes")
        .output()?;
    assert_eq!(child.status.code(), Some(67));
    let output = String::from_utf8_lossy(&child.stdout);
    let leaf = output.split("LAB=").nth(1).unwrap().lines().next().unwrap();
    assert!(
        leaf.starts_with("OptimizeDiscard-")
            && leaf.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    );
    let root = std::env::temp_dir().join(leaf);
    let _pins = lock_parents(&root.join("target/OptimizeCaches/uv/nested/probe"))?;
    let _src = lock_parents(&root.join("source/uv/cache/nested/probe"))?;
    for (name, len) in NAMES.iter().zip([65537, 0, 8]) {
        assert!(!root
            .join("target/OptimizeCaches/uv")
            .join(name)
            .try_exists()?);
        assert_eq!(
            fs::metadata(root.join("source/uv/cache").join(name))?.len(),
            len
        );
    }
    assert_eq!(
        fs::read(root.join("target/OptimizeCaches/uv/keep"))?,
        b"sentinel"
    );
    Ok(())
}

#[test]
fn exclusion_and_space_gate() -> io::Result<()> {
    use crate::cleaner::normalized;
    let lab = Lab::fresh()?;
    for block in [lab.input.join("nested"), lab.output.join("first.bin")] {
        let rules = [normalized(&block)];
        assert!(lab.select(NAMES, &rules).is_err());
        assert!(
            matches!(lab.plan(NAMES)?.checked(&rules,Some(MAX_BYTES),|_|false),Err(e) if e.to_string()=="rules changed")
        );
    }
    File::create_new(lab.input.join("Cookies"))?.write_all(b"protected")?;
    assert!(lab.plan(&["Cookies"]).is_err());
    for (space, reason) in [
        (None, "space unknown"),
        (Some(0), "shortfall"),
        (Some(65544), "shortfall"),
    ] {
        assert!(
            matches!(lab.plan(NAMES)?.checked(&[],space,|_|false),Err(e) if e.to_string()==reason)
        );
    }
    for n in NAMES {
        assert!(!lab.output.join(n).try_exists()?);
    }
    lab.plan(NAMES)?
        .checked(&[], Some(65545), |_| false)?
        .rollback()?;
    lab.plan(&[NAMES[1]])?
        .checked(&[], Some(0), |_| false)?
        .rollback()
}

// Separate, bounded laboratory snapshot, never serialized or accepted from the UI.
type Index = std::collections::BTreeMap<PathBuf, integrity::Stamp>;
struct Snapshot {
    rules: Vec<String>,
    files: Index,
    bytes: Vec<Vec<u8>>,
}
impl Lab {
    fn index(&self, rules: &[String]) -> io::Result<Index> {
        let mut files = Index::new();
        let mut size = 0u64;
        migration::visit_missing(
            self.input.ancestors().nth(2).unwrap(),
            &self.input,
            self.output.ancestors().nth(2).unwrap(),
            rules,
            || false,
            |relative, handle| {
                let info = integrity::stamp(handle)?;
                size = size
                    .checked_add(info.1)
                    .filter(|n| *n <= MAX_BYTES)
                    .ok_or_else(|| fail("budget"))?;
                if files.len() >= 32 || files.insert(relative.to_owned(), info).is_some() {
                    return Err(fail("invalid selection"));
                }
                Ok(())
            },
        )?;
        if files.is_empty() {
            return Err(fail("empty inventory"));
        }
        Ok(files)
    }
    fn lock_index(&self, index: &Index, rules: &[String]) -> io::Result<Plan> {
        let paths = index
            .keys()
            .map(|p| p.to_str().ok_or_else(|| fail("path")))
            .collect::<io::Result<Vec<_>>>()?;
        let plan = self.select(&paths, rules)?;
        for (entry, stamp) in plan.files.iter().zip(index.values()) {
            if integrity::stamp(&entry.src)? != *stamp {
                return Err(fail("changed during lock"));
            }
        }
        Ok(plan)
    }
    fn snapshot(&self, rules: &[String]) -> io::Result<Snapshot> {
        let files = self.index(rules)?;
        let mut plan = self.lock_index(&files, rules)?;
        let mut bytes = Vec::new();
        for entry in &mut plan.files {
            let mut data = vec![0; entry.bytes as usize];
            entry.src.read_exact(&mut data)?;
            bytes.push(data);
        }
        Ok(Snapshot {
            rules: rules.to_vec(),
            files,
            bytes,
        })
    }
    fn prepare(&self, prior: Snapshot, current: &[String]) -> io::Result<Plan> {
        if prior.rules != current {
            return Err(fail("rules changed"));
        }
        let now = self.index(current)?;
        if now.keys().ne(prior.files.keys()) {
            return Err(fail("inventory changed"));
        }
        let mut plan = self.lock_index(&now, current)?;
        for (((entry, old), stamp), expected) in plan
            .files
            .iter_mut()
            .zip(prior.files.values())
            .zip(now.values())
            .zip(prior.bytes)
        {
            if old.4 != stamp.4 {
                return Err(fail("identity changed"));
            }
            if old.1 != stamp.1 {
                return Err(fail("length changed"));
            }
            let mut bytes = vec![0; expected.len()];
            entry.src.read_exact(&mut bytes)?;
            entry.src.rewind()?;
            if bytes != expected {
                return Err(fail("content changed"));
            }
            if stamp != old {
                return Err(fail("metadata changed"));
            }
        }
        Ok(plan)
    }
}

#[test]
fn inventory_roundtrip() -> io::Result<()> {
    let lab = Lab::fresh()?;
    File::create_new(lab.input.join("Cookies"))?.write_all(b"private")?;
    File::create_new(lab.output.join("first.bin"))?.write_all(b"other")?;
    let rules = [crate::cleaner::normalized(
        &lab.output.join("nested/empty.bin"),
    )];
    let snap = lab.snapshot(&rules)?;
    assert_eq!(snap.files.len(), 1);
    assert!(snap.files.contains_key(Path::new("nested/end.bin")));
    let plan = lab.prepare(snap, &rules)?;
    assert_eq!(plan.bytes, 8);
    let run = plan.checked(&rules, Some(8), |_| false)?;
    assert_eq!(run.copies.len(), 1);
    run.rollback()?;
    assert_eq!(fs::read(lab.output.join("first.bin"))?, b"other");
    assert_eq!(fs::read(lab.input.join("Cookies"))?, b"private");
    for name in ["Cookies", "nested/empty.bin", "nested/end.bin"] {
        assert!(!lab.output.join(name).try_exists()?);
    }
    Ok(())
}

#[test]
fn same_size_content_and_identity() -> io::Result<()> {
    let lab = Lab::fresh()?;
    let path = lab.input.join("nested/end.bin");
    let before = lab.snapshot(&[])?;
    let time = fs::metadata(&path)?.modified()?;
    let mut file = OpenOptions::new().write(true).open(&path)?;
    file.write_all(&[9; 8])?;
    file.set_modified(time)?;
    drop(file);
    assert_eq!(fs::metadata(&path)?.modified()?, time);
    assert!(matches!(lab.prepare(before,&[]),Err(e) if e.to_string()=="content changed"));
    let before = lab.snapshot(&[])?;
    let saved = lab.input.parent().unwrap().join("saved.bin");
    fs::rename(&path, &saved)?;
    let mut replacement = File::create_new(&path)?;
    replacement.write_all(&[9; 8])?;
    replacement.set_modified(time)?;
    drop(replacement);
    assert_eq!(fs::read(&path)?, fs::read(saved)?);
    assert!(matches!(lab.prepare(before,&[]),Err(e) if e.to_string()=="identity changed"));
    for n in NAMES {
        assert!(!lab.output.join(n).try_exists()?);
    }
    Ok(())
}

#[test]
fn inventory_drift() -> io::Result<()> {
    let lab = Lab::fresh()?;
    let rules = [crate::cleaner::normalized(&lab.input.join("nested"))];
    let old = lab.snapshot(&[])?;
    assert!(matches!(lab.prepare(old,&rules),Err(e) if e.to_string()=="rules changed"));
    let old = lab.snapshot(&rules)?;
    assert!(matches!(lab.prepare(old,&[]),Err(e) if e.to_string()=="rules changed"));
    let old = lab.snapshot(&[])?;
    File::create_new(lab.input.join("added.bin"))?;
    assert!(matches!(lab.prepare(old,&[]),Err(e) if e.to_string()=="inventory changed"));
    let old = lab.snapshot(&[])?;
    File::create_new(lab.output.join("first.bin"))?.write_all(b"keep")?;
    assert!(matches!(lab.prepare(old,&[]),Err(e) if e.to_string()=="inventory changed"));
    assert_eq!(fs::read(lab.output.join("first.bin"))?, b"keep");
    Ok(())
}

#[test]
fn inventory_beyond_display_limit() -> io::Result<()> {
    let lab = Lab::fresh()?;
    for i in 0..23 {
        File::create_new(lab.input.join(format!("extra{i}.bin")))?.write_all(&[1])?;
    }
    let before = lab.snapshot(&[])?;
    assert_eq!(before.files.len(), 26);
    let plan = lab.prepare(before, &[])?;
    assert_eq!(plan.bytes, 65568);
    let run = plan.execute(|_| false)?;
    assert_eq!(run.copies.len(), 26);
    run.rollback()?;
    assert_eq!(fs::read_dir(&lab.input)?.count(), 25);
    Ok(())
}

#[test]
fn inventory_late_conflict() -> io::Result<()> {
    let lab = Lab::fresh()?;
    let plan = lab.prepare(lab.snapshot(&[])?, &[])?;
    let last = plan.files.last().unwrap().target.clone();
    File::create_new(&last)?.write_all(b"foreign")?;
    assert!(matches!(plan.execute(|_|false),Err(e) if e.kind()==io::ErrorKind::AlreadyExists));
    for n in NAMES {
        let p = lab.output.join(n);
        if p != last {
            assert!(!p.try_exists()?);
        }
    }
    assert_eq!(fs::read(last)?, b"foreign");
    Ok(())
}

#[path = "recovery_lab.rs"]
mod recovery;
