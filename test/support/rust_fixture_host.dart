/// Private fixture adapter. All message pricing and layout execute in Rust.
library;

import 'dart:convert';
import 'dart:io';

import 'package:starry_domain_entities/starry_domain_entities.dart';
import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';

export 'package:starry_prompt_compiler/starry_prompt_compiler.dart';

Object? _native(Map<String, Object?> request) {
  final binary = Platform.environment['STARRY_DOMAIN_FIXTURE_HOST'];
  if (binary == null || !File(binary).existsSync()) {
    throw StateError(
      'Build the Rust runtime test host and set STARRY_DOMAIN_FIXTURE_HOST.',
    );
  }
  final temporary = Directory.systemTemp.createTempSync(
    'starry-domain-fixture-',
  );
  try {
    final input = File('${temporary.path}/input.json')
      ..writeAsStringSync(jsonEncode(request), flush: true);
    final result = Process.runSync(
      binary,
      [
        '--exact',
        'conversation::prompt_plan::domain_fixture_host::exchange_with_dart',
        '--ignored',
        '--nocapture',
      ],
      environment: {'STARRY_DOMAIN_FIXTURE_INPUT': input.path},
    );
    if (result.exitCode != 0) {
      throw StateError('Rust fixture host failed: ${result.stderr}');
    }
    final lines = const LineSplitter().convert(result.stdout as String);
    final line = lines.singleWhere(
      (line) => line.startsWith('STARRY_DOMAIN_FIXTURE '),
    );
    final response =
        jsonDecode(line.substring('STARRY_DOMAIN_FIXTURE '.length)) as Map;
    if (response['error'] case final String error) {
      if (error.startsWith('context_limit')) {
        throw PromptBudgetOverflowException(
          code: 'context_limit',
          trace: [
            CroppingTrace(
              unitId: 'protected_context',
              stage: CroppingStage.finalRetainDrop,
              decision: RetainDecision.dropMandatoryOverflow,
              reason: 'protected_context_exceeds_input_limit',
            ),
          ],
        );
      }
      throw ArgumentError(error);
    }
    return response['output'];
  } finally {
    temporary.deleteSync(recursive: true);
  }
}

enum StandaloneMessageRole { system, user, assistant, tool }

class StandaloneToolCall {
  const StandaloneToolCall({
    required this.id,
    required this.name,
    required this.arguments,
  });
  final String id;
  final String name;
  final String arguments;
  Map<String, Object?> toJson() => {
    'id': id,
    'name': name,
    'arguments': arguments,
  };
}

class StandalonePromptMessage {
  StandalonePromptMessage({
    required this.role,
    required this.content,
    this.sourceId,
    this.slotId,
    this.toolCallId,
    this.toolCalls = const [],
  }) {
    if ((role == StandaloneMessageRole.tool) != (toolCallId != null) ||
        (toolCalls.isNotEmpty && role != StandaloneMessageRole.assistant)) {
      throw ArgumentError('invalid fixture tool message');
    }
  }
  final StandaloneMessageRole role;
  final String content;
  final String? sourceId;
  final String? slotId;
  final String? toolCallId;
  final List<StandaloneToolCall> toolCalls;
  Map<String, Object?> toModelJson() => {
    'role': role.name,
    'content': content,
    if (toolCallId != null) 'tool_call_id': toolCallId,
    if (toolCalls.isNotEmpty)
      'tool_calls': [
        for (final call in toolCalls)
          {
            'id': call.id,
            'type': 'function',
            'function': {'name': call.name, 'arguments': call.arguments},
          },
      ],
  };
  Map<String, Object?> toSnapshotJson() => {
    ...toModelJson(),
    if (sourceId != null) 'source_id': sourceId,
    if (slotId != null) 'slot_id': slotId,
  };
  Map<String, Object?> toFixtureJson() => {
    'role': role.name,
    'content': content,
    if (sourceId != null) 'source_id': sourceId,
    if (slotId != null) 'slot_id': slotId,
    if (toolCallId != null) 'tool_call_id': toolCallId,
    'tool_calls': [for (final call in toolCalls) call.toJson()],
  };
  factory StandalonePromptMessage.fromJson(Map<String, dynamic> json) =>
      StandalonePromptMessage(
        role: StandaloneMessageRole.values.byName(json['role'] as String),
        content: json['content'] as String,
        sourceId: json['source_id'] as String?,
        slotId: json['slot_id'] as String?,
        toolCallId: json['tool_call_id'] as String?,
        toolCalls: [
          for (final call in json['tool_calls'] as List? ?? [])
            StandaloneToolCall(
              id: call['id'] as String,
              name: call['name'] as String,
              arguments: call['arguments'] as String,
            ),
        ],
      );
}

