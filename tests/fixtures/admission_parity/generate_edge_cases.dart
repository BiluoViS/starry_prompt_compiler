// Regenerates tests/fixtures/admission_parity/edge_cases_v1.json from the
// frozen pre-rust-only Dart implementation.
//
// Run inside an isolated checkout of tag `pre-rust-only` (commit
// 67e8ae51deb9b422809c36b20a870dcce4917144) whose sibling
// `starry_domain_entities` is at b54a69f:
//
//   PUB_CACHE=<pub-cache> dart pub get --offline
//   dart run tool/generate_admission_parity.dart > edge_cases_v1.json
//
// The output is frozen expected data; normal Rust regression tests read it
// directly and never execute Dart.

import 'dart:convert';
import 'dart:io';

import 'package:starry_domain_entities/starry_domain_entities.dart';
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';

late final PreparedPromptCandidates base;

const _eastSource = PromptSourceSnapshot(
  key: 'east-guide-snapshot',
  locator: 'library:worldbooks',
  resourceId: 'east-guide',
  revision: '1',
  contentHash: 'east-guide-hash',
);

PreparedPromptCandidates candidates(
  List<CompiledPromptUnit> units,
  List<PromptEmission> emissions, {
  List<PromptCompilationTrace> trace = const [],
  List<PromptSourceSnapshot> extraSources = const [],
}) => PreparedPromptCandidates(
  compilationId: 'parity-edge',
  sourceSnapshots: [...base.sourceSnapshots, ...extraSources],
  inputSnapshot: base.inputSnapshot,
  speakerRef: base.speakerRef,
  units: units,
  emissions: emissions,
  transformedInput: base.transformedInput,
  historyTransformDigest: base.historyTransformDigest,
  trace: trace,
);

CompiledPromptUnit wb(
  String id, {
  String book = 'north-guide',
  int priority = 0,
  ExecutionBudgetTier tier = ExecutionBudgetTier.normal,
  PromptRetention retention = PromptRetention.optional,
  bool ignore = false,
  List<PromptUnitIdentity> projections = const [],
  String text = 'lore',
  int injectionOrder = 0,
  int sourceOrder = 0,
}) => CompiledPromptUnit(
  unitId: id,
  sourceKind: ExecutionSourceKind.worldInfoEntry,
  sourceResourceId: book,
  sourceSnapshotKey: book == 'north-guide'
      ? 'worldbook-snapshot'
      : '$book-snapshot',
  semanticKind: PromptSemanticKind.knowledge,
  role: TurnMessageRole.user,
  expandedText: text,
  retention: retention,
  budgetTier: tier,
  worldbookId: book,
  ignoreWorldbookBudget: ignore,
  injectionOrder: injectionOrder,
  budgetPriority: priority,
  unitProjections: projections,
  sourceOrder: sourceOrder,
);

CompiledPromptUnit core(
  String id, {
  int priority = 0,
  ExecutionBudgetTier tier = ExecutionBudgetTier.normal,
  PromptRetention retention = PromptRetention.required,
  List<PromptUnitIdentity> projections = const [],
  String text = 'sys',
}) => CompiledPromptUnit(
  unitId: id,
  sourceKind: ExecutionSourceKind.characterCore,
  sourceResourceId: 'starry',
  sourceSnapshotKey: 'character-snapshot',
  semanticKind: PromptSemanticKind.instruction,
  role: TurnMessageRole.system,
  expandedText: text,
  retention: retention,
  budgetTier: tier,
  worldbookId: null,
  ignoreWorldbookBudget: false,
  injectionOrder: 0,
  budgetPriority: priority,
  unitProjections: projections,
  sourceOrder: 0,
);

PromptEmission em(
  String id,
  String unitId,
  int sequence, {
  PromptPlacement placement = PromptPlacement.beforeHistory,
  int? depth,
  String? outlet,
}) => PromptEmission(
  emissionId: id,
  unitId: unitId,
  placement: placement,
  sequence: sequence,
  depth: depth,
  outletName: outlet,
);

Map<String, dynamic> trimmedUnit(CompiledPromptUnit unit) => {
  'unit_id': unit.unitId,
  'source_resource_id': unit.sourceResourceId,
  'retention': unit.retention.name,
  'budget_tier': unit.budgetTier.name,
  if (unit.worldbookId != null) 'worldbook_id': unit.worldbookId,
  'ignore_worldbook_budget': unit.ignoreWorldbookBudget,
  'budget_priority': unit.budgetPriority,
  'unit_projections': unit.unitProjections.map((p) => p.toJson()).toList(),
};

