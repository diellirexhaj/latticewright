//! Puts the icon into the programs on Windows. The linker takes a resource file as it is, so this
//! needs no resource compiler.

use std::path::PathBuf;

const ICON: &str = "assets/latticewright.ico";

/// One resource: its size, its kind and number, and the data, padded to four bytes.
fn resource(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(32u32.to_le_bytes());
    for number in [0xffff, kind, 0xffff, id] {
        out.extend(number.to_le_bytes());
    }
    // Version of the data, flags, language, version and characteristics
    out.extend([0u8; 4]);
    out.extend(0x1010u16.to_le_bytes());
    out.extend(0x0409u16.to_le_bytes());
    out.extend([0u8; 8]);
    out.extend(data);
    out.resize(out.len().next_multiple_of(4), 0);
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let icon = std::fs::read(ICON).expect("the icon");
    let count = u16::from_le_bytes([icon[4], icon[5]]);
    let mut out = Vec::new();
    // Every resource file starts with an empty one.
    resource(&mut out, 0, 0, &[]);
    out[20..32].fill(0);
    let mut group = icon[..6].to_vec();
    for i in 0..count {
        let entry = &icon[6 + 16 * i as usize..][..16];
        let number = |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("four bytes")) as usize;
        resource(&mut out, 3, i + 1, &icon[number(12)..][..number(8)]);
        group.extend(&entry[..12]);
        group.extend((i + 1).to_le_bytes());
    }
    resource(&mut out, 14, 1, &group);
    let path = PathBuf::from(std::env::var("OUT_DIR").expect("cargo sets it")).join("icon.res");
    std::fs::write(&path, out).expect("the resource file");
    println!("cargo:rustc-link-arg-bins={}", path.display());
}
