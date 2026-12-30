fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Match macOS/Linux 8 MiB main-thread stack on Windows (default is 1 MiB).
        println!("cargo:rustc-link-arg-bin=sandcastle=/STACK:8388608");
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // Devices with 16 KB memory pages refuse libraries aligned to 4 KB.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
        // release.yml matches the archived unstripped .so to the shipped one by this ID.
        println!("cargo:rustc-link-arg-cdylib=-Wl,--build-id=sha1");
    }
    tauri_build::build();
}
