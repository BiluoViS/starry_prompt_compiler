/// Host-verified facts for one save slot. Never populate these from dialogue.
class LoreAccessContext {
  const LoreAccessContext({
    this.unlockedConditions = const {},
    this.reachedStages = const {'default'},
  });

  final Set<String> unlockedConditions;
  final Set<String> reachedStages;
}

/// Authored choices, never proof that a choice was made in a save.
class LoreConditionDefinition {
  const LoreConditionDefinition({
    required this.label,
    this.requiresConditions = const [],
  });

  factory LoreConditionDefinition.fromJson(Object? value) {
    final json = _object(value);
    _keys(json, {'label', 'requires_conditions'});
    return LoreConditionDefinition(
      label: _text(json['label']),
      requiresConditions: _strings(json['requires_conditions'] ?? const []),
    );
  }

  final String label;
  final List<String> requiresConditions;

  Map<String, dynamic> toJson() => {
    'label': label,
    'requires_conditions': requiresConditions,
  };
}

Map<String, LoreConditionDefinition> parseLoreConditions(Object? value) {
  if (value == null) return const {};
  final conditions = {
    for (final entry in _object(value).entries)
      _text(entry.key): LoreConditionDefinition.fromJson(entry.value),
  };
  final checked = <String>{};
  void visit(String id, Set<String> ancestors) {
    if (checked.contains(id)) return;
    final condition = conditions[id];
    if (condition == null || !ancestors.add(id)) {
      throw const FormatException('Invalid lore prerequisite graph');
    }
    for (final parent in condition.requiresConditions) {
      visit(parent, ancestors);
    }
    ancestors.remove(id);
    checked.add(id);
  }

  for (final id in conditions.keys) {
    visit(id, {});
  }
  return Map.unmodifiable(conditions);
}

class LoreEligibility {
  const LoreEligibility({
    this.requiredConditions = const [],
    this.minStage = 'default',
    this.speakerScope = const ['*'],
  });

  factory LoreEligibility.fromJson(Object? value) {
    final json = _object(value);
    _keys(json, {'required_conditions', 'min_stage', 'speaker_scope'});
    return LoreEligibility(
      requiredConditions: json.containsKey('required_conditions')
          ? _strings(json['required_conditions'])
          : const [],
      minStage: json.containsKey('min_stage')
          ? _text(json['min_stage'])
          : 'default',
      speakerScope: json.containsKey('speaker_scope')
          ? _strings(json['speaker_scope'])
          : const ['*'],
    );
  }

  final List<String> requiredConditions;

  /// Symbolic stage; the host supplies all stages actually reached.
  final String minStage;
  final List<String> speakerScope;

  String? blockedReason(LoreAccessContext access, String speakerId) {
    if (!speakerScope.contains('*') && !speakerScope.contains(speakerId)) {
      return 'speaker_scope';
    }
    if (!access.reachedStages.contains(minStage)) return 'stage_locked';
    if (!requiredConditions.every(access.unlockedConditions.contains)) {
      return 'condition_locked';
    }
    return null;
  }

  Map<String, dynamic> toJson() => {
    'required_conditions': requiredConditions,
    'min_stage': minStage,
    'speaker_scope': speakerScope,
  };
}

/// Exact projected content identity, independent of storage-row remapping.
class PromptUnitIdentity {
  const PromptUnitIdentity({
    required this.assetId,
    required this.revision,
    required this.unitId,
    required this.scope,
  });

  factory PromptUnitIdentity.fromJson(Object? value) {
    final json = _object(value);
    _keys(json, {'asset_id', 'revision', 'unit_id', 'scope'});
    return PromptUnitIdentity(
      assetId: _text(json['asset_id']),
      revision: _text(json['revision']),
      unitId: _text(json['unit_id']),
      scope: _text(json['scope']),
    );
  }

  final String assetId;
  final String revision;
  final String unitId;
  final String scope;

  Map<String, dynamic> toJson() => {
    'asset_id': assetId,
    'revision': revision,
    'unit_id': unitId,
    'scope': scope,
  };

  @override
  bool operator ==(Object other) =>
      other is PromptUnitIdentity &&
      assetId == other.assetId &&
      revision == other.revision &&
      unitId == other.unitId &&
      scope == other.scope;

  @override
  int get hashCode => Object.hash(assetId, revision, unitId, scope);
}

List<PromptUnitIdentity> parseUnitIdentities(Object? value) {
  if (value == null) return const [];
  if (value is! List) throw const FormatException('Invalid unit identities');
  final result = value.map(PromptUnitIdentity.fromJson).toList();
  if (result.toSet().length != result.length) {
    throw const FormatException('Duplicate unit identity');
  }
  return List.unmodifiable(result);
}

Map<String, dynamic> _object(Object? value) {
  if (value is! Map<String, dynamic>) {
    throw const FormatException('Invalid lore metadata');
  }
  return value;
}

void _keys(Map<String, dynamic> value, Set<String> allowed) {
  if (value.keys.any((key) => !allowed.contains(key))) {
    throw const FormatException('Unknown lore metadata field');
  }
}

String _text(Object? value) {
  if (value is! String || value.trim().isEmpty) {
    throw const FormatException('Expected non-empty lore identifier');
  }
  return value;
}

List<String> _strings(Object? value) {
  if (value is! List) throw const FormatException('Expected lore identifiers');
  final result = value.map(_text).toList();
  if (result.toSet().length != result.length) {
    throw const FormatException('Duplicate lore identifier');
  }
  return List.unmodifiable(result);
}