class StandaloneHistoryGroup {
  StandaloneHistoryGroup({required this.id, required this.messages}) {
    _native({
      'operation': 'history',
      'history': [toJson()],
    });
  }
  final String id;
  final List<StandalonePromptMessage> messages;
  Map<String, Object?> toJson() => {
    'id': id,
    'messages': [for (final message in messages) message.toFixtureJson()],
  };
}

class HeuristicPromptCostEstimator {
  const HeuristicPromptCostEstimator();
  String get id => 'starry_ascii4_unicode1_image16384_v1';
  int text(String value) =>
      _native({'operation': 'cost', 'text': value}) as int;
  int message(String value) => 4 + text(value);
}

class StandalonePromptBudgetPolicy {
  StandalonePromptBudgetPolicy({
    required this.contextTokens,
    required this.outputReserveTokens,
    this.autoCompactTokens,
  }) {
    _snapshot = Map<String, dynamic>.from(
      _native({'operation': 'policy', 'policy': toJson()}) as Map,
    );
  }
  final int contextTokens;
  final int outputReserveTokens;
  final int? autoCompactTokens;
  late final Map<String, dynamic> _snapshot;
  int get protocolReserveTokens => _snapshot['protocol_margin'] as int;
  int get inputLimit => _snapshot['input_limit'] as int;
  int get autoTrigger => _snapshot['auto_trigger'] as int;
  int get softTarget => _snapshot['soft_target'] as int;
  String get digest => promptDigest(_snapshot);
  Map<String, Object?> toJson() => {
    'context_tokens': contextTokens,
    'output_reserve_tokens': outputReserveTokens,
    if (autoCompactTokens != null) 'auto_compact_tokens': autoCompactTokens,
  };
}

class StandalonePromptAssembly {
  StandalonePromptAssembly.fromJson(Map<String, dynamic> json)
    : messages = [
        for (final message in json['messages'] as List)
          StandalonePromptMessage.fromJson(
            Map<String, dynamic>.from(message as Map),
          ),
      ],
      retainedHistoryGroupIds = List<String>.from(
        json['retained_history_group_ids'] as List,
      ),
      estimatedTokens = json['estimated_tokens'] as int,
      trace = [
        for (final entry in json['trace'] as List)
          PromptCompilationTrace.fromJson(
            Map<String, dynamic>.from(entry as Map),
          ),
      ];
  final List<StandalonePromptMessage> messages;
  final List<String> retainedHistoryGroupIds;
  final int estimatedTokens;
  final List<PromptCompilationTrace> trace;
}

class StandalonePromptAssembler {
  const StandalonePromptAssembler();
  Map<String, Object?> _request(
    String operation,
    PreparedPromptCandidates candidates,
    StandalonePromptBudgetPolicy policy,
    List<StandaloneHistoryGroup> history,
    List<StandalonePromptMessage> fixed,
    int toolSchemaTokens,
  ) => {
    'operation': operation,
    'candidates': candidates.toJson(),
    'policy': policy.toJson(),
    'history': [for (final group in history) group.toJson()],
    'fixed_messages': [for (final message in fixed) message.toFixtureJson()],
    'tool_schema_tokens': toolSchemaTokens,
  };
  PromptAdmissionBudget prepareAdmission({
    required PreparedPromptCandidates candidates,
    required StandalonePromptBudgetPolicy policy,
    List<StandaloneHistoryGroup> history = const [],
    List<StandalonePromptMessage> fixedMessages = const [],
    int toolSchemaTokens = 0,
  }) => PromptAdmissionBudget.fromJson(
    _native(
      _request(
        'budget',
        candidates,
        policy,
        history,
        fixedMessages,
        toolSchemaTokens,
      ),
    ),
  );
  StandalonePromptAssembly assemble({
    required PreparedPromptCandidates candidates,
    required CompiledPromptPlan plan,
    required StandalonePromptBudgetPolicy policy,
    List<StandaloneHistoryGroup> history = const [],
    List<StandalonePromptMessage> fixedMessages = const [],
    int toolSchemaTokens = 0,
  }) => StandalonePromptAssembly.fromJson(
    Map<String, dynamic>.from(
      _native({
            ..._request(
              'assemble',
              candidates,
              policy,
              history,
              fixedMessages,
              toolSchemaTokens,
            ),
            'plan': plan.toJson(),
          })
          as Map,
    ),
  );
}
