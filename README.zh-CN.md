<p align="center">
  <img src=".github/assets/starry-logo.png" alt="Starry 标志" width="120" height="120">
</p>
<h1 align="center">Starry Prompt Compiler</h1>
<p align="center"><a href="README.md">English</a> · <strong>简体中文</strong></p>

Starry 原生助手、角色、预览和 Forge 路径使用的纯 Rust 提示词编译库，并提供 JSON 进、JSON 出的 C ABI，供 Dart 注入服务调用。本仓不再包含 Dart 包。

编译器展开模板、匹配知识、应用正则，返回冻结正文、来源身份、等价关系和位置约束。调用方提供已授权资料、当前分支历史，以及明确的时间、变量和随机环境。编译不访问存储、网络、系统时钟或模型。

执行 runtime 负责模型容量、附件和工具成本、历史布局、预算取舍及供应商请求。工具续轮与压缩后装配消费原冻结结果，不重新展开资料。保留优先级与输出顺序分别处理。

## 快速开始

使用 Rust 1.88 或更新版本：

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo fmt --all --check
```

[公共 API](src/lib.rs)提供 `compile(&CompileInput) -> Result<Frozen, Error>`、本地开场白展开、知识匹配与正则预览。[编译测试](tests/compile.rs)包含助手、角色、Persona 和命名知识插槽的完整输入。

生产调用方须固定经审阅的 Git revision 与源码摘要。离线构建提供锁定依赖和 Cargo 来源替换配置，再使用 `--locked --offline`。`BUILD_ID` 标识二进制实际链接的编译器源码；调用方同时记录依赖锁和二进制摘要。

## C ABI

`ffi/` 产出 `cdylib` 与 `staticlib`。所有请求和响应都是 UTF-8 JSON 信封：

```json
{"ok":true,"result":{"...": "..."}}
{"ok":false,"error":{"code":"invalid_input","message":"..."}}
```

导出：

- `starry_prompt_compiler_resolve`
- `starry_prompt_compiler_compile`
- `starry_prompt_compiler_compile_fixed_edition`
- `starry_prompt_compiler_prepare`
- `starry_prompt_compiler_match`
- `starry_prompt_compiler_admit`
- `starry_prompt_compiler_admit_flat`
- `starry_prompt_compiler_expand_macros`
- `starry_prompt_compiler_apply_regex`
- `starry_prompt_compiler_build_id`
- `starry_prompt_compiler_metadata`
- `starry_prompt_compiler_free`

响应字符串由 Rust 分配；调用方拥有它，必须把原指针交给 `starry_prompt_compiler_free`。不要用其他分配器释放。

`starry_prompt_compiler_metadata` 返回 JSON 元数据，其中包含 `core_build_id`、
`ffi_abi_version` 和 `schema_digest`。Dart 调用方在启动时应先读取并校验这三项，
再处理请求；也可以设置 `STARRY_PROMPT_COMPILER_EXPECTED_BUILD_ID`，要求二进制与
部署清单中的源码构建 ID 完全一致。元数据校验失败时应拒绝启动，避免把不匹配的
动态库当成可用服务。

## 调用方

- `starry_injection_service` 通过 `dart:ffi` 加载动态库，HTTP、资产 codec 和响应整形仍留在 Dart。
- DSH 插件将固定版角色交给已配对的 Workspace Host，由注入服务调用校验通过的原生库；插件不随包分发编译器。
- 原生调用方固定经审阅的 Cargo revision，并校验 `BUILD_ID`。

## 许可证

[Apache 2.0](LICENSE)
