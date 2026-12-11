import 'package:starry_domain_entities/starry_domain_entities.dart';
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';
import 'package:test/test.dart';

import 'world_info_book_policy_test.dart' as fixture;

WorldInfoEntry lore(
  String id, {
  String key = 'alpha',
  String bookId = 'book',
  LoreEligibility? eligibility,
  List<PromptUnitIdentity> identities = const [],
  int budgetPriority = 0,
  int insertionOrder = 0,
}) {
  final base = fixture.entry(id, key: key);
  return WorldInfoEntry(
    id: base.id,
    worldbookId: bookId,
    keys: base.keys,
    secondaryKeys: base.secondaryKeys,
    content: base.content,
    comment: '',
    enabled: true,
    constant: key.isEmpty,
    selective: false,
    insertionOrder: insertionOrder,
    budgetPriority: budgetPriority,
    caseSensitive: false,
    matchWholeWords: false,
    useGroupScoring: false,
    probability: 100,
    useProbability: false,
    position: WorldInfoPosition.after,
    depth: 0,
    group: null,
    groupWeight: 0,
    preventRecursion: false,
    delayUntilRecursion: false,
    scanDepth: null,
    role: 0,
    sticky: 0,
    cooldown: 0,
    delay: 0,
    characterFilter: const {},
    eligibility: eligibility,
    unitProjections: identities,
  );
}

const identity = PromptUnitIdentity(
  assetId: 'shared-setting',
  revision: 'revision-a',
  unitId: 'harbor',
  scope: 'public present',
);

Worldbook snapshotBook(Map<String, dynamic> extensions) => fixture
    .book('book')
    .copyWith(
      entries: [
        WorldbookEntry(
          id: 'row',
          worldbookId: 'book',
          entryUid: 'entry',
          comment: '',
          content: 'Content',
          keys: const ['alpha'],
          secondaryKeys: const [],
          enabled: true,
          position: 'outlet',
          role: 0,
          entryOrder: 0,
          depth: 0,
          probability: 100,
          useProbability: false,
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
          extensions: extensions,
          createdAt: DateTime.utc(2026),
          updatedAt: DateTime.utc(2026),
        ),
      ],
    );

