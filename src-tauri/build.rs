fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // Match macOS/Linux 8 MiB main-thread stack on Windows (default is 1 MiB).
        println!("cargo:rustc-link-arg-bin=sandcastle=/STACK:8388608");
    }
    tauri_build::build();
}