Map<String, dynamic> capture({
  required String name,
  required String description,
  required PreparedPromptCandidates candidateSet,
  required int inputLimit,
  required int worldbookAvailable,
  required Map<String, int> emissionCosts,
  List<String> admittedNonWorldbook = const [],
  int fixedContext = 0,
  int nonWorldbookCost = 0,
  int protectedHistory = 0,
  bool policyEnabled = false,
  double policyPercent = 1.0,
  int? policyCap,
  int policyMin = 0,
  Map<String, int> bookBudgets = const {},
  WorldInfoAdmissionMode mode = WorldInfoAdmissionMode.requiredContext,
  String? candidateDigestOverride,
  bool requiresCompaction = false,
}) {
  final budget = PromptAdmissionBudget(
    candidateDigest: candidateDigestOverride ?? candidateSet.digest,
    budgetSnapshotDigest: 'budget-$name',
    layoutHistoryDigest: 'layout-$name',
    inputLimit: inputLimit,
    worldbookAvailableTokens: worldbookAvailable,
    emissionCosts: emissionCosts,
    admittedNonWorldbookUnitIds: admittedNonWorldbook,
    fixedContextCost: fixedContext,
    nonWorldbookPromptCost: nonWorldbookCost,
    protectedHistoryCost: protectedHistory,
    requiresCompaction: requiresCompaction,
  );
  final policy = WorldInfoBudgetPlan(
    enabled: policyEnabled,
    percent: policyPercent,
    capTokens: policyCap,
    minTokens: policyMin,
  );
  Map<String, dynamic> expected;
  try {
    final plan = const WorldInfoBudgetAdmissionService().admitCandidates(
      candidateSet,
      budget,
      worldInfoPolicy: policy,
      worldbookTokenBudgets: bookBudgets,
      mode: mode,
    );
    final costs = budget.validateFor(candidateSet);
    expected = {
      'ok': true,
      'schema_digest': promptPlanSchemaDigest,
      'candidate_digest': plan.candidateDigest,
      'budget_snapshot_digest': plan.budgetSnapshotDigest,
      'costs_digest': plan.costsDigest,
      'requires_compaction': plan.requiresCompaction,
      'selected_unit_ids': plan.selectedUnits.map((u) => u.unitId).toList(),
      'emissions': plan.emissions.map((e) => e.toJson()).toList(),
      'unit_costs': costs,
      'trace': plan.admissionTrace.map((t) => t.toJson()).toList(),
    };
  } on PromptBudgetOverflowException catch (error) {
    expected = {
      'ok': false,
      'code': error.code,
      'trace': [
        for (final item in error.trace)
          {
            'unit_id': item.unitId,
            'stage': item.stage.name,
            'decision': item.decision.name,
            'reason': item.reason,
          },
      ],
    };
  } on FormatException catch (error) {
    expected = {'ok': false, 'code': error.message};
  }
  final budgetJson = budget.toJson();
  return {
    'name': name,
    'description': description,
    'input': {
      'candidates': candidateSet.toJson(),
      'admission': budgetJson,
      'policy': {
        'enabled': policy.enabled,
        'percent': policy.percent,
        'cap_tokens': policy.capTokens,
        'min_tokens': policy.minTokens,
      },
      'worldbook_token_budgets': bookBudgets,
      'mode': mode == WorldInfoAdmissionMode.requiredContext ? 'required_context' : 'injection_allowance',
    },
    'rust': {
      'candidates': {
        'digest': candidateSet.digest,
        'units': candidateSet.units.map(trimmedUnit).toList(),
        'emissions': [
          for (final e in candidateSet.emissions)
            {'emission_id': e.emissionId, 'unit_id': e.unitId},
        ],
        'trace': <Map<String, Object?>>[],
      },
      'budget': {
        for (final key in [
          'candidate_digest',
          'budget_snapshot_digest',
          'layout_history_digest',
          'input_limit',
          'worldbook_available_tokens',
          'emission_costs',
          'admitted_non_worldbook_unit_ids',
          'fixed_context_cost',
          'non_worldbook_prompt_cost',
          'protected_history_cost',
          'requires_compaction',
          'trace',
        ])
          key: budgetJson[key],
      },
      'policy': {
        'enabled': policy.enabled,
        'percent': policy.percent,
        'cap_tokens': policy.capTokens,
        'min_tokens': policy.minTokens,
      },
      'worldbook_token_budgets': bookBudgets,
      'mode': mode == WorldInfoAdmissionMode.requiredContext ? 'required_context' : 'injection_allowance',
    },
    'expected': expected,
  };
}

