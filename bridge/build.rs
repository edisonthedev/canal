//! Gives canal.exe its icon, name and version, which Windows shows in Task Manager, in the list of
//! installed apps and among the startup apps. The resources are small and fixed, so they are
//! written by hand here instead of pulling in a build dependency and a resource compiler. Both
//! linkers take a `.res` file as it is.

use std::{env, fs, path::PathBuf};

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect()
}

fn align(bytes: &mut Vec<u8>) {
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
}

/// One node of the version tree: length, value length, value type, key, value, children.
fn node(key: &str, value: &[u8], value_length: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = vec![0, 0];
    out.extend((value_length as u16).to_le_bytes());
    out.extend(u16::from(text).to_le_bytes());
    out.extend(utf16(key));
    align(&mut out);
    out.extend(value);
    for child in children {
        align(&mut out);
        out.extend(child);
    }
    let length = (out.len() as u16).to_le_bytes();
    out[..2].copy_from_slice(&length);
    out
}

fn string(key: &str, value: &str) -> Vec<u8> {
    node(key, &utf16(value), value.encode_utf16().count() + 1, true, &[])
}

/// A resource entry with numeric type and name.
fn entry(kind: u16, name: u16, flags: u16, language: u16, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for id in [kind, name] {
        out.extend([0xff, 0xff]);
        out.extend(id.to_le_bytes());
    }
    out.extend(0u32.to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend(language.to_le_bytes());
    out.extend([0; 8]);
    out.extend(data);
    align(&mut out);
    out
}

/// An `.ico` file becomes one resource per image, plus a group that lists them by number.
fn icon(ico: &[u8]) -> Vec<u8> {
    let count = u16::from_le_bytes([ico[4], ico[5]]);
    let mut out = Vec::new();
    let mut group = ico[..6].to_vec();
    for (id, record) in (1..=count).zip(ico[6..].chunks_exact(16)) {
        let length = u32::from_le_bytes(record[8..12].try_into().unwrap()) as usize;
        let offset = u32::from_le_bytes(record[12..16].try_into().unwrap()) as usize;
        out.extend(entry(3, id, 0x1010, 0x0409, &ico[offset..offset + length]));
        // The same record as in the file, with the image's number where its position was.
        group.extend(&record[..12]);
        group.extend(id.to_le_bytes());
    }
    out.extend(entry(14, 1, 0x1030, 0x0409, &group));
    out
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/canal.ico");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let version = env::var("CARGO_PKG_VERSION").unwrap();
    let part = |name: &str| env::var(name).unwrap().parse::<u32>().unwrap();
    let high = part("CARGO_PKG_VERSION_MAJOR") << 16 | part("CARGO_PKG_VERSION_MINOR");
    let low = part("CARGO_PKG_VERSION_PATCH") << 16;

    // VS_FIXEDFILEINFO: signature, structure version, file and product version, flag mask, flags,
    // OS (Windows NT), type (application), subtype, date.
    let fixed: Vec<u8> = [0xfeef_04bd, 0x0001_0000, high, low, high, low, 0x3f, 0, 0x0004_0004, 1, 0, 0, 0]
        .iter()
        .flat_map(|word: &u32| word.to_le_bytes())
        .collect();
    let strings = [
        string("CompanyName", "edisonthedev"),
        string("FileDescription", "Canal headset bridge"),
        string("FileVersion", &version),
        string("InternalName", "canal"),
        string("OriginalFilename", "canal.exe"),
        string("ProductName", "Canal"),
        string("ProductVersion", &version),
    ];
    let table = node("040904b0", &[], 0, true, &strings);
    let translation = node("Translation", &[0x09, 0x04, 0xb0, 0x04], 4, false, &[]);
    let info = node(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len(),
        false,
        &[node("StringFileInfo", &[], 0, true, &[table]), node("VarFileInfo", &[], 0, true, &[translation])],
    );

    // A .res file opens with an empty entry that marks it as 32-bit.
    let mut res = entry(0, 0, 0, 0, &[]);
    res.extend(icon(&fs::read("assets/canal.ico").unwrap()));
    res.extend(entry(16, 1, 0x0030, 0x0409, &info));

    let path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("version.res");
    fs::write(&path, res).unwrap();
    println!("cargo:rustc-link-arg-bin=canal={}", path.display());
}
