#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

use std::path::PathBuf;

fn main() {
    let target = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../src/lib/bindings.ts");
    if let Some(parent) = target.parent() {
        if let Err(err) = std::fs::create_dir_all(parent) {
            eprintln!("failed to create bindings dir: {err}");
            std::process::exit(1);
        }
    }
    let Some(path_str) = target.to_str() else {
        eprintln!("non-UTF-8 bindings path");
        std::process::exit(1);
    };
    if let Err(err) = sandcastle_lib::ipc::export_bindings(path_str) {
        eprintln!("{err}");
        std::process::exit(1);
    }
    println!("Exported TypeScript bindings to {path_str} and linkCommandTable.ts");
}