void main() {
  final baseFixture =
      jsonDecode(
            File(
              'test/fixtures/required_projection_admission_v1.json',
            ).readAsStringSync(),
          )
          as Map<String, dynamic>;
  base = PreparedPromptCandidates.fromJson(baseFixture['candidates']);

  final cases = <Map<String, dynamic>>[];

  // 1. No worldbook sub-budget policy: optional units fit the global allowance.
  {
    final c = candidates(
      [core('sys'), wb('a', priority: 5), wb('b', priority: 1)],
      [em('e-sys', 'sys', 0), em('e-a', 'a', 1), em('e-b', 'b', 2)],
    );
    cases.add(
      capture(
        name: 'no_policy_all_optional_fit',
        description: 'policy disabled; optional units fit global allowance',
        candidateSet: c,
        inputLimit: 40,
        worldbookAvailable: 20,
        emissionCosts: {'e-sys': 9, 'e-a': 3, 'e-b': 4},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 9,
      ),
    );
  }

  // 2. Zero worldbook budget drops optional units but keeps admitted context.
  {
    final c = candidates(
      [core('sys'), wb('optional')],
      [em('e-sys', 'sys', 0), em('e-opt', 'optional', 1)],
    );
    cases.add(
      capture(
        name: 'zero_worldbook_budget_drops_optional',
        description: 'worldbook allowance 0 admits no optional lore',
        candidateSet: c,
        inputLimit: 20,
        worldbookAvailable: 0,
        emissionCosts: {'e-sys': 9, 'e-opt': 1},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 9,
      ),
    );
  }

  // 3. Required worldbook overflow is a hard error with overflow trace.
  {
    final c = candidates(
      [
        wb(
          'required-lore',
          retention: PromptRetention.required,
          tier: ExecutionBudgetTier.mandatory,
        ),
      ],
      [em('e-required', 'required-lore', 0)],
    );
    cases.add(
      capture(
        name: 'required_worldbook_overflow',
        description: 'required worldbook unit exceeds global allowance',
        candidateSet: c,
        inputLimit: 50,
        worldbookAvailable: 5,
        emissionCosts: {'e-required': 12},
      ),
    );
  }

  // 4. ignoreBudget bypasses policy and per-book limits but charges globally.
  {
    final c = candidates(
      [wb('exempt', ignore: true, priority: 5), wb('blocked')],
      [em('e-exempt', 'exempt', 0), em('e-blocked', 'blocked', 1)],
    );
    cases.add(
      capture(
        name: 'ignore_budget_bypasses_sublimits',
        description: 'ignoreBudget bypasses policy cap and book limit',
        candidateSet: c,
        inputLimit: 100,
        worldbookAvailable: 10,
        emissionCosts: {'e-exempt': 5, 'e-blocked': 2},
        policyEnabled: true,
        policyPercent: 0.1,
        policyCap: 2,
        bookBudgets: {'north-guide': 1},
      ),
    );
  }

  // 5. Per-book token budgets are independent.
  {
    final c = candidates(
      [
        wb('n1', book: 'north-guide'),
        wb('n2', book: 'north-guide'),
        wb('e1', book: 'east-guide'),
      ],
      [em('e-n1', 'n1', 0), em('e-n2', 'n2', 1), em('e-e1', 'e1', 2)],
      extraSources: const [_eastSource],
    );
    cases.add(
      capture(
        name: 'per_book_token_budgets',
        description: 'book limits reject only their own units',
        candidateSet: c,
        inputLimit: 100,
        worldbookAvailable: 100,
        emissionCosts: {'e-n1': 6, 'e-n2': 5, 'e-e1': 10},
        bookBudgets: {'north-guide': 5, 'east-guide': 10},
      ),
    );
  }

  // 6. Duplicate projection dedupes after the unit was already seen.
  {
    const projection = PromptUnitIdentity(
      assetId: 'shared-card',
      revision: 'fixed-revision',
      unitId: 'shared-lore',
      scope: 'character',
    );
    final c = candidates(
      [
        core('intro', projections: const [projection]),
        wb('dup', projections: const [projection]),
        wb('other'),
      ],
      [em('e-intro', 'intro', 0), em('e-dup', 'dup', 1), em('e-other', 'other', 2)],
    );
    cases.add(
      capture(
        name: 'duplicate_projection_dedup',
        description: 'already injected projection suppresses duplicate unit trace',
        candidateSet: c,
        inputLimit: 40,
        worldbookAvailable: 10,
        emissionCosts: {'e-intro': 3, 'e-dup': 2, 'e-other': 2},
        admittedNonWorldbook: ['intro'],
        nonWorldbookCost: 3,
      ),
    );
  }

  // 7. Same tier and priority break ties by unitId ascending.
  {
    final c = candidates(
      [wb('c', priority: 5), wb('a', priority: 5), wb('b', priority: 5)],
      [em('e-c', 'c', 0), em('e-a', 'a', 1), em('e-b', 'b', 2)],
    );
    cases.add(
      capture(
        name: 'same_tier_priority_tie_breaks_by_unit_id',
        description: 'stable unitId tie-break after priority ties',
        candidateSet: c,
        inputLimit: 40,
        worldbookAvailable: 4,
        emissionCosts: {'e-c': 2, 'e-a': 2, 'e-b': 2},
      ),
    );
  }

  // 8. Non-worldbook cost is charged and validated.
  {
    final c = candidates(
      [core('sys'), wb('lore')],
      [em('e-sys', 'sys', 0), em('e-lore', 'lore', 1)],
    );
    cases.add(
      capture(
        name: 'non_worldbook_cost_matches',
        description: 'admitted non-worldbook emission cost equals prompt cost',
        candidateSet: c,
        inputLimit: 30,
        worldbookAvailable: 10,
        emissionCosts: {'e-sys': 7, 'e-lore': 2},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 7,
      ),
    );
    cases.add(
      capture(
        name: 'non_worldbook_cost_mismatch',
        description: 'declared non-worldbook cost differs from emission vector',
        candidateSet: c,
        inputLimit: 30,
        worldbookAvailable: 10,
        emissionCosts: {'e-sys': 7, 'e-lore': 2},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 8,
      ),
    );
  }

  // 9. Missing emission cost is rejected before selection.
  {
    final c = candidates(
      [core('sys'), wb('lore')],
      [em('e-sys', 'sys', 0), em('e-lore', 'lore', 1)],
    );
    cases.add(
      capture(
        name: 'missing_emission_cost',
        description: 'cost vector does not cover all emissions',
        candidateSet: c,
        inputLimit: 30,
        worldbookAvailable: 10,
        emissionCosts: {'e-sys': 7},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 7,
      ),
    );
  }

  // 10. Stale candidate digest is rejected.
  {
    final c = candidates(
      [core('sys'), wb('lore')],
      [em('e-sys', 'sys', 0), em('e-lore', 'lore', 1)],
    );
    cases.add(
      capture(
        name: 'stale_candidate_digest',
        description: 'budget candidate digest differs from candidate set',
        candidateSet: c,
        inputLimit: 30,
        worldbookAvailable: 10,
        emissionCosts: {'e-sys': 7, 'e-lore': 2},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 7,
        candidateDigestOverride: 'stale-candidate-digest',
      ),
    );
  }

  // 11. UTF-16 and emoji text remain part of the frozen candidate digest.
  {
    final c = candidates(
      [core('sys', text: 'system 😀'), wb('emoji-lore', text: '𠀀 lore 😀')],
      [
        em('e-sys', 'sys', 0, placement: PromptPlacement.beforeHistory),
        em('e-emoji', 'emoji-lore', 1, placement: PromptPlacement.afterHistory),
      ],
    );
    cases.add(
      capture(
        name: 'utf16_emoji_digest',
        description: 'emoji and supplementary-plane text in canonical digest',
        candidateSet: c,
        inputLimit: 32,
        worldbookAvailable: 12,
        emissionCosts: {'e-sys': 10, 'e-emoji': 6},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 10,
      ),
    );
  }

  // 12. Injection allowance mode rejects non-worldbook units.
  {
    final c = candidates(
      [core('sys'), wb('lore')],
      [em('e-sys', 'sys', 0), em('e-lore', 'lore', 1)],
    );
    cases.add(
      capture(
        name: 'injection_mode_rejects_non_worldbook_units',
        description: 'injection allowance requires a worldbook-only set',
        candidateSet: c,
        inputLimit: 30,
        worldbookAvailable: 10,
        emissionCosts: {'e-sys': 7, 'e-lore': 2},
        admittedNonWorldbook: ['sys'],
        nonWorldbookCost: 7,
        mode: WorldInfoAdmissionMode.injectionAllowance,
      ),
    );
  }

  final output = {
    'schema_version': 1,
    'source_revision': 'pre-rust-only',
    'source_commit': '67e8ae51deb9b422809c36b20a870dcce4917144',
    'domain_entities_commit': 'b54a69f',
    'generator': 'tool/generate_admission_parity.dart',
    'comparison': [
      'selected_unit_ids',
      'emissions',
      'unit_costs',
      'admission_trace',
      'candidate_digest',
      'budget_snapshot_digest',
      'costs_digest',
      'error_code',
    ],
    'cases': cases,
  };
  stdout.writeln(const JsonEncoder.withIndent('  ').convert(output));
}