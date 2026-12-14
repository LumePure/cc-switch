# 全应用 Live 配置所有权 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 建立统一的 live 配置所有权内核，让 Claude、Claude Desktop、Codex、Gemini、Grok Build、OpenCode、OpenClaw、Hermes、Pi 的外部配置变更都先进入可审 pending diff，并在用户接受或恢复前阻止 CC Switch 覆盖对应配置。

**Architecture:** 新建 `config_ownership` 服务作为唯一写入门禁，以 `LiveConfigAdapter` 抽象九个应用的目标文件、解析器、字段 registry、managed scope 和 canonical patch。独占模式按完整投影比较，累加模式只比较 CC Switch 管理的 provider/MCP 节点，Claude Desktop 与 Pi 按字段或子树处理部分所有权；watcher 只触发扫描，同步 preflight 才是覆盖保护的最终依据。

**Tech Stack:** Rust 2021、Tauri 2、rusqlite、serde、tokio、notify、React 18、TypeScript、TanStack Query、Vitest。

**Spec:** `docs/superpowers/specs/2026-09-17-config-ownership-and-universal-provider.md`

## Global Constraints

- 基线固定为 `v3.20.3` / `d695a2d77fd9081eafd3e9eedcbf2a97b3410928`。
- 正式范围同时包含九个 `AppType`：Claude、Claude Desktop、Codex、Gemini、Grok Build、OpenCode、OpenClaw、Hermes、Pi；不能用 `unsupported` 跳过任一应用。
- live 外部修改未经确认不得进入 canonical store，也不得被 Provider 切换、启动同步、MCP 同步、代理接管/恢复、本地导入、数据库恢复、WebDAV 或 S3 下载覆盖。
- watcher 只缩短发现延迟；每条写路径必须在修改 current、数据库、live backup 或 live 文件之前同步执行 preflight。
- 同一业务动作涉及多个 `AppType` 时必须进入一个多应用协调区间，不能逐应用执行 `assert` 后再写；所有应用锁保持到 live 回读和同一数据库事务提交完成。
- 统一锁层级为“全局 restore/sync lock -> 按 `AppType::all()` 排序的应用锁 -> 数据库 `BEGIN IMMEDIATE`”；任何路径不得持有 Database mutex 后进入 coordinator。
- `actor_kind` 只能是 `cc_switch` 或 `external`。进程名只有在操作系统提供可验证证据时才写入 `process_hint`；普通文件事件不得猜测写入者。
- 真实 API Key、OAuth token、cookie、MCP secret header 和代理占位凭据不得进入 diff JSON、事件 payload、日志或前端状态；接受秘密变更时从 hash 未变化的 live 文件重新读取原值。
- 官方 OAuth、应用原生登录和运行时缓存保持应用专属，不能被接受为通用供应商字段。
- 独占模式允许确定性重建 CC Switch 管理的完整投影；累加模式只增改 CC Switch 管理的节点并保留其他节点；Pi 只管理 `models.json.providers`，不写 `auth.json` 或 `settings.json`。
- Claude Desktop 只管理 CC Switch profile、`deploymentMode`、CC Switch 对应的 `_meta.json` 条目及明确登记的 enterprise gateway 字段，其他 profile 和配置项原样保留。
- 所有 parser 失败都形成 `invalid` 阻塞记录并保留磁盘原文，不能用空对象兜底后覆盖。
- 保留上游 Provider、MCP、OAuth、proxy takeover、原子写和回滚行为；本计划只把这些写入收口到统一门禁。
- `config_ownership` 必须作为独立服务和九适配器存在；现有上游 writer 只添加 permit 参数和少量接线，不在上游大文件内铺开新业务逻辑。
- 本计划的上游触点、新模块、schema 迁移和验证命令必须登记到 `docs/local-patches/manifest.json`，后续上游 tag 通过兼容检查后才能更新 baseline。
- 不自动创建 Git commit；用户决定提交边界。

## App Adapter Matrix

| AppType | 模式 | Adapter 管理目标 | Managed scope |
| --- | --- | --- | --- |
| Claude | 独占 | `settings.json` 或 legacy `claude.json`、Claude MCP 文件 | provider env/model、common、MCP；本机路径归 `device` |
| Claude Desktop | 部分 | normal/3P `claude_desktop_config.json`、CC Switch profile、`_meta.json` | 仅 CC Switch profile、deployment mode、对应 meta entry 和 enterprise gateway 键 |
| Codex | 独占多文件 | `auth.json`、`config.toml`、catalog、managed OAuth marker | provider、model、common、MCP、generated；原生 OAuth token 不导入 provider |
| Gemini | 独占多文件 | `.env`、`settings.json` | provider env、auth selected type、common、MCP；原生 OAuth 数据保持应用专属 |
| Grok Build | 独占 | `config.toml` | `[models]`、选中 `[model.*]`、common、MCP；官方登录态不转成第三方配置 |
| OpenCode | 累加 | `opencode.json` | `provider.<managed-id>`、CC Switch 管理的 `mcp.<id>` 和已登记 common 路径 |
| OpenClaw | 累加 | `openclaw.json` | `models.providers.<managed-id>` 和已登记 common 路径，保留其他 provider/agent/tool 配置 |
| Hermes | 累加 | `config.yaml` | 可写的 `custom_providers` 条目、当前 model、CC Switch 管理的 `mcp_servers`；`providers:` dict 只读 |
| Pi | 部分累加 | `models.json` | 仅 `providers.<managed-key>`；`settings.json`、`auth.json` 与当前模型由 Pi 所有 |

## File Map

- `src-tauri/src/services/config_ownership/model.rs`：状态机、脱敏 diff、target snapshot、owner 和 write intent。
- `src-tauri/src/services/config_ownership/adapter.rs`：`LiveConfigAdapter`、adapter registry、managed scope 匹配。
- `src-tauri/src/services/config_ownership/adapters/*.rs`：九个应用的 target、parser、registry、diff 和 canonical patch 映射。
- `src-tauri/src/services/config_ownership/projection.rs`：单应用/多应用同步 preflight、固定顺序锁、自写 operation、回读登记和条件式补偿恢复。
- `src-tauri/src/services/config_ownership/watcher.rs`：目录监听、500ms debounce、启动扫描和事件通知。
- `src-tauri/src/database/dao/config_changes.rs`：projection 与 pending change 的事务 CRUD。
- `src-tauri/src/commands/config_changes.rs`：列表、接受、恢复、稍后处理命令。
- `src/lib/api/config-changes.ts`、`src/hooks/useConfigChanges.ts`、`src/components/config-changes/*`：前端审查入口和弹窗。
- 现有 live writers 保留格式转换职责，但改为必须持有 `ProjectionPermit` 才能执行。

---

### Task 1: 定义统一 ownership 模型和 adapter 契约

**Files:**
- Create: `src-tauri/src/services/config_ownership/mod.rs`
- Create: `src-tauri/src/services/config_ownership/model.rs`
- Create: `src-tauri/src/services/config_ownership/adapter.rs`
- Create: `src-tauri/src/services/config_ownership/adapters/mod.rs`
- Create: `src-tauri/src/services/config_ownership/tests.rs`
- Modify: `src-tauri/src/services/mod.rs`

**Interfaces:**
- Produces: `ConfigOwner`、`ImportPolicy`、`OwnershipMode`、`ConfigFormat`、`ManagedScope`、`LiveTarget`、`TargetSnapshot`、`LiveSnapshot`、`OwnedFieldDiff`、`ClassifiedLiveDiff`、`CanonicalPatch`、`LiveConfigAdapter`、`AdapterRegistry`。
- Consumes: 现有 `AppType`、`AppState`、`Database` 和各配置模块公开的 path/parser 函数。

- [ ] **Step 1: 写 adapter 完整性和敏感值失败测试**

```rust
#[test]
fn registry_rejects_duplicate_app_adapters() {
    let first = fake_adapter(AppType::Claude, "settings");
    let duplicate = fake_adapter(AppType::Claude, "mcp");
    assert!(AdapterRegistry::new(vec![first, duplicate]).is_err());
}

#[test]
fn sensitive_diff_never_serializes_plaintext() {
    let diff = OwnedFieldDiff::sensitive_changed(
        "auth.OPENAI_API_KEY",
        ConfigOwner::ProviderCore,
        ImportPolicy::Selectable,
    );
    let json = serde_json::to_string(&diff).unwrap();
    assert!(!json.contains("sk-live-secret"));
    assert!(json.contains("changed"));
}
```

