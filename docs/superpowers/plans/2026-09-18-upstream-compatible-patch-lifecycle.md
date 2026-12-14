# 可持续跟随上游的本地补丁生命周期 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 把 CC Switch 本地功能做成可在后续官方稳定 tag 上审计、重放、阻断冲突并重新验证的长期补丁层。

**Architecture:** 用结构化 baseline 和 patch manifest 保存上游身份、本地补丁边界及契约测试。`upstream-compat.mjs` 只读比较已存在的 Git refs，生成 JSON/Markdown 报告并对删除、重命名、schema/IPC 变更和未审触点失败关闭；它不自动 fetch、merge、rebase 或解决冲突。

**Tech Stack:** Node.js ESM、Git 非交互命令、JSON Schema、Vitest、现有 Rust/TypeScript 质量门。

**Spec:** `docs/superpowers/specs/2026-09-17-config-ownership-and-universal-provider.md`

## Global Constraints

- 正式基线只能是已验证的官方稳定 tag + commit，不使用浮动 `main`。
- 兼容工具只读取 Git refs 和工作树；不访问用户配置，不修改分支，不自动解决冲突。
- 本地业务逻辑放在聚焦模块、adapter/registry 和 DAO；上游文件仅保留少量接线点。
- 禁止直改构建产物、安装目录或其他会被重生成的文件。
- manifest 是本地补丁清单，不是绕过编译和测试的白名单。
- 新 baseline 只在补丁重放、上游测试、本地契约和隔离验收全部通过后更新。
- 不自动创建 Git commit；用户决定提交边界。

---

### Task 1: 上游 baseline 与 patch manifest 契约

**Files:**
- Create: `docs/local-patches/upstream-baseline.json`
- Create: `docs/local-patches/manifest.json`
- Create: `docs/local-patches/manifest.schema.json`
- Create: `tests/scripts/upstreamCompatManifest.test.ts`

**Interfaces:**
- Produces: `UpstreamBaselineV1`、`LocalPatchManifestV1`、`LocalPatchEntryV1`。
- Consumes: 当前 `v3.20.3` tag 和 commit、三份功能计划。

- [ ] **Step 1: 写 manifest 结构失败测试**

```ts
it("requires every patch to declare upstream touchpoints and verification", () => {
  const manifest = loadFixture("missing-contracts.json");
  expect(() => validateManifest(manifest)).toThrow("PATCH_MANIFEST_INVALID");
});
```

- [ ] **Step 2: 定义 baseline 和 manifest schema**

`upstream-baseline.json` 固定保存 `schemaVersion/repository/tag/commit/verifiedAt`。`manifest.json` 的每个 patch 必须包含 `id/objective/owners/upstreamTouchpoints/localModules/migrations/verification/status`；`upstreamTouchpoints` 至少包含路径和触点用途，`verification` 必须是可执行的命令数组。

- [ ] **Step 3: 登记首批补丁**

至少登记 `external-skills-ownership`、`live-config-ownership`、`universal-provider-v2`。还未实现的 patch 使用 `planned`，不得伪造为 `verified`。

- [ ] **Step 4: 运行 schema 测试**

Run: `pnpm test:unit -- tests/scripts/upstreamCompatManifest.test.ts`

Expected: PASS；基线 tag/commit 和三个 patch 均有完整触点与验证命令。

### Task 2: 只读上游触点差异报告

**Files:**
- Create: `scripts/upstream-compat.mjs`
- Create: `scripts/lib/upstream-compat/manifest.mjs`
- Create: `scripts/lib/upstream-compat/git.mjs`
- Create: `scripts/lib/upstream-compat/report.mjs`
- Create: `tests/scripts/upstreamCompatCli.test.ts`

**Interfaces:**
- Produces: `check --manifest <path> --upstream-ref <ref> [--json <path>] [--markdown <path>]`。
- Consumes: Task 1 manifest、本地 Git object database 中已存在的 candidate ref。

- [ ] **Step 1: 写变更/删除/重命名触点测试**

```ts
it("blocks when a candidate deletes or renames a registered touchpoint", () => {
  const result = runCompatFixture("renamed-provider-service");
  expect(result.exitCode).toBe(2);
  expect(result.report.blockers[0].code).toBe("UPSTREAM_TOUCHPOINT_CHANGED");
});
```

- [ ] **Step 2: 实现非交互 Git 读取**

只使用 `git rev-parse --verify`、`git diff --name-status -M`、`git diff --numstat` 和 `git show <ref>:<path>`。ref 不存在返回 `UPSTREAM_REF_NOT_FOUND`；工具不自动 fetch、checkout、merge 或 rebase。

- [ ] **Step 3: 生成结构化报告**

报告包含 baseline/candidate、每个 patch 的 unchanged/changed/deleted/renamed touchpoints、schema/IPC 高风险路径、blockers、warnings 和必跑验证命令。任一 blocker 返回退出码 2，报告仍写完。

- [ ] **Step 4: 运行 CLI 测试**

Run: `pnpm test:unit -- tests/scripts/upstreamCompatCli.test.ts`

