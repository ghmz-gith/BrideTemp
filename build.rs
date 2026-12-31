// Intègre l'icône et le manifeste (droits administrateur, thème, DPI), et limite le chargement des DLL à System32.
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let level = std::env::var("BRIDETEMP_NIVEAU").unwrap_or("requireAdministrator".into());
    println!("cargo:rerun-if-env-changed=BRIDETEMP_NIVEAU");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rerun-if-changed=docs/icon.ico");
    let res = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&res, icon_resource(&std::fs::read("docs/icon.ico").unwrap())).unwrap();
    println!("cargo:rustc-link-arg-bins={}", res.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='{level}' uiAccess='false'");
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}

/// Convertit un .ico en fichier .res, sans outil externe : une ressource par taille, puis leur index (n° 1).
fn icon_resource(ico: &[u8]) -> Vec<u8> {
    fn add(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes()); // taille de cet en-tête
        for v in [0xFFFF, kind, 0xFFFF, id, 0, 0, 0x1010, 0, 0, 0, 0, 0] {
            out.extend((v as u16).to_le_bytes());
        }
        out.extend(data);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let mut out = Vec::new();
    add(&mut out, 0, 0, &[]); // entrée vide qui ouvre tout fichier .res
    let mut index = ico[..6].to_vec();
    for i in 0..u16::from_le_bytes([ico[4], ico[5]]) {
        let e = &ico[6 + 16 * i as usize..][..16];
        let at = |p: usize| u32::from_le_bytes(e[p..p + 4].try_into().unwrap()) as usize;
        add(&mut out, 3, i + 1, &ico[at(12)..][..at(8)]);
        index.extend(&e[..12]);
        index.extend((i + 1).to_le_bytes());
    }
    add(&mut out, 14, 1, &index);
    out
}