- [ ] **Step 2: 运行测试并确认失败**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::registry_rejects_duplicate_app_adapters`

Expected: FAIL，`config_ownership` 模块和 adapter registry 尚不存在。

- [ ] **Step 3: 定义共享类型和不可泄密的 diff 表示**

```rust
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConfigOwner {
    ProviderCore, AppModel, AppOverride, Common, Mcp, Device, Generated, Unknown,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ImportPolicy {
    Selectable, RequiresOwnerAssignment, PreserveLiveOnly, NeverImport,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipMode { Exclusive, Additive, Partial }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RedactedValue {
    Value { value: Value }, Changed, Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OwnedFieldDiff {
    pub target_id: String,
    pub path: String,
    pub owner: ConfigOwner,
    pub import_policy: ImportPolicy,
    pub before: RedactedValue,
    pub after: RedactedValue,
    pub sensitive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigFormat { Json, Json5, Toml, Yaml, DotEnv }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManagedScope {
    WholeDocument,
    LogicalPaths(Vec<String>),
    MapEntries { root: String, keys: Vec<String> },
    SequenceEntries { root: String, identity_key: String, identities: Vec<String> },
}

#[derive(Debug, Clone)]
pub struct LiveTarget {
    pub target_id: String,
    pub path: PathBuf,
    pub format: ConfigFormat,
    pub scope: ManagedScope,
}

#[derive(Clone)]
pub struct TargetSnapshot {
    pub target: LiveTarget,
    pub exists: bool,
    pub raw_hash: String,
    pub managed_hash: String,
    pub parsed: Value,
}

#[derive(Clone)]
pub struct LiveSnapshot {
    pub app_type: AppType,
    pub targets: BTreeMap<String, TargetSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldSelection {
    pub target_id: String,
    pub path: String,
    pub assigned_owner: Option<ConfigOwner>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind { CcSwitch, External }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChangeActor {
    pub actor_kind: ActorKind,
    pub process_hint: Option<String>,
    pub evidence: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedLiveDiff {
    pub app_type: AppType,
    pub fields: Vec<OwnedFieldDiff>,
    pub actor: ChangeActor,
}

pub enum CanonicalPatch {
    ProviderField { app: AppType, provider_id: String, path: String, value: Value },
    CommonField { app: AppType, path: String, value: Value },
    McpField { app: AppType, server_id: String, path: String, value: Value },
}

pub enum WriteIntent {
    ProviderSwitch,
    ProviderMutation,
    McpSync,
    StartupProjection,
    ProxyTakeover,
    ProxyRestore,
    ImportProjection,
    ResolveAccept { change_id: String },
    ResolveRestore { change_id: String },
}
```

`CanonicalPatch` 只存在于接受命令的内存调用链，不派生 `Serialize`，并实现固定脱敏的 `Debug`。`TargetSnapshot` 同时保存 raw hash、managed scope hash 和 parser 输出；raw bytes 只在本次操作与回滚期间存在，不进入数据库。敏感 registry 命中的字段和所有 `Unknown` 字段都只输出 `RedactedValue::Changed`；unknown 的原值只在接受阶段重新读取，避免新出现且尚未登记的 secret 被 diff 泄漏。

- [ ] **Step 4: 定义 adapter 契约和 owner 冲突检查**

```rust
pub trait LiveConfigAdapter: Send + Sync {
    fn app_type(&self) -> AppType;
    fn mode(&self) -> OwnershipMode;
    fn target_kinds(&self) -> &'static [&'static str];
    fn targets(&self, state: &AppState) -> Result<Vec<LiveTarget>, AppError>;
    fn snapshot(&self, state: &AppState) -> Result<LiveSnapshot, AppError>;
    fn expected_snapshot(
        &self,
        state: &AppState,
        observed: &LiveSnapshot,
    ) -> Result<LiveSnapshot, AppError>;
    fn classify(
        &self,
        state: &AppState,
        baseline: &LiveSnapshot,
        observed: &LiveSnapshot,
    ) -> Result<ClassifiedLiveDiff, AppError>;
    fn build_accept_patches(
        &self,
        state: &AppState,
        observed: &LiveSnapshot,
        selections: &[FieldSelection],
    ) -> Result<Vec<CanonicalPatch>, AppError>;
}
```

`expected_snapshot` 从当前 canonical store 确定性生成预期 managed 内容；累加和部分模式以 `observed` 为底，仅替换 managed scope，不改邻居。`AdapterRegistry::new` 拒绝重复 `AppType`，`get(app)` 对未注册应用返回显式错误。registry 构造时检查同一 target/path 不能由两个 owner 声明；显式 map merge 规则允许子 key 各自归属，禁止无条件 deep merge。

- [ ] **Step 5: 运行共享模型测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests --lib`

Expected: PASS；重复 app adapter 和冲突 owner 声明被拒绝，敏感值序列化只有 `changed`。

### Task 2: 持久化 projection、pending generation 和状态机

**Files:**
- Modify: `src-tauri/src/database/schema.rs`
- Create: `src-tauri/src/database/dao/config_changes.rs`
- Modify: `src-tauri/src/database/dao/mod.rs`
- Modify: `src-tauri/src/database/mod.rs`
- Test: `src-tauri/src/database/dao/config_changes.rs`

**Interfaces:**
- Consumes: `ClassifiedLiveDiff` 中已经脱敏的数据、每个 target 的 raw hash、`ChangeActor`。
- Produces: `ConfigProjectionRecord`、`ExternalConfigChangeRecord`、`record_observation`、`get_active_external_changes`、`compare_and_set_change_status`、`complete_projection_operation_tx`、`with_immediate_transaction`、`apply_canonical_patches_transactional`。

- [ ] **Step 1: 写 active generation、重启恢复和 CAS 失败测试**

```rust
#[test]
fn observation_updates_one_active_generation_per_app() {
    let db = Database::memory().unwrap();
    db.record_observation(&pending_change("codex", "hash-b")).unwrap();
    db.record_observation(&pending_change("codex", "hash-c")).unwrap();
    let active = db.get_active_external_changes().unwrap();
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].observed_hashes["config"], "hash-c");
}

#[test]
fn status_change_is_compare_and_set() {
    let db = Database::memory().unwrap();
    let id = db.record_observation(&pending_change("claude", "hash-b")).unwrap();
    db.compare_and_set_change_status(&id, "pending_review", "deferred").unwrap();
    assert!(db.compare_and_set_change_status(&id, "pending_review", "applying").is_err());
}
```

- [ ] **Step 2: 增加表、约束和索引**

将 `src-tauri/src/database/mod.rs` 的 `SCHEMA_VERSION` 从 `18` 升到 `19`，在 `create_tables_on_conn` 加入新库建表，在 `apply_schema_migrations_on_conn` 增加 `18 -> 19` 分支和 `migrate_v18_to_v19`。迁移只创建下列表/索引，不读取 live 文件，也不生成 pending 记录：

```sql
CREATE TABLE config_projections (
  app_type TEXT NOT NULL,
  target_id TEXT NOT NULL,
  target_path TEXT NOT NULL,
  managed_scope TEXT NOT NULL,
  content_hash TEXT NOT NULL,
  canonical_revision INTEGER NOT NULL,
  operation_id TEXT NOT NULL,
  generated_at INTEGER NOT NULL,
  PRIMARY KEY (app_type, target_id)
);

CREATE TABLE external_config_changes (
  id TEXT PRIMARY KEY,
  app_type TEXT NOT NULL,
  baseline_hashes_json TEXT NOT NULL,
  observed_hashes_json TEXT NOT NULL,
  diff_json TEXT NOT NULL,
  actor_json TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN (
    'pending_review','deferred','invalid','applying','restoring','accepted','rejected'
  )),
  detected_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE UNIQUE INDEX idx_external_config_one_active_app
ON external_config_changes(app_type)
WHERE status IN ('pending_review','deferred','invalid','applying','restoring');
```

在 schema 测试中构造 `user_version = 18` 的旧库，运行迁移后断言版本为 19、两张表和 partial unique index 存在；重复运行迁移必须成功且不清空已有 change rows。

- [ ] **Step 3: 实现事务 API 并禁止持久化 secret 原值**

`record_observation` 在事务中 upsert 同一应用的 active generation；新观察会更新 target hashes、脱敏 diff、actor 和 `updated_at`。`apply_canonical_patches_transactional` 按 owner 写入现有 provider、common snippet 和 MCP SSOT；`Generated`、`PreserveLiveOnly`、`NeverImport` 在进入事务前拒绝，`Unknown` 必须附带 adapter 验证过的 owner assignment。

为协调器增加 crate 内事务入口；调用方的 canonical 更新与 coordinator 的 projection rows 必须处于同一个 `BEGIN IMMEDIATE` 事务，不能先后调用多个自带 transaction 的 DAO：

```rust
pub(crate) fn with_immediate_transaction<T, F>(&self, operation: F) -> Result<T, AppError>
where
    F: for<'tx> FnOnce(&rusqlite::Transaction<'tx>) -> Result<T, AppError>;

pub(crate) fn complete_projection_operation_tx(
    tx: &rusqlite::Transaction<'_>,
    records: &[ConfigProjectionRecord],
) -> Result<(), AppError>;
```

- [ ] **Step 4: 运行 DAO 与 schema 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_changes --lib`

Expected: PASS；应用重启后 active record 可恢复，重复观察不产生多条弹窗，CAS 竞争只有一个调用成功。

### Task 3: 实现同步门禁、自写识别和 watcher

**Files:**
- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/Cargo.lock`
- Create: `src-tauri/src/services/config_ownership/projection.rs`
- Create: `src-tauri/src/services/config_ownership/watcher.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Produces: `ProjectionCoordinator::scan_app`、`assert_projection_writable`、`assert_all_projections_writable`、`execute_write`、`execute_multi_app_write`、`scan_all`、`start_config_ownership_watcher`、`ProjectionPermit`、`MultiAppProjectionPermits`、`MultiAppReadback`。
- Consumes: adapter registry、projection/change DAO、Tauri `AppHandle`。

- [ ] **Step 1: 写 watcher 不是安全边界、自写不弹窗和并发互斥测试**

```rust
#[test]
fn synchronous_preflight_detects_change_without_watcher_event() {
    let fixture = OwnershipHarness::new(AppType::Claude);
    fixture.seed_projection(json!({"env": {"ANTHROPIC_BASE_URL": "https://a"}}));
    fixture.external_write(json!({"env": {"ANTHROPIC_BASE_URL": "https://b"}}));
    let error = fixture.begin_provider_switch().unwrap_err();
    assert!(error.to_string().contains("CONFIG_EXTERNAL_CHANGE_PENDING"));
    assert_eq!(fixture.live_base_url(), "https://b");
}

#[test]
fn guarded_self_write_records_projection_without_pending_change() {
    let fixture = OwnershipHarness::new(AppType::Gemini);
    fixture.guarded_write_provider("provider-b").unwrap();
    fixture.scan().unwrap();
    assert!(fixture.active_changes().is_empty());
}

#[test]
fn multi_app_write_failure_restores_earlier_apps_and_keeps_database_unchanged() {
    let fixture = MultiAppOwnershipHarness::new([AppType::Claude, AppType::Codex]);
    let before = fixture.snapshot_database_and_live();
    fixture.fail_write_for(AppType::Codex);
    assert!(fixture.execute_multi_update().is_err());
    assert_eq!(fixture.snapshot_database_and_live(), before);
}

#[test]
fn multi_app_db_commit_failure_restores_all_live_snapshots() {
    let fixture = MultiAppOwnershipHarness::new([AppType::Gemini, AppType::GrokBuild]);
    let before = fixture.snapshot_database_and_live();
    fixture.fail_next_database_commit();
    assert!(fixture.execute_multi_update().is_err());
    assert_eq!(fixture.snapshot_database_and_live(), before);
}

#[test]
fn multi_app_readback_failure_restores_every_recorded_target() {
    let fixture = MultiAppOwnershipHarness::new([AppType::ClaudeDesktop, AppType::Pi]);
    let before = fixture.snapshot_database_and_live();
    fixture.corrupt_readback_for(AppType::Pi);
    assert!(fixture.execute_multi_update().is_err());
    assert_eq!(fixture.snapshot_database_and_live(), before);
}

#[test]
fn compensation_never_overwrites_a_new_external_edit() {
    let fixture = MultiAppOwnershipHarness::new([AppType::OpenCode, AppType::OpenClaw]);
    fixture.external_edit_after_our_write(AppType::OpenCode);
    fixture.fail_write_for(AppType::OpenClaw);
    assert!(fixture.execute_multi_update().is_err());
    assert_eq!(fixture.open_code_external_value(), "external-after-write");
    assert_eq!(fixture.active_change_app(), Some(AppType::OpenCode));
}

#[test]
fn reversed_request_order_uses_one_global_lock_order() {
    let fixture = Arc::new(MultiAppOwnershipHarness::new([
        AppType::Claude,
        AppType::Codex,
    ]));
    let left = fixture.spawn_update([AppType::Codex, AppType::Claude]);
    let right = fixture.spawn_update([AppType::Claude, AppType::Codex]);
    left.join().unwrap().unwrap();
    right.join().unwrap().unwrap();
}

#[test]
fn multi_app_preflight_failure_issues_no_permits_and_runs_no_callbacks() {
    let fixture = MultiAppOwnershipHarness::new([AppType::Claude, AppType::Gemini]);
    fixture.external_edit_before_preflight(AppType::Gemini);
    let error = fixture.execute_multi_update().unwrap_err();
    assert!(error.to_string().contains("CONFIG_EXTERNAL_CHANGE_PENDING"));
    assert_eq!(fixture.permit_count(), 0);
    assert_eq!(fixture.live_callback_count(), 0);
    assert_eq!(fixture.db_commit_count(), 0);
}

#[test]
fn successful_multi_app_write_uses_one_operation_and_one_db_commit() {
    let fixture = MultiAppOwnershipHarness::new([
        AppType::Claude,
        AppType::Codex,
        AppType::Gemini,
    ]);
    fixture.execute_multi_update().unwrap();
    assert_eq!(fixture.distinct_operation_ids(), 1);
    assert_eq!(fixture.permit_apps(), 3);
    assert_eq!(fixture.db_commit_count(), 1);
    assert!(fixture.readbacks_match_projection_rows());
}
```

- [ ] **Step 2: 增加 `notify` 并实现每应用写锁**

在 `[dependencies]` 增加 `notify = "8"`。`ProjectionCoordinator` 持有九个应用的 mutex 和 in-flight operation map。全局锁顺序固定使用 `AppType::all()` 的顺序：Claude、Claude Desktop、Codex、Gemini、Grok Build、OpenCode、OpenClaw、Hermes、Pi；请求先去重并按该顺序排序，再持锁到 live 回读和数据库事务提交结束，禁止按调用方传入顺序加锁。

`ProjectionPermit` 字段私有，只能由 coordinator 创建，包含 `operation_id`、`app_type`、允许 target IDs 和可选 resolution change ID。每个底层 writer 在一次 target 原子写成功后必须立即调用 `record_target_write`，登记该 target 的预期 raw hash 与 managed hash；回读校验和补偿恢复都以此记录为准。

```rust
#[derive(Debug, Clone)]
pub struct AppWriteRequest {
    pub app_type: AppType,
    pub intent: WriteIntent,
}

pub struct MultiAppProjectionPermits {
    operation_id: String,
    permits: HashMap<AppType, ProjectionPermit>,
}

impl MultiAppProjectionPermits {
    pub fn for_app(&self, app: &AppType) -> Result<&ProjectionPermit, AppError>;
}

impl ProjectionPermit {
    pub(crate) fn record_target_write(
        &self,
        target_id: &str,
        expected_raw_hash: String,
        expected_managed_hash: String,
    ) -> Result<(), AppError>;
}

pub struct MultiAppReadback {
    pub operation_id: String,
    pub snapshots: HashMap<AppType, LiveSnapshot>,
}

pub fn execute_write<T, W, C>(
    &self,
    state: &AppState,
    request: AppWriteRequest,
    write_live: W,
    commit_db: C,
) -> Result<T, AppError>
where
    W: FnOnce(&ProjectionPermit) -> Result<T, AppError>,
    C: for<'tx> FnOnce(
        &rusqlite::Transaction<'tx>,
        &T,
        &LiveSnapshot,
    ) -> Result<(), AppError>;

pub fn execute_multi_app_write<T, W, C>(
    &self,
    state: &AppState,
    requests: &[AppWriteRequest],
    write_live: W,
    commit_db: C,
) -> Result<T, AppError>
where
    W: FnOnce(&MultiAppProjectionPermits) -> Result<T, AppError>,
    C: for<'tx> FnOnce(
        &rusqlite::Transaction<'tx>,
        &T,
        &MultiAppReadback,
    ) -> Result<(), AppError>;

pub fn assert_projection_writable(
    &self,
    state: &AppState,
    app: &AppType,
) -> Result<(), AppError>;

pub fn assert_all_projections_writable(
    &self,
    state: &AppState,
    apps: &[AppType],
) -> Result<(), AppError>;
```

`assert_projection_writable(&self, state: &AppState, app: &AppType)` 是真实的单应用只读诊断签名：target paths 和 managed scopes 只能由该应用 adapter 提供，调用方不能传 paths 缩小检查范围。该函数加单应用锁、同步扫描、返回后释放锁，因此不能作为后续写入授权；任何会写 live 或 canonical 的调用必须使用 `execute_write` 或 `execute_multi_app_write`。`assert_all_projections_writable` 同样只用于不紧随写入的状态检查。

- [ ] **Step 3: 实现 authoritative preflight 与写后回读**

`execute_write` 委托给单元素 `execute_multi_app_write`。多应用固定顺序为：校验 request 非空且 AppType 不重复、按全局顺序加全部应用锁、逐应用读取 live、由 adapter 从 canonical 生成 expected snapshot、同步 preflight、保存所有 target 的 raw rollback snapshot、为每个应用签发同一 operation ID 下的独立 permit、执行 `write_live`、逐应用回读解析、核对每个 `record_target_write` 的 expected managed hash、执行一个 `BEGIN IMMEDIATE` 数据库事务、在事务中先调用 `commit_db` 再写入全部 projection records、提交、清理 in-flight、逆序释放锁。

`write_live` 只能写 permit 所属 target，不能改 canonical 数据库；`commit_db` 只能使用收到的 `rusqlite::Transaction` 做 canonical/current/backup 变更，不能再调用会自行开 transaction 或重入 Database mutex 的 DAO。这样所有 live 都验证成功后才提交 canonical，canonical 变更与 projection rows 同一事务生效。

调用方可以在进入 coordinator 前读取并渲染 staged 数据，但 commit closure 必须对 parent/canonical revision 做 compare-and-set；若期间 canonical 被另一操作更新，CAS 失败按 DB commit failure 处理并补偿 live。所有现有写路径都要调整为先进入 coordinator 再取得 Database transaction，不能沿用“先锁 DB、再写 live”的调用顺序。

任一应用 preflight 失败时不签发 permit、不调用 `write_live` 或 `commit_db`。任一 live 写入、target 登记、回读、managed hash 校验或 DB transaction/commit 失败时，coordinator 对已经登记的 target 按逆应用顺序、逆 target 顺序执行补偿。独占 scope 只有在当前 raw hash 仍等于本次登记的 expected raw hash 时才恢复进入操作前的 raw snapshot；累加/部分 scope 只有在当前 managed hash 仍等于 expected managed hash 时才把 before snapshot 的 managed scope patch 回当前文档，未管理邻居保持当前值。hash 已被外部程序再次改变时停止覆盖该 target，立即扫描形成 pending/invalid，并把“原错误 + 补偿冲突”一起返回。DB commit 失败由 SQLite transaction 回滚 canonical/projection rows，随后执行同一 live 补偿流程。

首次升级没有 projection 记录时不能把当前 live 静默登记为 baseline：若 live managed snapshot 与 canonical expected snapshot 一致，登记 clean projection；若不一致，直接形成 pending；若没有对应 canonical 实体，保持外部/未管理状态，不创建空 canonical 记录。

仅 `ResolveAccept(change_id)` 和 `ResolveRestore(change_id)` 可以穿过同一 change 的 active gate；change ID、app 和 observed hashes 必须同时匹配。其他 intent 遇到 `pending_review`、`deferred` 或 `invalid` 一律返回 `CONFIG_EXTERNAL_CHANGE_PENDING:<id>`。

- [ ] **Step 4: 实现自写识别和 actor 证据规则**

扫描结果的 hashes 与最新 projection 完全一致时标记 clean；命中同一 in-flight operation 的目标集合时等待写操作完成再重扫；其余变化标记 `external`。`ChangeActor` 默认不含进程提示：

```rust
ChangeActor {
    actor_kind: ActorKind::External,
    process_hint: None,
    evidence: None,
}
```

没有 OS 审计证据时日志和 UI 只显示外部程序，不读取最近活动窗口或按文件名猜进程。

- [ ] **Step 5: 启动 watcher 和启动扫描**

watcher 对注入 registry 中 adapter 返回的父目录去重监听，500ms debounce 后只调用 `scan_app`。路径新增、修改、删除、rename 都触发扫描；watcher 错误只记脱敏 warning。测试注入 fixture adapters 验证事件合并；正式 registry 的 Tauri 启动接线放在 Task 7，避免核心协调器依赖尚未完成的应用 adapter。发出的 `external-config-change` 事件只包含 `id`、`appType`、`status`、`detectedAt`。

- [ ] **Step 6: 运行协调器文件系统测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership --lib -- --test-threads=1`

Expected: PASS；跳过 watcher 仍能阻止覆盖，自写不产生 pending，反向 app 请求无死锁，多应用任一写入/回读/DB 提交失败都会补偿已写 live 且不提交 canonical。

### Task 4: 实现 Claude 与 Codex 独占模式 adapters

**Files:**
- Create: `src-tauri/src/services/config_ownership/adapters/claude.rs`
- Create: `src-tauri/src/services/config_ownership/adapters/codex.rs`
- Modify: `src-tauri/src/services/config_ownership/adapters/mod.rs`
- Modify: `src-tauri/src/codex_config.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Produces: `ClaudeAdapter`、`CodexAdapter` 及各自显式 ownership registry。
- Consumes: `get_claude_settings_path`、`get_claude_mcp_path`、`read_codex_live_settings`、Codex auth/config/catalog/marker path helpers。

- [ ] **Step 1: 写 Claude/Codex 分类、解析失败和多文件 generation 测试**

```rust
#[test]
fn claude_registry_separates_provider_common_and_mcp() {
    let diff = classify_fixture(AppType::Claude, "claude-provider-common-mcp");
    assert_owner(&diff, "settings.env.ANTHROPIC_BASE_URL", ConfigOwner::ProviderCore);
    assert_owner(&diff, "settings.model", ConfigOwner::AppModel);
    assert_owner(&diff, "settings.permissions", ConfigOwner::Common);
    assert_owner(&diff, "mcp.mcpServers.echo", ConfigOwner::Mcp);
}

#[test]
fn codex_oauth_token_is_sensitive_and_not_importable() {
    let diff = classify_fixture(AppType::Codex, "codex-oauth-token-change");
    let token = field(&diff, "auth.tokens.access_token");
    assert!(token.sensitive);
    assert_eq!(token.import_policy, ImportPolicy::PreserveLiveOnly);
    assert_eq!(token.after, RedactedValue::Changed);
}

#[test]
fn malformed_codex_toml_blocks_all_codex_targets() {
    let fixture = OwnershipHarness::new(AppType::Codex);
    fixture.external_write_target("config", b"model = [broken");
    fixture.scan().unwrap();
    assert_eq!(fixture.active_status(), "invalid");
    assert!(fixture.begin_provider_switch().is_err());
}
```

- [ ] **Step 2: 实现 Claude registry**

Claude adapter 将 provider endpoint/key/认证 env 标为 `ProviderCore`，model/角色模型标为 `AppModel`，permissions/hooks/plugins/features 标为 `Common`，MCP 文件中的 server 节点标为 `Mcp`，本机绝对路径标为 `Device`。API key、authorization/header/token 字段统一敏感；未知字段保持 `Unknown`，不能被 common 提取器静默吞入。

- [ ] **Step 3: 实现 Codex 多文件 registry**

Codex adapter 对 TOML 做结构化解析，不比较 TOML 文本排版。至少登记：`model`/`model_provider` 为 `AppModel`；选中 `model_providers.*` 的 endpoint、wire API、headers、key 引用为 `ProviderCore` 或 `AppOverride`；reasoning、sandbox、approval、features、projects/hooks/memories 为 `Common`；`mcp_servers` 为 `Mcp`；`model_catalog_json`、catalog 文件和 managed marker 为 `Generated`。`auth.json` 中第三方 API key 可选择导入，官方 OAuth token、account metadata 和登录缓存为敏感 `PreserveLiveOnly`。

- [ ] **Step 4: 让 Codex adapter 获取完整 target path 集**

将 managed OAuth marker path 暴露为 `pub(crate)` helper；adapter 一次 snapshot auth/config/catalog/marker。任一文件变化都更新同一 Codex active generation，接受或恢复前再次核对四个 observed hashes，避免只接受一半状态。

- [ ] **Step 5: 运行独占 adapter 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::claude_ --lib`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::codex_ --lib`

Expected: PASS；Claude 和 Codex 的 provider/common/MCP 分流正确，secret 无明文，解析错误保持原文件并阻塞写入。

### Task 5: 实现 Gemini 与 Grok Build 独占模式 adapters

**Files:**
- Create: `src-tauri/src/services/config_ownership/adapters/gemini.rs`
- Create: `src-tauri/src/services/config_ownership/adapters/grokbuild.rs`
- Modify: `src-tauri/src/services/config_ownership/adapters/mod.rs`
- Modify: `src-tauri/src/gemini_config.rs`
- Modify: `src-tauri/src/grok_config.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Produces: `GeminiAdapter`、`GrokBuildAdapter`。
- Consumes: Gemini `.env` strict parser/settings JSON parser、Grok TOML parser 与现有 model/MCP helpers。

- [ ] **Step 1: 写 Gemini 双文件和 Grok 官方态失败测试**

```rust
#[test]
fn gemini_env_and_settings_form_one_generation() {
    let diff = classify_fixture(AppType::Gemini, "gemini-env-settings");
    assert_owner(&diff, "env.GEMINI_API_KEY", ConfigOwner::ProviderCore);
    assert_owner(&diff, "settings.security.auth.selectedType", ConfigOwner::AppOverride);
    assert_owner(&diff, "settings.mcpServers.echo", ConfigOwner::Mcp);
}

#[test]
fn grok_official_login_state_is_not_imported_as_third_party_provider() {
    let diff = classify_fixture(AppType::GrokBuild, "grok-official-state");
    assert!(diff.fields.iter().all(|field| {
        field.owner != ConfigOwner::ProviderCore
            || field.import_policy != ImportPolicy::Selectable
    }));
}
```

- [ ] **Step 2: 实现 Gemini adapter**

严格解析 `.env`，按 key 比较而非按行文本比较；API key 和 token 值敏感。endpoint/key 为 `ProviderCore`，model 选择为 `AppModel`，`security.auth.selectedType` 为白名单 `AppOverride`，settings 中工具偏好为 `Common`，MCP 节点为 `Mcp`。官方 OAuth 相关文件不加入 target，`oauth-personal` 只作为应用认证模式保留，不提取 OAuth 凭据。

- [ ] **Step 3: 实现 Grok Build adapter**

使用 TOML Value 比较 `[models]` 和 `[model.<selected>]`；`base_url`、`api_key`/`env_key` 为 `ProviderCore`，模型名/context window 为 `AppModel`，`api_backend` 为 `AppOverride`，`mcp_servers` 为 `Mcp`。`is_official_live_config` 为 true 时只审查 common/MCP，不能构造第三方 provider patch；inline `api_key` 敏感，`env_key` 只保存变量名。

- [ ] **Step 4: 运行 Gemini/Grok adapter 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::gemini_ --lib`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::grok_ --lib`

Expected: PASS；双文件变化合并为一个 Gemini generation，Grok 官方态不会被错误导入，TOML 排版变化不产生字段 diff。

### Task 6: 实现 OpenCode、OpenClaw、Hermes 累加模式 adapters

**Files:**
- Create: `src-tauri/src/services/config_ownership/adapters/opencode.rs`
- Create: `src-tauri/src/services/config_ownership/adapters/openclaw.rs`
- Create: `src-tauri/src/services/config_ownership/adapters/hermes.rs`
- Modify: `src-tauri/src/services/config_ownership/adapters/mod.rs`
- Modify: `src-tauri/src/opencode_config.rs`
- Modify: `src-tauri/src/openclaw_config.rs`
- Modify: `src-tauri/src/hermes_config.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Produces: `OpenCodeAdapter`、`OpenClawAdapter`、`HermesAdapter`，以及按 managed ID/name 计算 scope hash 的 helper。
- Consumes: 数据库中 provider 的 `meta.live_config_managed`、MCP SSOT 的 enabled IDs、三个现有配置 parser。

- [ ] **Step 1: 写邻居节点保留、删除检测和 Hermes 只读 dict 测试**

```rust
#[test]
fn opencode_unmanaged_neighbor_does_not_create_diff() {
    let fixture = AdditiveHarness::opencode_with_managed("ours");
    fixture.external_set("provider.theirs.options.baseURL", json!("https://changed"));
    assert!(fixture.scan().unwrap().is_none());
}

#[test]
fn openclaw_managed_provider_delete_creates_pending() {
    let fixture = AdditiveHarness::openclaw_with_managed("ours");
    fixture.external_remove("models.providers.ours");
    assert_eq!(fixture.scan().unwrap().unwrap().app_type, AppType::OpenClaw);
}

#[test]
fn hermes_providers_dict_remains_external_read_only() {
    let diff = classify_fixture(AppType::Hermes, "hermes-providers-dict-change");
    let field = field(&diff, "providers.anthropic.base_url");
    assert_eq!(field.import_policy, ImportPolicy::PreserveLiveOnly);
}
```

- [ ] **Step 2: 实现 managed scope hash**

累加 adapter 的 projection hash 由排序后的 managed provider/MCP 子树生成，不用整文件 hash 判断冲突。target 仍记录整文件路径用于 watcher，但 `managed_scope` 明确列出 `provider.<id>`、`models.providers.<id>`、`custom_providers[name=<id>]` 和 MCP IDs；外部只改未管理节点时不产生 pending。

- [ ] **Step 3: 实现 OpenCode 和 OpenClaw registry**

OpenCode provider fragment 与 `mcp` 节点可接受，顶层 theme/plugin/model 等已登记路径进入 `Common`，未登记顶层字段为 `Unknown`。OpenClaw 只接管 `models.providers` 中 managed IDs；agents、tools、channels、原生登录和其他 provider 保留。两者拒绝整文件替换，恢复操作只 patch managed scope。

- [ ] **Step 4: 实现 Hermes registry**

`custom_providers` 中数据库管理的 name 可增改删；`model.provider/default` 为 `AppModel`；managed `mcp_servers` 为 `Mcp`。Hermes v12+ `providers:` dict 保持只读 `PreserveLiveOnly`，即使与 `custom_providers` 同名也不写回 dict。YAML 注释与排版变化不形成字段 diff。

- [ ] **Step 5: 运行累加模式测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::opencode_ --lib`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::openclaw_ --lib`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::hermes_ --lib`

Expected: PASS；未管理邻居不触发冲突也不被恢复覆盖，managed 节点的新增、修改、删除均产生 pending。

### Task 7: 实现 Claude Desktop 与 Pi 部分所有权 adapters

**Files:**
- Create: `src-tauri/src/services/config_ownership/adapters/claude_desktop.rs`
- Create: `src-tauri/src/services/config_ownership/adapters/pi.rs`
- Modify: `src-tauri/src/services/config_ownership/adapters/mod.rs`
- Modify: `src-tauri/src/claude_desktop_config.rs`
- Modify: `src-tauri/src/pi_config/mod.rs`
- Modify: `src-tauri/src/store.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Produces: `ClaudeDesktopAdapter`、`PiAdapter`、`get_managed_paths()` helper、部分 scope 的读/patch API、`production_adapter_registry()`。
- Consumes: Claude Desktop 现有四文件 rollback、Pi `models.json` revision guard。

- [ ] **Step 1: 写部分所有权边界测试**

```rust
#[test]
fn claude_desktop_other_profile_is_preserved() {
    let fixture = ClaudeDesktopHarness::with_cc_switch_and_other_profile();
    fixture.external_edit_other_profile("corp-profile");
    assert!(fixture.scan().unwrap().is_none());
    fixture.reproject_cc_switch().unwrap();
    assert_eq!(fixture.other_profile_name(), "corp-profile");
}

#[test]
fn pi_settings_and_auth_are_never_targets() {
    let registry = production_adapter_registry().unwrap();
    let adapter = registry.get(AppType::Pi).unwrap();
    let targets = adapter.targets(pi_fixture().state()).unwrap();
    assert_eq!(targets.len(), 1);
    assert!(targets[0].path.ends_with("models.json"));
}

#[test]
fn pi_managed_provider_change_is_pending_but_neighbor_is_not() {
    let fixture = PiHarness::with_managed_provider("ours");
    fixture.external_set_provider("theirs", json!({"baseUrl": "https://b"}));
    assert!(fixture.scan().unwrap().is_none());
    fixture.external_set_provider("ours", json!({"baseUrl": "https://c"}));
    assert!(fixture.scan().unwrap().is_some());
}
```

- [ ] **Step 2: 暴露 Claude Desktop managed path/scope helper**

将当前私有 `ClaudeDesktopPaths` 通过只读 `ClaudeDesktopManagedPaths` 暴露给 adapter，不公开写函数。scope 包括 normal/3P config 的 `deploymentMode`、3P enterprise gateway 白名单、CC Switch 固定 profile 文件和 `_meta.json` 中 `PROFILE_ID` 对应 entry/appliedId；其他 profile、meta entries 和未登记 enterprise 字段不参与 hash。

- [ ] **Step 3: 实现 Claude Desktop adapter**

profile 中 base URL/key 为 `ProviderCore`，模型列表/route 为 `AppModel`，mode/auth scheme 为 `AppOverride`，profile ID/meta 标记为 `Generated`。gateway key 敏感。检测到其他程序改了 CC Switch profile 时产生 pending；其他 profile 的变化不提示、不恢复。

- [ ] **Step 4: 实现 Pi adapter**

Pi adapter 只解析 `models.json.providers`，managed keys 来自数据库中 `live_config_managed != false` 的 Pi provider。provider endpoint/key 为 `ProviderCore`，models/thinking/context 为 `AppModel`，API mode 为 `AppOverride`。`settings.json` 默认 provider/model 和 `auth.json` 登录不进入 targets，既不弹窗也不被 CC Switch 写入。

- [ ] **Step 5: 组装正式 registry 和 AppState**

完成 `production_adapter_registry()`，用穷尽的九项列表构造 registry，并在测试中断言 `AppType::all()` 每项恰好一个 adapter。将共享 coordinator 放入 `AppState`，使业务写入使用同一组应用锁和 in-flight operation；启动恢复、首次扫描与 watcher 在 Task 9 的 IPC/状态恢复完成后接入 Tauri setup。

- [ ] **Step 6: 运行部分所有权与 registry 测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::claude_desktop_ --lib -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::pi_ --lib -- --test-threads=1`

Expected: PASS；Claude Desktop 与 Pi 都只保护 CC Switch 明确拥有的 scope，应用自己的配置不受影响。

### Task 8: 用 `ProjectionPermit` 收口全部 live 写路径并移除静默回填

**Files:**
- Modify: `src-tauri/src/services/provider/mod.rs`
- Modify: `src-tauri/src/services/provider/live.rs`
- Modify: `src-tauri/src/services/config.rs`
- Modify: `src-tauri/src/services/mcp.rs`
- Modify: `src-tauri/src/mcp/claude.rs`
- Modify: `src-tauri/src/mcp/codex.rs`
- Modify: `src-tauri/src/mcp/gemini.rs`
- Modify: `src-tauri/src/services/proxy.rs`
- Modify: `src-tauri/src/claude_desktop_config.rs`
- Modify: `src-tauri/src/pi_config/mod.rs`
- Modify: `src-tauri/src/commands/import_export.rs`
- Modify: `src-tauri/src/commands/webdav_sync.rs`
- Modify: `src-tauri/src/commands/s3_sync.rs`
- Modify: `src-tauri/src/services/sync_protocol.rs`
- Test: `src-tauri/tests/provider_commands.rs`
- Test: `src-tauri/tests/import_export_sync.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Consumes: `ProjectionCoordinator::execute_write`、`execute_multi_app_write`、`ProjectionPermit` 和 transaction-aware DAO。
- Produces: 所有九类应用在 Provider、MCP、proxy、restore、sync 写入上的统一阻塞语义。

- [ ] **Step 1: 写切换、累加节点、代理恢复和数据库下载回归测试**

```rust
#[test]
fn pending_change_blocks_switch_before_current_or_live_mutates() {
    let fixture = ProviderFixture::for_app(AppType::GrokBuild);
    fixture.external_edit_managed_field("model.grok.base_url", "https://external");
    let before = fixture.snapshot_db_settings_backup_and_live();
    let error = fixture.switch_to("target").unwrap_err();
    assert!(error.to_string().contains("CONFIG_EXTERNAL_CHANGE_PENDING"));
    assert_eq!(fixture.snapshot_db_settings_backup_and_live(), before);
}

#[test]
fn pending_additive_node_blocks_only_its_app_write() {
    let fixture = ProviderFixture::for_app(AppType::OpenCode);
    fixture.external_edit_managed_field("provider.ours.options.baseURL", "https://external");
    assert!(fixture.update_current_provider().is_err());
    assert!(fixture.update_unrelated_claude_provider().is_ok());
}

#[tokio::test]
async fn pending_any_app_blocks_snapshot_restore_before_database_import() {
    let fixture = RestoreFixture::with_pending(AppType::Hermes);
    let before = fixture.database_hash();
    assert!(fixture.restore_downloaded_snapshot().await.is_err());
    assert_eq!(fixture.database_hash(), before);
}

#[test]
fn universal_multi_app_update_does_not_have_assert_then_write_gap() {
    let fixture = UniversalProjectionFixture::new([AppType::Claude, AppType::Gemini]);
    fixture.pause_after_diagnostic_assert();
    fixture.external_edit(AppType::Gemini);
    let error = fixture.resume_coordinated_update().unwrap_err();
    assert!(error.to_string().contains("CONFIG_EXTERNAL_CHANGE_PENDING"));
    assert!(fixture.no_live_or_database_mutation());
}
```

- [ ] **Step 2: 删除九个应用的静默 live backfill**

`ProviderService::switch_normal` 不再执行 `read_live_settings -> save_provider`，`sync_common_config_snippet_from_live` 不再从切换路径自动学习 Claude/Codex。外部变更只能经 config change 接受命令进入 canonical store；Provider 编辑页读取 live 仅用于展示，保存仍受 gate。

- [ ] **Step 3: 让底层 writer 必须接收 permit**

将 CC Switch 会触达用户 live 文件的写入口改为接收 `&ProjectionPermit`，并在函数开头校验 app/target：

```rust
pub(crate) fn write_live_snapshot(
    permit: &ProjectionPermit,
    app_type: &AppType,
    provider: &Provider,
) -> Result<(), AppError>;

pub(crate) fn apply_provider(
    permit: &ProjectionPermit,
    db: &Database,
    provider: &Provider,
) -> Result<(), AppError>;

pub(crate) fn replace_pi_provider(
    permit: &ProjectionPermit,
    provider_key: &str,
    expected: &Value,
    replacement: &Value,
) -> Result<(), AppError>;
```

同样修改 MCP 单应用同步、additive set/remove、Claude Desktop restore、Pi insert/remove 和 proxy 的 Claude/Codex/Gemini/Grok writer。permit 的构造器保持 `projection.rs` 私有，业务调用方不能自行绕过 preflight。

- [ ] **Step 4: 包装 Provider 与 MCP 写入**

`switch`、current provider update/delete、`sync_current_to_live`、`sync_current_provider_for_app`、启动 post-import sync 和单独 MCP sync 使用 `execute_write`。write closure 只执行 live 投影并逐 target 登记 raw/managed hash；current、provider row、live backup 和 projection rows 放入 transaction-aware commit closure。门禁发生在 `settings::set_current_provider`、`db.set_current_provider`、`save_live_backup` 和任何 live write 之前，应用锁直到 DB commit 后才释放。

Universal Provider 一次保存/删除/重投影多个 binding 时，先在内存渲染所有启用 child，再为实际受影响 AppType 构造 `AppWriteRequest`，整批调用一次 `execute_multi_app_write`。不得循环调用 `assert_projection_writable`，也不得循环调用单应用 `execute_write`；parent revision、全部派生 child/current/backup 更新和全部 projection rows 在 multi-app commit closure 的同一 transaction 中提交。

- [ ] **Step 5: 包装 proxy takeover、hot switch 与 restore**

代理开启接管、运行中切换、关闭接管恢复和 fallback 恢复均使用 `WriteIntent::ProxyTakeover` 或 `ProxyRestore`。开始接管前先 gate，再保存 live backup；pending 时不能刷新 backup。Codex OAuth 保护和四文件 rollback 保持原样，但写后由 coordinator 登记为同一 self operation。

- [ ] **Step 6: 在导入与云下载修改数据库前 gate 全应用**

`import_config_from_file`、`restore_db_backup`、WebDAV/S3 download apply 在持有现有全局 restore lock 后，先把输入 SQL/backup 恢复到临时数据库并渲染九应用的目标 live 投影，再用 `AppType::all().map(ImportProjection)` 构造一个 `execute_multi_app_write`。write closure 投影临时数据库生成的 live，commit closure 在同一个 transaction 导入已验证 canonical 数据并写 projection rows；任何 active change、live 写入、回读或 DB import/commit 失败都保持旧 canonical，并补偿所有已写 live。`assert_all_projections_writable` 只供导入预览状态展示，不再作为导入后的写入授权。

- [ ] **Step 7: 运行写路径回归测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test provider_commands -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test import_export_sync -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::all_write_paths_require_permit --lib`

Expected: PASS；pending 前后 current、数据库、backup 和 live 字节一致；未涉及 pending 的其他应用仍可操作；一次 Universal Provider 多应用更新只有一个 operation ID 和一次 canonical/projection transaction，任一阶段失败不留下半套投影。

### Task 9: 实现接受、恢复、稍后处理命令和 canonical patch 路由

**Files:**
- Create: `src-tauri/src/commands/config_changes.rs`
- Modify: `src-tauri/src/commands/mod.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/services/config_ownership/mod.rs`
- Modify: `src-tauri/src/services/config_ownership/projection.rs`
- Test: `src-tauri/src/services/config_ownership/tests.rs`

**Interfaces:**
- Produces IPC: `get_external_config_changes`、`accept_external_config_change`、`restore_external_config_change`、`defer_external_config_change`；服务接口：`recover_incomplete_resolutions`。
- Accept input: `AcceptExternalConfigChangeInput { change_id, selections: Vec<FieldSelection> }`；前端不能提交 before/after 值。
- Emits: `external-config-change`，payload 只包含非敏感索引字段。

- [ ] **Step 1: 写三种决策、stale hash 和 unknown owner assignment 测试**

```rust
#[test]
fn accept_rereads_live_and_rejects_stale_observed_hash() {
    let fixture = ReviewHarness::pending(AppType::Codex);
    let id = fixture.change_id();
    fixture.external_edit_again();
    assert!(fixture.accept(id, known_selections()).is_err());
    assert_eq!(fixture.canonical_hash(), fixture.original_canonical_hash());
}

#[test]
fn defer_keeps_change_active_and_blocks_projection() {
    let fixture = ReviewHarness::pending(AppType::OpenClaw);
    fixture.defer().unwrap();
    assert_eq!(fixture.status(), "deferred");
    assert!(fixture.reproject().is_err());
}

#[test]
fn unknown_field_requires_valid_owner_assignment() {
    let fixture = ReviewHarness::pending_unknown(AppType::Gemini);
    assert!(fixture.accept_unknown(None).is_err());
    assert!(fixture.accept_unknown(Some(ConfigOwner::ProviderCore)).is_err());
    assert!(fixture.accept_unknown(Some(ConfigOwner::Common)).is_ok());
}
```

- [ ] **Step 2: 实现后端选择校验**

命令只信任 change ID 和 path selection。后端重新加载 active record、重新 snapshot、比较 observed hashes、重新 classify；已知字段必须保持相同 owner，unknown 的用户归属必须通过 adapter 的允许列表和 shape validator。`Generated`、原生登录、`PreserveLiveOnly`、`NeverImport` 不可选择。

- [ ] **Step 3: 实现接受事务**

状态 CAS 为 `pending_review/deferred -> applying` 后，从 hash 未变化的最新 live snapshot 构建内存 `CanonicalPatch` 和 staged canonical view。调用单应用 `execute_write`：write closure 使用 staged view 确定性投影 live，回读通过后，commit closure 在同一 transaction 写 provider/common/MCP patch、projection rows，并把 change 标记 `accepted`。live 写入、回读或 DB commit 失败时 canonical transaction 不生效，coordinator 条件式恢复 live，状态回到原 active 状态；错误摘要先经过已知秘密脱敏，旧 secret 不写入 change 表。

- [ ] **Step 4: 实现恢复与稍后处理**

恢复执行 `pending_review/deferred/invalid -> restoring`，不改 canonical，通过 `ResolveRestore(change_id)` 重建 managed scope，成功标记 `rejected`。invalid 记录允许恢复但不允许接受。稍后处理只执行 CAS 到 `deferred`，不写数据库业务表和 live；新的外部变化更新同一 generation 并回到 `pending_review`。

- [ ] **Step 5: 恢复中断状态并启动扫描**

`recover_incomplete_resolutions` 在启动时先处理 `applying/restoring`：`applying` 重新核对 observed hashes 后幂等构建 patch 和投影，匹配则完成 `accepted`，不匹配则生成新的 `pending_review`；`restoring` 从当前 canonical 重新投影，成功完成 `rejected`。恢复不持久化 secret rollback 副本。Tauri setup 顺序固定为：构造 state、恢复中断状态、`scan_all`、启动 watcher、注册前端事件。

- [ ] **Step 6: 注册 IPC 并运行状态机测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership::tests::review_ --lib -- --test-threads=1`

Expected: PASS；接受、恢复只有一个并发请求成功，stale live 不进入 canonical，稍后处理可在重启后再次打开。

### Task 10: 实现全局差异弹窗和待处理入口

**Files:**
- Create: `src/lib/api/config-changes.ts`
- Modify: `src/lib/api/index.ts`
- Create: `src/hooks/useConfigChanges.ts`
- Create: `src/components/config-changes/ExternalConfigChangeDialog.tsx`
- Create: `src/components/config-changes/PendingConfigChangesButton.tsx`
- Modify: `src/App.tsx`
- Modify: `src/i18n/locales/zh.json`
- Modify: `src/i18n/locales/zh-TW.json`
- Modify: `src/i18n/locales/en.json`
- Modify: `src/i18n/locales/ja.json`
- Test: `tests/components/ExternalConfigChangeDialog.test.tsx`
- Test: `tests/integration/App.test.tsx`

**Interfaces:**
- Consumes: 四个 config change IPC、`external-config-change` 事件。
- Produces: 启动自动弹窗、owner 分组 diff、unknown 归属选择、待处理计数入口。

- [ ] **Step 1: 写脱敏展示、稍后重开和 actor 文案失败测试**

```tsx
it("shows owner and file but never renders secret values", async () => {
  render(<ExternalConfigChangeDialog change={sensitiveFixture} />);
  expect(screen.getByText("provider_core")).toBeInTheDocument();
  expect(screen.getByText(/auth\.json/)).toBeInTheDocument();
  expect(screen.getByText("已变化")).toBeInTheDocument();
  expect(screen.queryByText("sk-live-secret")).not.toBeInTheDocument();
});

it("defers without writing and remains available from the pending button", async () => {
  render(<ConfigChangeReviewHarness change={pendingFixture} />);
  await user.click(screen.getByRole("button", { name: "稍后处理" }));
  expect(configChangesApi.defer).toHaveBeenCalledWith("change-1");
  expect(screen.getByRole("button", { name: /待处理配置变更 1/ })).toBeVisible();
});

it("does not invent a process name without evidence", () => {
  render(<ExternalConfigChangeDialog change={externalActorWithoutHint} />);
  expect(screen.getByText("外部程序")).toBeInTheDocument();
  expect(screen.queryByText(/Code|Claude|PowerShell/)).not.toBeInTheDocument();
});
```

- [ ] **Step 2: 实现 API 类型和 query/event bridge**

TypeScript 类型逐字段镜像后端脱敏 DTO。`useConfigChanges` 启动查询 active changes，监听事件后 invalidate；同一时间只展示一个弹窗，按 `detectedAt` 排序。IPC 错误中的 change ID 可用于直接打开对应记录，不解析秘密或文件内容。

- [ ] **Step 3: 实现差异审查弹窗**

弹窗展示应用、目标文件、检测时间、actor、owner、字段路径和脱敏前后值。`Selectable` 默认勾选，`RequiresOwnerAssignment` 默认不勾选并显示 adapter 提供的 owner 选项，`PreserveLiveOnly/NeverImport` 禁用。三个命令为“接受所选变更”“恢复 CC Switch 配置”“稍后处理”；接受为空时禁用。

- [ ] **Step 4: 实现持久待处理入口**

在 `App.tsx` 顶部工具区加入带 warning 图标与数量的 `PendingConfigChangesButton`。稍后处理、关闭弹窗或应用重启后仍能从此入口打开；`invalid` 使用错误状态并只提供恢复/稍后处理。窄窗口下按钮只显示图标和数字，tooltip 使用本地化名称。

- [ ] **Step 5: 运行前端测试与类型检查**

Run: `pnpm test:unit -- tests/components/ExternalConfigChangeDialog.test.tsx tests/integration/App.test.tsx`

Run: `pnpm typecheck`

Expected: PASS；UI 永不展示 secret 原值，稍后处理记录可重开，没有证据时不显示具体进程名。

### Task 11: 全应用隔离验收、文档和质量门

**Files:**
- Modify: `docs/superpowers/specs/2026-09-17-config-ownership-and-universal-provider.md`
- Create: `docs/user-manual/zh/2-providers/external-config-review.md`
- Create: `docs/user-manual/en/2-providers/external-config-review.md`
- Create: `src-tauri/tests/config_ownership_matrix.rs`
- Create: `scripts/dev-isolated.mjs`

**Interfaces:**
- Consumes: 九个 adapters、统一写入门禁、四个 IPC 和前端入口。
- Produces: 可重复的自动化矩阵与隔离 home 人工验收记录。

- [ ] **Step 1: 增加九应用自动验收矩阵**

```rust
#[test]
fn all_apps_pass_external_change_contract() {
    for app in AppType::all() {
        let fixture = MatrixFixture::new(app.clone());
        fixture.seed_canonical_and_project().unwrap();
        fixture.external_change_managed_field().unwrap();
        assert_eq!(fixture.scan().unwrap().status, "pending_review");
        assert!(fixture.try_overwrite().is_err());
        fixture.defer().unwrap();
        assert!(fixture.try_overwrite().is_err());
        fixture.restore().unwrap();
        assert!(fixture.active_change().is_none());
        fixture.external_change_managed_field().unwrap();
        fixture.accept_known_fields().unwrap();
        assert!(fixture.canonical_matches_live());
        fixture.guarded_self_write().unwrap();
        assert!(fixture.active_change().is_none());
    }
}
```

矩阵为每个应用分别断言：managed 外改产生 pending、稍后仍阻塞、恢复只改 managed scope、接受进入正确 canonical owner、自写无弹窗、secret 不落库。OpenCode/OpenClaw/Hermes/Pi 额外断言未管理邻居不变；Claude Desktop 额外断言其他 profile 不变；Codex/Gemini 额外断言多文件 generation 不拆分。

- [ ] **Step 2: 增加写路径动作矩阵**

在同一测试文件逐项覆盖 Provider switch、active provider update/delete、MCP sync、startup/post-import sync、proxy takeover/hot switch/restore、本地 SQL import、backup restore、WebDAV download、S3 download。每项先制造一个 active change，再断言对应动作在首个 canonical/live mutation 前返回 `CONFIG_EXTERNAL_CHANGE_PENDING`。

增加跨应用矩阵：Universal Provider 同时更新 Claude/Codex/Gemini 时只有一个 operation ID 和一次 DB transaction；将请求顺序反转并发执行不死锁；第二个应用 preflight、live write、readback、managed hash 校验、DB commit 分别注入失败时，canonical/projection rows 保持旧值且先前应用 live 被补偿；补偿前插入外部新改动时该改动保留并形成 pending。单独调用 `assert_projection_writable` 后再外改，随后调用 multi-app API 必须在持锁 preflight 再次发现变化，证明 assert 不是写入许可。

- [ ] **Step 3: 补用户文档**

文档写明：为什么出现弹窗；字段 owner 的含义；接受、恢复、稍后的实际效果；invalid 的处理；累加/部分所有权不会接管哪些配置；进程提示不是审计结论；secret 只显示“已变化”；Pi 登录和当前模型仍由 Pi 管理。

- [ ] **Step 4: 新增隔离启动脚本**

脚本使用系统临时目录，不在仓库或真实 home 建隔离数据；Windows 同时覆盖 `LOCALAPPDATA` 与 `APPDATA`，确保 Claude Desktop 四文件和 Tauri Store 也隔离。使用独立 Tauri identifier，避免读到正式应用的 `app_paths.json`：

```js
import { mkdir, writeFile } from "node:fs/promises";
import { spawn } from "node:child_process";
import os from "node:os";
import path from "node:path";

const root = path.join(os.tmpdir(), "cc-switch-v3203-isolated");
const home = path.join(root, "home");
const localAppData = path.join(root, "local-app-data");
const appData = path.join(root, "app-data");
await Promise.all([
  mkdir(home, { recursive: true }),
  mkdir(localAppData, { recursive: true }),
  mkdir(appData, { recursive: true }),
]);

const configPath = path.join(root, "tauri-isolated.json");
await writeFile(
  configPath,
  JSON.stringify({ identifier: "com.ccswitch.desktop.dev-isolated" }),
  "utf8",
);

console.log(`CC Switch isolated root: ${root}`);
const command = process.platform === "win32" ? "pnpm.cmd" : "pnpm";
const child = spawn(command, ["tauri", "dev", "--config", configPath], {
  stdio: "inherit",
  env: {
    ...process.env,
    CC_SWITCH_TEST_HOME: home,
    LOCALAPPDATA: localAppData,
    APPDATA: appData,
    XDG_CONFIG_HOME: path.join(root, "xdg-config"),
    XDG_DATA_HOME: path.join(root, "xdg-data"),
    XDG_CACHE_HOME: path.join(root, "xdg-cache"),
  },
});
child.on("exit", (code) => process.exit(code ?? 1));
```

- [ ] **Step 5: 使用隔离 home 做九应用人工验收**

Run: `node scripts/dev-isolated.mjs`

在脚本输出的隔离目录中依次选择九个应用，每个应用执行一次 managed 外改并验证弹窗。Claude、Codex、Gemini、Grok Build 验证稍后阻塞切换；OpenCode、OpenClaw、Hermes 验证未管理邻居保留；Claude Desktop 验证其他 profile 保留；Pi 验证修改 `settings.json` 不触发、修改 managed `models.json.providers` 会触发。每个应用再验证一次接受和一次恢复，正式用户 home 不得出现文件时间变化。

再创建一个同时启用 Claude、Codex、Gemini 的隔离 Universal Provider：先外改 Gemini managed 字段并点击保存，确认三应用 live、parent revision、派生 child 和 current 均未变化；处理 pending 后再次保存，确认三应用在一次操作中同时更新且只增加一个 parent revision。自动化 failure injection 覆盖 live 写入、回读与 DB commit 补偿，人工验收不修改正式数据库制造故障。

- [ ] **Step 6: 运行针对性质量门**

Run: `node scripts/upstream-compat.mjs check --manifest docs/local-patches/manifest.json --upstream-ref <candidate-tag>`

Expected: `live-config-ownership` 的所有 upstream touchpoint 存在；任一触点被删除、重命名或出现 schema/IPC 变化时阻断并输出报告。

Run: `pnpm typecheck`

Run: `pnpm test:unit -- tests/components/ExternalConfigChangeDialog.test.tsx tests/integration/App.test.tsx`

Run: `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check`

Run: `cargo test --manifest-path src-tauri/Cargo.toml --test config_ownership_matrix -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml config_ownership --lib -- --test-threads=1`

Run: `git diff --check`

Expected: 全部通过；九个 `AppType` 都在矩阵中被执行，隔离目录与正式用户目录完全分离，diff 和日志扫描不含 fixture secret。
