<p align="center">
  <img src=".github/assets/starry-logo.png" alt="Starry logo" width="120" height="120">
</p>
<h1 align="center">Starry Prompt Compiler</h1>
<p align="center"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>

A prompt compiler for Starry's native assistant, character, preview and Forge paths, with a Rust Cargo package at the repository root and a Dart domain API in `lib/` for external injection hosts.

The compiler expands templates, matches knowledge, applies regex rules and records frozen content, source identities, equivalences and placement constraints. The caller supplies authorized assets, the current branch's history and an explicit clock, variable and random environment. Compilation does not access storage, the network, the system clock or a model.

The execution runtime owns model capacity, attachment and tool costs, history layout, budget selection and provider requests. It consumes the original frozen result for tool continuations and after compaction; it does not expand the source again. Retention priority and output order are separate.

## Quick start

Use Rust 1.88 or later:

```sh
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

The [public API](src/lib.rs) exposes `compile(&CompileInput) -> Result<Frozen, Error>`, local opening expansion, knowledge matching and regex preview. [Compilation tests](tests/compile.rs) provide complete inputs for assistants, characters, Persona and named knowledge outlets.

Production consumers must pin a reviewed Git revision and its source digest. For an offline build, provide the locked dependencies and Cargo source replacement configuration, then run with `--locked --offline`. `BUILD_ID` identifies the compiler source actually linked into a binary; the consumer also records its dependency lock and binary digest.

## Dart consumers

Use Dart 3.9.2 or later:

```sh
dart pub get
dart run example/domain.dart
dart run example/character.dart
```

The [domain example](example/domain.dart) freezes expanded assistant candidates. The [character example](example/character.dart) adds a character description and a user persona.

Use [`starry_prompt_compiler.dart`](lib/starry_prompt_compiler.dart) for domain planning, expansion and admission. The calling runtime owns final message assembly, model capacity and history policy.

This Dart engine depends on `starry_domain_entities` through a sibling path.
Consumers import public assets directly from that package; this library does
not re-export asset models. Publish entities before compiler and codec, then
publish the injection service. Git distribution and the plugin's
`core-source.json` require real published references. Existing native consumers
continue to use their pinned Cargo revision.

Validate changes to the Dart interfaces with `dart analyze`, `dart test` and `dart format --set-exit-if-changed .`. Native compilation changes use the Rust checks above and affected consumer tests.

## License

[Apache 2.0](LICENSE)
