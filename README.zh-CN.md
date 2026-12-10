<p align="center">
  <img src=".github/assets/starry-logo.png" alt="Starry 标志" width="120" height="120">
</p>
<h1 align="center">Starry Prompt Compiler</h1>
<p align="center"><a href="README.md">English</a> · <strong>简体中文</strong></p>

Starry 原生助手、角色、预览和 Forge 路径使用的纯 Rust 提示词编译库。`rust` 分支在仓库根定义 `starry-prompt-compiler` Cargo 包。

编译器展开模板、匹配知识、应用正则，返回冻结正文、来源身份、等价关系和位置约束。调用方提供已授权资料、当前分支历史，以及明确的时间、变量和随机环境。编译不访问存储、网络、系统时钟或模型。

执行 runtime 负责模型容量、附件和工具成本、历史布局、预算取舍及供应商请求。工具续轮与压缩后装配消费原冻结结果，不重新展开资料。保留优先级与输出顺序分别处理。

## 快速开始

使用 Rust 1.88 或更新版本：

```sh
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo fmt --check
```

[公共 API](src/lib.rs)提供 `compile(&CompileInput) -> Result<Frozen, Error>`、本地开场白展开、知识匹配与正则预览。[编译测试](tests/compile.rs)包含助手、角色、Persona 和命名知识插槽的完整输入。

生产调用方须固定经审阅的 Git revision 与源码摘要。离线构建提供锁定依赖和 Cargo 来源替换配置，再使用 `--locked --offline`。`BUILD_ID` 标识二进制实际链接的编译器源码；调用方同时记录依赖锁和二进制摘要。

## Dart 调用方

既有 [Dart 领域 API](lib/starry_prompt_compiler.dart)、[独立宿主 API](lib/starry_prompt_standalone.dart) 和[示例](example/)继续服务资产类型与外部 Dart 宿主，其契约独立于原生执行路径。`dart` 分支保留此次迁移对账的参考行为。不要为了满足 Rust 依赖而切换应用的同级 Dart 检出；Cargo 使用固定源码。

修改这些 Dart 接口时运行 `dart analyze`、`dart test` 和 `dart format --set-exit-if-changed .`。原生编译修改使用上面的 Rust 检查，以及受影响的调用方测试。

## 许可证

[Apache 2.0](LICENSE)
