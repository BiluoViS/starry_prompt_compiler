import 'package:test/test.dart';
import 'package:starry_domain_entities/starry_domain_entities.dart';
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart'
    show TurnMessageRole, DomainPromptPlanningInput, PromptExecutionPlan;
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart'
    show
        WorldInfoEntry,
        WorldInfoOutputPolicy,
        WorldInfoPosition,
        WorldInfoRuntimePolicy,
        CharacterHistoryMessage,
        ResolvedPromptContext,
        ExecutionDisableSource,
        ExecutionInsertionMode,
        ExecutionSourceKind,
        ExecutionTraceStage,
        PromptExecutionPlanner,
        ResolvedExecutionUnit;

import '../support/default_prompt_blocks.dart';
import 'prompt_scenario.dart';

void main() {
  group('PromptExecutionPlanner', () {
    test(
      'builds shell sequence and history splice points from prompt blocks',
      () {
        final request = _buildRequest();
        final character = _buildCharacter();
        final promptProfile = _profileGraph(
          id: 'profile_1',
          name: 'Profile',
          blocks: <PromptBlock>[
            _customBlock(
              id: 'pre',
              promptProfileId: 'profile_1',
              content: 'PRE',
              sortOrder: 1,
            ),
            const PromptBlock(
              id: 'skip',
              promptProfileId: 'profile_1',
              kind: 'core:custom',
              name: 'Skip',
              content: 'SKIP',
              role: 'system',
              activation: PromptBlockActivation(
                generationTriggers: <String>['quiet'],
              ),
              priority: PromptBlockPriority(sortOrder: 2),
            ),
            const PromptBlock(
              id: 'history',
              promptProfileId: 'profile_1',
              kind: 'core:chatHistory',
              name: 'History',
              priority: PromptBlockPriority(sortOrder: 3),
            ),
            const PromptBlock(
              id: 'post',
              promptProfileId: 'profile_1',
              kind: 'core:custom',
              name: 'Post',
              content: 'POST',
              role: 'system',
              priority: PromptBlockPriority(sortOrder: 4),
            ),
            const PromptBlock(
              id: 'depth',
              promptProfileId: 'profile_1',
              kind: 'core:custom',
              name: 'Depth',
              content: 'DEPTH',
              role: 'system',
              placement: PromptBlockPlacement(
                anchor: 'absolute',
                injectionPosition: 1,
                depth: 0,
              ),
              priority: PromptBlockPriority(sortOrder: 5, injectionOrder: 0),
            ),
          ],
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
        );

        final plan = _plan(
          request: request,
          resolvedContext: _buildResolvedContext(
            character: character,
            promptContext: request.promptContext,
            promptProfile: promptProfile,
          ),
        );

        expect(
          plan.shellSequence.map((unit) => unit.id).toList(growable: false),
          <String>['pre', 'history', 'post'],
        );
        expect(
          plan.shellSequence.first.insertionMode,
          ExecutionInsertionMode.relativeBefore,
        );
        expect(plan.shellSequence[1].sourceKind, ExecutionSourceKind.marker);
        expect(
          plan.shellSequence.last.insertionMode,
          ExecutionInsertionMode.afterHistory,
        );
        expect(plan.disabledUnits.map((unit) => unit.id), <String>['skip']);
        expect(plan.historySplicePoints, hasLength(1));
        expect(plan.historySplicePoints.single.offsetFromEnd, 0);
        expect(
          plan.historySplicePoints.single.units.map((unit) => unit.id),
          <String>['depth'],
        );
      },
    );

    test(
      'orders same-depth splice units by descending injectionOrder then role precedence',
      () {
        final request = _buildRequest(
          promptContext: const SessionPromptContext(
            authorNotePolicy: AuthorNotePolicy(
              enabled: true,
              text: 'NOTE',
              role: 'user',
              depth: 1,
            ),
          ),
        );
        final promptProfile = _profileGraph(
          id: 'profile_splice_order',
          name: 'Profile',
          blocks: const <PromptBlock>[
            PromptBlock(
              id: 'history',
              promptProfileId: 'profile_splice_order',
              kind: 'core:chatHistory',
              name: 'History',
              priority: PromptBlockPriority(sortOrder: 1),
            ),
            PromptBlock(
              id: 'absolute_high_user',
              promptProfileId: 'profile_splice_order',
              kind: 'core:custom',
              name: 'Absolute High User',
              content: 'ABS_HIGH_USER',
              role: 'user',
              placement: PromptBlockPlacement(
                anchor: 'absolute',
                injectionPosition: 1,
                depth: 1,
              ),
              priority: PromptBlockPriority(sortOrder: 10, injectionOrder: 10),
            ),
            PromptBlock(
              id: 'absolute_high_system',
              promptProfileId: 'profile_splice_order',
              kind: 'core:custom',
              name: 'Absolute High System',
              content: 'ABS_HIGH_SYSTEM',
              role: 'system',
              placement: PromptBlockPlacement(
                anchor: 'absolute',
                injectionPosition: 1,
                depth: 1,
              ),
              priority: PromptBlockPriority(sortOrder: 11, injectionOrder: 10),
            ),
            PromptBlock(
              id: 'absolute_low_system',
              promptProfileId: 'profile_splice_order',
              kind: 'core:custom',
              name: 'Absolute Low System',
              content: 'ABS_LOW_SYSTEM',
              role: 'system',
              placement: PromptBlockPlacement(
                anchor: 'absolute',
                injectionPosition: 1,
                depth: 1,
              ),
              priority: PromptBlockPriority(sortOrder: 12, injectionOrder: 2),
            ),
          ],
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
        );
        final persona = Persona(
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
          id: 'persona_depth',
          name: 'Depth Persona',
          description: 'PERSONA_DEPTH',
          descriptionSettings: const PersonaDescriptionSettings(
            position: PersonaDescriptionPosition.atDepth,
            depth: 1,
            role: PersonaDescriptionRole.assistant,
          ),
        );
        final character = _buildCharacter().copyWith(
          depthPrompt: const CharacterDepthPrompt(text: 'CHAR_DEPTH', depth: 1),
        );

        final plan = _plan(
          request: request,
          resolvedContext: _buildResolvedContext(
            character: character,
            promptContext: request.promptContext,
            promptProfile: promptProfile,
            persona: persona,
            worldInfoEntries: <WorldInfoEntry>[
              _worldInfoEntry(
                id: 'wi_depth',
                content: 'WI_DEPTH',
                insertionOrder: 10,
                position: WorldInfoPosition.atDepth,
                depth: 1,
                role: 1,
              ),
            ],
          ),
        );

        final point = plan.historySplicePoints.firstWhere(
          (item) => item.offsetFromEnd == 1,
        );

        expect(
          point.units.map((unit) => unit.id).toList(growable: false),
          <String>[
            'absolute_high_system',
            'absolute_high_user',
            'wi:wb_1:wi_depth',
            'absolute_low_system',
            'character_depth_prompt:character_1',
            'author_note',
            'persona:persona_depth',
          ],
        );
      },
    );

    test('includes author note as shell unit when cadence allows it', () {
      const promptContext = SessionPromptContext(
        authorNotePolicy: AuthorNotePolicy(
          enabled: true,
          text: 'NOTE',
          role: 'assistant',
          placement: 'before_history',
        ),
      );
      final request = _buildRequest(promptContext: promptContext);
      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: _buildCharacter(),
          promptContext: promptContext,
        ),
      );

      final authorNoteUnit = plan.shellSequence.firstWhere(
        (unit) => unit.sourceKind == ExecutionSourceKind.authorNote,
      );
      expect(authorNoteUnit.role, 'assistant');
      expect(
        authorNoteUnit.insertionMode,
        ExecutionInsertionMode.beforeHistory,
      );
    });

    test(
      'projects persona topAN and bottomAN into author note adjacency units',
      () {
        final request = _buildRequest();

        final topPlan = _plan(
          request: request,
          resolvedContext: _buildResolvedContext(
            character: _buildCharacter(),
            promptContext: request.promptContext,
            persona: Persona(
              createdAt: DateTime.utc(2026, 3, 23),
              updatedAt: DateTime.utc(2026, 3, 23),
              id: 'persona_top',
              name: 'Top Persona',
              description: 'top',
              descriptionSettings: const PersonaDescriptionSettings(
                position: PersonaDescriptionPosition.topAN,
              ),
            ),
          ),
        );
        final bottomPlan = _plan(
          request: request,
          resolvedContext: _buildResolvedContext(
            character: _buildCharacter(),
            promptContext: request.promptContext,
            persona: Persona(
              createdAt: DateTime.utc(2026, 3, 23),
              updatedAt: DateTime.utc(2026, 3, 23),
              id: 'persona_bottom',
              name: 'Bottom Persona',
              description: 'bottom',
              descriptionSettings: const PersonaDescriptionSettings(
                position: PersonaDescriptionPosition.bottomAN,
              ),
            ),
          ),
        );

        final topUnit = topPlan.shellSequence.firstWhere(
          (unit) => unit.sourceKind == ExecutionSourceKind.persona,
        );
        final bottomUnit = bottomPlan.shellSequence.firstWhere(
          (unit) => unit.sourceKind == ExecutionSourceKind.persona,
        );
        expect(topUnit.insertionMode, ExecutionInsertionMode.authorNoteTop);
        expect(topUnit.anchorId, 'authorNote');
        expect(
          bottomUnit.insertionMode,
          ExecutionInsertionMode.authorNoteBottom,
        );
        expect(bottomUnit.anchorId, 'authorNote');
      },
    );

    test(
      'adds a synthetic author note anchor when AN-adjacent persona needs it',
      () {
        final request = _buildRequest();
        final promptProfile = _profileGraph(
          id: 'profile_without_author_note_slot',
          name: 'Profile',
          blocks: const <PromptBlock>[
            PromptBlock(
              id: 'system',
              promptProfileId: 'profile_without_author_note_slot',
              kind: 'core:systemPrompt',
              name: 'System',
              content: 'SYS',
              role: 'system',
              priority: PromptBlockPriority(sortOrder: 1),
            ),
            PromptBlock(
              id: 'history',
              promptProfileId: 'profile_without_author_note_slot',
              kind: 'core:chatHistory',
              name: 'History',
              priority: PromptBlockPriority(sortOrder: 2),
            ),
          ],
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
        );

        final plan = _plan(
          request: request,
          resolvedContext: _buildResolvedContext(
            character: _buildCharacter(),
            promptContext: request.promptContext,
            promptProfile: promptProfile,
            persona: Persona(
              createdAt: DateTime.utc(2026, 3, 23),
              updatedAt: DateTime.utc(2026, 3, 23),
              id: 'persona_top',
              name: 'Top Persona',
              description: 'top',
              descriptionSettings: const PersonaDescriptionSettings(
                position: PersonaDescriptionPosition.topAN,
              ),
            ),
          ),
        );

        expect(
          plan.shellSequence.any(
            (unit) =>
                unit.id == 'synthetic_author_note_marker' &&
                unit.markerId == 'authorNote',
          ),
          isTrue,
        );
        expect(
          plan.shellSequence.any(
            (unit) =>
                unit.sourceKind == ExecutionSourceKind.persona &&
                unit.anchorId == 'authorNote' &&
                unit.insertionMode == ExecutionInsertionMode.authorNoteTop,
          ),
          isTrue,
        );
      },
    );

    test('records applied and blocked persona overrides in execution plan', () {
      final request = _buildRequest();
      final character = _buildCharacter().copyWith(
        systemPrompt: 'BASE',
        postHistoryInstructions: 'POST_BASE',
      );
      final promptProfile = _profileGraph(
        id: 'profile_override',
        name: 'Profile',
        blocks: const <PromptBlock>[
          PromptBlock(
            id: 'system',
            promptProfileId: 'profile_override',
            kind: 'core:systemPrompt',
            name: 'System',
            content: 'BASE',
            role: 'system',
            priority: PromptBlockPriority(sortOrder: 1),
          ),
          PromptBlock(
            id: 'post',
            promptProfileId: 'profile_override',
            kind: 'core:postHistoryInstructions',
            name: 'Post',
            content: 'POST_BASE',
            role: 'system',
            protection: PromptBlockProtection(forbidOverride: true),
            priority: PromptBlockPriority(sortOrder: 2),
          ),
          PromptBlock(
            id: 'history',
            promptProfileId: 'profile_override',
            kind: 'core:chatHistory',
            name: 'History',
            priority: PromptBlockPriority(sortOrder: 3),
          ),
        ],
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
      );
      final persona = Persona(
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
        id: 'persona_1',
        name: 'User',
        description: 'desc',
        systemPromptOverride: 'OVERRIDE',
        postHistoryInstructions: 'POST_OVERRIDE',
      );

      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: character,
          promptContext: request.promptContext,
          promptProfile: promptProfile,
          persona: persona,
        ),
      );

      final systemUnit = plan.shellSequence.firstWhere(
        (unit) => unit.id == 'system',
      );
      final postUnit = plan.shellSequence.firstWhere(
        (unit) => unit.id == 'post',
      );
      expect(systemUnit.contentTemplate, 'OVERRIDE');
      expect(postUnit.contentTemplate, 'POST_BASE');
      final overrideTrace = plan.trace
          .where((entry) => entry.stage == ExecutionTraceStage.override)
          .toList(growable: false);
      expect(
        overrideTrace
            .where((entry) => entry.reason == 'persona_system_prompt_override')
            .map((entry) => entry.unitId)
            .toList(growable: false),
        <String>['persona:persona_1:systemPromptOverride'],
      );
      expect(
        overrideTrace
            .where((entry) => entry.reason == 'locked_or_forbid_override')
            .map((entry) => entry.unitId)
            .toList(growable: false),
        <String>['persona:persona_1:postHistoryInstructions'],
      );
      expect(
        overrideTrace.map((entry) => entry.reason).toList(growable: false),
        containsAll(<String>[
          'persona_system_prompt_override',
          'locked_or_forbid_override',
        ]),
      );
    });

    test('applies session disable overlay to prompt units', () {
      final request = _buildRequest(
        sessionDisableOverlay: const PromptDisableOverlay(
          disabledUnitIds: <String>['system'],
        ),
      );
      final promptProfile = _profileGraph(
        id: 'profile_session_disable',
        name: 'Profile',
        blocks: const <PromptBlock>[
          PromptBlock(
            id: 'system',
            promptProfileId: 'profile_session_disable',
            kind: 'core:systemPrompt',
            name: 'System',
            content: 'BASE',
            role: 'system',
            priority: PromptBlockPriority(sortOrder: 1),
          ),
          PromptBlock(
            id: 'history',
            promptProfileId: 'profile_session_disable',
            kind: 'core:chatHistory',
            name: 'History',
            priority: PromptBlockPriority(sortOrder: 2),
          ),
        ],
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
      );

      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: _buildCharacter(),
          promptContext: request.promptContext,
          promptProfile: promptProfile,
        ),
      );

      expect(
        plan.shellSequence.map((unit) => unit.id),
        isNot(contains('system')),
      );
      final disabled = plan.disabledUnits.firstWhere(
        (unit) => unit.id == 'system',
      );
      expect(disabled.disableSource, ExecutionDisableSource.sessionOverlay);
      expect(disabled.disableReason, 'session_disable_overlay');
    });

    test('applies character disable overlay to prompt units', () {
      final request = _buildRequest(
        characterDisableOverlay: const PromptDisableOverlay(
          disabledUnitIds: <String>['post'],
        ),
      );
      final promptProfile = _profileGraph(
        id: 'profile_character_disable',
        name: 'Profile',
        blocks: const <PromptBlock>[
          PromptBlock(
            id: 'history',
            promptProfileId: 'profile_character_disable',
            kind: 'core:chatHistory',
            name: 'History',
            priority: PromptBlockPriority(sortOrder: 1),
          ),
          PromptBlock(
            id: 'post',
            promptProfileId: 'profile_character_disable',
            kind: 'core:postHistoryInstructions',
            name: 'Post',
            content: 'POST',
            role: 'system',
            priority: PromptBlockPriority(sortOrder: 2),
          ),
        ],
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
      );

      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: _buildCharacter(),
          promptContext: request.promptContext,
          promptProfile: promptProfile,
        ),
      );

      expect(
        plan.shellSequence.map((unit) => unit.id),
        isNot(contains('post')),
      );
      final disabled = plan.disabledUnits.firstWhere(
        (unit) => unit.id == 'post',
      );
      expect(disabled.disableSource, ExecutionDisableSource.characterOverlay);
      expect(disabled.disableReason, 'character_disable_overlay');
    });

    test('keeps basic shell plan parity for default prompt blocks', () {
      final request = _buildRequest();
      final character = _buildCharacter().copyWith(
        systemPrompt: 'SYS',
        description: 'DESC',
        personality: 'PERS',
        scenario: 'SCENE',
        postHistoryInstructions: 'POST',
      );

      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: character,
          promptContext: request.promptContext,
        ),
      );

      expect(
        plan.shellSequence
            .where((unit) => unit.sourceKind != ExecutionSourceKind.marker)
            .map((unit) => unit.markerId ?? unit.id)
            .toList(growable: false),
        <String>[
          'systemPrompt',
          'persona',
          'characterDescription',
          'characterPersonality',
          'characterScenario',
          'exampleMessages',
          'worldInfo',
          'authorNote',
          'worldInfoAfter',
          'postHistoryInstructions',
        ],
      );
    });

    test(
      'maps world info positions to distinct anchors instead of collapsing them',
      () {
        final request = _buildRequest();
        final promptProfile = _profileGraph(
          id: 'profile_wi_slots',
          name: 'Profile',
          blocks: const <PromptBlock>[
            PromptBlock(
              id: 'system_marker',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:marker',
              name: 'System Marker',
              provenance: PromptBlockProvenance(identifier: 'systemPrompt'),
              priority: PromptBlockPriority(sortOrder: 1),
            ),
            PromptBlock(
              id: 'example_marker',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:marker',
              name: 'Example Marker',
              provenance: PromptBlockProvenance(identifier: 'exampleMessages'),
              priority: PromptBlockPriority(sortOrder: 2),
            ),
            PromptBlock(
              id: 'world_info_marker',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:marker',
              name: 'World Info Marker',
              provenance: PromptBlockProvenance(identifier: 'worldInfo'),
              priority: PromptBlockPriority(sortOrder: 3),
            ),
            PromptBlock(
              id: 'custom_world_info_outlet_marker',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:marker',
              name: 'Custom World Info Outlet Marker',
              provenance: PromptBlockProvenance(
                identifier: 'customWorldInfoOutlet',
              ),
              priority: PromptBlockPriority(sortOrder: 4),
            ),
            PromptBlock(
              id: 'world_info_after_marker',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:marker',
              name: 'World Info After Marker',
              provenance: PromptBlockProvenance(identifier: 'worldInfoAfter'),
              priority: PromptBlockPriority(sortOrder: 5),
            ),
            PromptBlock(
              id: 'author_marker',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:marker',
              name: 'Author Marker',
              provenance: PromptBlockProvenance(identifier: 'authorNote'),
              priority: PromptBlockPriority(sortOrder: 6),
            ),
            PromptBlock(
              id: 'history',
              promptProfileId: 'profile_wi_slots',
              kind: 'core:chatHistory',
              name: 'History',
              priority: PromptBlockPriority(sortOrder: 7),
            ),
          ],
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
        );
        final resolvedContext = ResolvedPromptContext(
          character: _buildCharacter(),
          worldInfoEntries: <WorldInfoEntry>[
            _worldInfoEntry(
              id: 'before',
              content: 'BEFORE',
              insertionOrder: 1,
              position: WorldInfoPosition.before,
            ),
            _worldInfoEntry(
              id: 'after',
              content: 'AFTER',
              insertionOrder: 2,
              position: WorldInfoPosition.after,
            ),
            _worldInfoEntry(
              id: 'em_top',
              content: 'EM_TOP',
              insertionOrder: 3,
              position: WorldInfoPosition.emTop,
            ),
            _worldInfoEntry(
              id: 'em_bottom',
              content: 'EM_BOTTOM',
              insertionOrder: 4,
              position: WorldInfoPosition.emBottom,
            ),
            _worldInfoEntry(
              id: 'outlet',
              content: 'OUTLET',
              insertionOrder: 5,
              position: WorldInfoPosition.outlet,
              outletName: 'customWorldInfoOutlet',
            ),
          ],
          groupedWorldInfoEntries:
              const <WorldInfoPosition, List<WorldInfoEntry>>{},
          resolvedPromptBlocks: promptProfile.blocks,
          promptContext: request.promptContext,
          resolvedVariables: const <String, dynamic>{},
        );

        final plan = _plan(request: request, resolvedContext: resolvedContext);

        ResolvedExecutionUnit wi(String id) =>
            plan.shellSequence.firstWhere((unit) => unit.id == 'wi:wb_1:$id');

        expect(wi('before').anchorId, 'systemPrompt');
        expect(
          wi('before').insertionMode,
          ExecutionInsertionMode.relativeBefore,
        );
        expect(wi('after').anchorId, 'worldInfoAfter');
        expect(wi('after').insertionMode, ExecutionInsertionMode.relativeAfter);
        expect(wi('em_top').anchorId, 'exampleMessages');
        expect(
          wi('em_top').insertionMode,
          ExecutionInsertionMode.relativeBefore,
        );
        expect(wi('em_bottom').anchorId, 'exampleMessages');
        expect(
          wi('em_bottom').insertionMode,
          ExecutionInsertionMode.relativeAfter,
        );
        expect(
          plan.outletMap['customWorldInfoOutlet']?.single.id,
          'wi:wb_1:outlet',
        );
      },
    );

    test('orders same-anchor world info shell units by insertionOrder', () {
      final request = _buildRequest();
      final promptProfile = _profileGraph(
        id: 'profile_wi_order',
        name: 'Profile',
        blocks: const <PromptBlock>[
          PromptBlock(
            id: 'system_marker',
            promptProfileId: 'profile_wi_order',
            kind: 'core:marker',
            name: 'System Marker',
            provenance: PromptBlockProvenance(identifier: 'systemPrompt'),
            priority: PromptBlockPriority(sortOrder: 1),
          ),
          PromptBlock(
            id: 'history',
            promptProfileId: 'profile_wi_order',
            kind: 'core:chatHistory',
            name: 'History',
            priority: PromptBlockPriority(sortOrder: 2),
          ),
        ],
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
      );

      final plan = _plan(
        request: request,
        resolvedContext: ResolvedPromptContext(
          character: _buildCharacter(),
          worldInfoEntries: <WorldInfoEntry>[
            _worldInfoEntry(
              id: 'late',
              content: 'LATE',
              insertionOrder: 2,
              position: WorldInfoPosition.before,
            ),
            _worldInfoEntry(
              id: 'early',
              content: 'EARLY',
              insertionOrder: 1,
              position: WorldInfoPosition.before,
            ),
          ],
          groupedWorldInfoEntries:
              const <WorldInfoPosition, List<WorldInfoEntry>>{},
          resolvedPromptBlocks: promptProfile.blocks,
          promptContext: request.promptContext,
          resolvedVariables: const <String, dynamic>{},
        ),
      );

      final beforeSystem = plan.shellSequence
          .where(
            (unit) =>
                unit.sourceKind == ExecutionSourceKind.worldInfoEntry &&
                unit.anchorId == 'systemPrompt',
          )
          .map((unit) => unit.id)
          .toList(growable: false);
      expect(beforeSystem, <String>['wi:wb_1:early', 'wi:wb_1:late']);
    });

    test(
      'prefers runtime outlet over entry outletName for world info outlet anchor',
      () {
        final request = _buildRequest();
        final promptProfile = _profileGraph(
          id: 'profile_wi_runtime_outlet',
          name: 'Profile',
          blocks: const <PromptBlock>[
            PromptBlock(
              id: 'runtime_outlet_marker',
              promptProfileId: 'profile_wi_runtime_outlet',
              kind: 'core:marker',
              name: 'Runtime Outlet Marker',
              provenance: PromptBlockProvenance(identifier: 'runtimeOutlet'),
              priority: PromptBlockPriority(sortOrder: 1),
            ),
            PromptBlock(
              id: 'world_info_marker',
              promptProfileId: 'profile_wi_runtime_outlet',
              kind: 'core:marker',
              name: 'World Info Marker',
              provenance: PromptBlockProvenance(identifier: 'worldInfo'),
              priority: PromptBlockPriority(sortOrder: 2),
            ),
            PromptBlock(
              id: 'history',
              promptProfileId: 'profile_wi_runtime_outlet',
              kind: 'core:chatHistory',
              name: 'History',
              priority: PromptBlockPriority(sortOrder: 3),
            ),
          ],
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
        );

        final plan = _plan(
          request: request,
          resolvedContext: ResolvedPromptContext(
            character: _buildCharacter(),
            worldInfoEntries: <WorldInfoEntry>[
              _worldInfoEntry(
                id: 'outlet',
                content: 'OUTLET',
                insertionOrder: 1,
                position: WorldInfoPosition.outlet,
                outletName: 'entryOutlet',
                runtimePolicy: const WorldInfoRuntimePolicy(
                  output: WorldInfoOutputPolicy(outlet: 'runtimeOutlet'),
                ),
              ),
            ],
            groupedWorldInfoEntries:
                const <WorldInfoPosition, List<WorldInfoEntry>>{},
            resolvedPromptBlocks: promptProfile.blocks,
            promptContext: request.promptContext,
            resolvedVariables: const <String, dynamic>{},
          ),
        );

        final outletUnit = plan.outletMap['runtimeOutlet']!.single;
        expect(outletUnit.anchorId, 'runtimeOutlet');
        expect(outletUnit.insertionMode, ExecutionInsertionMode.outlet);
      },
    );

    test(
      'groups outlet units by named outlet and orders them by injectionOrder',
      () {
        final request = _buildRequest();
        final promptProfile = _profileGraph(
          id: 'profile_outlet_order',
          name: 'Profile',
          blocks: const <PromptBlock>[
            PromptBlock(
              id: 'custom_outlet_marker',
              promptProfileId: 'profile_outlet_order',
              kind: 'core:marker',
              name: 'Custom Outlet Marker',
              provenance: PromptBlockProvenance(identifier: 'customOutlet'),
              priority: PromptBlockPriority(sortOrder: 1),
            ),
            PromptBlock(
              id: 'history',
              promptProfileId: 'profile_outlet_order',
              kind: 'core:chatHistory',
              name: 'History',
              priority: PromptBlockPriority(sortOrder: 2),
            ),
          ],
          createdAt: DateTime.utc(2026, 3, 23),
          updatedAt: DateTime.utc(2026, 3, 23),
        );

        final plan = _plan(
          request: request,
          resolvedContext: _buildResolvedContext(
            character: _buildCharacter(),
            promptContext: request.promptContext,
            promptProfile: promptProfile,
            worldInfoEntries: <WorldInfoEntry>[
              _worldInfoEntry(
                id: 'late',
                content: 'LATE',
                insertionOrder: 5,
                position: WorldInfoPosition.outlet,
                outletName: 'customOutlet',
              ),
              _worldInfoEntry(
                id: 'early',
                content: 'EARLY',
                insertionOrder: 1,
                position: WorldInfoPosition.outlet,
                outletName: 'customOutlet',
              ),
            ],
          ),
        );

        expect(
          plan.outletMap['customOutlet']
              ?.map((unit) => unit.id)
              .toList(growable: false),
          <String>['wi:wb_1:early', 'wi:wb_1:late'],
        );
      },
    );

    test('disables outlet units when the outlet anchor is missing', () {
      final request = _buildRequest();
      final promptProfile = _profileGraph(
        id: 'profile_missing_outlet_anchor',
        name: 'Profile',
        blocks: const <PromptBlock>[
          PromptBlock(
            id: 'history',
            promptProfileId: 'profile_missing_outlet_anchor',
            kind: 'core:chatHistory',
            name: 'History',
            priority: PromptBlockPriority(sortOrder: 1),
          ),
        ],
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
      );

      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: _buildCharacter(),
          promptContext: request.promptContext,
          promptProfile: promptProfile,
          worldInfoEntries: <WorldInfoEntry>[
            _worldInfoEntry(
              id: 'missing_outlet',
              content: 'MISSING',
              insertionOrder: 1,
              position: WorldInfoPosition.outlet,
              outletName: 'doesNotExist',
            ),
          ],
        ),
      );

      expect(plan.outletMap.containsKey('doesNotExist'), isFalse);
      expect(
        plan.disabledUnits.any(
          (unit) =>
              unit.id == 'wi:wb_1:missing_outlet' &&
              unit.disableSource == ExecutionDisableSource.missingAnchor &&
              unit.disableReason == 'missing_outlet_anchor',
        ),
        isTrue,
      );
      expect(
        plan.trace.any(
          (trace) =>
              trace.unitId == 'wi:wb_1:missing_outlet' &&
              trace.stage == ExecutionTraceStage.filtering &&
              trace.reason == 'missing_outlet_anchor',
        ),
        isTrue,
      );
      expect(
        plan.trace.any(
          (trace) =>
              trace.unitId == 'wi:wb_1:missing_outlet' &&
              trace.reason == 'outlet_routed',
        ),
        isFalse,
      );
    });

    test('accepts outlet anchors provided by scaffold shell units', () {
      final request = _buildRequest();
      final promptProfile = _profileGraph(
        id: 'profile_scaffold_outlet_anchor',
        name: 'Profile',
        blocks: const <PromptBlock>[
          PromptBlock(
            id: 'world_info_slot',
            promptProfileId: 'profile_scaffold_outlet_anchor',
            kind: 'core:worldInfo',
            name: 'World Info Slot',
            role: 'system',
            priority: PromptBlockPriority(sortOrder: 1),
          ),
          PromptBlock(
            id: 'history',
            promptProfileId: 'profile_scaffold_outlet_anchor',
            kind: 'core:chatHistory',
            name: 'History',
            priority: PromptBlockPriority(sortOrder: 2),
          ),
        ],
        createdAt: DateTime.utc(2026, 3, 23),
        updatedAt: DateTime.utc(2026, 3, 23),
      );

      final plan = _plan(
        request: request,
        resolvedContext: _buildResolvedContext(
          character: _buildCharacter(),
          promptContext: request.promptContext,
          promptProfile: promptProfile,
          worldInfoEntries: <WorldInfoEntry>[
            _worldInfoEntry(
              id: 'scaffold_outlet',
              content: 'OUTLET',
              insertionOrder: 1,
              position: WorldInfoPosition.outlet,
              outletName: 'worldInfo',
            ),
          ],
        ),
      );

      expect(
        plan.outletMap['worldInfo']
            ?.map((unit) => unit.id)
            .toList(growable: false),
        <String>['wi:wb_1:scaffold_outlet'],
      );
      expect(
        plan.disabledUnits.any((unit) => unit.id == 'wi:wb_1:scaffold_outlet'),
        isFalse,
      );
    });
  });
}

