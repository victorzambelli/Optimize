//! Test-only, fixed fixture names. A supervising test holds the original receipt.
//! No journal-supplied paths, no user cache, no file removal during recovery.
use super::*;
use std::ffi::OsStr;
use std::process::{Command, Stdio};

const KEY: &str = "OPTIMIZE_RECOVERY_FIXTURE_42";
const DATA: [(&str, usize, u8); 3] = [
    ("first.bin", 65537, 19),
    ("nested/empty.bin", 0, 0),
    ("nested/end.bin", 8, 7),
];

fn require(ok: bool) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(fail("unverified lab batch"))
    }
}
fn receipt_entry(f: &mut File, len: usize, val: u8) -> io::Result<String> {
    check_stream(f)?;
    let stamp = integrity::stamp(f)?;
    require(!stamp.0 && stamp.1 == len as u64)?;
    f.rewind()?;
    let mut bytes = vec![0; len];
    f.read_exact(&mut bytes)?;
    require(bytes.iter().all(|&b| b == val))?;
    Ok(format!("{stamp:?} {}\n", f.metadata()?.file_attributes()))
}
fn header(root: &Path, pins: &mut Vec<File>) -> io::Result<String> {
    let mut record = String::from("OptimizeDiscard-v1\n");
    for dir in [
        "",
        "source/uv/cache",
        "source/uv/cache/nested",
        "target/OptimizeCaches/uv",
        "target/OptimizeCaches/uv/nested",
        "return",
    ] {
        let mut locks = lock_parents(&root.join(dir).join("probe"))?;
        let id = integrity::stamp(locks.last().ok_or_else(|| fail("directory"))?)?.4;
        record.push_str(&format!("{id:?}\n"));
        pins.append(&mut locks);
    }
    Ok(record)
}
// Trusted controller only. Never serialize the key to the lab files, command line or environment.
struct Key([u8; 32]);
#[link(name = "bcrypt")]
extern "system" {
    fn BCryptGenRandom(alg: *mut c_void, out: *mut u8, len: u32, flags: u32) -> i32;
    fn BCryptOpenAlgorithmProvider(
        alg: *mut *mut c_void,
        name: *const u16,
        provider: *const u16,
        flags: u32,
    ) -> i32;
    fn BCryptHash(
        alg: *mut c_void,
        key: *const u8,
        key_len: u32,
        input: *const u8,
        len: u32,
        out: *mut u8,
        out_len: u32,
    ) -> i32;
    fn BCryptCloseAlgorithmProvider(alg: *mut c_void, flags: u32) -> i32;
}
impl Key {
    fn fresh() -> io::Result<Self> {
        let mut key = Self([0; 32]);
        require(unsafe { BCryptGenRandom(std::ptr::null_mut(), key.0.as_mut_ptr(), 32, 2) } == 0)?;
        Ok(key)
    }
    fn read() -> io::Result<Self> {
        let mut key = Self([0; 32]);
        io::stdin().read_exact(&mut key.0)?;
        Ok(key)
    }
    fn tag(&self, leaf: &str, data: &[u8]) -> io::Result<[u8; 32]> {
        require(data.len() <= 8192 && leaf.len() <= 128)?;
        let input = [
            b"OptimizeDiscard-v2\0".as_slice(),
            leaf.as_bytes(),
            b"\0",
            data,
        ]
        .concat();
        let name: Vec<_> = "SHA256".encode_utf16().chain([0]).collect();
        let mut alg = std::ptr::null_mut();
        let mut tag = [0; 32];
        // CNG HMAC provider. All buffers live through the synchronous calls.
        unsafe {
            require(
                BCryptOpenAlgorithmProvider(&mut alg, name.as_ptr(), std::ptr::null(), 8) == 0,
            )?;
            let status = BCryptHash(
                alg,
                self.0.as_ptr(),
                32,
                input.as_ptr(),
                input.len() as u32,
                tag.as_mut_ptr(),
                32,
            );
            let closed = BCryptCloseAlgorithmProvider(alg, 0);
            require(status == 0 && closed == 0)?;
        }
        Ok(tag)
    }
}
impl Drop for Key {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            unsafe { std::ptr::write_volatile(byte, 0) }
        }
    }
}
fn writer(key: &Key, point: &str) -> io::Result<std::process::Output> {
    let mut child = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "transfer::migration_lab::recovery::stage_worker",
            "--nocapture",
        ])
        .env("OPT_STAGE_CHILD_42", "yes")
        .env("OPT_CUT_43", point)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child.stdin.take().unwrap().write_all(&key.0)?;
    child.wait_with_output()
}
struct Session {
    key: Key,
    root: PathBuf,
    receipt: String,
}
impl Session {
    fn stage() -> io::Result<Self> {
        let key = Key::read()?;
        let lab = Lab::fresh()?;
        let root = lab.input.ancestors().nth(3).unwrap().to_owned();
        fs::create_dir(root.join("return"))?;
        let lab_id = root.file_name().unwrap().to_str().unwrap();
        let mode = std::env::var("OPT_CUT_43").unwrap_or_default();
        let cut = |point: &str| {
            if mode == point {
                println!("CUT43={lab_id}");
                io::stdout().flush().unwrap();
                std::process::exit(69);
            }
        };
        File::create_new(lab.output.join("keep"))?.write_all(b"third party")?;
        let mut pins = vec![];
        let mut receipt = header(&root, &mut pins)?;
        let mut plan = lab.prepare(lab.snapshot(&[])?, &[])?;
        require(plan.files.len() == DATA.len())?;
        for (name, len, val) in DATA {
            let path = lab.output.join(name);
            let e = plan
                .files
                .iter_mut()
                .find(|e| e.target == path)
                .ok_or_else(|| fail("not selected"))?;
            receipt += &receipt_entry(&mut e.src, len, val)?;
            e.src.rewind()?;
            {
                let mut out = OpenOptions::new()
                    .create_new(true)
                    .write(true)
                    .share_mode(0)
                    .custom_flags(NO_FOLLOW)
                    .open(&path)?;
                if name == "first.bin" && mode == "partial-copy" {
                    io::copy(&mut (&mut e.src).take(4096), &mut out)?;
                    out.sync_all()?;
                    cut("partial-copy");
                }
                require(io::copy(&mut e.src, &mut out)? == len as u64)?;
                out.sync_all()?;
                // Bind the receipt to the created handle before reopening for final timestamps.
                let id = integrity::stamp(&out)?.4;
                drop(out);
                let mut copy = source(&path)?;
                require(integrity::stamp(&copy)?.4 == id)?;
                receipt += &receipt_entry(&mut copy, len, val)?;
                if name == "first.bin" {
                    cut("first");
                }
            }
        }
        cut("copies");
        // A crash can leave a partial local record. Only the final external
        // publication authorizes a retry after all writer handles have closed.
        let mut log = File::create_new(root.join("receipt.txt"))?;
        cut("empty-log");
        let (first, last) = receipt.as_bytes().split_at(receipt.len() / 2);
        log.write_all(first)?;
        log.sync_all()?;
        cut("partial-log");
        log.write_all(last)?;
        log.sync_all()?;
        drop(log);
        cut("before-commit");
        let marker = reference(&root)?;
        let _guard = lock_parents(&marker)?;
        let mut staged = OpenOptions::new()
            .create_new(true)
            .write(true)
            .access_mode(0x40000000 | DELETE)
            .share_mode(0)
            .custom_flags(NO_FOLLOW)
            .open(marker.with_extension("partial"))?;
        staged.write_all(&key.tag(lab_id, receipt.as_bytes())?)?;
        staged.write_all(first)?;
        staged.sync_all()?;
        cut("partial-reference");
        staged.write_all(last)?;
        staged.sync_all()?;
        publish(&staged, &marker)?;
        cut("committed");
        Ok(Self { root, receipt, key })
    }
    fn child(&self, interrupt: bool) -> io::Result<i32> {
        let mut proc = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "transfer::migration_lab::recovery::reopen_worker",
            ])
            .env(KEY, self.root.file_name().unwrap())
            .env("OPT_RECOVERY_STOP", if interrupt { "1" } else { "0" })
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        proc.stdin.as_mut().unwrap().write_all(&self.key.0)?;
        proc.stdin
            .take()
            .unwrap()
            .write_all(self.receipt.as_bytes())?;
        Ok(proc.wait()?.code().unwrap_or(-1))
    }
    fn dest(&self) -> PathBuf {
        self.root.join("target/OptimizeCaches/uv")
    }
    fn preserved(&self) -> io::Result<()> {
        require(fs::read(self.dest().join("keep"))? == b"third party")?;
        for (name, len, val) in DATA {
            require(fs::read(self.root.join("source/uv/cache").join(name))? == vec![val; len])?;
        }
        Ok(())
    }
}

