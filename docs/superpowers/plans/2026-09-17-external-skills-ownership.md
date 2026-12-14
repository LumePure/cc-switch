# 外部 Skills 所有权 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在 v3.20.3 上增加设备级外部 Skills 管理模式，使 CC Switch 停止所有 Skills 写入，同时继续负责模型与服务商配置。

**Architecture:** `settings.json` 保存设备级 ownership flag；所有 Skills 写路径在同一把状态锁内检查 flag。云同步在外部模式仅同步配置数据并保留本机 Skills 表与目录，前端不挂载旧 Skills 写页面。

**Tech Stack:** Rust、Tauri、SQLite backup/sync protocol、React、Vitest。

**Spec:** `docs/superpowers/specs/2026-09-17-config-ownership-and-universal-provider.md`

## Global Constraints

- 默认关闭，升级后行为不变。
- 开关切换不移动、删除、重建或投影 Skills。
- 外部模式保留 v3.20.3 上游已有的 Skills 元数据、仓库、目录和卸载备份；旧 Skills V2 专家团/分类数据留待 Skill Buddy 迁移。
- 实现保持为 settings/service/command/UI 的小型接线和契约测试，必须登记进 local patch manifest；禁止用仅针对 v3.20.3 行号或构建产物的一次性替换。
- 运行验证使用隔离 home。
- 不自动创建 Git commit；用户决定提交边界。

---

### Task 1: 设备设置与后端门禁

**Files:**
- Modify: `src-tauri/src/settings.rs`
- Modify: `src-tauri/src/services/skill.rs`
- Modify: `src-tauri/src/commands/skill.rs`
- Test: `src-tauri/src/services/skill.rs`

**Interfaces:**
- Produces: `get_skills_external_management()`、`ensure_internal_skill_management()` 和 Skills 状态锁。

- [ ] **Step 1: 写外部模式失败测试**

```rust
#[test]
fn external_management_keeps_files_and_rejects_mutations() {
    let fixture = SkillOwnershipFixture::external();
    let before = fixture.snapshot();
    assert!(SkillService::uninstall(&fixture.db, "local:kept").is_err());
    assert!(SkillService::toggle_app(&fixture.db, "local:kept", &AppType::Codex, true).is_err());
    assert_eq!(fixture.snapshot(), before);
}
```

- [ ] **Step 2: 增加设置字段**

`AppSettings.skills_external_management` 使用 `#[serde(default)]`，默认 false。`update_settings` 的文件写入和内存更新必须与 Settings 锁串行，并在 Skills 状态锁内切换 ownership。

- [ ] **Step 3: 覆盖写路径**

安装、卸载、更新、恢复、迁移、启停、ZIP、仓库增删、分类、扫描、专家团、update policy 及应用投影在真正写入前检查。网络下载可以在锁外进行，但下载完成后必须再次检查。

- [ ] **Step 4: 运行门禁测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml external_management --lib -- --test-threads=1`

Expected: PASS；读取列表仍可用，写操作返回稳定错误码。

### Task 2: 启动与 Profile 停写

**Files:**
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/services/profile.rs`
- Test: `src-tauri/src/services/profile.rs`

**Interfaces:**
- Consumes: ownership getter 和状态锁。
- Produces: 外部模式下无启动迁移、无 Profile Skills 投影。

- [ ] **Step 1: 写启动与 Profile 测试**

在隔离目录设置 migration pending 并启用外部模式，断言启动不导入；应用包含 Skills 快照的 Profile，断言 provider/MCP/prompt 继续处理，Skills 状态不变。

- [ ] **Step 2: 接入启动与运行检查**

启动时跳过默认 repo 初始化和 SSOT 迁移。

- [ ] **Step 3: 接入 Profile**

Profile 应用时过滤 Skills 段并记录普通信息日志，不把“主动跳过”作为失败 warning。