PromptBlock _customBlock({
  required String id,
  required String promptProfileId,
  required String content,
  required int sortOrder,
}) {
  return PromptBlock(
    id: id,
    promptProfileId: promptProfileId,
    kind: 'core:custom',
    name: id,
    content: content,
    role: 'system',
    priority: PromptBlockPriority(sortOrder: sortOrder),
  );
}

({PromptProfileResource metadata, List<PromptBlock> blocks}) _profileGraph({
  required String id,
  required String name,
  required List<PromptBlock> blocks,
  required DateTime createdAt,
  required DateTime updatedAt,
}) => (
  metadata: PromptProfileResource(
    id: id,
    name: name,
    createdAt: createdAt,
    updatedAt: updatedAt,
  ),
  blocks: blocks,
);

PromptExecutionPlan _plan({
  required PromptScenarioInput request,
  required ResolvedPromptContext resolvedContext,
  String generationType = 'chat',
}) => const PromptExecutionPlanner().buildDomainPlan(
  DomainPromptPlanningInput(
    character: resolvedContext.character,
    persona: resolvedContext.persona,
    promptBlocks: resolvedContext.resolvedPromptBlocks,
    worldInfoEntries: resolvedContext.worldInfoEntries,
    promptContext: request.promptContext,
    historyLength: request.history.length,
    generationType: generationType,
    sessionDisableOverlay: request.sessionDisableOverlay,
    characterDisableOverlay: request.characterDisableOverlay,
  ),
);

