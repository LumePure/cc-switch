# CC Switch 配置所有权与统一供应商规范

## 目标

CC Switch 以官方稳定版 `v3.20.3` 为产品基线，只维护能解决明确缺陷的本地补丁。live 配置文件是 canonical 数据的投影；外部修改必须先形成可审差异，得到用户确认后才能进入 canonical store。本规范的配置所有权与通用供应商范围同时覆盖 v3.20.3 的九个 `AppType`：Claude、Claude Desktop、Codex、Gemini、Grok Build、OpenCode、OpenClaw、Hermes、Pi，不以 Codex 或前三个应用作为正式范围。Skills 生命周期迁往 Skill Buddy，CC Switch 只保留外部管理所有权开关。

## 上游基线与已知现状

- 基线 tag：`v3.20.3`，commit `d695a2d77fd9081eafd3e9eedcbf2a97b3410928`。
- 开发工作树：`E:/YC/Project/自建工具/cc-switch-v3.20.3`，分支 `feat/v3.20.3-local-patches`。
- 上游 `ProviderService::switch_normal` 会在切换时读取 live，静默回填当前 provider，并自动学习 Claude/Codex common snippet。
- 上游已增强托管 Codex 的回滚，但普通独占模式仍会先提交 current，再写 live。
- 上游 `UniversalProvider` 已共享名称、Base URL、API Key 和元数据，模型只按 Claude/Codex/Gemini 分开，尚未覆盖全部九个应用及其协议、认证和字段例外。
- 标准文件监听无法跨平台稳定提供准确写入进程。必须确定 CC Switch 自写或外部写、应用、路径和字段 owner；进程名只作为有操作系统证据时的提示。

## 产品原则

1. 上游优先：保留官方 UI、适配器、代理、OAuth、会话、用量和发布结构。
2. 单向投影：切换时不再静默把 live 学回数据库。
3. 显式接管：外部修改执行“检测、解析、分类、预览、确认、导入或恢复”。
4. 写入门禁：待处理差异存在时，任何可能覆盖该应用 live 的动作必须停止。
5. 语义通用：endpoint、API Key、可共享 headers 和展示元数据只保存一次；模型、协议、认证映射差异和少量客户端例外保存在应用绑定。
6. 所有权明确：provider core、app model、app override、common、MCP、device、generated、unknown 不能互相静默覆盖。
7. 秘密不扩散：真实密钥不进入差异正文、日志、WebDAV canonical 文档或普通导出。
8. 稳定身份：canonical 实体使用稳定 ID；文件路径、provider 显示名和应用投影 ID 不是实体身份。
9. 九应用同一门禁：所有写路径使用同一 ownership 内核，不允许某个应用绕过检测、审查或恢复流程。
10. 可持续跟随上游：本地功能必须是可重放、可检测冲突、可重新验证的补丁层，不得实现为仅对当前 commit 有效的一次性脚本或手工替换。

“通用”表示同一业务含义只维护一份 canonical 值，不表示把 Claude、Codex 或任一客户端的原始键复制给其他客户端。适配器负责把通用意图映射成 JSON、TOML、YAML、`.env` 或 profile/library 结构；只有模型、协议选择、认证映射和适配器明确注册的少量字段进入应用覆盖。

## 上游兼容与补丁生命周期

- 当前官方 tag/commit 必须保存在结构化 baseline 文件，不从浮动 `main` 构建正式本地版。
- 每个本地补丁都必须在 manifest 记录目标、所有者、上游触点文件、本地模块、迁移和验证命令。
- 新上游 tag 到来时，先在隔离工作树生成触点差异报告，再重放补丁。报告中的删除、重命名、schema/IPC 变化和无法定位的触点是阻断项，不自动猜测合并。
- 本地业务逻辑优先放入新的聚焦模块、adapter/registry 和 transaction-aware DAO；上游文件只保留少量明确接线点，不复制整个上游模块。
- 禁止直改会被生成器、安装器或上游构建覆盖的产物；必须修改真实源码或生成源。
- 重放后必须通过编译/类型、数据库迁移、adapter contract、九应用 fixture、脱敏和隔离 home 验收，才能更新 baseline。

完整实施见 `docs/superpowers/plans/2026-09-18-upstream-compatible-patch-lifecycle.md`。

