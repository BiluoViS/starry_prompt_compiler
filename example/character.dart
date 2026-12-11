import 'dart:io';

import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';
import 'package:starry_domain_entities/starry_domain_entities.dart';

/// Character domain candidates with an at-depth Persona.
void main() {
  final now = DateTime.utc(2026, 11, 11);
  final character = Character(
    id: 'aria',
    ownerUserId: 'example',
    name: 'Aria',
    nickname: '',
    description: 'Aria is a librarian who answers patiently.',
    personality: '',
    scenario: '',
    firstMessage: '',
    alternateGreetings: [],
    exampleMessages: '',
    systemPrompt: '',
    postHistoryInstructions: '',
    tags: [],
    isSystem: false,
    visibilityScope: 'private',
    createdAt: now,
    updatedAt: now,
  );
  const sources = [
    PromptSourceSnapshot(
      key: 'aria:1',
      locator: 'example',
      resourceId: 'aria',
      revision: '1',
      contentHash: 'aria-content',
    ),
    PromptSourceSnapshot(
      key: 'persona:1',
      locator: 'example',
      resourceId: 'persona',
      revision: '1',
      contentHash: 'persona-content',
    ),
  ];
  final execution = const PromptExecutionPlanner().buildDomainPlan(
    DomainPromptPlanningInput(
      character: character,
      persona: Persona(
        createdAt: now,
        updatedAt: now,
        id: 'persona',
        name: 'Traveler',
        description: 'A curious visitor.',
        descriptionSettings: const PersonaDescriptionSettings(
          position: PersonaDescriptionPosition.atDepth,
          depth: 1,
        ),
      ),
      promptBlocks: const [
        PromptBlock(
          id: 'identity',
          kind: 'core:characterDescription',
          name: 'identity',
        ),
      ],
    ),
  );
  final candidates = const DomainPromptCompiler().prepareCandidates(
    compilationId: 'character-example',
    executionPlan: execution,
    sourceSnapshots: sources,
    inputSnapshot: PromptInputSnapshot(
      canonicalInputDigest: promptDigest('Where is the atlas?'),
      scanHistoryDigest: promptDigest([]),
      variablesDigest: promptDigest({}),
      environmentDigest: promptDigest({'now': now.toIso8601String()}),
    ),
    speakerRef: const PromptSpeakerRef(
      kind: PromptSpeakerKind.character,
      resourceId: 'aria',
      snapshotKey: 'aria:1',
    ),
    unitSnapshotKeys: {'identity': 'aria:1', 'persona:persona': 'persona:1'},
    transformer: PromptContentTransformer(
      chatId: 'example',
      macroService: MacroService(
        MacroContext.fromData(character: character),
        clock: FrozenClock(now),
      ),
    ),
    currentInput: 'Where is the atlas?',
    historyTransformDigest: promptDigest(null),
  );
  for (final unit in candidates.units) {
    stdout.writeln('${unit.role.name}: ${unit.expandedText}');
  }
}
