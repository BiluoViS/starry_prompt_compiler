#[path = "build_support/identity.rs"]
mod identity;

fn main() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for entry in identity::INPUTS {
        println!("cargo:rerun-if-changed={entry}");
    }
    let hash = identity::compute(root);
    println!("cargo:rustc-env=STARRY_PROMPT_COMPILER_BUILD_ID={hash:016x}");
}
