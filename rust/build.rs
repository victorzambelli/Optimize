//! Pack the shell icon without depending on a separately installed Windows SDK
//! or windres. One read-only COFF section with image-relative relocations.
use std::{env, fs, path::PathBuf};

fn word(out: &mut Vec<u8>, n: usize) {
    out.extend(u16::try_from(n).unwrap().to_le_bytes());
}
fn dword(out: &mut Vec<u8>, n: usize) {
    out.extend(u32::try_from(n).unwrap().to_le_bytes());
}
fn directory(out: &mut Vec<u8>, entries: &[(usize, usize)]) {
    out.extend([0; 14]);
    word(out, entries.len());
    for &(id, offset) in entries {
        dword(out, id);
        dword(out, offset);
    }
}
fn main() {
    println!("cargo:rerun-if-changed=Optimize.ico");
    if env::var("CARGO_CFG_TARGET_OS").unwrap() != "windows" {
        return;
    }
    let (machine, rva) = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "x86_64" => (0x8664, 3),
        "x86" => (0x14c, 7),
        "aarch64" => (0xaa64, 2),
        _ => panic!("Unsupported COFF architecture"),
    };
    let ico = include_bytes!("Optimize.ico");
    assert_eq!(&ico[..4], &[0, 0, 1, 0]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = ico[..6].to_vec();
    let mut images = Vec::new();
    for i in 0..count {
        let e = &ico[6 + 16 * i..][..16];
        let size = u32::from_le_bytes(e[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(e[12..16].try_into().unwrap()) as usize;
        images.push(&ico[offset..offset + size]);
        group.extend(&e[..12]);
        word(&mut group, i + 1);
    }
    images.push(&group);
    // RT_ICON and RT_GROUP_ICON -> numeric IDs -> neutral language -> data.
    let sub = 1 << 31;
    let group_dir = 32 + 16 + 8 * count;
    let langs = group_dir + 24;
    let data = langs + 24 * images.len();
    let mut section = Vec::new();
    directory(&mut section, &[(3, sub + 32), (14, sub + group_dir)]);
    directory(
        &mut section,
        &(0..count)
            .map(|i| (i + 1, sub + langs + i * 24))
            .collect::<Vec<_>>(),
    );
    directory(&mut section, &[(1, sub + langs + count * 24)]);
    for i in 0..images.len() {
        directory(&mut section, &[(0, data + 16 * i)]);
    }
    let mut reloc = Vec::new();
    let mut offset = data + 16 * images.len();
    for bytes in &images {
        dword(&mut reloc, section.len());
        dword(&mut reloc, 0); // symbol index of .rsrc
        word(&mut reloc, rva);
        dword(&mut section, offset);
        dword(&mut section, bytes.len());
        section.extend([0; 8]);
        offset += bytes.len().next_multiple_of(4);
    }
    for bytes in images {
        section.extend(bytes);
        section.resize(section.len().next_multiple_of(4), 0);
    }
    assert_eq!(section.len(), offset);
    let mut obj = Vec::new();
    word(&mut obj, machine);
    word(&mut obj, 1);
    dword(&mut obj, 0);
    dword(&mut obj, 60 + offset + reloc.len());
    dword(&mut obj, 1);
    dword(&mut obj, 0);
    let name = b".rsrc\0\0\0";
    obj.extend(name);
    obj.extend([0; 8]);
    dword(&mut obj, offset);
    dword(&mut obj, 60);
    dword(&mut obj, 60 + offset);
    dword(&mut obj, 0);
    word(&mut obj, count + 1);
    word(&mut obj, 0);
    dword(&mut obj, 0x40300040);
    obj.extend(section);
    obj.extend(reloc);
    obj.extend(name);
    obj.extend([0, 0, 0, 0, 1, 0, 0, 0, 3, 0]);
    dword(&mut obj, 4);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icon.obj");
    fs::write(&out, obj).unwrap();
    println!("cargo:rustc-link-arg-bin=optimize={}", out.display());
}
