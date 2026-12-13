fn main() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/ipc/bindings.ts");
    sandcastle_lib::export_bindings(&sandcastle_lib::specta_builder(), path).expect("TypeScript binding generation failed");
    println!("Generated {path}");
}
