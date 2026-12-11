# AGENTS.md — starry_prompt_compiler

Starry 的领域提示词编译核心。仓库根目录的 Cargo 包是原生执行链的编译库；
`lib/` 内的 Dart 包服务外部注入宿主，公共资产类型由同级领域实体包提供。

## Rust 原生库

- `compile` 只消费显式输入，负责匹配、覆盖、模板、变量、正则、来源等价关系和
  抽象位置。禁止数据库、网络、系统时间、模型调用及宿主权限授予。
- Runtime 唯一决定真实模型预算、历史布局、工具交换和最终报文。编译正文冻结后，
  续轮和摘要后的重估不得回放宏或重新读取资产。
- 生产调用方锁定本仓经审阅的 Git revision、源码摘要和 Cargo.lock；不以可变
  分支头或临时 path 依赖作为正式制品来源。
- 修改原生代码运行 `cargo test --locked`、`cargo clippy --all-targets --locked -- -D warnings`
  和 `cargo fmt --check`，并验证受影响的 Host、FFI 或 Forge 入口。离线材料使用
  `--locked --offline`，缺件、内容改变及组件身份错配须明确拒绝。
- 不修改应用现有同级 Dart 检出的分支；不在应用内复制编译器实现。

以下各节约束仍在使用的 Dart 包和外部宿主接口，不用于恢复原生 Dart 执行路径。
该 Dart 包无 Flutter、Riverpod、I/O 或数据库；外部宿主提供其自身成本和额度。

本包直接依赖公共资产底层:

```
starry_domain_entities
  ├── starry_prompt_compiler
  └── starry_character_card_codec
         └── starry_injection_service（同时依赖 compiler 与 entities）
```

## 1. 架构边界

领域主路径是 `buildDomainPlan` → `prepareCandidates` → 宿主计费 →
`admitCandidates`。候选正文仅展开一次，准入消费冻结结果，不回放宏。
普通 Assistant 不要求假造 Character。外部注入宿主使用同一 Dart planner 和
compiler；Starry 原生聊天使用 Rust 引擎。不得绕过相应引擎的筛选与决策。

`/v1/injections:resolve` 是扁平外部注入宿主，明确使用 `flatInjections`、
`literalInjectionText` 和 `injectionAllowance`；保留裸正文、外部注入额度及
原 UTF-16 成本口径，位置、展开和最终总预算由调用它的宿主负责。
Starry 完整模型链默认使用 contextual／expanded／required 策略，不使用这些
外部端点策略。默认必选内容超限必须报错，不得把外部份额策略用于模型链。

`starry_prompt_compiler.dart` 是唯一领域入口。最终消息与全局历史、容量策略
属于调用方运行时；Starry 原生链由 Rust Host 物化。
示例：`dart run example/domain.dart` 和 `dart run example/character.dart`。

领域 API 不接受最终装配请求、附件路径或宿主全局裁剪计划；有效行为测试直接驱动
领域编译和明确选择的宿主装配器，禁止为测试恢复生产兼容接口。

- **匹配、排序、预算准入只有一份实现**。`MacroService` / `RegexService` /
  `WorldInfoMatcher` 是各自领域的唯一真源;上层不得重新实现,只能调用。
- **不引入 I/O 与平台依赖**。`lib/` 下 `dart:io`、`dart:ui`、`package:flutter`
  一律禁止(当前零违反)。`test/` 下有一处例外
  (`text_recall_calibration_test.dart:21` 用 `dart:io` 读标定数据),
  测试侧按需放行,生产代码不行。
- 依赖保持最小：`intl` 与 `starry_domain_entities`。迁出的资产类型不经
  编译器入口转导出；调用方必须直接引用领域实体。

## 2. `SessionPromptContext` 只有当前 V1 形态

`SessionPromptContext` 不再写入或读取开发期 `version` 字段。当前只存在一套会话提示词上下文语义；旧 JSON 中多余的 `version` 键会被 `fromJson` 自然忽略。

- 不要重新引入没有行为分支的版本戳、兼容 shim 或双轨结构。
- 只有外部契约出现真实且不可压平的多版本输入时，才应先定义差异语义与迁移测试，再讨论版本字段。

## 3. override 决策收敛为 trace

`ExecutionOverrideDecision` 是 planner 内部计算 override 结果的中间模型。`_applyOverrides` 将这些决策转换为 `ExecutionTraceEntry`，最终 `PromptExecutionPlan` 只公开 `trace`，不再重复公开 `effectiveOverrides`。

- 新增 override 类型时应继续写入 `ExecutionTraceStage.override` 的 trace。
- 不要恢复两份表达同一决策的公共结果字段。

## 4. 验证

```powershell
dart analyze
dart test
dart format --set-exit-if-changed .
```

验证以实际命令结果为准，不以历史测试数量代替当前检查。

历史布局与成本断言通过 `test/support/rust_fixture_host.dart` 调用主应用的
Rust 测试宿主，Dart 只编译领域候选。构建 `starry-runtime-core` 的 lib 测试
（`cargo test --locked --offline -p starry-runtime-core --lib --no-run`），
将实际生成的测试可执行文件路径设为 `STARRY_DOMAIN_FIXTURE_HOST` 后运行测试。
该测试接缝不编译进生产运行时，也不恢复 Dart 全局预算或历史装配算法。

使用满足锁文件约束的 SDK。GitHub Actions 已停用；
分析、测试与格式检查均在本地完成，不触发付费 CI。

改动影响上层时，回同级主工程 `starry` 跑
`flutter analyze` 与 `flutter test`——本包全绿不代表上层能编译。

## 5. 约定

- 不写墓碑注释("这里删了 X / 待清理"),版本历史可追溯。
- 不为假想的未来场景预埋兼容层、fallback 或双轨逻辑。
- 判断"零调用"时先分清:**生产写入** / 仅测试读取 / 真零引用。三者处置不同。
- 临时产物放系统临时目录，正式交付遵守工作区 `AGENTS.md`。