void main() {
  test('numeric outlet changes invalidate the content snapshot', () {
    final first = snapshotBook({
      'st_extra': {'outlet_name': 123},
    });
    final second = snapshotBook({
      'st_extra': {'outlet_name': 456},
    });
    expect(
      WorldInfoEntry.fromCanonicalEntry(first.entries.single).outletName,
      '123',
    );
    expect(
      worldbookContentDigest(first),
      isNot(worldbookContentDigest(second)),
    );
  });

  test('budget rejection leaves an eligible duplicate available', () {
    final matches = const WorldInfoMatcher().findMatchingEntriesWithMetadata(
      context: const WorldInfoMatchContext(history: 'alpha'),
      entries: [
        lore(
          'high',
          bookId: 'high-book',
          identities: [identity],
          budgetPriority: 80,
        ),
        lore(
          'low',
          bookId: 'low-book',
          identities: [identity],
          budgetPriority: 10,
        ),
      ],
      characterId: 'character',
      characterTags: const [],
    );
    final result = fixture.admit(
      PromptExecutionPlan(
        shellSequence: [
          for (final match in matches)
            fixture
                .unit(match.entry.id, match.entry.worldbookId)
                .copyWith(
                  budgetPriority: match.entry.budgetPriority,
                  unitProjections: match.entry.unitProjections,
                ),
        ],
        outletMap: const {},
        historySplicePoints: const [],
        disabledUnits: const [],
      ),
      available: 5,
      bookBudgets: {'high-book': 0, 'low-book': 5},
    );
    expect(result.selectedUnits.single.unitId, 'low');
    expect(
      CompiledPromptPlan.fromJson(
        result.toJson(),
      ).selectedUnits.single.unitProjections,
      [identity],
    );
  });

  test(
    'required duplicate takes precedence over optional numeric priority',
    () {
      final result = fixture.admit(
        PromptExecutionPlan(
          shellSequence: [
            fixture
                .unit('optional', 'book')
                .copyWith(budgetPriority: 80, unitProjections: [identity]),
            fixture
                .unit('required', 'book')
                .copyWith(
                  mandatory: true,
                  budgetPriority: 10,
                  unitProjections: [identity],
                ),
          ],
          outletMap: const {},
          historySplicePoints: const [],
          disabledUnits: const [],
        ),
        available: 5,
      );
      expect(result.selectedUnits.single.unitId, 'required');
    },
  );

  test(
    'snapshot follows runtime outlet fallback and explicit empty override',
    () {
      final fallback = snapshotBook({'outletName': 'scene'});
      final saved = snapshotBook({
        'outletName': 'scene',
        'st_extra': {'outlet_name': 'scene'},
      });
      expect(worldbookContentDigest(saved), worldbookContentDigest(fallback));
      final blank = snapshotBook({
        'outletName': 'scene',
        'st_extra': {'outlet_name': ''},
      });
      expect(
        worldbookContentDigest(blank),
        isNot(worldbookContentDigest(fallback)),
      );
    },
  );

  test('matching retains duplicate alternatives until budget admission', () {
    final matches = const WorldInfoMatcher().findMatchingEntriesWithMetadata(
      context: const WorldInfoMatchContext(history: 'alpha'),
      entries: [
        lore('high', identities: [identity], budgetPriority: 80),
        lore('low', identities: [identity], budgetPriority: 10),
      ],
      characterId: 'character',
      characterTags: const [],
    );
    expect(matches.map((match) => match.entry.id).toSet(), {'high', 'low'});
  });

  test('already injected projections do not consume recall quota', () {
    final matches = const WorldInfoMatcher().findMatchingEntriesWithMetadata(
      context: const WorldInfoMatchContext(history: '父亲怎么了'),
      entries: [
        for (final id in ['a', 'b', 'c'])
          lore(id, key: '米雪儿的父亲', identities: [identity]),
        lore('d', key: '米雪儿的父亲'),
        for (var i = 0; i < 8; i++) lore('unrelated$i', key: '工程维修'),
      ],
      characterId: 'character',
      characterTags: const [],
      injectedUnits: {identity},
    );
    expect(matches.map((match) => match.entry.id), ['d']);
  });

  test('conflicting occurrences cannot silently choose budget priority', () {
    expect(
      () => fixture.admit(
        PromptExecutionPlan(
          shellSequence: [
            fixture.unit('shared', 'book').copyWith(budgetPriority: 10),
            fixture.unit('shared', 'book').copyWith(budgetPriority: 80),
          ],
          outletMap: const {},
          historySplicePoints: const [],
          disabledUnits: const [],
        ),
      ),
      throwsFormatException,
    );
  });

  test('condition graph rejects unknown prerequisites and cycles', () {
    for (final graph in [
      {
        'visit': {
          'label': 'Visit',
          'requires_conditions': ['missing'],
        },
      },
      {
        'visit': {
          'label': 'Visit',
          'requires_conditions': ['visit'],
        },
      },
      {
        'visit': {
          'label': 'Visit',
          'requires_conditions': ['clue'],
        },
        'clue': {
          'label': 'Clue',
          'requires_conditions': ['visit'],
        },
      },
    ]) {
      expect(() => parseLoreConditions(graph), throwsFormatException);
    }
    final parsed = parseLoreConditions({
      'visit': {'label': 'Visit'},
      'clue': {
        'label': 'Clue',
        'requires_conditions': ['visit'],
      },
      'relationship': {
        'label': 'Relationship',
        'requires_conditions': ['visit', 'clue'],
      },
    });
    expect(parsed['relationship']!.requiresConditions, ['visit', 'clue']);
    expect(
      parseLoreConditions({
        for (final item in parsed.entries) item.key: item.value.toJson(),
      }).keys,
      parsed.keys,
    );
  });

  test('projection parsing rejects malformed and duplicate identities', () {
    expect(parseUnitIdentities([identity.toJson()]), [identity]);
    for (final value in [
      'harbor',
      [identity.toJson(), identity.toJson()],
      [
        {...identity.toJson(), 'revision': ''},
      ],
      [
        {...identity.toJson(), 'asset': 'unknown'},
      ],
    ]) {
      expect(() => parseUnitIdentities(value), throwsFormatException);
    }
  });

  test('duplicate keeps higher budget priority independent of placement', () {
    for (final order in [-100, 100]) {
      final result = const WorldInfoMatcher().findMatchingEntriesWithMetadata(
        context: const WorldInfoMatchContext(history: 'alpha'),
        entries: [
          lore(
            'low',
            identities: [identity],
            budgetPriority: 1,
            insertionOrder: -order,
          ),
          lore(
            'high',
            identities: [identity],
            budgetPriority: 80,
            insertionOrder: order,
          ),
          lore('independent', insertionOrder: 0),
        ],
        characterId: 'character',
        characterTags: const [],
      );
      final admitted = fixture.admit(
        PromptExecutionPlan(
          shellSequence: [
            for (final match in result)
              fixture
                  .unit(
                    match.entry.id,
                    match.entry.worldbookId,
                    order: match.entry.insertionOrder,
                  )
                  .copyWith(
                    budgetPriority: match.entry.budgetPriority,
                    unitProjections: match.entry.unitProjections,
                  ),
          ],
          outletMap: const {},
          historySplicePoints: const [],
          disabledUnits: const [],
        ),
      );
      expect(
        admitted.selectedUnits.map((unit) => unit.unitId),
        order < 0 ? ['high', 'independent'] : ['independent', 'high'],
      );
    }
  });
  test('locked lore never enters constant, keyword, recall or cascade', () {
    final trace = <PromptCompilationTrace>[];
    final results = const WorldInfoMatcher().findMatchingEntriesWithMetadata(
      context: const WorldInfoMatchContext(history: 'alpha 父亲怎么了'),
      entries: [
        for (final key in ['', 'alpha', '米雪儿的父亲'])
          lore(
            key,
            key: key,
            eligibility: const LoreEligibility(
              requiredConditions: ['relationship', 'clue'],
            ),
          ),
        lore('downstream', key: 'beta'),
      ],
      characterId: 'character',
      characterTags: const [],
      trace: trace,
      access: const LoreAccessContext(unlockedConditions: {'clue'}),
    );
    expect(results, isEmpty);
    expect(trace.map((t) => t.reason), everyElement('condition_locked'));
    expect(trace, hasLength(3));
  });

  test('speaker and stage checks apply even with all conditions unlocked', () {
    final entry = lore(
      'guarded',
      eligibility: const LoreEligibility(
        requiredConditions: ['clue'],
        minStage: 'after-visit',
        speakerScope: ['speaker'],
      ),
    );
    List<WorldInfoMatch> run(String speaker, LoreAccessContext access) =>
        const WorldInfoMatcher().findMatchingEntriesWithMetadata(
          context: const WorldInfoMatchContext(history: 'alpha'),
          entries: [entry],
          characterId: speaker,
          characterTags: const [],
          access: access,
        );
    const allowed = LoreAccessContext(
      unlockedConditions: {'clue'},
      reachedStages: {'default', 'after-visit'},
    );
    expect(run('other', allowed), isEmpty);
    expect(
      run('speaker', const LoreAccessContext(unlockedConditions: {'clue'})),
      isEmpty,
    );
    expect(run('speaker', allowed).single.entry.id, 'guarded');
  });

  test(
    'dedup is exact, scoped and never removes a partially new projection',
    () {
      final trace = <PromptCompilationTrace>[];
      const otherScope = PromptUnitIdentity(
        assetId: 'shared-setting',
        revision: 'revision-a',
        unitId: 'harbor',
        scope: 'private recollection',
      );
      const otherRevision = PromptUnitIdentity(
        assetId: 'shared-setting',
        revision: 'revision-b',
        unitId: 'harbor',
        scope: 'public present',
      );
      final result = const WorldInfoMatcher().findMatchingEntriesWithMetadata(
        context: const WorldInfoMatchContext(history: 'alpha'),
        entries: [
          lore('a', identities: [identity]),
          lore('b', identities: [identity, otherScope]),
          lore('c', identities: [otherRevision]),
          lore('d'),
        ],
        characterId: 'character',
        characterTags: const [],
        injectedUnits: {identity},
        trace: trace,
      );
      expect(result.map((m) => m.entry.id), ['b', 'c', 'd']);
      expect(
        trace.where((t) => t.stage == 'deduplication').single.unitId,
        'wi:book:a',
      );
    },
  );

  test('malformed qualification cannot silently become public', () {
    for (final value in [
      null,
      <Object?>[],
      {'required_conditions': 'clue'},
      {
        'required_conditions': ['clue', 'clue'],
      },
      {'min_stage': ''},
      {
        'speaker_scope': [false],
      },
      {
        'required_condition': ['clue'],
      },
    ]) {
      expect(() => LoreEligibility.fromJson(value), throwsFormatException);
    }
  });

  test('budget priority outranks placement and survives compiled wire', () {
    for (final order in [-999, 999]) {
      final result = fixture.admit(
        PromptExecutionPlan(
          shellSequence: [
            fixture
                .unit('a-low', 'book', order: -order)
                .copyWith(budgetPriority: 10),
            fixture
                .unit('z-high', 'book', order: order)
                .copyWith(budgetPriority: 80),
          ],
          outletMap: const {},
          historySplicePoints: const [],
          disabledUnits: const [],
        ),
        available: 5,
      );
      expect(result.selectedUnits.single.unitId, 'z-high');
      final restored = CompiledPromptPlan.fromJson(result.toJson());
      expect(restored.selectedUnits.single.budgetPriority, 80);
      expect(restored.selectedUnits.single.injectionOrder, order);
    }
  });
}
