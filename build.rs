// Embeds the .exe icon. icon.res is prebuilt from icon.rc with the Windows SDK: rc /fo icon.res icon.rc
fn main() {
    println!("cargo:rerun-if-changed=assets/icon.res");
    // Only the MSVC linker accepts a .res file directly.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        println!("cargo:rustc-link-arg-bins={dir}/assets/icon.res");
    }
}