- [ ] **Step 4: 运行测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml profile --lib -- --test-threads=1`

Expected: PASS。

### Task 3: 数据库与云同步保留

**Files:**
- Modify: `src-tauri/src/database/backup.rs`
- Modify: `src-tauri/src/services/sync_protocol.rs`
- Modify: `src-tauri/src/services/webdav_sync.rs`
- Modify: `src-tauri/src/services/s3_sync.rs`
- Test: `src-tauri/src/database/backup.rs`
- Test: `src-tauri/src/services/sync_protocol.rs`

**Interfaces:**
- Produces: config-only snapshot protocol 和 Skills 表依赖顺序保留。

- [ ] **Step 1: 写恢复保留测试**

```rust
#[test]
fn external_mode_restore_keeps_local_skill_data_and_imports_remote_provider() {
    let local = fixture_with_skill("local-skill");
    let remote = fixture_with_provider("remote-provider");
    local.import_config_only_snapshot(&remote.export_sql_string_for_sync().unwrap()).unwrap();
    assert!(local.skill_exists("local-skill"));
    assert!(local.provider_exists("remote-provider"));
}
```

- [ ] **Step 2: 定义 Skills 表清单**

保留 `skills`、`skill_repos` 及 `skills_*` settings migration marker。旧 `feat/skills-v2` 的自定义表不加入 v3.20.3 schema，也不进入云同步。

- [ ] **Step 3: config-only manifest**

外部模式上传不读取 `skills.zip`，manifest 使用新协议版本并省略该 artifact。旧客户端必须因版本不兼容拒绝，不能把缺失 artifact 当作空目录。新客户端收到 config-only snapshot 时保留本机 Skills。

- [ ] **Step 4: 运行同步测试**

Run: `cargo test --manifest-path src-tauri/Cargo.toml sync_protocol --lib -- --test-threads=1`

Run: `cargo test --manifest-path src-tauri/Cargo.toml database::backup --lib -- --test-threads=1`

Expected: PASS；外部模式快照没有 Skills bytes。

### Task 4: 设置与只读提示界面

**Files:**
- Modify: `src/types.ts`
- Modify: `src/hooks/useSettingsForm.ts`
- Modify: `src/components/settings/SettingsPage.tsx`
- Create: `src/components/settings/SkillsManagementSettings.tsx`
- Create: `src/components/skills/ExternalSkillsNotice.tsx`
- Modify: `src/App.tsx`
- Modify: `src/components/DeepLinkImportDialog.tsx`
- Modify: `src/i18n/locales/{zh,zh-TW,en,ja}.json`
- Test: `tests/components/SettingsDialog.test.tsx`
- Test: `tests/integration/App.test.tsx`

**Interfaces:**
- Consumes: `skillsExternalManagement` 设置。
- Produces: ownership 开关、保存失败回滚、Skills 页面接管提示。

- [ ] **Step 1: 写组件测试**

验证即时保存、失败回滚、内部存储/同步/LLM 控件隐藏、Skills 和 Discovery 页面不挂载写组件、Skill deep link 导入按钮禁用。

- [ ] **Step 2: 实现设置行和提示页**

复用现有 ToggleRow、按钮和设置页层级。设置未加载时不挂载 Skills 页面；外部模式提供返回设置的入口，不声称已经迁移数据。

- [ ] **Step 3: 运行前端验证**

Run: `pnpm test:unit -- tests/components/SettingsDialog.test.tsx tests/integration/App.test.tsx`

Run: `pnpm typecheck`

Expected: PASS。

### Task 5: 隔离验收

**Files:**
- Create: `scripts/dev-isolated.mjs`
- Create: `src-tauri/tauri.dev.conf.json`
- Create: `docs/skills-external-management.md`

**Interfaces:**
- Produces: 用户验收清单和回退说明。

- [ ] **Step 1: 创建隔离启动器**

```js
const devHome = path.resolve('.dev-home')
const env = {
  ...process.env,
  CC_SWITCH_TEST_HOME: devHome,
  HERMES_HOME: path.join(devHome, '.hermes'),
  XDG_DATA_HOME: path.join(devHome, '.local', 'share'),
  OPENCODE_DB: path.join(devHome, '.local', 'share', 'opencode', 'opencode.db'),
  CODEX_SQLITE_HOME: path.join(devHome, '.codex'),
}
```

启动器创建所需目录，再调用 Tauri CLI 并传 `src-tauri/tauri.dev.conf.json`；不得修改进程外环境变量。

- [ ] **Step 2: 启动隔离应用**

Run: `node scripts/dev-isolated.mjs`

- [ ] **Step 3: 人工验收**

开启外部模式，核对现有测试 Skill 未变化；尝试安装/卸载/切换/恢复并确认拒绝；执行 Provider 切换确认正常；构造 config-only 云快照并确认 Skills 保留；关闭开关确认不会立即投影旧数据。

- [ ] **Step 4: 最终质量门**

先运行 `node scripts/upstream-compat.mjs check --manifest docs/local-patches/manifest.json --upstream-ref <candidate-tag>`，确认 `external-skills-ownership` 补丁的上游触点无未审冲突。

Run: `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check`

Run: `pnpm typecheck`

Run: `git diff --check`

Expected: 全部通过，正式 CC Switch 进程和用户 Skills 未被修改。
