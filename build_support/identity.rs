//! Deterministic source fingerprint for the compiler build identity.
//!
//! Shared by `build.rs` and its regression test so a change limited to the C
//! ABI wrapper (`ffi/src`) updates the identity just like a core change does.

use std::fs;
use std::path::Path;

/// Repository-relative inputs covered by the build identity, in fixed order.
pub const INPUTS: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "build.rs",
    "build_support/identity.rs",
    "src",
    "ffi/Cargo.toml",
    "ffi/src",
];

pub fn update(hash: &mut u64, bytes: &[u8]) {
    for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
        *hash ^= u64::from(*byte);
        *hash = hash.wrapping_mul(0x100000001b3);
    }
}

pub fn visit(root: &Path, path: &Path, hash: &mut u64) {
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

/// FNV-1a fingerprint over every input listed in [`INPUTS`].
pub fn compute(root: &Path) -> u64 {
    let mut hash = 0xcbf29ce484222325;
    for entry in INPUTS {
        visit(root, &root.join(entry), &mut hash);
    }
    hash
}
