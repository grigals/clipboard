//! Adds the icon, the version details and the manifest to the program. The resource object is
//! written directly, so no Windows SDK is needed and every Rust toolchain can link it.

use std::path::PathBuf;

const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency><dependentAssembly><assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/></dependentAssembly></dependency>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges><requestedExecutionLevel level="asInvoker" uiAccess="false"/></requestedPrivileges></security></trustInfo>
  <application xmlns="urn:schemas-microsoft-com:asm.v3"><windowsSettings>
    <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    <longPathAware xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">true</longPathAware>
  </windowsSettings></application>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application><supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/></application></compatibility>
</assembly>"#;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=PASTEHISTORY_REPO");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let machine: u16 = match std::env::var("CARGO_CFG_TARGET_ARCH")
        .unwrap_or_default()
        .as_str()
    {
        "x86_64" => 0x8664,
        "aarch64" => 0xAA64,
        _ => return Ok(()),
    };
    if os != "windows" {
        return Ok(());
    }
    let ico = std::fs::read("assets/icon.ico")?;
    let mut items: Vec<(u32, u32, Vec<u8>)> = vec![];
    // The .ico directory becomes a group resource that points at numbered pictures.
    let n = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = ico[..6].to_vec();
    for i in 0..n {
        let e = &ico[6 + i * 16..22 + i * 16];
        let len = u32::from_le_bytes(e[8..12].try_into()?) as usize;
        let at = u32::from_le_bytes(e[12..16].try_into()?) as usize;
        group.extend(&e[..12]);
        group.extend((i as u16 + 1).to_le_bytes());
        items.push((3, i as u32 + 1, ico[at..at + len].to_vec()));
    }
    items.push((14, 1, group));
    items.push((16, 1, version_info()));
    items.push((24, 1, MANIFEST.as_bytes().to_vec()));
    let out = PathBuf::from(std::env::var("OUT_DIR")?).join("resources.o");
    std::fs::write(&out, object(machine, &items))?;
    println!("cargo:rustc-link-arg-bins={}", out.display());
    Ok(())
}

fn wide(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

fn pad4(v: &mut Vec<u8>) {
    while !v.len().is_multiple_of(4) {
        v.push(0);
    }
}

/// One block of a version resource: length, value length, kind, name, value, children.
fn block(key: &str, value: &[u8], text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut v = vec![0, 0];
    let len = if text { value.len() / 2 } else { value.len() };
    v.extend((len as u16).to_le_bytes());
    v.extend((text as u16).to_le_bytes());
    v.extend(wide(key));
    pad4(&mut v);
    v.extend(value);
    for c in children {
        pad4(&mut v);
        v.extend(c);
    }
    let n = v.len() as u16;
    v[..2].copy_from_slice(&n.to_le_bytes());
    v
}

fn version_info() -> Vec<u8> {
    let num = |k: &str| {
        std::env::var(k)
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(0)
    };
    let (a, b, c) = (
        num("CARGO_PKG_VERSION_MAJOR"),
        num("CARGO_PKG_VERSION_MINOR"),
        num("CARGO_PKG_VERSION_PATCH"),
    );
    let (ms, ls) = (a << 16 | b, c << 16);
    let fixed: Vec<u8> = [
        0xFEEF04BDu32,
        0x10000,
        ms,
        ls,
        ms,
        ls,
        0x3F,
        0,
        0x40004,
        1,
        0,
        0,
        0,
    ]
    .iter()
    .flat_map(|x| x.to_le_bytes())
    .collect();
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let strings: Vec<Vec<u8>> = [
        ("CompanyName", "PasteHistory"),
        ("FileDescription", "PasteHistory"),
        ("FileVersion", version.as_str()),
        ("InternalName", "PasteHistory"),
        ("OriginalFilename", "PasteHistory.exe"),
        ("ProductName", "PasteHistory"),
        ("ProductVersion", version.as_str()),
    ]
    .iter()
    .map(|(k, v)| block(k, &wide(v), true, &[]))
    .collect();
    let table = block("040904B0", &[], true, &strings);
    let sfi = block("StringFileInfo", &[], true, &[table]);
    let tr = block("Translation", &[0x09, 0x04, 0xB0, 0x04], false, &[]);
    let vfi = block("VarFileInfo", &[], true, &[tr]);
    block("VS_VERSION_INFO", &fixed, false, &[sfi, vfi])
}

/// A COFF object with one .rsrc section: type → id → language → data.
fn object(machine: u16, items: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut types: Vec<u32> = items.iter().map(|i| i.0).collect();
    types.dedup();
    let count = |t: u32| items.iter().filter(|i| i.0 == t).count();
    let root = 16 + 8 * types.len();
    let level2: usize = types.iter().map(|&t| 16 + 8 * count(t)).sum();
    let level3 = items.len() * 24;
    let leaves = root + level2 + level3;
    let data = leaves + items.len() * 16;
    let dir = |n: usize| -> Vec<u8> {
        let mut v = vec![0u8; 14];
        v.extend((n as u16).to_le_bytes());
        v
    };
    let mut s: Vec<u8> = dir(types.len());
    let mut at = root;
    for &t in &types {
        s.extend(t.to_le_bytes());
        s.extend((at as u32 | 0x8000_0000).to_le_bytes());
        at += 16 + 8 * count(t);
    }
    let mut k = 0;
    for &t in &types {
        s.extend(dir(count(t)));
        for i in items.iter().filter(|i| i.0 == t) {
            s.extend(i.1.to_le_bytes());
            s.extend(((root + level2 + k * 24) as u32 | 0x8000_0000).to_le_bytes());
            k += 1;
        }
    }
    for k in 0..items.len() {
        s.extend(dir(1));
        s.extend(1033u32.to_le_bytes());
        s.extend(((leaves + k * 16) as u32).to_le_bytes());
    }
    let mut offs = vec![];
    let mut at = data;
    for i in items {
        offs.push(at);
        at += i.2.len().div_ceil(8) * 8;
    }
    for (i, off) in items.iter().zip(&offs) {
        s.extend((*off as u32).to_le_bytes());
        s.extend((i.2.len() as u32).to_le_bytes());
        s.extend([0u8; 8]);
    }
    for i in items {
        s.extend(&i.2);
        while !s.len().is_multiple_of(8) {
            s.push(0);
        }
    }
    let relocs = items.len();
    let sym_at = 60 + s.len() + relocs * 10;
    let mut o = vec![];
    o.extend(machine.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(0u32.to_le_bytes());
    o.extend((sym_at as u32).to_le_bytes());
    o.extend(1u32.to_le_bytes());
    o.extend(0u32.to_le_bytes());
    o.extend(b".rsrc\0\0\0");
    o.extend([0u8; 8]);
    o.extend((s.len() as u32).to_le_bytes());
    o.extend(60u32.to_le_bytes());
    o.extend(((60 + s.len()) as u32).to_le_bytes());
    o.extend(0u32.to_le_bytes());
    o.extend((relocs as u16).to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o.extend(0x4030_0040u32.to_le_bytes());
    o.extend(&s);
    // Each data entry holds an address the linker fills in (ADDR32NB).
    let kind: u16 = if machine == 0x8664 { 3 } else { 2 };
    for k in 0..relocs {
        o.extend(((leaves + k * 16) as u32).to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(kind.to_le_bytes());
    }
    o.extend(b".rsrc\0\0\0");
    o.extend(0u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o.extend([3, 0]);
    o.extend(4u32.to_le_bytes());
    o
}