PromptScenarioInput _buildRequest({
  SessionPromptContext? promptContext,
  PromptDisableOverlay sessionDisableOverlay = const PromptDisableOverlay(),
  PromptDisableOverlay characterDisableOverlay = const PromptDisableOverlay(),
}) {
  return PromptScenarioInput(
    sessionId: 'session_1',
    topicId: 'topic_1',
    characterId: 'character_1',
    history: <CharacterHistoryMessage>[
      CharacterHistoryMessage(
        role: TurnMessageRole.assistant,
        content: 'older reply',
        timestamp: DateTime.utc(2026, 3, 23),
      ),
    ],
    pendingUserInput: const PromptScenarioUserInput(text: 'hello'),
    promptContext: promptContext ?? const SessionPromptContext(),
    sessionDisableOverlay: sessionDisableOverlay,
    characterDisableOverlay: characterDisableOverlay,
  );
}

Character _buildCharacter() {
  return Character(
    id: 'character_1',
    ownerUserId: 'user_1',
    name: 'Char',
    nickname: 'Char',
    description: '',
    personality: '',
    scenario: '',
    firstMessage: '',
    alternateGreetings: const <String>[],
    exampleMessages: '',
    systemPrompt: '',
    postHistoryInstructions: '',
    tags: const <String>[],
    isSystem: false,
    visibilityScope: 'private',
    createdAt: DateTime.utc(2026, 3, 23),
    updatedAt: DateTime.utc(2026, 3, 23),
  );
}

