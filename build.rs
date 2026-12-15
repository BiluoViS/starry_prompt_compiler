use std::{fs, path::Path};

fn update(hash: &mut u64, bytes: &[u8]) {
    for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

fn visit(root: &Path, path: &Path, hash: &mut u64) {
    if path.is_dir() {
        let mut children: Vec<_> = fs::read_dir(path)
            .expect("compiler source directory")
            .map(|entry| entry.expect("compiler source entry").path())
            .collect();
        children.sort_unstable();
        for child in children {
            visit(root, &child, hash);
        }
    } else {
        let relative = path
            .strip_prefix(root)
            .expect("compiler source")
            .to_str()
            .expect("UTF-8 source path")
            .replace('\\', "/");
        update(hash, relative.as_bytes());
        update(hash, &fs::read(path).expect("compiler source bytes"));
    }
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut hash = 0xcbf29ce484222325;
    for entry in [
        "Cargo.toml",
        "Cargo.lock",
        "build.rs",
        "src",
        "ffi/Cargo.toml",
        "ffi/src",
    ] {
        println!("cargo:rerun-if-changed={entry}");
        visit(root, &root.join(entry), &mut hash);
    }
    println!("cargo:rustc-env=STARRY_PROMPT_COMPILER_BUILD_ID={hash:016x}");
}