// No fallback to unsigned v1 witnesses.
fn reference(root: &Path) -> io::Result<PathBuf> {
    let leaf = root
        .file_name()
        .and_then(OsStr::to_str)
        .ok_or_else(|| fail("leaf"))?;
    let p = std::env::temp_dir().join(format!("OptWitness-{leaf}.receipt"));
    valid(&p)?;
    Ok(p)
}

fn recover(leaf: &OsStr) -> io::Result<()> {
    let text = leaf.to_str().ok_or_else(|| fail("name"))?;
    let (pid, nonce) = text
        .strip_prefix("OptimizeDiscard-")
        .and_then(|s| s.split_once('-'))
        .ok_or_else(|| fail("root"))?;
    require(
        pid.parse::<u32>().is_ok()
            && nonce.parse::<u128>().is_ok()
            && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
    )?;
    let root = std::env::temp_dir().join(leaf);
    let marker = reference(&root)?;
    let _guard = lock_parents(&marker)?;
    let mut witness = source(&marker)?;
    migration::single_link(&witness)?;
    let key = Key::read()?;
    let mut tag = [0; 32];
    witness.read_exact(&mut tag)?;
    let mut trusted = String::new();
    (&mut witness).take(8193).read_to_string(&mut trusted)?;
    require(!trusted.is_empty() && trusted.len() <= 8192)?;
    let expected = key.tag(text, trusted.as_bytes())?;
    require(
        tag.iter()
            .zip(expected)
            .fold(0u8, |diff, (a, b)| diff | (*a ^ b))
            == 0,
    )?;
    if std::env::var_os("OPT_OFFLINE_43").is_none() {
        let mut supplied = String::new();
        io::stdin().take(8193).read_to_string(&mut supplied)?;
        require(supplied == trusted)?;
    }
    let mut pins = Vec::new();
    let mut actual = header(&root, &mut pins)?;
    let mut log = source(&root.join("receipt.txt"))?;
    migration::single_link(&log)?;
    let mut record = String::new();
    (&mut log).take(8193).read_to_string(&mut record)?;
    require(record == trusted)?;
    let mut pending = Vec::new();
    let mut held = Vec::new();
    for (i, (name, len, val)) in DATA.into_iter().enumerate() {
        let mut original = source(&root.join("source/uv/cache").join(name))?;
        actual += &receipt_entry(&mut original, len, val)?;
        held.push(original);
        let active = root.join("target/OptimizeCaches/uv").join(name);
        let parked = root.join("return").join(format!("owned-{i}"));
        valid(&parked)?;
        let exists = active.try_exists()?;
        require(exists != parked.try_exists()?)?;
        let mut copy = OpenOptions::new()
            .access_mode(0x80000000 | DELETE)
            .share_mode(0)
            .custom_flags(NO_FOLLOW)
            .open(if exists { &active } else { &parked })?;
        actual += &receipt_entry(&mut copy, len, val)?;
        if exists {
            pending.push((copy, parked))
        } else {
            held.push(copy)
        }
    }
    require(actual == trusted)?;
    for (file, to) in pending {
        publish(&file, &to)?;
        if std::env::var("OPT_RECOVERY_STOP").as_deref() == Ok("1") {
            std::process::exit(67);
        }
    }
    Ok(())
}
#[test]
fn reopen_worker() {
    if let Some(leaf) = std::env::var_os(KEY) {
        std::process::exit(if recover(&leaf).is_ok() { 0 } else { 68 });
    }
}
#[test]
fn return_and_resume() -> io::Result<()> {
    for stop in [false, true] {
        let s = closed_writer()?;
        if stop {
            assert_eq!(s.child(true)?, 67);
            assert!(s.root.join("return/owned-0").exists());
            assert!(s.dest().join(DATA[1].0).exists());
        }
        assert_eq!(s.child(false)?, 0);
        assert_eq!(s.child(false)?, 0);
        for (i, (name, len, val)) in DATA.into_iter().enumerate() {
            assert!(!s.dest().join(name).try_exists()?);
            assert_eq!(
                fs::read(s.root.join(format!("return/owned-{i}")))?,
                vec![val; len]
            );
        }
        s.preserved()?;
    }
    Ok(())
}
#[test]
fn refuse_unowned() -> io::Result<()> {
    for mode in [
        "content",
        "identity",
        "ambiguous",
        "missing",
        "link",
        "journal",
        "stream",
    ] {
        let s = closed_writer()?;
        let end = s.dest().join(DATA[2].0);
        let other = s.root.join("foreign");
        match mode {
            "content" => {
                let ts = fs::metadata(&end)?.modified()?;
                let mut f = OpenOptions::new().write(true).open(&end)?;
                f.write_all(&[8; 8])?;
                f.set_modified(ts)?;
            }
            "identity" => {
                fs::rename(&end, &other)?;
                File::create_new(&end)?.write_all(&[7; 8])?;
            }
            "ambiguous" => {
                File::create_new(s.root.join("return/owned-2"))?.write_all(b"foreign")?
            }
            "missing" => fs::rename(&end, &other)?,
            "link" => fs::hard_link(&end, &other)?,
            "journal" => OpenOptions::new()
                .append(true)
                .open(s.root.join("receipt.txt"))?
                .write_all(b"invalid")?,
            "stream" => {
                File::create_new(format!("{}:extra", end.display()))?.write_all(b"foreign")?
            }
            _ => unreachable!(),
        }
        let before = fs::read(&end).ok();
        assert_eq!(s.child(false)?, 68, "{mode}");
        assert_eq!(fs::read(&end).ok(), before);
        assert!(s.dest().join(DATA[0].0).exists());
        assert!(!s.root.join("return/owned-0").exists());
        s.preserved()?;
    }
    Ok(())
}