## 九应用配置边界

| AppType | live 配置面 | 写入模式 | CC Switch 管理边界 |
| --- | --- | --- | --- |
| Claude | JSON | 独占 | provider、模型和已登记 common；官方 OAuth/会话保持专属 |
| Claude Desktop | profile/library 专用流程 | 专用 | provider profile 投影；Desktop 原生状态和运行时缓存保持专属 |
| Codex | `auth.json`、`config.toml`、catalog、marker | 独占、多文件 | provider、模型、已登记 common 和生成标记；官方登录状态保持专属 |
| Gemini | `.env`、`settings.json` | 独占、多文件 | provider、模型和已登记 common；原生登录与运行时缓存保持专属 |
| Grok Build | TOML | 独占 | provider、模型和已登记 common；原生登录状态保持专属 |
| OpenCode | JSON | 累加 | 只修改 CC Switch 拥有的 provider 节点；保留其他 provider 和未知字段 |
| OpenClaw | JSON | 累加 | 只修改 CC Switch 拥有的 provider 节点；保留其他 provider 和未知字段 |
| Hermes | YAML | 累加 | 只修改 CC Switch 拥有的 provider 节点；保留其他 provider 和未知字段 |
| Pi | `models.json.providers` | 累加、受限 | 只管理 `models.json.providers`；登录、`settings.json` 和 current model 永远由 Pi 拥有 |

累加模式不是无条件 deep merge。每个适配器必须声明可写节点、保留节点、map 合并策略和删除语义；未声明路径归 `unknown`。Claude Desktop 和 Pi 即使没有与其他客户端相同的模型表单，也必须注册 adapter、ownership 和验收 fixture，不能退回绕过式写入。

## 字段所有权

| Owner | 典型内容 | 导入策略 |
| --- | --- | --- |
| `provider_core` | Base URL、API Key/密钥引用、可共享请求头、网站、备注、图标、共享运营元数据 | 用户确认后更新一次，重投影所有启用绑定 |
| `app_model` | 模型、角色模型、推理强度、context 声明 | 更新当前应用绑定 |
| `app_override` | 协议、认证映射、应用专属 headers/flags | 仅允许适配器注册的路径；不得存第二份 API Key |
| `common` | sandbox、approval、features、plugins、hooks 等工具公共设置 | 按业务语义更新 common profile，再由应用适配器映射；不复制原始键 |
| `mcp` | MCP 定义和应用绑定 | 进入 MCP SSOT，不进入 provider |
| `device` | 本机绝对路径、native pipe、runtime、通知程序、窗口偏好 | 只留本机，不进云同步 |
| `generated` | 投影 marker、catalog 路径、渲染辅助字段和 hash | 不允许反向持久化 |
| `unknown` | ownership registry 未声明字段 | 默认不导入，要求用户选择归属或放弃 |

同一路径被两个 owner 声明时返回冲突并停止生成。允许合并的 map 必须由适配器声明合并策略，不使用无条件 deep merge。官方 OAuth token、原生登录资料、运行时缓存、设备状态以及 Pi `settings.json`/current model 不允许被登记为 `provider_core` 或 `app_override`。

## 统一 live ownership 内核

内核只处理观察、判定、差异、决策、门禁和事务；文件格式和路径知识全部由九个应用适配器提供。每个 `LiveConfigAdapter` 必须声明：

- `managed_files`：该应用的文件/逻辑目标清单及是否允许缺失。
- `parse_snapshot`：把 live 文件集合解析为带来源路径的语义字段。
- `classify_fields`：将每个字段映射到唯一 `ConfigOwner`，未登记路径返回 `unknown`。
- `render_projection`：从 canonical 数据确定性生成目标文件集合。
- `merge_policy`：独占、累加或专用写入，以及 map 保留和删除规则。
- `allowed_override_paths`：应用绑定允许保存的协议、认证映射和少量例外路径。
- `self_write_match`：使用 operation ID、路径和预期 hash 判断 CC Switch 自写；不能仅按时间窗口吞掉事件。
- `redact`：对 API Key、token、cookie 和认证字段生成不可逆掩码。

