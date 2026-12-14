# 通用供应商核心与九应用覆盖 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 将上游 `UniversalProvider` 演进为九个 `AppType` 共用的唯一供应商核心，公共 endpoint、API Key、headers 和展示元数据只保存一次，模型、协议、认证映射与少量应用差异进入白名单覆盖层。

**Architecture:** 保留上游 `UniversalProvider` API、界面入口和派生子 provider ID，通过兼容反序列化迁移到 schema v2。统一 registry 为 Claude、Claude Desktop、Codex、Gemini、Grok Build、OpenCode、OpenClaw、Hermes、Pi 各注册一个 adapter；adapter 把同一个 core 与对应 binding 转换成各应用的 provider 投影，并在写 live 前接入统一 ownership 门禁。派生子 provider 继续使用现有 providers 表和切换链路，但公共字段只能回到 UniversalProvider 修改，不能形成第二份真相源。

**Tech Stack:** Rust/serde、SQLite settings DAO、React/TypeScript、现有 Provider adapters、Tauri IPC、Vitest。

**Spec:** `docs/superpowers/specs/2026-09-17-config-ownership-and-universal-provider.md`

## Global Constraints

- 正式范围同时覆盖 Claude、Claude Desktop、Codex、Gemini、Grok Build、OpenCode、OpenClaw、Hermes、Pi；允许分批实现，不允许只交付 Codex 或 Claude/Codex/Gemini。
- 依赖 live ownership 计划提供的 `ConfigOwner`、`LiveConfigAdapter`、`AppWriteRequest` 和 `execute_multi_app_write`；`assert_projection_writable(state, &app)` 只做只读诊断，不能作为写入许可。
- “通用”按业务语义定义，不复制任一客户端的原始配置键；格式和键名转换只存在于对应 adapter。
- `UniversalProviderCore` 只保存一份 Base URL、API Key、公共请求头、网站、备注、图标、颜色和共享运营元数据。
- `UniversalAppBinding` 只保存该应用的模型、协议、认证映射和 adapter 白名单参数；不得保存第二份 endpoint、API Key 或完整公共 headers。
- 官方 OAuth、原生登录、订阅凭据和运行时缓存保持应用专属。Pi 的登录、`settings.json` 和 current model 不读取、不迁移、不写入。
- OpenCode、OpenClaw、Hermes、Pi 使用累加/受限投影，必须保留非 CC Switch 节点和未知字段；不允许无条件 deep merge。
- 保持 `universal-{app}-{id}` 子 provider ID，避免破坏 current 指针和已有引用。
- 公共 API Key 在本计划沿用上游本机存储形状，但差异、日志、普通导出和云同步必须排除真实值；系统 `secret_ref` 在后续独立安全计划迁移。
- v1 的 `baseUrl/apiKey/websiteUrl/notes/icon/iconColor/meta/apps/models/createdAt/sortIndex` 必须全部进入明确迁移映射；未知或无法无损归类的 `meta` 字段阻止 apply。
- v2 类型、adapter registry、迁移和同步服务保持在聚焦模块；上游 `provider.rs` 和 `services/provider/mod.rs` 只保留兼容类型与接线，不再复制九应用分支。
- `universal-provider-v2` 补丁的触点、迁移和验证命令必须登记到 `docs/local-patches/manifest.json`，后续上游升级不得绕过兼容报告。
- 所有运行测试使用隔离 home，不读取或写入正式用户配置。
- 不自动创建 Git commit；用户决定提交边界。

---

### Task 1: UniversalProvider v2 完整类型与兼容解码

**Files:**
- Modify: `src-tauri/src/provider.rs`
- Modify: `src/types.ts`
- Create: `tests/types/universalProvider.test.ts`
- Test: `src-tauri/src/provider.rs`

**Interfaces:**
- Produces: `UniversalProviderV2`、`UniversalProviderCore`、`UniversalProviderOperationalMeta`、`UniversalAppBinding`、`UniversalProviderV1Document`、`UniversalProviderDocument`、`decode_universal_provider_document`。
- Consumes: 旧 JSON 字段 `baseUrl/apiKey/websiteUrl/notes/icon/iconColor/meta/apps/models/createdAt/sortIndex` 和现有 `AppType::all()`。

- [ ] **Step 1: 写 v1 完整字段兼容解码失败测试**

```rust
#[test]
fn universal_v1_document_preserves_display_and_meta_fields() {
    let old = json!({
        "id": "relay",
        "name": "Relay",
        "providerType": "custom",
        "baseUrl": "https://api.example.com",
        "apiKey": "secret",
        "websiteUrl": "https://example.com",
        "notes": "legacy note",
        "icon": "relay-icon",
        "iconColor": "#123456",
        "apps": {"claude": true, "codex": true, "gemini": false},
        "models": {
            "claude": {"model": "claude-x"},
            "codex": {"model": "gpt-x"}
        },
        "meta": {
            "isPartner": true,
            "costMultiplier": "0.8",
            "apiFormat": "openai_responses"
        },
        "createdAt": 1700000000000_i64,
        "sortIndex": 7
    });
    let UniversalProviderDocument::V1(decoded) =
        decode_universal_provider_document(old).unwrap()
    else { panic!("expected v1") };
    assert_eq!(decoded.provider.website_url.as_deref(), Some("https://example.com"));
    assert_eq!(decoded.provider.notes.as_deref(), Some("legacy note"));
    assert_eq!(decoded.provider.icon.as_deref(), Some("relay-icon"));
    assert_eq!(decoded.provider.icon_color.as_deref(), Some("#123456"));
    assert_eq!(decoded.provider.created_at, Some(1700000000000));
    assert_eq!(decoded.provider.sort_index, Some(7));
    assert_eq!(decoded.raw_meta["apiFormat"], "openai_responses");
}
```