Expected: PASS；报告稳定排序，不包含凭据、用户 home 或未脱敏配置。

### Task 3: 本地模块边界和接线约束

**Files:**
- Modify: `docs/local-patches/manifest.json`
- Modify: `docs/superpowers/plans/2026-09-17-external-skills-ownership.md`
- Modify: `docs/superpowers/plans/2026-09-17-live-config-ownership.md`
- Modify: `docs/superpowers/plans/2026-09-17-universal-provider-overlays.md`
- Create: `tests/scripts/localPatchBoundaries.test.ts`

**Interfaces:**
- Produces: 可机检的 localModules/upstreamTouchpoints 双向覆盖。
- Consumes: 三份功能计划的 Files/Interfaces 清单。

- [ ] **Step 1: 写 manifest 与计划漏登测试**

```ts
it("rejects a local patch file that has no manifest owner", () => {
  expect(scanUnownedLocalModules()).toEqual([]);
});
```

- [ ] **Step 2: 固定实施边界**

ownership 核心位于 `services/config_ownership/`，Universal Provider v2 适配位于 `services/provider/universal/`，外部 Skills 所有权使用现有 settings/service/command 边界。上游大文件只允许模块导入、状态注入、permit 参数、IPC 注册和 UI 入口这类明确接线。

- [ ] **Step 3: 阻止不可维护形态**

边界测试检查每个新本地模块有 manifest owner 和 contract test；检查 manifest 不指向 `dist/`、`target/`、安装目录或其他生成产物。

- [ ] **Step 4: 运行边界测试**

Run: `pnpm test:unit -- tests/scripts/localPatchBoundaries.test.ts`

Expected: PASS；本地模块、上游接线和契约测试一一对应。

### Task 4: 新 tag 重放流程与验证记录

**Files:**
- Create: `docs/local-patches/UPGRADE.md`
- Create: `docs/local-patches/reports/.gitkeep`
- Modify: `docs/local-patches/upstream-baseline.json`
- Modify: `docs/local-patches/manifest.json`

**Interfaces:**
- Produces: 每次升级的 review checklist 和报告命名规则。
- Consumes: Task 2 JSON/Markdown 报告、实际 patch commit 序列。

- [ ] **Step 1: 编写升级步骤**

`UPGRADE.md` 固定流程：获取新 tag -> 验证 tag/commit -> 建隔离工作树 -> 运行 compat report -> 审查 blockers -> 按 patch commit 重放 -> 运行 manifest verification -> 隔离人工验收 -> 更新 baseline。禁止在旧脏工作树原地 merge 上游。

- [ ] **Step 2: 定义报告命名与内容**

报告使用 `<old-tag>-to-<new-tag>.json/.md`，记录 refs、触点变化、人工决策、重放 commit、测试结果和未解决项。不记录凭据、正式用户路径或 live 配置原文。

- [ ] **Step 3: 固定 baseline 更新门禁**

仅当 report blockers 为空、manifest 命令全部通过且用户验收完成时，才修改 `upstream-baseline.json`。失败的 candidate 报告可保留，但不改变已验证 baseline。

- [ ] **Step 4: 文档校验**

Run: `node scripts/upstream-compat.mjs validate-manifest --manifest docs/local-patches/manifest.json`

Expected: PASS；UPGRADE 流程与 manifest/baseline schema 一致。

### Task 5: 升级回归门和最终验收

**Files:**
- Create: `tests/scripts/upstreamUpgradeWorkflow.test.ts`
- Modify: `package.json`
- Modify: `docs/local-patches/UPGRADE.md`

**Interfaces:**
- Produces: `pnpm upstream:check -- --upstream-ref <candidate-tag>` 和升级工作流回归测试。
- Consumes: Tasks 1-4 的 baseline、manifest、CLI 和升级文档。

- [ ] **Step 1: 模拟上游升级失败与成功**

在系统临时目录创建小型 Git fixture，分别模拟未变触点、触点修改、删除、重命名和不存在 candidate ref。测试结束清理临时目录，不在仓库生成 fixture Git 对象。

- [ ] **Step 2: 增加统一命令**

`package.json` 增加 `upstream:check`，只调用已测试的 `scripts/upstream-compat.mjs check`，不包含 fetch/merge/rebase。

- [ ] **Step 3: 运行工作流测试**

Run: `pnpm test:unit -- tests/scripts/upstreamCompatManifest.test.ts tests/scripts/upstreamCompatCli.test.ts tests/scripts/localPatchBoundaries.test.ts tests/scripts/upstreamUpgradeWorkflow.test.ts`

Expected: PASS；冲突失败关闭，无冲突报告稳定，命令不修改 Git refs 或工作树。

- [ ] **Step 4: 运行本地补丁验证集**

Run: `pnpm typecheck`

Run: `cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check`

Run: `cargo test --manifest-path src-tauri/Cargo.toml`

Run: `pnpm test:unit`

Run: `git diff --check`

Expected: 全部通过；升级报告、重放 commit 和验证结果齐全后，才允许标记 candidate baseline 可用。
