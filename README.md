<p align="center">
  <img src=".github/assets/starry-logo.png" alt="Starry logo" width="120" height="120">
</p>
<h1 align="center">Starry Prompt Compiler</h1>
<p align="center"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>

A pure Dart library that compiles character settings, worldbook entries, and conversation context into prompts. It expands macros, matches worldbook entries, and selects prompt content within a budget.

Worldbook matching checks host-verified conditions, reached stages and speaker scope before recall. Exact projection identities support deduplication; `budget_priority` retains higher values first within a budget tier, independently of insertion order. Matching and admission expose structured traces.

Hosts can use `prepareCandidates` expansion observations with `freezeCardProjections` to reuse native card field results and expand other Skill sections in the same frozen environment, without replaying macros during admission.

## Quick start

Clone this repository with Dart 3.9.2 or later and run either example:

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
`core-source.json` require real published references.

## License

[Apache 2.0](LICENSE)