// The supervisor receives the original record over a pipe before the writer exits.
// Recovery must not trust a mutable disk record by itself.
#[test]
fn stage_worker() -> io::Result<()> {
    if std::env::var_os("OPT_STAGE_CHILD_42").is_some() {
        let s = Session::stage()?;
        println!(
            "BEGIN42\n{}\n{}END42",
            s.root.file_name().unwrap().to_str().unwrap(),
            s.receipt
        );
    }
    Ok(())
}
fn closed_writer() -> io::Result<Session> {
    let key = Key::fresh()?;
    let out = writer(&key, "")?;
    require(out.status.success())?;
    let text = String::from_utf8(out.stdout)
        .map_err(|_| fail("record"))?
        .replace("\r\n", "\n");
    let (_, data) = text.split_once("BEGIN42\n").ok_or_else(|| fail("start"))?;
    let (leaf, data) = data.split_once('\n').ok_or_else(|| fail("leaf"))?;
    require(
        leaf.starts_with("OptimizeDiscard-")
            && leaf.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
    )?;
    let (record, _) = data.split_once("END42").ok_or_else(|| fail("end"))?;
    Ok(Session {
        key,
        root: std::env::temp_dir().join(leaf),
        receipt: record.to_owned(),
    })
}
#[test]
fn closed_writer_conflicts() -> io::Result<()> {
    for mode in ["source", "parked", "replacement", "busy"] {
        let s = closed_writer()?;
        assert_eq!(s.child(true)?, 67);
        let parked = s.root.join("return/owned-0");
        let original = s.root.join("source/uv/cache/nested/end.bin");
        let mut busy = None;
        match mode {
            "source" => fs::write(&original, [3; 8])?,
            "parked" => OpenOptions::new()
                .write(true)
                .open(&parked)?
                .write_all(b"x")?,
            "replacement" => File::create_new(s.dest().join("first.bin"))?.write_all(b"foreign")?,
            "busy" => busy = Some(source(&s.dest().join("nested/end.bin"))?),
            _ => unreachable!(),
        }
        let saved = fs::read(&parked)?;
        assert_eq!(s.child(false)?, 68, "{mode}");
        drop(busy);
        assert_eq!(fs::read(&parked)?, saved);
        assert!(s.dest().join("nested/empty.bin").exists());
        assert_eq!(fs::read(s.dest().join("nested/end.bin"))?, [7; 8]);
        assert_eq!(fs::read(s.dest().join("keep"))?, b"third party");
        if mode == "replacement" {
            assert_eq!(fs::read(s.dest().join("first.bin"))?, b"foreign");
        }
        if mode == "source" {
            assert_eq!(fs::read(original)?, [3; 8]);
        } else {
            s.preserved()?;
        }
    }
    Ok(())
}

