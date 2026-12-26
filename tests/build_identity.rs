#[path = "../build_support/identity.rs"]
mod identity;

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn fixture() -> PathBuf {
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!(
        "starry-compiler-identity-{}-{unique}",
        std::process::id()
    ));
    for (path, text) in [
        ("Cargo.toml", "[package]\nname = \"x\"\n"),
        ("Cargo.lock", "version = 4\n"),
        ("build.rs", "fn main() {}\n"),
        ("build_support/identity.rs", "// identity\n"),
        ("src/lib.rs", "pub fn core() {}\n"),
        ("ffi/Cargo.toml", "[package]\nname = \"x-ffi\"\n"),
        ("ffi/src/lib.rs", "pub extern \"C\" fn exported() {}\n"),
    ] {
        let target = root.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, text).unwrap();
    }
    root
}

#[test]
fn core_and_ffi_only_changes_each_update_the_identity() {
    let root = fixture();
    let base = identity::compute(&root);

    fs::write(root.join("src/lib.rs"), "pub fn core() { work(); }\n").unwrap();
    let core_changed = identity::compute(&root);
    assert_ne!(
        base, core_changed,
        "core source change must update identity"
    );

    fs::write(root.join("src/lib.rs"), "pub fn core() {}\n").unwrap();
    fs::write(
        root.join("ffi/src/lib.rs"),
        "pub extern \"C\" fn exported() { changed(); }\n",
    )
    .unwrap();
    let ffi_changed = identity::compute(&root);
    assert_ne!(
        base, ffi_changed,
        "FFI-only source change must update identity"
    );
    assert_ne!(core_changed, ffi_changed);

    fs::write(
        root.join("ffi/src/lib.rs"),
        "pub extern \"C\" fn exported() {}\n",
    )
    .unwrap();
    assert_eq!(identity::compute(&root), base);
    let _ = fs::remove_dir_all(&root);
}
