// Intègre le manifeste (droits administrateur, thème, DPI) et limite le chargement des DLL à System32.
fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let level = std::env::var("BRIDETEMP_NIVEAU").unwrap_or("requireAdministrator".into());
    println!("cargo:rerun-if-env-changed=BRIDETEMP_NIVEAU");
    println!("cargo:rerun-if-changed=app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{dir}\\app.manifest");
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:level='{level}' uiAccess='false'");
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}