适配器注册表在启动时必须恰好包含九个 `AppType`；缺失、重复或 ownership 路径冲突均阻止相关应用写入。`assert_projection_writable(state, &app)` 只用于不紧随写入的同步诊断；所有 Provider 切换、保存、删除、启动投影、common 应用、云端下载恢复、备份恢复和迁移写盘必须通过 `execute_write` 或 `execute_multi_app_write` 持锁到 live 回读与数据库提交完成，不能把诊断结果当作写入许可，也不能只依赖异步 watcher。

### 外部修改状态机

```text
clean
  -> observed
  -> pending_review
       -> accepted -> applying -> clean
       -> rejected -> restoring -> clean
       -> deferred -> pending_review
  -> invalid (解析失败，保持文件且禁止覆盖)
```

每个变化记录：应用、目标文件、上次投影 hash、磁盘 hash、检测时间、字段 diff、owner、敏感掩码、actor kind 和可选 process hint。`actor_kind` 只能是 `cc_switch` 或 `external`；没有操作系统证据时不得声称具体进程。多文件应用以同一观察批次生成一个 review，避免把一次 Codex 或 Gemini 更新拆成互相覆盖的多条决定。

CC Switch 自写使用 operation ID、目标路径和预期 hash 抑制 watcher 噪声；写后回读、解析并登记新投影。写后内容与预期不一致时转入 `pending_review` 或 `invalid`，不得更新“最后已知良好”hash。

## 弹窗行为

- 展示应用、文件、时间、字段分类和结构化前后值；秘密只显示掩码和“已变化”。
- `接受所选变更`：默认选中已知 owner，unknown 默认不选；事务写 canonical，再重新投影受影响绑定。
- `保持 CC Switch 配置`：使用已验证 canonical 投影覆盖 live，并保存恢复证据。
- `稍后处理`：不写任何文件，保留 pending；Provider 切换、恢复、云下载和相关保存动作返回明确阻塞错误。
- 应用重启后继续显示未处理记录，并能从配置管理页重新打开。
- 对 Pi 明确标注 `settings.json`、登录和 current model 不在 CC Switch 管理范围内，不能把这些差异作为可接受导入项。

## 通用供应商 v2

```rust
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

pub struct UniversalProviderCore {
    pub base_url: String,
    // 兼容阶段沿用上游字段；系统凭据引用在独立安全计划中迁移。
    pub api_key: String,
    pub request_headers: BTreeMap<String, String>,
    pub website_url: Option<String>,
    pub notes: Option<String>,
    pub icon: Option<String>,
    pub icon_color: Option<String>,
    pub operational_meta: UniversalProviderOperationalMeta,
}

pub struct UniversalProviderOperationalMeta {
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

pub struct UniversalAppBinding {
    pub enabled: bool,
    pub model: Option<serde_json::Value>,
    pub protocol: Option<String>,
    pub auth_binding: Option<AuthBinding>,
    pub overrides: serde_json::Value,
}
```

`bindings` 使用与 `AppType::as_str()` 一致的稳定应用 key：`claude`、`claude-desktop`、`codex`、`gemini`、`grokbuild`、`opencode`、`openclaw`、`hermes`、`pi`。后端遍历直接使用现有 `AppType::all()`，不增加另一份“全部应用”函数或枚举。`protocol` 和 `auth_binding` 只描述该应用的协议/认证来源，不保存 token、cookie 或第二份 API Key；空模型对 Claude Desktop 或 Pi 等受限绑定是合法值。适配器必须校验 binding 是否适用于对应应用。

### v1 完整迁移映射

旧 `UniversalProvider` 的全部顶层字段都必须有明确去向：

| v1 字段 | v2 去向 | 规则 |
| --- | --- | --- |
| `id/name/providerType` | v2 同名字段 | 原样保留 |
| `baseUrl/apiKey` | `common.baseUrl/common.apiKey` | 只保存一份 |
| `websiteUrl/notes/icon/iconColor` | `common` 同名展示字段 | 原样保留，迁移测试逐项断言 |
| `apps/models` | `bindings` | Claude/Codex/Gemini 原样迁移；其他六项建立禁用空 binding |
| `meta` | 按下表拆分 | 禁止整体复制到 core 或全部子 provider |
| `createdAt/sortIndex` | v2 同名字段 | 原样保留 |
| v2 新增 `common.requestHeaders` | 空 map | 不得从 `localProxyRequestOverrides.headers` 推断 |
| v2 新增 `revision/schemaVersion` | `0/2` | apply 成功后 revision 按 DAO 规则递增 |

