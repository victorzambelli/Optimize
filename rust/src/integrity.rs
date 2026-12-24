//! Bounded, read-only verification of two local directories after a transfer.
use super::*;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};
const ENTRIES: usize = 4096;
const BYTES: u64 = 128 * 1024 * 1024;
pub(super) type Stamp = (bool, u64, u64, u64, [u64; 3]);
type Tree = BTreeMap<PathBuf, Stamp>;

pub(super) fn stamp(file: &File) -> io::Result<Stamp> {
    let m = file.metadata()?;
    if m.file_attributes() & RISK != 0 || !(m.is_dir() || m.is_file()) {
        return Err(fail("item incompatível"));
    }
    if m.is_file() {
        super::migration::single_link(file)?;
    }
    let mut id = [0u64; 3];
    // FILE_ID_INFO contains a 64-bit volume serial and a 128-bit file identifier.
    if unsafe { GetFileInformationByHandleEx(file.as_raw_handle(), 18, id.as_mut_ptr().cast(), 24) }
        == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok((
        m.is_dir(),
        m.len(),
        m.creation_time(),
        m.last_write_time(),
        id,
    ))
}

fn check(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err(fail("cancelada pelo usuário"))
    } else {
        Ok(())
    }
}

fn inventory(root: &Path, stop: &AtomicBool) -> io::Result<Tree> {
    let mut tree = Tree::new();
    let mut todo = vec![root.to_owned()];
    while let Some(dir) = todo.pop() {
        check(stop)?;
        let _pins = lock_parents(&dir.join("probe"))?;
        for item in fs::read_dir(&dir)? {
            check(stop)?;
            if tree.len() >= ENTRIES {
                return Err(fail("limite de 4096 entradas por pasta"));
            }
            let item = item?;
            let path = item.path();
            valid(&path)?;
            let m = item.metadata()?;
            if m.file_attributes() & RISK != 0 || !(m.is_dir() || m.is_file()) {
                return Err(fail("item redirecionado, criptografado ou sob demanda"));
            }
            let handle = OpenOptions::new()
                .access_mode(0x80)
                .share_mode(3)
                .custom_flags(DIRECTORY | NO_FOLLOW)
                .open(&path)?;
            let info = stamp(&handle)?;
            let relative = path
                .strip_prefix(root)
                .map_err(|_| fail("fora da pasta"))?
                .to_owned();
            if tree.insert(relative, info).is_some() {
                return Err(fail("nome ambíguo"));
            }
            if info.0 {
                todo.push(path)
            }
        }
    }
    Ok(tree)
}

fn equal(a: &Path, b: &Path, before: &Stamp, after: &Stamp, stop: &AtomicBool) -> io::Result<bool> {
    let _a = lock_parents(a)?;
    let _b = lock_parents(b)?;
    let mut left = source(a)?;
    let mut right = source(b)?;
    let len = before.1;
    if stamp(&left)? != *before || stamp(&right)? != *after {
        return Err(fail("arquivo alterado"));
    }
    let mut x = vec![0; 65536];
    let mut y = vec![0; 65536];
    let mut remaining = len;
    while remaining > 0 {
        check(stop)?;
        let n = remaining.min(x.len() as u64) as usize;
        left.read_exact(&mut x[..n])?;
        right.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
        remaining -= n as u64;
    }
    Ok(true)
}

