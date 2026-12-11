import 'package:starry_domain_entities/starry_domain_entities.dart';

/// Fixed identities and labels used by the existing behavior corpus.
List<PromptBlock> defaultFixturePromptBlocks() {
  const labels = {
    'systemPrompt': 'System Prompt',
    'persona': 'User Persona',
    'characterDescription': 'Character Description',
    'characterPersonality': 'Character Personality',
    'characterScenario': 'Scenario',
    'exampleMessages': 'Example Messages',
    'worldInfo': 'World Info (Before)',
    'authorNote': "Author's Note",
    'chatHistory': 'Chat History',
    'worldInfoAfter': 'World Info (After)',
    'postHistoryInstructions': 'Post-History Instructions',
  };
  return [
    for (final (index, entry) in labels.entries.indexed)
      PromptBlock(
        id: 'local_${entry.key}_$index',
        kind: 'core:${entry.key}',
        name: entry.value,
        content: defaultPromptBlockContent(entry.key),
        placement: const PromptBlockPlacement(anchor: 'relative'),
        priority: PromptBlockPriority(sortOrder: index, injectionOrder: index),
      ),
  ];
}