`ProviderMeta` 按业务所有权逐字段拆分：

| v1 `meta` 字段 | 归属与迁移规则 |
| --- | --- |
| `custom_endpoints`、`usage_script`、`endpointAutoSelect`、`isPartner`、`partnerPromotionKey`、`costMultiplier`、`pricingModelSource`、`limitDailyUsd`、`limitMonthlyUsd` | 进入 `common.operationalMeta`，只保存一份 |
| `commonConfigEnabled` | 复制到 Claude/Codex/Gemini 三个旧 binding 的白名单 override，保持以后重新启用旧 binding 时的行为；不推断到其余六个新 binding |
| `claudeDesktopMode`、`claudeDesktopModelRoutes` | 只进入 `claude-desktop` binding |
| `apiFormat` | 进入兼容 adapter 的 binding `protocol`；旧数据同时影响多个兼容子 provider 时按原值分别复制，任一 adapter 不接受该值则阻止 apply |
| `apiKeyField` | 只进入 Claude binding override |
| `promptCacheRouting`、`codexFastMode`、`codexChatReasoning`、`impersonateClaudeCode`、`maxOutputTokens` | 只进入 Codex binding override |
| `isFullUrl`、`promptCacheKey`、`customUserAgent`、`localProxyRequestOverrides` | 只复制到声明支持该字段的旧 binding；无法由 adapter 白名单无损承接时阻止 apply。`localProxyRequestOverrides.headers` 不是公共 headers |
| `authBinding` | `provider_config` 复制到 Claude/Codex/Gemini 旧 binding，仍只引用各自 provider 配置；`managed_account` 必须保留为应用专属认证引用，只有能从现有派生 provider/账号记录证明唯一 `AppType` 时才迁入该 binding，否则阻止 apply |
| `githubAccountId` | 旧认证兼容字段；先与 `authBinding` 归一化。无法证明唯一目标应用或两者冲突时阻止 apply |
| `liveConfigManaged` | 运行时/生成状态，不进入 core 或 binding；dry-run 明示“由 live ownership 重新计算”，apply 后从实际投影登记 |
| `providerType` | 与顶层 `providerType` 相同则去重；不同时报告冲突并阻止 apply |
| 未被当前 `ProviderMeta` 类型识别的原始 JSON key | 归为 unresolved，阻止 apply，不能依赖 serde 静默忽略 |
| v1 根对象中未被 `UniversalProvider` 识别的顶层 key | 归为 unresolved，阻止 apply，保留原 settings blob |

迁移必须从原始 JSON 生成 dry-run 报告，逐项列出 `shared`、`binding(app)`、`runtime_recomputed` 和 `unresolved`，但秘密只显示掩码。只要存在 `unresolved`、认证目标不唯一、顶层/`meta.providerType` 冲突或 adapter 白名单拒绝项，apply 就返回 `UNIVERSAL_MIGRATION_BLOCKED`，原 settings blob 保持原字节。

迁移先 dry-run，再原子保存。用户显式启用其余六个 binding 后才能投影；迁移不能根据 URL、供应商名称或 endpoint 猜测协议、认证目标或新增应用启用状态。官方 OAuth/托管账号需要转成应用专属 provider 时只在用户确认后的独立流程处理，不自动进入 core。

生成的子 provider ID 保持 `universal-{app}-{id}`，兼容上游 UI、当前指针和已有引用。子 provider 是派生投影：公共字段只从 core 生成，模型、协议、认证映射和白名单参数只从 binding 生成。编辑派生子卡时，公共字段重定向到 UniversalProvider，不能形成第二份真相源。

官方 OAuth、应用原生登录、订阅 provider、运行时缓存和无法共享认证语义的 provider 保持应用专属。Pi 绑定只能投影 `models.json.providers`，不得读取或写入 Pi 登录、`settings.json` 或 current model。公共请求头先由 core 提供，binding 只能按适配器声明的 key 做覆盖或删除，禁止保存完整 headers 副本。

## Skills 边界

