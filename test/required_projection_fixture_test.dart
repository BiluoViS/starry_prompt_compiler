import 'dart:convert';
import 'dart:io';

import 'package:starry_prompt_compiler/starry_prompt_compiler.dart';
import 'package:test/test.dart';

void main() {
  test('required projection plan consumes the real Rust budget once', () {
    final fixture =
        jsonDecode(
              File(
                'test/fixtures/required_projection_admission_v1.json',
              ).readAsStringSync(),
            )
            as Map<String, dynamic>;
    final candidates = PreparedPromptCandidates.fromJson(fixture['candidates']);
    final budget = PromptAdmissionBudget.fromJson(fixture['admission']);
    final plan = const DomainPromptCompiler().admitCandidates(
      candidates,
      budget,
    );
    expect(plan.toJson(), fixture['plan']);
    expect(plan.selectedUnits.map((unit) => unit.unitId), [
      'char-core',
      'world-entry',
    ]);
    expect(
      plan.admissionTrace
          .singleWhere((item) => item.stage == 'deduplication')
          .reason,
      'projected_units_already_injected',
    );
    expect(
      budget.fixedContextCost +
          budget.nonWorldbookPromptCost +
          budget.protectedHistoryCost +
          budget.worldbookAvailableTokens,
      budget.inputLimit,
    );
  });
}