- [ ] **Step 2: 定义完整 v2 Rust 类型**

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniversalProviderV2 {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub provider_type: String,
    pub common: UniversalProviderCore,
    pub bindings: BTreeMap<String, UniversalAppBinding>,
    pub revision: i64,
    pub created_at: Option<i64>,
    pub sort_index: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniversalProviderCore {
    pub base_url: String,
    // 兼容阶段沿用上游字段；secret_ref 由后续安全计划迁移。
    pub api_key: String,
    #[serde(default)]
    pub request_headers: BTreeMap<String, String>,
    pub website_url: Option<String>,
    pub notes: Option<String>,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    #[serde(default)]
    pub operational_meta: UniversalProviderOperationalMeta,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniversalProviderOperationalMeta {
    #[serde(default)]
    pub custom_endpoints: BTreeMap<String, CustomEndpoint>,
    pub usage_script: Option<UsageScript>,
    pub endpoint_auto_select: Option<bool>,
    pub is_partner: Option<bool>,
    pub partner_promotion_key: Option<String>,
    pub cost_multiplier: Option<String>,
    pub pricing_model_source: Option<String>,
    pub limit_daily_usd: Option<String>,
    pub limit_monthly_usd: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UniversalAppBinding {
    pub enabled: bool,
    pub model: Option<Value>,
    pub protocol: Option<String>,
    pub auth_binding: Option<AuthBinding>,
    #[serde(default = "empty_object")]
    pub overrides: Value,
}

#[derive(Debug, Clone)]
pub struct UniversalProviderV1Document {
    pub provider: UniversalProvider,
    pub raw_root: serde_json::Map<String, Value>,
    pub raw_meta: serde_json::Map<String, Value>,
}

#[derive(Debug, Clone)]
pub enum UniversalProviderDocument {
    V1(UniversalProviderV1Document),
    V2(UniversalProviderV2),
}
```

以上字段覆盖现有 `UniversalProvider` 的全部顶层数据：`id/name/providerType`、apps/models 的 v2 去向、`baseUrl/apiKey`、四个展示字段、`meta` 拆分结果、`createdAt/sortIndex`。`request_headers`、`revision`、`schema_version` 是 v2 新字段，不得冒充旧字段。

- [ ] **Step 3: 定义并实现 schema helper**

```rust
fn empty_object() -> Value;

pub fn decode_universal_provider_document(
    value: Value,
) -> Result<UniversalProviderDocument, AppError>;

impl UniversalProviderV2 {
    pub fn binding(&self, app: &AppType) -> Option<&UniversalAppBinding>;
    pub fn binding_mut(&mut self, app: &AppType) -> Option<&mut UniversalAppBinding>;
}
```

`decode_universal_provider_document` 根据 `schemaVersion` 分派，同时保留 v1 根对象和原始 `meta` JSON，供 Task 5 检查未知顶层 key 与未知 meta key，不在解码阶段静默丢字段。不新增第二套后端应用枚举或全应用遍历函数；所有九应用遍历直接使用现有 `AppType::all()`，binding key 使用 `AppType::as_str()`。

- [ ] **Step 4: 同步 TypeScript 类型和 key 顺序测试**

TypeScript 使用 `schemaVersion/common/bindings/revision`，binding key 复用 `src/lib/api/types` 的 `AppId`，显示与遍历顺序复用 `src/config/appConfig.tsx` 的 `APP_IDS`；不创建另一套应用联合类型。保留只读 v1 类型仅供导入解析，UI state 统一为 v2。

```tsx
expect(APP_IDS).toEqual([
  "claude", "claude-desktop", "codex", "gemini", "grokbuild",
  "opencode", "openclaw", "hermes", "pi",
]);
```

- [ ] **Step 5: 运行类型兼容测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal_v1_document_preserves_display_and_meta_fields --lib`

Run: `pnpm test:unit -- tests/types/universalProvider.test.ts`

Expected: PASS；v1 全部顶层字段和原始 meta 均可供迁移阶段读取，v2 Rust/TS 类型字段一致。

### Task 2: 九应用 adapter registry 与白名单契约

**Files:**
- Create: `src-tauri/src/services/provider/universal/mod.rs`
- Create: `src-tauri/src/services/provider/universal/registry.rs`
- Create: `src-tauri/src/services/provider/universal/tests.rs`
- Modify: `src-tauri/src/services/provider/mod.rs`

**Interfaces:**
- Produces: `UniversalBindingAdapter`、`UniversalAdapterRegistry`、`render_universal_child`、`render_all_enabled_bindings`。
- Consumes: Task 1 的 `UniversalProviderV2`、`UniversalAppBinding` 和现有 `AppType`。

- [ ] **Step 1: 写 registry 完整性和重复注册失败测试**

```rust
#[test]
fn registry_matches_app_type_all() {
    let registry = UniversalAdapterRegistry::built_in().unwrap();
    let expected: HashSet<AppType> = AppType::all().collect();
    assert_eq!(registry.app_types(), expected);
}
```

另写 `duplicate_app_type_is_rejected`，相同 `AppType` 注册两次返回 `UNIVERSAL_ADAPTER_DUPLICATE`。

- [ ] **Step 2: 定义 adapter 契约**

```rust
pub struct UniversalAdapterRegistry {
    adapters: HashMap<AppType, Box<dyn UniversalBindingAdapter>>,
}

pub trait UniversalBindingAdapter: Send + Sync {
    fn app_type(&self) -> AppType;
    fn validate_binding(&self, binding: &UniversalAppBinding) -> Result<(), AppError>;
    fn allowed_override_paths(&self) -> &'static [&'static str];
    fn render(&self, source: &UniversalProviderV2) -> Result<Provider, AppError>;
}

impl UniversalAdapterRegistry {
    pub fn built_in() -> Result<Self, AppError>;
    pub fn app_types(&self) -> HashSet<AppType>;
}

pub fn render_universal_child(
    registry: &UniversalAdapterRegistry,
    source: &UniversalProviderV2,
    app: &AppType,
) -> Result<Provider, AppError>;

pub fn render_all_enabled_bindings(
    registry: &UniversalAdapterRegistry,
    source: &UniversalProviderV2,
) -> Result<HashMap<AppType, Provider>, AppError>;
```

`validate_binding` 必须拒绝 binding 中的 `baseUrl`、`apiKey`、`requestHeaders` 和任何未在 `allowed_override_paths` 注册的路径，错误码统一为 `UNIVERSAL_OVERRIDE_NOT_ALLOWED`。`render` 的公共字段只从 `source.common` 读取；生成 `ProviderMeta` 时按“共享运营字段 + 当前 binding 白名单字段 + generated source metadata”重建，禁止 `parent.meta.clone()`。

- [ ] **Step 3: 定义公共 headers 合并语义**

adapter 先读取 core headers，再应用白名单中的单 key 设置或删除操作；binding 不接受完整 headers map。相同输入必须按稳定 key 顺序生成，不依赖 `HashMap` 迭代顺序。

- [ ] **Step 4: 接入 live ownership 前置门禁**

`render_all_enabled_bindings` 只负责内存渲染和校验。实际同步先为需要改动 live 的应用构造 `AppWriteRequest`，再整批调用一次 `execute_multi_app_write`；由 coordinator 持锁完成同步 preflight、写入、回读、revision CAS 和单次数据库提交。门禁失败时不保存 parent revision，也不保存任何派生子卡。

- [ ] **Step 5: 运行 registry 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml services::provider::universal::tests --lib`

Expected: PASS；registry 恰好九项，未知/重复 adapter 和越权 override 都被拒绝。

### Task 3: Claude、Codex、Gemini、Grok Build 独占适配器

**Files:**
- Create: `src-tauri/src/services/provider/universal/claude.rs`
- Create: `src-tauri/src/services/provider/universal/codex.rs`
- Create: `src-tauri/src/services/provider/universal/gemini.rs`
- Create: `src-tauri/src/services/provider/universal/grok_build.rs`
- Create: `src-tauri/tests/fixtures/universal/claude.json`
- Create: `src-tauri/tests/fixtures/universal/codex.json`
- Create: `src-tauri/tests/fixtures/universal/gemini.json`
- Create: `src-tauri/tests/fixtures/universal/grokbuild.json`
- Test: `src-tauri/src/services/provider/universal/tests.rs`

**Interfaces:**
- Produces: `ClaudeUniversalAdapter`、`CodexUniversalAdapter`、`GeminiUniversalAdapter`、`GrokBuildUniversalAdapter`。
- Consumes: Task 2 的 `UniversalBindingAdapter`。

- [ ] **Step 1: 写四应用公共字段单源测试**

```rust
#[test]
fn exclusive_adapters_share_core_but_keep_models_independent() {
    let source = fixture_all_apps();
    let rendered = render_apps(&source, &[
        AppType::Claude, AppType::Codex, AppType::Gemini, AppType::GrokBuild,
    ]).unwrap();
    assert!(rendered.values().all(|p| provider_url(p) == "https://api.example.com"));
    assert_eq!(provider_model(&rendered[&AppType::Claude]), "claude-x");
    assert_eq!(provider_model(&rendered[&AppType::Codex]), "gpt-x");
    assert_eq!(provider_model(&rendered[&AppType::Gemini]), "gemini-x");
    assert_eq!(provider_model(&rendered[&AppType::GrokBuild]), "grok-x");
}
```

- [ ] **Step 2: 实现 Claude 与 Codex adapter**

复用上游对应 provider 输出形状。Claude 允许角色模型类白名单覆盖；Codex 保留上游 endpoint `/v1` 归一化、wire protocol 和推理强度映射。两者的 OAuth/token、会话和运行时字段不进入 binding。

- [ ] **Step 3: 实现 Gemini 与 Grok Build adapter**

Gemini adapter 把同一 core 映射到 `.env`/`settings.json` 所需 provider 字段，Grok Build adapter 映射到 TOML provider 字段。协议和认证映射只能使用各自白名单枚举值；原生登录字段不得出现在输出 Provider。

- [ ] **Step 4: 加入确定性与敏感字段 fixture**

每个 fixture 同时包含一个模型差异、一个允许的协议/认证映射和一个公共 header。测试连续 render 两次字节一致，并断言调试输出不含 fixture 的 `real-secret-exclusive`。

- [ ] **Step 5: 运行独占 adapter 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal::tests::exclusive --lib`

Expected: PASS；四个 adapter 只从 core 取得公共字段，模型和白名单覆盖互不串写。

### Task 4: OpenCode、OpenClaw、Hermes、Claude Desktop、Pi 适配器

**Files:**
- Create: `src-tauri/src/services/provider/universal/opencode.rs`
- Create: `src-tauri/src/services/provider/universal/openclaw.rs`
- Create: `src-tauri/src/services/provider/universal/hermes.rs`
- Create: `src-tauri/src/services/provider/universal/claude_desktop.rs`
- Create: `src-tauri/src/services/provider/universal/pi.rs`
- Create: `src-tauri/tests/fixtures/universal/opencode.json`
- Create: `src-tauri/tests/fixtures/universal/openclaw.json`
- Create: `src-tauri/tests/fixtures/universal/hermes.yaml`
- Create: `src-tauri/tests/fixtures/universal/claude-desktop.json`
- Create: `src-tauri/tests/fixtures/universal/pi-models.json`
- Test: `src-tauri/src/services/provider/universal/tests.rs`

**Interfaces:**
- Produces: 五个 `UniversalBindingAdapter` 实现和累加/专用投影 fixture。
- Consumes: Task 2 的 adapter 契约、上游对应应用 provider 形状。

- [ ] **Step 1: 写累加投影保留未知节点测试**

```rust
#[test]
fn cumulative_adapters_preserve_unowned_providers_and_unknown_fields() {
    for app in [AppType::OpenCode, AppType::OpenClaw, AppType::Hermes, AppType::Pi] {
        let live = cumulative_fixture(&app);
        let projected = project_into_live(app, fixture_all_apps(), live.clone()).unwrap();
        assert_eq!(unowned_provider(&projected), unowned_provider(&live));
        assert_eq!(unknown_top_level_field(&projected), unknown_top_level_field(&live));
    }
}
```

- [ ] **Step 2: 实现 OpenCode、OpenClaw、Hermes adapter**

三个 adapter 只生成 CC Switch 拥有的 provider 节点和各自模型/协议映射。与 live 合并时按 adapter 声明的 provider key 替换或删除，保留其他 provider、未知字段和原顺序可保留部分；不得用通用 JSON/YAML deep merge。

- [ ] **Step 3: 实现 Claude Desktop 专用 adapter**

复用上游 profile/library 写入形状，只将 core 与该 binding 的白名单字段转换为 provider profile。Desktop 原生状态、窗口配置、运行时缓存和 OAuth 信息不进入 UniversalProvider。

- [ ] **Step 4: 实现 Pi 受限 adapter**

Pi adapter 只生成 `models.json.providers` 下 CC Switch 拥有的 provider 内容。写 fixture 时同时放入 `settings.json` 和 current model 哨兵值，测试投影前后哨兵字节一致；登录数据不作为 adapter 输入。

- [ ] **Step 5: 运行累加与特殊 adapter 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal::tests::cumulative --lib`

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal::tests::claude_desktop --lib`

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal::tests::pi_scope --lib`

Expected: PASS；五个 adapter 的公共字段来自同一 core，未知节点被保留，Pi 专属状态不变。

### Task 5: v1 数据迁移、九绑定规范化与 DAO 原子更新

**Files:**
- Modify: `src-tauri/src/database/dao/universal_providers.rs`
- Modify: `src-tauri/src/services/provider/mod.rs`
- Create: `src-tauri/src/services/provider/universal/migration.rs`
- Create: `src-tauri/tests/fixtures/universal/provider-v1.json`
- Create: `src-tauri/tests/fixtures/universal/provider-v1-ambiguous-meta.json`
- Create: `src-tauri/tests/fixtures/universal/provider-v2-all-apps.json`
- Test: `src-tauri/src/database/dao/universal_providers.rs`

**Interfaces:**
- Produces: `UniversalProviderMigrationReport`、`UniversalMetaMigrationPlan`、`UniversalMigrationBlocker`、`split_v1_provider_meta`、`migrate_v1_provider`、`preview_universal_provider_migration`、`apply_universal_provider_migration`、`normalize_universal_bindings`，以及测试模块内的 `UniversalMigrationHarness`。
- Consumes: Task 1 的 `UniversalProviderV1Document`、Task 2 registry、settings key `universal_providers` 的原始 JSON。

- [ ] **Step 1: 写完整展示字段迁移与 dry-run 无副作用测试**

```rust
#[test]
fn migration_preview_preserves_v1_fields_without_writing() {
    let harness = UniversalMigrationHarness::from_fixture("provider-v1.json");
    let before = harness.snapshot();
    let report = harness.preview().unwrap();
    assert_eq!(report.providers, 1);
    assert_eq!(report.binding_count, 9);
    assert!(report.blockers.is_empty());
    assert_eq!(harness.snapshot(), before);
    assert!(!format!("{report:?}").contains("real-secret"));

    let migrated = harness.migrate_in_memory().unwrap();
    assert_eq!(migrated.id, "relay");
    assert_eq!(migrated.name, "Relay");
    assert_eq!(migrated.provider_type, "custom");
    assert_eq!(migrated.common.base_url, "https://api.example.com");
    assert_eq!(migrated.common.api_key, "real-secret");
    assert_eq!(migrated.common.website_url.as_deref(), Some("https://example.com"));
    assert_eq!(migrated.common.notes.as_deref(), Some("legacy note"));
    assert_eq!(migrated.common.icon.as_deref(), Some("relay-icon"));
    assert_eq!(migrated.common.icon_color.as_deref(), Some("#123456"));
    assert_eq!(migrated.created_at, Some(1700000000000));
    assert_eq!(migrated.sort_index, Some(7));
    assert!(migrated.common.operational_meta.is_partner.unwrap());
    assert!(migrated.bindings["claude"].enabled);
    assert_eq!(migrated.bindings["claude"].model.as_ref().unwrap()["model"], "claude-x");
    assert!(!migrated.bindings["openclaw"].enabled);
    assert_eq!(migrated.bindings["claude"].protocol.as_deref(), Some("openai_responses"));
    assert_eq!(migrated.bindings["codex"].protocol.as_deref(), Some("openai_responses"));
}
```

- [ ] **Step 2: 定义迁移报告与 helper 签名**

```rust
#[derive(Debug, Clone, Serialize)]
pub struct UniversalMigrationBlocker {
    pub path: String,
    pub reason: String,
}

#[derive(Debug, Clone)]
pub struct UniversalMetaMigrationPlan {
    pub operational_meta: UniversalProviderOperationalMeta,
    pub binding_patches: BTreeMap<String, Value>,
    pub runtime_recomputed: Vec<String>,
    pub mapped_paths: Vec<String>,
    pub blockers: Vec<UniversalMigrationBlocker>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UniversalProviderMigrationReport {
    pub providers: usize,
    pub binding_count: usize,
    pub has_api_key: bool,
    pub mapped_paths: Vec<String>,
    pub runtime_recomputed: Vec<String>,
    pub blockers: Vec<UniversalMigrationBlocker>,
    pub source_hash: String,
}

pub fn split_v1_provider_meta(
    source: &UniversalProviderV1Document,
    registry: &UniversalAdapterRegistry,
) -> UniversalMetaMigrationPlan;

pub fn migrate_v1_provider(
    source: UniversalProviderV1Document,
    registry: &UniversalAdapterRegistry,
) -> Result<UniversalProviderV2, AppError>;

pub fn normalize_universal_bindings(
    provider: &mut UniversalProviderV2,
) -> Result<(), AppError>;

pub fn preview_universal_provider_migration(
    db: &Database,
    registry: &UniversalAdapterRegistry,
) -> Result<UniversalProviderMigrationReport, AppError>;

pub fn apply_universal_provider_migration(
    db: &Database,
    registry: &UniversalAdapterRegistry,
    expected_source_hash: &str,
) -> Result<Vec<UniversalProviderV2>, AppError>;

#[cfg(test)]
struct UniversalMigrationHarness {
    db: Database,
    registry: UniversalAdapterRegistry,
}

#[cfg(test)]
impl UniversalMigrationHarness {
    fn from_fixture(name: &str) -> Self;
    fn snapshot(&self) -> Vec<u8>;
    fn preview(&self) -> Result<UniversalProviderMigrationReport, AppError>;
    fn migrate_in_memory(&self) -> Result<UniversalProviderV2, AppError>;
    fn apply(&self, expected_source_hash: &str) -> Result<Vec<UniversalProviderV2>, AppError>;
}
```

`normalize_universal_bindings` 直接遍历 `AppType::all()`；不得新增另一个全应用 helper。迁移报告只显示 `has_api_key` 和掩码，不序列化真实值。

- [ ] **Step 3: 实现 ProviderMeta 逐字段拆分**

按规范的迁移表实现以下固定去向：

- `custom_endpoints/usage_script/endpointAutoSelect/isPartner/partnerPromotionKey/costMultiplier/pricingModelSource/limitDailyUsd/limitMonthlyUsd` 进入 `common.operational_meta`。
- `commonConfigEnabled` 复制到 Claude/Codex/Gemini 旧 binding；`claudeDesktopMode/claudeDesktopModelRoutes` 只进 Claude Desktop；`apiKeyField` 只进 Claude；`promptCacheRouting/codexFastMode/codexChatReasoning/impersonateClaudeCode/maxOutputTokens` 只进 Codex。
- `apiFormat` 进入兼容 binding 的 `protocol`；`isFullUrl/promptCacheKey/customUserAgent/localProxyRequestOverrides` 只进 adapter 明确允许的 binding。`localProxyRequestOverrides.headers` 不得迁成 `common.request_headers`。
- `authBinding.source=provider_config` 复制到 Claude/Codex/Gemini 旧 binding；`managed_account` 和旧 `githubAccountId` 只有在能证明唯一应用且两者不冲突时才进入该 binding，并始终保持应用专属，不能放进 core。
- `liveConfigManaged` 进入 `runtime_recomputed`；`meta.providerType` 与顶层相同则去重，不同则 blocker；原始根对象和 meta 的未知 key 一律 blocker。

v1 Claude/Codex/Gemini enabled/model 原样迁移；Claude Desktop、Grok Build、OpenCode、OpenClaw、Hermes、Pi 创建禁用空 binding。不得根据 URL、名称或 endpoint 推断协议、认证目标或启用状态。

- [ ] **Step 4: 写歧义字段阻塞 apply 测试**

```rust
#[test]
fn unresolved_or_ambiguous_meta_blocks_apply_and_preserves_source_blob() {
    let harness = UniversalMigrationHarness::from_fixture("provider-v1-ambiguous-meta.json");
    let before = harness.snapshot();
    let report = harness.preview().unwrap();
    assert!(report.blockers.iter().any(|i| i.path == "meta.unknownFutureField"));
    assert!(report.blockers.iter().any(|i| i.path == "meta.authBinding"));
    let err = harness.apply(&report.source_hash).unwrap_err();
    assert_eq!(err.code(), "UNIVERSAL_MIGRATION_BLOCKED");
    assert_eq!(harness.snapshot(), before);
}

#[test]
fn unknown_v1_root_field_blocks_apply_and_preserves_source_blob() {
    let harness = UniversalMigrationHarness::from_fixture("provider-v1-unknown-root.json");
    let before = harness.snapshot();
    let report = harness.preview().unwrap();
    assert!(report.blockers.iter().any(|i| i.path == "unknownFutureField"));
    assert_eq!(harness.apply(&report.source_hash).unwrap_err().code(), "UNIVERSAL_MIGRATION_BLOCKED");
    assert_eq!(harness.snapshot(), before);
}
```

- [ ] **Step 5: 实现原子 apply 与 revision compare-and-swap**

apply 先比较 settings 原始 blob 的 hash 与 `expected_source_hash`，再确认 blockers 为空，并在一个数据库事务内转换全部 v1 JSON。解析、九 adapter 校验、派生子卡渲染或保存任一步失败时 settings blob 保持原字节。已存在 v2 数据缺少某个已知 binding 时补成禁用空 binding，不覆盖已有值。

`save_universal_provider(provider, expected_revision)` 在 revision 不匹配时返回 `UNIVERSAL_PROVIDER_CONFLICT`。需要同步 live 时，它在进入 coordinator 前渲染 staged parent/children，再使用 `execute_multi_app_write`；成功时 revision +1，并在该批量操作的 commit closure 中通过同一 DB 事务更新 parent JSON、全部派生子卡和 projection rows。任一 live preflight、写入、回读或 revision CAS 失败时数据库不提交，已写 live 按 ownership 计划的补偿规则恢复。

- [ ] **Step 6: 固定导出与云同步脱敏边界**

普通导出、WebDAV 和 S3 snapshot 清空 v2 `common.apiKey`；bindings 中检测到 key/token/cookie 类未注册字段时拒绝导出并返回 `UNIVERSAL_BINDING_SECRET_NOT_ALLOWED`。本机数据库继续兼容当前 API Key 行为，等待后续 secret store 计划迁移。

- [ ] **Step 7: 运行迁移、阻塞、冲突和脱敏测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal_providers --lib -- --test-threads=1`

Expected: PASS；v1 顶层与 meta 字段逐项有去向，新增应用不被误启用，未知/歧义字段阻止 apply，失败回滚原字节，报告/导出/云同步包无真实 key。

### Task 6: 九应用子 provider 同步、编辑归属与 ownership 门禁

**Files:**
- Modify: `src-tauri/src/services/provider/mod.rs`
- Modify: `src-tauri/src/commands/provider.rs`
- Modify: `src/lib/api/providers.ts`
- Modify: `src/hooks/useProviderActions.ts`
- Modify: `src/components/providers/EditProviderDialog.tsx`
- Test: `src-tauri/tests/provider_commands.rs`
- Test: `tests/components/EditProviderDialog.test.tsx`

**Interfaces:**
- Consumes: 九 adapter renderer、revision CAS、live ownership 门禁。
- Produces: `sync_universal_to_apps`、派生 provider source metadata、编辑重定向。

- [ ] **Step 1: 写公共字段禁止在派生子卡分叉的测试**

```rust
#[test]
fn editing_derived_common_field_requires_universal_parent_update_for_every_app() {
    for app in AppType::all() {
        let child = fixture_universal_child(&app);
        let err = ProviderService::update(
            &state, app.clone(), Some(&child.id), child.with_url("https://other")
        ).unwrap_err();
        assert_eq!(err.code(), "EDIT_UNIVERSAL_PARENT");
    }
}
```

- [ ] **Step 2: 标记派生来源并兼容旧子卡**

```rust
#[serde(rename = "universalSourceId", skip_serializing_if = "Option::is_none")]
pub universal_source_id: Option<String>,
#[serde(rename = "universalSourceRevision", skip_serializing_if = "Option::is_none")]
pub universal_source_revision: Option<i64>,
```

两个新增字段标记为 `generated`，不反向迁入 core 或 binding。读取旧 `universal-{app}-{id}` 子卡时只允许执行一次稳定来源补写；后续所有判断使用 metadata，不靠字符串解析。派生子卡的 `ProviderMeta` 必须由 `common.operational_meta`、当前 binding 白名单字段和 generated source metadata 重新组装，禁止克隆旧 parent `meta`。

- [ ] **Step 3: 实现九应用同步事务**

`sync_universal_to_apps` 先校验九 binding，渲染全部 enabled 子卡，再为实际受影响的应用构造 `AppWriteRequest`，整批调用一次 `execute_multi_app_write`，禁止循环调用只读 assert 或单应用 write。write closure 只写 live 并登记 target hash；commit closure 通过 revision CAS 在同一数据库事务保存 parent、子卡和 projection rows。disabled binding 删除对应派生子卡前检查 current 引用并返回明确冲突，不能留下悬空 current。

- [ ] **Step 4: 实现公共字段与 binding 编辑路由**

派生卡的 Base URL、API Key、公共 headers 和展示元数据只读，点击编辑跳转 UniversalProvider。模型、协议、`auth_binding` 和白名单 overrides 保存到对应 binding；普通 provider update API 遇到派生卡公共字段变化返回 `EDIT_UNIVERSAL_PARENT`。

- [ ] **Step 5: 写 pending review 阻塞同步测试**

构造 Gemini pending 与其他八应用 clean，断言同步不写 parent、Gemini 子卡或任一 live 文件；错误包含 app 和 paths，且不会把 Gemini live 静默学回 binding。

- [ ] **Step 6: 运行同步、门禁和 UI 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml sync_universal_to_apps --lib -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal_sync_respects_pending_review --lib -- --test-threads=1`

Run: `pnpm test:unit -- tests/components/EditProviderDialog.test.tsx`

Expected: PASS；九应用子卡不会产生公共字段分叉，任一冲突不会造成部分提交。

### Task 7: Universal Provider v2 九应用表单

**Files:**
- Modify: `src/components/universal/UniversalProviderFormModal.tsx`
- Modify: `src/components/universal/UniversalProviderCard.tsx`
- Modify: `src/components/universal/UniversalProviderPanel.tsx`
- Modify: `src/config/universalProviderPresets.ts`
- Modify: `src/i18n/locales/zh.json`
- Modify: `src/i18n/locales/zh-TW.json`
- Modify: `src/i18n/locales/en.json`
- Modify: `src/i18n/locales/ja.json`
- Test: `tests/components/UniversalProviderFormModal.test.tsx`

**Interfaces:**
- Consumes: UniversalProvider v2 API、九应用 adapter capability 描述。
- Produces: core 编辑、九应用 binding 分段编辑、revision conflict UI。

- [ ] **Step 1: 写九 binding 表单隔离测试**

```tsx
it("changes the OpenClaw model without changing core or other bindings", async () => {
  render(<UniversalProviderFormModal provider={allAppsFixture} open onOpenChange={vi.fn()} />);
  await user.click(screen.getByRole("tab", { name: "OpenClaw" }));
  await user.clear(screen.getByLabelText("OpenClaw model"));
  await user.type(screen.getByLabelText("OpenClaw model"), "openclaw-new");
  await user.click(screen.getByRole("button", { name: /save/i }));
  expect(save).toHaveBeenCalledWith(expect.objectContaining({
    common: allAppsFixture.common,
    bindings: expect.objectContaining({
      claude: allAppsFixture.bindings.claude,
      openclaw: expect.objectContaining({
        model: expect.objectContaining({ model: "openclaw-new" }),
      }),
    }),
  }));
});
```

- [ ] **Step 2: 重排表单**

顶部 core 区只放名称、Base URL、API Key 状态、公共请求头、网站、备注、图标与颜色。下方固定显示九应用 tabs，分别编辑 enabled/model/protocol/auth binding/allowed overrides；adapter 不支持模型时隐藏模型控件并说明由应用管理，不用禁用文本框伪装支持。

- [ ] **Step 3: 限制 Pi 与应用专属认证 UI**

Pi tab 明确显示“仅管理 models.json providers”，不提供 current model、登录或 `settings.json` 控件。所有应用的 OAuth/原生登录只提供跳转应用自身管理入口，不写入 UniversalProvider payload。

- [ ] **Step 4: 处理 revision 与 ownership 冲突**

revision 冲突保留用户输入，显示“配置已在别处更新”并提供重新加载。ownership pending 错误显示冲突应用、文件和“查看待处理变更”入口；不自动重试或覆盖 live。

- [ ] **Step 5: 运行组件测试和类型检查**

Run: `pnpm test:unit -- tests/components/UniversalProviderFormModal.test.tsx`

Run: `pnpm typecheck`

Expected: PASS；九个 tab 均可访问，公共字段只提交一次，最长四语文案不截断控件。

### Task 8: 九应用 fixture、迁移说明与验收矩阵

**Files:**
- Create: `docs/user-manual/zh/2-providers/universal-provider-v2.md`
- Create: `docs/user-manual/en/2-providers/universal-provider-v2.md`
- Create: `src-tauri/tests/universal_provider_matrix.rs`
- Modify: `docs/superpowers/specs/2026-09-17-config-ownership-and-universal-provider.md`

**Interfaces:**
- Consumes: v1 migration、九 adapter、v2 UI、live ownership 门禁。
- Produces: 用户迁移说明、九应用自动化矩阵和最终验收记录。

- [ ] **Step 1: 建立九应用矩阵测试**

`universal_provider_matrix.rs` 对每个 `AppType` 使用隔离目录执行：读取 v2 fixture、render 两次、比较字节、写入含外部节点的 live fixture、验证 ownership 门禁、应用 core URL 变化、应用单一 binding 模型/协议变化。矩阵预期如下：

| AppType | 公共 core 投影 | binding 隔离 | live 保留规则 | 专属状态保护 |
| --- | --- | --- | --- | --- |
| Claude | 是 | 模型/角色模型 | 独占管理区确定性 | OAuth/会话不写 |
| Claude Desktop | 是 | profile 白名单 | profile/library 专用事务 | 原生状态/缓存不写 |
| Codex | 是 | 模型/协议/推理参数 | 多文件原子投影 | 官方登录不写 |
| Gemini | 是 | 模型/协议 | `.env` + settings 原子投影 | 原生登录/缓存不写 |
| Grok Build | 是 | 模型/协议 | TOML 独占管理区 | 原生登录不写 |
| OpenCode | 是 | 模型/协议 | 保留非 CC Switch JSON 节点 | 原生状态不写 |
| OpenClaw | 是 | 模型/协议 | 保留非 CC Switch JSON 节点 | 原生状态不写 |
| Hermes | 是 | 模型/协议 | 保留非 CC Switch YAML 节点 | 原生状态不写 |
| Pi | 是，仅 providers | provider 模型描述 | 保留非 CC Switch providers | 登录/settings/current model 不写 |

- [ ] **Step 2: 执行隔离 v1 迁移验收**

复制脱敏 `provider-v1.json` 到隔离 home，先运行 dry-run 并核对 provider 数、九 bindings、启用状态和密钥掩码，再 apply 并重启读取。逐项核对 `baseUrl/apiKey/websiteUrl/notes/icon/iconColor/apps/models/createdAt/sortIndex` 等值迁移、共享运营 meta 只出现一次、应用 meta 只出现在对应 binding；确认 Claude/Codex/Gemini 保持旧值，其余六项默认禁用。随后用 `provider-v1-ambiguous-meta.json` 验证未知字段和认证目标歧义阻止 apply，settings 原 blob 不变。

- [ ] **Step 3: 执行一次公共修改和九次 binding 修改验收**

修改一次 Base URL 和一个公共 header，确认九个 enabled binding 均从同一 core 更新。随后逐一修改九个 binding 的模型、协议或 `auth_binding`，确认另外八个 binding、core 和应用专属状态字节不变。

- [ ] **Step 4: 编写用户文档和接入门槛**

中英文文档说明 v1 迁移、九应用管理边界、公共字段与应用覆盖的区别、OAuth/原生登录保留原则、Pi 特例、pending review 处理与回滚。文档规定未来新增 `AppType` 必须同时提供 registry 条目、adapter、allowed override paths、v1/v2 fixture、字节稳定测试、secret 行为和 live ownership 门禁测试。

Run: `node scripts/upstream-compat.mjs check --manifest docs/local-patches/manifest.json --upstream-ref <candidate-tag>`

Expected: `universal-provider-v2` 触点无未审冲突；类型、schema、IPC 或派生子卡链路变化时升级阻断。

- [ ] **Step 5: 运行质量门**

Run: `pnpm typecheck`

Run: `pnpm test:unit -- tests/types/universalProvider.test.ts tests/components/UniversalProviderFormModal.test.tsx tests/components/EditProviderDialog.test.tsx`

Run: `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check`

Run: `cargo test --manifest-path src-tauri/Cargo.toml universal_provider --lib -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test universal_provider_matrix -- --test-threads=1`

Run: `git diff --check`

Expected: 全部通过；九应用矩阵无缺项，普通导出/云同步/日志无真实密钥，正式用户目录未被读取或写入。