- CC Switch 增加设备级 `skillsExternalManagement`，默认关闭。
- 开启后禁止 CC Switch 的 Skills 写命令、启动迁移、Profile Skills 应用和云端 Skills 恢复。
- v3.20.3 已有的 `skills`、`skill_repos`、`skills_*` settings、Skills 目录和卸载备份保留，不自动迁移或删除。
- 旧 `feat/skills-v2` 的专家团、分类和 watcher 表不迁回 CC Switch；它们只作为 Skill Buddy 行为与迁移参考。
- Skill Buddy 研发在本规范对应的 CC Switch 验收后开始。

## 实施顺序

1. 建立 upstream baseline、local patch manifest、触点差异报告和升级门禁。
2. 外部 Skills 所有权开关移植到 v3.20.3。
3. 建立统一 live ownership 内核、九应用 adapter registry、持久化 pending review 和同步写入门禁。
4. 按“Claude；Codex；Gemini/Grok Build；OpenCode/OpenClaw/Hermes；Claude Desktop；Pi”批次实现适配器，但正式验收以九个应用全部通过为终点。
5. 实现 UniversalProvider v2、九应用 bindings、白名单覆盖和兼容迁移。
6. 持久化 switch journal 和普通切换补偿回滚。
7. 系统凭据引用、脱敏导出和秘密迁移。
8. WebDAV canonical snapshot、ETag compare-and-swap 与下载 dry-run。
9. 用户验收 CC Switch 后开始 Skill Buddy 专家团与分类研发。

## 验收标准

1. 九个 adapter 都在注册表中，每个 adapter 的 managed files、owner registry、renderer、merge policy、自写识别和脱敏 fixture 通过。
2. 分别外部编辑 Claude JSON、Claude Desktop profile/library、Codex 多文件、Gemini `.env`/`settings.json`、Grok TOML、OpenCode JSON、OpenClaw JSON、Hermes YAML、Pi `models.json.providers`，均产生对应应用的 pending diff，且确认前不修改数据库。
3. pending 存在时，切换、保存、删除、启动投影、common 应用、恢复和云下载均不能覆盖涉及的 live 目标；其他无冲突应用仍可操作。
4. 接受变更后按 owner 更新 canonical；拒绝后恢复确定性投影；稍后处理后可从配置管理页再次打开。
5. CC Switch 自写不产生外部变更弹窗；写后 hash 不匹配时不能伪装成自写成功。
6. 独占适配器只生成其管理范围；OpenCode/OpenClaw/Hermes/Pi 累加适配器保留非 CC Switch 节点和未知字段。
7. Pi 登录、`settings.json` 和 current model 在检测、接受、拒绝、迁移和同步中均不被写入。
8. 修改一次 Base URL、API Key 或公共 headers 后，九个已启用且支持该语义的 binding 都从同一 core 重投影；各应用模型、协议和 `auth_binding` 互不覆盖。
9. 未注册 app override 被拒绝；官方 OAuth、原生登录、订阅凭据和运行时缓存不迁入通用供应商。
10. 九个 renderer 对同一输入连续执行两次字节一致，第二次不写盘；多文件应用的投影作为一个事务成功或回滚。
11. 日志和 diff 不出现真实秘密；普通导出和云同步排除 UniversalProvider 的 `api_key`。系统凭据引用在独立安全阶段迁移。
12. 外部 Skills 模式不写用户 Skills，关闭开关本身不投影旧数据；旧 Skills V2 专家团数据不进入新 CC Switch 数据库。
13. v3.20.3 上游测试与本地九应用针对性测试通过；所有运行验证使用隔离 home。
14. v1 `baseUrl/apiKey/websiteUrl/notes/icon/iconColor/apps/models/createdAt/sortIndex` 逐项等值迁移；`meta` 每个已知字段出现在 dry-run 映射中，未知、冲突或无法确定应用归属的字段阻止 apply 且原 blob 不变。
15. 补丁 manifest 覆盖本地全部功能；用一个后续官方 tag/ref 运行升级 dry-run 时能生成触点报告，删除/重命名/schema/IPC 冲突会阻断而不是静默跳过。
16. 本地补丁在新基线工作树可按独立提交重放；通过上游测试和本地契约矩阵后才允许更新 baseline 文件。