// No receipt is passed. An independent controller must supply the ephemeral key.
fn keyed(root: &Path, stop: bool, key: Option<&Key>) -> io::Result<i32> {
    let mut proc = Command::new(std::env::current_exe()?)
        .args([
            "--exact",
            "transfer::migration_lab::recovery::reopen_worker",
        ])
        .env(KEY, root.file_name().unwrap())
        .env("OPT_OFFLINE_43", "1")
        .env("OPT_RECOVERY_STOP", if stop { "1" } else { "0" })
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()?;
    let mut pipe = proc.stdin.take().unwrap();
    if let Some(k) = key {
        if let Err(e) = pipe.write_all(&k.0) {
            if e.kind() != io::ErrorKind::BrokenPipe {
                return Err(e);
            }
        }
    }
    drop(pipe);
    let status = proc.wait()?;
    Ok(status.code().unwrap_or(-1))
}
fn crash_at(point: &str) -> io::Result<Session> {
    let key = Key::fresh()?;
    let out = writer(&key, point)?;
    require(out.status.code() == Some(69))?;
    let msg = String::from_utf8(out.stdout).map_err(|_| fail("encoding"))?;
    let leaf = msg
        .split_once("CUT43=")
        .and_then(|(_, s)| s.lines().next())
        .ok_or_else(|| fail("missing id"))?;
    require(
        leaf.starts_with("OptimizeDiscard-")
            && leaf.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
    )?;
    Ok(Session {
        key,
        root: std::env::temp_dir().join(leaf),
        receipt: String::new(),
    })
}
#[test]
fn incomplete_creation() -> io::Result<()> {
    for point in [
        "partial-copy",
        "first",
        "copies",
        "empty-log",
        "partial-log",
        "before-commit",
        "partial-reference",
    ] {
        let s = crash_at(point)?;
        let record = s.root.join("receipt.txt");
        let log = fs::read(&record).ok();
        match point {
            "partial-copy" | "first" | "copies" => assert!(log.is_none()),
            "empty-log" => assert_eq!(log.as_deref(), Some(&[][..])),
            _ => assert!(!log.as_ref().unwrap().is_empty()),
        }
        let snapshot = || DATA.map(|(name, _, _)| fs::read(s.dest().join(name)).ok());
        let before = snapshot();
        assert_eq!(
            before[0].as_ref().unwrap().len(),
            if point == "partial-copy" { 4096 } else { 65537 }
        );
        assert!(!reference(&s.root)?.try_exists()?);
        assert_eq!(keyed(&s.root, false, Some(&s.key))?, 68, "{point}");
        assert_eq!(snapshot(), before);
        assert_eq!(fs::read(&record).ok(), log);
        assert!(fs::read_dir(s.root.join("return"))?.next().is_none());
        s.preserved()?;
    }
    Ok(())
}
#[test]
fn keyed_recovery() -> io::Result<()> {
    let s = crash_at("committed")?;
    assert_eq!(keyed(&s.root, true, Some(&s.key))?, 67);
    assert!(s.root.join("return/owned-0").exists());
    assert_eq!(keyed(&s.root, false, Some(&s.key))?, 0);
    assert_eq!(keyed(&s.root, false, Some(&s.key))?, 0);
    for (i, (name, n, b)) in DATA.into_iter().enumerate() {
        assert!(!s.dest().join(name).try_exists()?);
        assert_eq!(
            fs::read(s.root.join(format!("return/owned-{i}")))?,
            vec![b; n]
        );
    }
    s.preserved()
}
#[test]
fn refuse_keyed_drift() -> io::Result<()> {
    for mode in ["log", "reference", "cross", "changed", "replacement"] {
        let s = crash_at("committed")?;
        let end = s.dest().join(DATA[2].0);
        match mode {
            "log" => OpenOptions::new()
                .write(true)
                .open(s.root.join("receipt.txt"))?
                .set_len(32)?,
            "reference" => OpenOptions::new()
                .write(true)
                .open(reference(&s.root)?)?
                .set_len(32)?,
            "cross" => {
                let other = crash_at("committed")?;
                fs::write(reference(&s.root)?, fs::read(reference(&other.root)?)?)?;
            }
            "changed" => fs::write(&end, [8; 8])?,
            "replacement" => {
                fs::rename(&end, s.root.join("old"))?;
                File::create_new(&end)?.write_all(&[7; 8])?;
            }
            _ => unreachable!(),
        }
        let before = fs::read(&end)?;
        assert_eq!(keyed(&s.root, false, Some(&s.key))?, 68, "{mode}");
        assert_eq!(fs::read(&end)?, before);
        assert!(fs::read_dir(s.root.join("return"))?.next().is_none());
        s.preserved()?;
    }
    Ok(())
}