fn verify(a: &Path, b: &Path, stop: &AtomicBool, budget: u64) -> io::Result<String> {
    check(stop)?;
    valid(a)?;
    valid(b)?;
    let _a = lock_parents(&a.join("probe"))?;
    let _b = lock_parents(&b.join("probe"))?;
    let left = PathBuf::from(a.canonicalize()?.to_string_lossy().to_lowercase());
    let right = PathBuf::from(b.canonicalize()?.to_string_lossy().to_lowercase());
    if left.starts_with(&right) || right.starts_with(&left) {
        return Err(fail("use pastas distintas, sem sobreposição"));
    }
    let origin = inventory(a, stop)?;
    let dest = inventory(b, stop)?;
    let mut notes = String::new();
    let mut differences = 0;
    let mut matching = 0;
    let mut total = 0;
    let mut note = |status: &str, path: &Path| {
        differences += 1;
        if differences <= 32 {
            notes.push_str(&format!("{status}    {}\n", path.display()));
        }
    };
    for (path, original) in &origin {
        let (dir, len, ..) = *original;
        check(stop)?;
        match dest.get(path) {
            None => note("Ausente no destino", path),
            Some(other) if dir != other.0 => note("Tipo diferente", path),
            Some(_) if dir => {}
            Some(other) if len != other.1 => note("Tamanho diferente", path),
            Some(other) => {
                if len > budget - total {
                    return Err(fail("limite de leitura de 128 MiB por lado"));
                }
                total += len;
                if equal(&a.join(path), &b.join(path), original, other, stop)? {
                    matching += 1
                } else {
                    note("Conteúdo diferente", path)
                }
            }
        }
    }
    for path in dest.keys().filter(|k| !origin.contains_key(*k)) {
        note("Extra no destino", path)
    }
    let now_a = inventory(a, stop)?;
    let now_b = inventory(b, stop)?;
    if origin != now_a || dest != now_b {
        return Err(fail("as pastas mudaram durante a análise"));
    }
    check(stop)?;
    let status = if differences > 0 {
        "DIFERENÇAS ENCONTRADAS"
    } else if matching == 0 {
        "SEM ARQUIVOS PARA VALIDAR"
    } else {
        "CONTEÚDO CONFERIDO"
    };
    Ok(format!("{status}\nOrigem    {}\nDestino    {}\n\nArquivos iguais byte a byte: {matching}\nDiferenças: {differences} (até 32 abaixo)\n{notes}\nSomente leitura. Nomes exatos, estrutura e dados dos arquivos. Não compara permissões ou datas entre pastas. A análise não é uma fotografia simultânea. Preserve a origem.",a.display(),b.display()))
}
pub fn report(a: &Path, b: &Path) -> String {
    verify(a,b,&crate::storage::CANCEL,BYTES).unwrap_or_else(|e|format!("VERIFICAÇÃO INCONCLUSIVA\n{e}\nPreserve a origem. Use duas pastas locais distintas, sem links ou arquivos em uso."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transfer_integrity_fixture() {
        let root = std::env::temp_dir().join(format!(
            "opt-compare-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let a = root.join("origem á");
        let b = root.join("cópia");
        let stop = AtomicBool::new(false);
        for dir in [&a, &b] {
            fs::create_dir(dir).unwrap();
            fs::create_dir(dir.join("empty")).unwrap();
        }
        let test = || verify(&a, &b, &stop, BYTES);
        assert!(test().unwrap().contains("SEM ARQUIVOS"));
        let mut bytes = vec![42; 65537];
        for dir in [&a, &b] {
            fs::write(dir.join("x"), &bytes).unwrap();
            fs::write(dir.join("empty/zero"), []).unwrap();
        }
        assert!(test().unwrap().contains("byte a byte: 2"));
        assert!(verify(&a, &b, &stop, 1).is_err());
        assert!(verify(&a, &a, &stop, BYTES).is_err());
        assert!(verify(&a, &a.join("empty"), &stop, BYTES).is_err());
        bytes[65536] = 0;
        fs::write(b.join("x"), &bytes).unwrap();
        fs::write(a.join("missing"), b"a").unwrap();
        fs::write(b.join("extra"), b"b").unwrap();
        fs::create_dir(a.join("type")).unwrap();
        fs::write(b.join("type"), []).unwrap();
        fs::write(b.join("empty/zero"), [1]).unwrap();
        let text = test().unwrap();
        for label in [
            "Conteúdo diferente",
            "Tamanho diferente",
            "Ausente no destino",
            "Extra no destino",
            "Tipo diferente",
            "Diferenças: 5",
        ] {
            assert!(text.contains(label), "{text}");
        }
        assert_eq!(fs::read(b.join("x")).unwrap(), bytes);
        let busy = File::open(a.join("x")).unwrap();
        assert!(test().is_err());
        drop(busy);
        stop.store(true, Ordering::Relaxed);
        assert!(test().is_err());
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn rejects_shared_backing() {
    let root = std::env::temp_dir().join(format!(
        "OptLink-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let a = root.join("a");
    let b = root.join("b");
    fs::create_dir(&a).unwrap();
    fs::create_dir(&b).unwrap();
    fs::write(a.join("zero"), []).unwrap();
    fs::hard_link(a.join("zero"), b.join("zero")).unwrap();
    let stop = AtomicBool::new(false);
    assert!(verify(&a, &b, &stop, BYTES)
        .unwrap_err()
        .to_string()
        .contains("links"));
    assert!(verify(&b, &a, &stop, BYTES)
        .unwrap_err()
        .to_string()
        .contains("links"));
}
