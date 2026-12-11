import 'package:starry_domain_entities/starry_domain_entities.dart';
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';
import 'package:test/test.dart';

void main() {
  test('empty native expansion never replays a projected scratch macro', () {
    const identity = PromptUnitIdentity(
      assetId: 'card',
      revision: 'revision',
      unitId: 'card:examples',
      scope: 'character-card-field',
    );
    final transformer = PromptContentTransformer(
      macroService: MacroService(const MacroContext()),
      chatId: 'topic',
      globalVariables: const {'n': 0},
    );
    final frozen = const DomainPromptCompiler().freezeCardProjections(
      templates: {identity: '{{incvar::n}}'},
      nativeExpansions: {identity: ''},
      transformer: transformer,
    );
    expect(frozen[identity], '');
    expect(transformer.expand('{{getvar::n}}'), '0');
  });
  test('native card identities bind each exact template before expansion', () {
    final character = Character(
      id: 'starry',
      ownerUserId: 'owner',
      name: 'Alice',
      nickname: '',
      firstMessage: '',
      alternateGreetings: const [],
      systemPrompt: '',
      postHistoryInstructions: '',
      tags: const [],
      isSystem: false,
      visibilityScope: 'private',
      createdAt: DateTime.utc(2026),
      updatedAt: DateTime.utc(2026),
      description: '{{char}} description',
      personality: '{{char}} personality',
      scenario: '{{char}} scenario',
      exampleMessages: '{{char}}: {{incvar::n}}',
    );
    final plan = const PromptExecutionPlanner().buildDomainPlan(
      DomainPromptPlanningInput(
        character: character,
        promptBlocks: [
          for (final kind in [
            'characterDescription',
            'characterPersonality',
            'characterScenario',
            'exampleMessages',
          ])
            PromptBlock(id: kind, kind: 'core:$kind', name: kind),
          const PromptBlock(
            id: 'override',
            promptProfileId: 'profile',
            kind: 'core:characterDescription',
            name: 'override',
            content: 'Description:\n{{char}} custom',
          ),
          const PromptBlock(
            id: 'instructions',
            promptProfileId: 'profile',
            kind: 'core:systemPrompt',
            name: 'instructions',
            content: 'Description:\n{{char}} custom',
          ),
        ],
      ),
    );
    final native = plan.shellSequence
        .where((u) => u.sourceKind == ExecutionSourceKind.characterCore)
        .toList();
    expect(native, hasLength(4));
    for (final unit in native) {
      final identity = unit.unitProjections.single;
      expect(identity.assetId, character.id);
      expect(identity.scope, 'character-card-field');
      expect(identity.revision, promptDigest(unit.contentTemplate.trim()));
    }
    expect(native.map((u) => u.unitProjections.single.unitId).toSet(), {
      'card:description',
      'card:personality',
      'card:scenario',
      'card:examples',
    });
    expect(
      plan.shellSequence
          .where((u) => {'override', 'instructions'}.contains(u.id))
          .every((u) => u.unitProjections.isEmpty),
      isTrue,
    );
    final candidates = const DomainPromptCompiler().prepareCandidates(
      compilationId: 'native-macro',
      executionPlan: plan,
      sourceSnapshots: const [
        PromptSourceSnapshot(
          key: 'card-snapshot',
          locator: 'library:starry',
          resourceId: 'starry',
          revision: 'card-revision',
          contentHash: 'card-hash',
        ),
        PromptSourceSnapshot(
          key: 'profile-snapshot',
          locator: 'library:profile',
          resourceId: 'profile',
          revision: 'profile-revision',
          contentHash: 'profile-hash',
        ),
      ],
      unitSnapshotKeys: {
        for (final unit in plan.shellSequence)
          unit.id: unit.sourceKind == ExecutionSourceKind.characterCore
              ? 'card-snapshot'
              : 'profile-snapshot',
      },
      inputSnapshot: const PromptInputSnapshot(
        canonicalInputDigest: 'input',
        scanHistoryDigest: 'history',
        variablesDigest: 'variables',
        environmentDigest: 'environment',
      ),
      speakerRef: const PromptSpeakerRef(
        kind: PromptSpeakerKind.character,
        resourceId: 'starry',
        snapshotKey: 'card-snapshot',
      ),
      transformer: PromptContentTransformer(
        macroService: MacroService(
          MacroContext.fromData(character: character),
          clock: FrozenClock(DateTime.utc(2026)),
          random: SeededRandomSource(3),
        ),
        chatId: 'topic',
        globalVariables: const {'n': 0},
      ),
      currentInput: 'hello',
      historyTransformDigest: 'regex',
    );
    final example = candidates.units.singleWhere(
      (u) => u.unitId == 'exampleMessages',
    );
    expect(example.expandedText, 'Example dialogue:\nAlice: 1');
    expect(
      example.unitProjections.single.revision,
      promptDigest('Example dialogue:\n{{char}}: {{incvar::n}}'),
    );
    final restored = PreparedPromptCandidates.fromJson(candidates.toJson());
    expect(restored.digest, candidates.digest);
    expect(
      restored.units
          .singleWhere((u) => u.unitId == example.unitId)
          .expandedText,
      example.expandedText,
    );
  });
}
