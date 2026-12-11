/// Pure Dart domain prompt compilation.
///
/// This library is the single public entry point. Callers must not reach into
/// `src/`; only the symbols re-exported here are considered stable.
///
/// Host budgeting consumes frozen candidates. Final messages and global
/// history/capacity policy belong to the calling runtime.
library;

// Ports.
export 'src/ports/clock.dart';
export 'src/ports/locale_tag.dart';
export 'src/ports/logger.dart';
export 'src/ports/random_source.dart';
export 'src/ports/variable_store.dart';

// Models. Order kept alphabetical for readability.
export 'src/models/resolved_prompt_context.dart';
export 'src/models/compiled_prompt_plan.dart';
export 'src/models/domain_prompt_inputs.dart';
export 'src/models/prompt_admission_budget.dart';
export 'src/models/conversation_turns_models.dart';
export 'src/models/prompt_budget_diagnostics.dart';
export 'src/models/prompt_execution_models.dart';
export 'src/models/world_info.dart';

// Services.
export 'src/compiler/domain_prompt_compiler.dart';
export 'src/compiler/prompt_content_transformer.dart';
export 'src/macros/macro_service.dart';
export 'src/planner/prompt_execution_planner.dart';
export 'src/regex/regex_service.dart';
export 'src/worldinfo/text_recall.dart';
export 'src/worldinfo/world_info_budget_admission.dart';
export 'src/worldinfo/world_info_matcher.dart';
export 'src/worldinfo/lore_eligibility.dart';

// Variables.
export 'src/variables/in_memory_variable_store.dart';
export 'src/variables/variable_engine.dart';
