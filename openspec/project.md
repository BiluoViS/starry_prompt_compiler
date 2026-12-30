# Starry Prompt Compiler

Pure Rust prompt compiler; no Dart package or Flutter dependency.

## Boundary

- Owns deterministic prompt compilation, template expansion, knowledge matching,
  recall and regex application, and frozen compilation results.
- The public Rust API is `src/lib.rs`. The JSON C ABI in `ffi/` exposes the
  same compilation authority to the Dart injection service.
- Consumers supply authorized assets, history and explicit clock/variable/random
  environment. The compiler does not own storage, network, model invocation or
  the system clock. The execution runtime owns model capacity, admission and
  continuation orchestration.
- Host/native consumers pin a reviewed Cargo source revision; FFI consumers
  verify build ID, ABI and schema metadata with the paired library.

## Conventions and verification

Use the Rust version in `rust-toolchain.toml` for reproducible local tests and
the MSRV declared in `Cargo.toml`. Run:
```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

A public Rust/C ABI removal requires actual cross-consumer validation. Maintain
the explicit time/input semantics, compiler source pin and consumer receipts.
Past implementation defects and test counts remain history rather than
current source claims. Current specs, tests and the manifest define the project.
