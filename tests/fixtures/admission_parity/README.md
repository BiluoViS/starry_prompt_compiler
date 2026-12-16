# admission_parity fixtures

Frozen Dart admission outputs replayed through the Rust admission boundary.

| File | Purpose |
| --- | --- |
| `required_projection_admission_v1.json` | Original required-projection plan generated from `pre-rust-only@67e8ae5`. |
| `edge_cases_v1.json` | Edge cases (no/zero budget, required overflow, ignoreBudget, per-book budgets, duplicate projection, tie sort, non-worldbook cost, missing cost, stale digest, UTF-16/emoji, injection mode, error codes). |
| `manifest.json` | Provenance and regression test map. |
| `generate_edge_cases.dart` | Generator script for `edge_cases_v1.json`. |

## Regenerating `edge_cases_v1.json`

The generator must run against the frozen Dart implementation, never against
current main:

```sh
git -C ../starry_prompt_compiler worktree add --detach "$TMP/starry-golden/starry_prompt_compiler" pre-rust-only
mkdir -p "$TMP/starry-golden/starry_domain_entities"
git -C ../starry_domain_entities archive b54a69f | tar -x -C "$TMP/starry-golden/starry_domain_entities"
cp tests/fixtures/admission_parity/generate_edge_cases.dart "$TMP/starry-golden/starry_prompt_compiler/tool/"
cd "$TMP/starry-golden/starry_prompt_compiler"
PUB_CACHE=<pub-cache> dart pub get --offline
PUB_CACHE=<pub-cache> dart run tool/generate_edge_cases.dart > edge_cases_v1.json
```

Copy the generated file over `edge_cases_v1.json`. Normal regression runs read
the frozen JSON only and never execute Dart.