ResolvedPromptContext _buildResolvedContext({
  required Character character,
  required SessionPromptContext promptContext,
  ({PromptProfileResource metadata, List<PromptBlock> blocks})? promptProfile,
  Persona? persona,
  List<WorldInfoEntry> worldInfoEntries = const <WorldInfoEntry>[],
}) {
  return ResolvedPromptContext(
    character: character,
    worldInfoEntries: worldInfoEntries,
    groupedWorldInfoEntries: <WorldInfoPosition, List<WorldInfoEntry>>{
      for (final position in WorldInfoPosition.values)
        position: worldInfoEntries
            .where((entry) => entry.position == position)
            .toList(growable: false),
    },
    resolvedPromptBlocks: promptProfile?.blocks ?? defaultFixturePromptBlocks(),
    promptContext: promptContext,
    persona: persona,
    promptProfile: promptProfile?.metadata,
    resolvedVariables: const <String, dynamic>{},
  );
}

WorldInfoEntry _worldInfoEntry({
  required String id,
  required String content,
  required int insertionOrder,
  required WorldInfoPosition position,
  int depth = 0,
  int role = 0,
  String? outletName,
  WorldInfoRuntimePolicy? runtimePolicy,
}) {
  return WorldInfoEntry(
    id: id,
    worldbookId: 'wb_1',
    keys: const <String>['key'],
    secondaryKeys: const <String>[],
    content: content,
    comment: '',
    enabled: true,
    constant: false,
    selective: false,
    insertionOrder: insertionOrder,
    caseSensitive: false,
    matchWholeWords: false,
    useGroupScoring: false,
    probability: 100,
    useProbability: false,
    position: position,
    depth: depth,
    group: null,
    groupWeight: 100,
    preventRecursion: false,
    delayUntilRecursion: false,
    scanDepth: 0,
    role: role,
    sticky: 0,
    cooldown: 0,
    delay: 0,
    characterFilter: const <String, dynamic>{},
    outletName: outletName,
    runtimePolicy: runtimePolicy,
  );
}
