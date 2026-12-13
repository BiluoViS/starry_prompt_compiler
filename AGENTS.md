# AGENTS.md — starry_prompt_compiler

Starry 的领域提示词编译核心。本仓是纯 Rust 仓：根 Cargo 包服务原生执行链，
`ffi/` 提供 JSON 进、JSON 出的 C ABI，供 Dart 注入服务调用。本仓不包含
`pubspec.yaml`、Dart `lib/` 或 Dart 测试；旧 Dart 包只保留在 `pre-rust-only`
tag，供 DSH 过渡。

## 架构边界

- `compile` 只消费显式输入，负责匹配、覆盖、模板、变量、正则、来源等价关系和
  抽象位置。禁止数据库、网络、系统时间、模型调用及宿主权限授予。
- Runtime 唯一决定真实模型预算、历史布局、工具交换和最终报文。编译正文冻结后，
  续轮和摘要后的重估不得回放宏或重新读取资产。
- 匹配、排序、预算准入只有 Rust 一份实现。`ffi/` 只做 JSON 编解码与 C ABI，
  不得重新实现领域规则。
- `ffi/` 的 `unsafe` 只允许出现在 C ABI 边界；core 保持
  `#![forbid(unsafe_code)]`。

## 验证

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

Windows 上若 `rust-toolchain.toml` 的固定通道未安装完整组件，使用已安装的
stable 工具链构建，但不得修改 `rust-version`/MSRV 契约。

跨仓验证：

- `starry_injection_service`：`dart analyze`、`dart test`，并设置
  `STARRY_PROMPT_COMPILER_LIB` 指向构建出的 `starry_prompt_compiler_ffi.dll`
  / `.so` / `.dylib`。
- 原生调用方锁定本仓经审阅的 Git revision、源码摘要和 `Cargo.lock`；不以可变
  分支头或临时 path 依赖作为正式制品来源。
- `BUILD_ID` 标识实际链接的编译器源码；调用方启动时应校验。

## 禁止事项

- 不恢复 Dart 领域编译器、Dart 装配 API 或旧 `starry_prompt_standalone.dart`。
- 不在主分支维护 Dart 包；DSH 过渡只 pin `pre-rust-only` tag。
- 不在应用内复制编译器匹配、预算或正则实现。
