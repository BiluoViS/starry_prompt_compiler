import 'dart:io';

import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';
import 'package:starry_domain_entities/starry_domain_entities.dart';

/// Frozen domain candidates; final messages and model budgets belong to a host.
void main() {
  const source = PromptSourceSnapshot(
    key: 'profile:1',
    locator: 'example',
    resourceId: 'profile',
    revision: '1',
    contentHash: 'example-profile',
  );
  final planningInput = DomainPromptPlanningInput(
    promptBlocks: const [
      PromptBlock(
        id: 'instruction',
        kind: 'app:instruction',
        name: 'instruction',
        promptProfileId: 'profile',
        content: '请用中文回答。{{setvar::style::简洁}}{{getvar::style}}',
      ),
    ],
  );
  final candidates = const DomainPromptCompiler().prepareCandidates(
    compilationId: 'example-turn',
    executionPlan: const PromptExecutionPlanner().buildDomainPlan(
      planningInput,
    ),
    sourceSnapshots: [source],
    inputSnapshot: PromptInputSnapshot(
      canonicalInputDigest: promptDigest('你好'),
      scanHistoryDigest: promptDigest([]),
      variablesDigest: promptDigest({}),
      environmentDigest: promptDigest({
        'now': '2026-11-11T00:00:00Z',
        'seed': 1,
      }),
    ),
    speakerRef: const PromptSpeakerRef(kind: PromptSpeakerKind.assistant),
    unitSnapshotKeys: {'instruction': source.key},
    transformer: PromptContentTransformer(
      macroService: MacroService(
        const MacroContext(),
        clock: FrozenClock(DateTime.utc(2026, 11, 11)),
        random: SeededRandomSource(1),
      ),
      chatId: 'example',
    ),
    currentInput: '你好',
    historyTransformDigest: promptDigest(null),
  );
  for (final unit in candidates.units) {
    stdout.writeln('${unit.role.name}: ${unit.expandedText}');
  }
  stdout.writeln('candidate digest: ${candidates.digest}');
}
