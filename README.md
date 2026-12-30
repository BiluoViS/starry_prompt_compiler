<p align="center">
  <img src=".github/assets/starry-logo.png" alt="Starry logo" width="120" height="120">
</p>
<h1 align="center">Starry Prompt Compiler</h1>
<p align="center"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>

A pure Rust prompt compiler for Starry's native assistant, character, preview and Forge paths, plus a JSON-in/JSON-out C ABI for the Dart injection service. There is no Dart package in this repository.

The compiler expands templates, matches knowledge, applies regex rules and records frozen content, source identities, equivalences and placement constraints. The caller supplies authorized assets, the current branch's history and an explicit clock, variable and random environment. Compilation does not access storage, the network, the system clock or a model.

The execution runtime owns model capacity, attachment and tool costs, history layout, budget selection and provider requests. It consumes the original frozen result for tool continuations and after compaction; it does not expand the source again. Retention priority and output order are separate.

## Quick start

Use Rust 1.88 or later:

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

The [public API](src/lib.rs) exposes `compile(&CompileInput) -> Result<Frozen, Error>`, local opening expansion, knowledge matching and regex preview. [Compilation tests](tests/compile.rs) provide complete inputs for assistants, characters, Persona and named knowledge outlets.

Production consumers must pin a reviewed Git revision and its source digest. For an offline build, provide the locked dependencies and Cargo source replacement configuration, then run with `--locked --offline`. `BUILD_ID` identifies the compiler source actually linked into a binary; the consumer also records its dependency lock and binary digest.

## C ABI

`ffi/` builds `cdylib` and `staticlib` artifacts. Every request and response is a UTF-8 JSON envelope:

```json
{"ok":true,"result":{"...": "..."}}
{"ok":false,"error":{"code":"invalid_input","message":"..."}}
```

Exports:

- `starry_prompt_compiler_resolve`
- `starry_prompt_compiler_compile`
- `starry_prompt_compiler_compile_fixed_edition`
- `starry_prompt_compiler_prepare`
- `starry_prompt_compiler_match`
- `starry_prompt_compiler_admit`
- `starry_prompt_compiler_admit_flat`
- `starry_prompt_compiler_expand_macros`
- `starry_prompt_compiler_apply_regex`
- `starry_prompt_compiler_build_id`
- `starry_prompt_compiler_metadata`
- `starry_prompt_compiler_free`

Rust allocates every response string; the caller owns it and must pass the original pointer to `starry_prompt_compiler_free`. Do not free it with another allocator.

`starry_prompt_compiler_metadata` returns `core_build_id`, `ffi_abi_version`, and
`schema_digest`. Dart callers should validate all three before serving requests.
`STARRY_PROMPT_COMPILER_EXPECTED_BUILD_ID` can require an exact build ID match.

## Consumers

- `starry_injection_service` loads the shared library through `dart:ffi` and keeps HTTP, asset codecs and response shaping in Dart.
- The DSH plugin sends fixed editions to the paired Workspace Host. The Host uses the injection service and its verified native library; the plugin does not bundle a compiler.
- Native consumers pin a reviewed Cargo revision and verify `BUILD_ID`.

## License

[Apache 2.0](LICENSE)