#[test]
fn authenticated_batch() -> io::Result<()> {
    let s = crash_at("committed")?;
    let marker = reference(&s.root)?;
    let local = s.root.join("receipt.txt");
    let saved = fs::read(&marker)?;
    let original = fs::read(&local)?;
    assert_eq!(&saved[32..], original.as_slice());
    assert_eq!(keyed(&s.root, false, None)?, 68);
    assert_eq!(keyed(&s.root, false, Some(&Key::fresh()?))?, 68);
    // Substitute a file and rebuild both public records to match the new identity.
    let path = s.dest().join(DATA[2].0);
    fs::rename(&path, s.root.join("preserved"))?;
    File::create_new(&path)?.write_all(&[7; 8])?;
    let mut altered = header(&s.root, &mut Vec::new())?;
    for (name, n, b) in DATA {
        for dir in [s.root.join("source/uv/cache"), s.dest()] {
            altered += &receipt_entry(&mut source(&dir.join(name))?, n, b)?;
        }
    }
    assert_ne!(altered.as_bytes(), original);
    fs::write(&local, altered.as_bytes())?;
    fs::write(&marker, [&saved[..32], altered.as_bytes()].concat())?;
    assert_eq!(keyed(&s.root, false, Some(&s.key))?, 68);
    fs::write(&marker, altered.as_bytes())?;
    assert_eq!(keyed(&s.root, false, Some(&s.key))?, 68);
    assert!(fs::read_dir(s.root.join("return"))?.next().is_none());
    assert_eq!(fs::read(&path)?, [7; 8]);
    assert_eq!(fs::read(s.root.join("preserved"))?, [7; 8]);
    s.preserved()
}
