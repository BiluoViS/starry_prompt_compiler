import 'package:starry_domain_entities/starry_domain_entities.dart';

/// Eligibility decisions applied by the Dart matching engine.
extension LoreEligibilityExecution on LoreEligibility {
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
}
