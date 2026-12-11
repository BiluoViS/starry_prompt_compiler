import 'package:starry_domain_entities/starry_domain_entities.dart';
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';
import 'package:test/test.dart';

void main() {
  test('imported canonical policies reach the Dart execution entry', () {
    final stamp = DateTime.utc(2024, 1, 1);
    final canonical = WorldbookEntry(
      id: 'wb:1',
      worldbookId: 'wb',
      entryUid: '1',
      comment: '',
      content: 'c',
      keys: const ['a'],
      secondaryKeys: const [],
      enabled: true,
      position: 'before_char',
      role: 0,
      entryOrder: 0,
      depth: 0,
      probability: 100,
      useProbability: true,
      sticky: 0,
      cooldown: 0,
      delay: 0,
      selectiveLogic: 0,
      caseSensitive: false,
      matchWholeWords: false,
      constant: false,
      selective: false,
      groupName: '',
      groupWeight: 0,
      groupOverride: 0,
      useGroup: false,
      useGroupScoring: false,
      preventRecursion: false,
      excludeRecursion: false,
      delayUntilRecursion: false,
      automationId: '',
      addMemo: false,
      characterFilter: const {},
      entryScanDepth: null,
      insertionOrder: 0,
      vectorizedValue: null,
      displayIndex: 0,
      isFavorite: false,
      createdAt: stamp,
      updatedAt: stamp,
      extensions: const {
        'ignoreBudget': true,
        'outletName': 'sidebar',
        'activationPolicy': {'delayLevel': 3},
      },
    );
    final entry = WorldInfoEntry.fromCanonicalEntry(canonical);
    expect(entry.ignoreBudget, isTrue);
    expect(entry.outletName, 'sidebar');
    expect(entry.runtimePolicy.activation.delayLevel, 3);
  });
}
