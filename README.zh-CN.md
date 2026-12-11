<p align="center">
  <img src=".github/assets/starry-logo.png" alt="Starry 标志" width="120" height="120">
</p>
<h1 align="center">Starry Prompt Compiler</h1>
<p align="center"><a href="README.md">English</a> · <strong>简体中文</strong></p>

一个纯 Dart 提示词编译库，将角色设定、世界书条目和对话上下文编译成提示词。支持展开宏、匹配世界书条目，以及在预算内筛选内容。

世界书在召回前核验宿主确认的条件、已达阶段和发言角色，以完整投射身份精确去重。同预算层内，`budget_priority` 越大越先保留，与注入顺序独立；匹配和预算决策均提供结构化追踪。

宿主可将 `prepareCandidates` 的展开记录交给 `freezeCardProjections`，复用原生卡字段结果，并在同一冻结环境中展开其他 Skill 段落；准入时不重放宏。

## 快速开始

使用 Dart 3.9.2 或更新版本。克隆本仓库后，可直接运行示例：

```sh
dart pub get
dart run example/domain.dart
dart run example/character.dart
```

[领域示例](example/domain.dart)冻结通用助手展开后的候选；[角色示例](example/character.dart)加入角色描述与用户人设。

使用 [`starry_prompt_compiler.dart`](lib/starry_prompt_compiler.dart) 完成领域规划、展开与准入。最终消息、模型容量与历史策略由调用方运行时负责。

本包通过兄弟 path 依赖公共领域实体；资产调用方直接引用实体包，编译器不转导出资产。发布顺序为 entities → compiler／codec → service。Git 分发与插件 `core-source.json` 仅使用真实公开提交。

## 许可证

[Apache 2.0](LICENSE)
