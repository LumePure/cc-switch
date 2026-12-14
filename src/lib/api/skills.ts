import { invoke } from "@tauri-apps/api/core";

import type { AppId } from "@/lib/api/types";

export type AppType =
  | "claude"
  | "claude-desktop"
  | "codex"
  | "gemini"
  | "grokbuild"
  | "opencode"
  | "openclaw"
  | "hermes";

/** Skill 应用启用状态 */
export interface SkillApps {
  claude: boolean;
  "claude-desktop"?: boolean;
  codex: boolean;
  gemini: boolean;
  grokbuild?: boolean;
  opencode: boolean;
  openclaw: boolean;
  hermes: boolean;
}

/** 已安装的 Skill（v3.10.0+ 统一结构） */
export interface InstalledSkill {
  id: string;
  name: string;
  description?: string;
  directory: string;
  repoOwner?: string;
  repoName?: string;
  repoBranch?: string;
  readmeUrl?: string;
  apps: SkillApps;
  installedAt: number;
  contentHash?: string;
  updatedAt: number;
}

export interface SkillUninstallResult {
  backupPath?: string;
}

export interface SkillBackupEntry {
  backupId: string;
  backupPath: string;
  createdAt: number;
  skill: InstalledSkill;
}

/** 可发现的 Skill（来自仓库） */
export interface DiscoverableSkill {
  key: string;
  name: string;
  description: string;
  directory: string;
  readmeUrl?: string;
  repoOwner: string;
  repoName: string;
  repoBranch: string;
}

/** 未管理的 Skill（用于导入） */
export interface UnmanagedSkill {
  directory: string;
  name: string;
  description?: string;
  foundIn: string[];
  path: string;
}

/** 导入已有 Skill 时提交的应用启用状态 */
export interface ImportSkillSelection {
  directory: string;
  apps: SkillApps;
}

/** 技能对象（兼容旧 API） */
export interface Skill {
  key: string;
  name: string;
  description: string;
  directory: string;
  readmeUrl?: string;
  installed: boolean;
  repoOwner?: string;
  repoName?: string;
  repoBranch?: string;
}

/** Skill 更新信息 */
export interface SkillUpdateInfo {
  id: string;
  name: string;
  currentHash?: string;
  remoteHash: string;
  analysis?: SkillUpdateAnalysis;
  policy: SkillUpdatePolicy;
}

export type SkillUpdatePolicyMode = "review" | "auto" | "pinned" | "ignore";

export interface SkillUpdatePolicy {
  skillId: string;
  mode: SkillUpdatePolicyMode;
  pinnedRef?: string;
  ignoredHash?: string;
  trusted: boolean;
  updatedAt: number;
}

export interface SkillFileChange {
  path: string;
  kind: "added" | "modified" | "removed" | "renamed";
  previousPath?: string;
}

export interface SkillUpdateAnalysis {
  fileChanges: SkillFileChange[];
  localRiskSummary: SkillRiskSummary;
  remoteRiskSummary: SkillRiskSummary;
  remoteRiskFindings: SkillRiskFinding[];
  highRiskDelta: number;
}

/** 存储位置迁移结果 */
export interface MigrationResult {
  migratedCount: number;
  skippedCount: number;
  errors: string[];
}

/** skills.sh 可发现的技能 */
export interface SkillsShDiscoverableSkill {
  key: string;
  name: string;
  directory: string;
  repoOwner: string;
  repoName: string;
  repoBranch: string;
  installs: number;
  readmeUrl?: string;
}

/** skills.sh 搜索结果 */
export interface SkillsShSearchResult {
  skills: SkillsShDiscoverableSkill[];
  totalCount: number;
  query: string;
}

/** 仓库配置 */
export interface SkillRepo {
  owner: string;
  name: string;
  branch: string;
  enabled: boolean;
}

export interface SkillChange {
  kind: "added" | "modified" | "removed" | "renamed" | "lock_updated";
  skill?: string;
  previousSkill?: string;
  changedFiles: string[];
}

export interface SkillChangeBatchSummary {
  id: string;
  status: "ready" | "review" | "failed";
  changes: SkillChange[];
  firstEventAt: number;
  lastEventAt: number;
  readyAt?: number;
}

export const SKILL_CHANGE_READY_EVENT = "skills-change-batch-ready";

export interface SkillScanConfig {
  enabled: boolean;
  appType: AppType;
  providerId: string;
  modelId: string;
  protocol: "openai_chat";
  inputPricePerMillion?: string;
  updatedAt: number;
}

export interface SkillScanProviderOption {
  appType: AppType;
  providerId: string;
  providerName: string;
  defaultModel?: string;
  declaredApiFormat?: string;
  hasBaseUrl: boolean;
  hasApiKey: boolean;
  recommendedForOpenaiChat: boolean;
}

export interface SkillScanProviderSummary {
  appType: AppType;
  providerId: string;
  providerName: string;
  modelId: string;
  protocol: "openai_chat";
}

export interface SkillScanFile {
  path: string;
  skillDirectory: string;
  mode: "summary" | "full";
  bytes: number;
  chars: number;
  sha256: string;
}

export interface SkippedSkillScanFile {
  path: string;
  reason: string;
}

export interface SkillScanInputSummary {
  directory: string;
  sourceKey: string;
  changeKinds: string[];
  removed: boolean;
  contentHash?: string;
  cachedSummary: boolean;
}

export interface SkillRiskFinding {
  skillDirectory: string;
  path: string;
  severity: "high" | "medium" | "low";
  category:
    | "script"
    | "binary"
    | "network"
    | "environment"
    | "credential"
    | "dangerous-command";
  indicator: string;
}

export interface SkillRiskSummary {
  high: number;
  medium: number;
  low: number;
}

export interface SkillScanPreflight {
  batchId: string;
  provider: SkillScanProviderSummary;
  manifestHash: string;
  files: SkillScanFile[];
  skippedFiles: SkippedSkillScanFile[];
  skills: SkillScanInputSummary[];
  inputChars: number;
  estimatedInputTokens: number;
  estimatedUncachedInputTokens: number;
  estimatedSavedTokens: number;
  cachedSkillCount: number;
  riskSummary: SkillRiskSummary;
  riskFindings: SkillRiskFinding[];
  inputPricePerMillion?: string;
  estimatedInputCost?: string;
}

export interface ScannedSkillSummary {
  directory: string;
  name: string;
  summary: string;
  capabilities: string[];
  sourceKey: string;
}

export interface ExpertTeamSuggestion {
  id: string;
  kind: "upstream" | "virtual";
  upstreamKey?: string;
  skillName?: string;
  name: string;
  description: string;
  categories?: string[];
  memberDirectories: string[];
  reason: string;
  changesSkillDirectories: boolean;
}

export interface SkillScanReview {
  batchId: string;
  status: "review";
  provider: SkillScanProviderSummary;
  manifestHash: string;
  files: SkillScanFile[];
  inputChars: number;
  estimatedInputTokens: number;
  estimatedInputCost?: string;
  riskSummary: SkillRiskSummary;
  riskFindings: SkillRiskFinding[];
  skills: ScannedSkillSummary[];
  teams: ExpertTeamSuggestion[];
  reconciledVirtualTeamIds?: string[];
  completedAt: number;
}

export interface SkillExpertTeamMember {
  skillDirectory: string;
  skillName: string;
  description: string;
  sourceKey?: string;
  instructionPath?: string;
  capabilities: string[];
}

/** Stable CC Switch-only category ids. AI may only choose from this taxonomy. */
export const SKILL_CATEGORY_IDS = [
  "office-suite",
  "general-productivity",
  "engineering",
  "devops-cloud",
  "data-ai",
  "product-design",
  "research-knowledge",
  "content",
  "marketing",
  "sales",
  "operations",
  "finance",
] as const;

export const EXPERT_TEAM_CATEGORY_IDS = SKILL_CATEGORY_IDS;
export type SkillCategoryId = (typeof SKILL_CATEGORY_IDS)[number];

export interface SkillCategoryDefinition {
  id: SkillCategoryId;
  description: string;
  examples: string[];
  excludes: string[];
}

export interface SkillClassification {
  entityKind: "skill" | "expert_team";
  entityId: string;
  primaryCategory?: SkillCategoryId;
  secondaryCategories: SkillCategoryId[];
  platformTags: string[];
  capabilityTags: string[];
  status: "unclassified" | "classified" | "stale";
  source: "none" | "ai" | "manual" | "rule";
  confidence?: number;
  reason?: string;
  locked: boolean;
  taxonomyVersion: number;
  contentHash?: string;
  classifiedAt?: number;
  updatedAt: number;
}

export interface SaveSkillClassificationRequest {
  entityKind: "skill" | "expert_team";
  entityId: string;
  primaryCategory: SkillCategoryId;
  secondaryCategories: SkillCategoryId[];
  platformTags: string[];
  capabilityTags: string[];
  locked: boolean;
}

export interface ClassifySkillEntitiesRequest {
  teamIds: string[];
  skillDirectories: string[];
  includeTeamMembers: boolean;
  force: boolean;
}

export interface ClassifySkillEntitiesResult {
  provider: SkillScanProviderSummary;
  classifications: SkillClassification[];
}

export interface SkillExpertTeam {
  id: string;
  name: string;
  description: string;
  categories: string[];
  classification: SkillClassification;
  kind: "upstream" | "virtual";
  upstreamKey?: string;
  projectionDirectory?: string;
  status: "active" | "archived";
  members: SkillExpertTeamMember[];
  insights: SkillExpertTeamInsights;
  updatedAt: number;
}

export interface SkillExpertTeamHealthIssue {
  code: string;
  severity: "error" | "warning";
  skillDirectory?: string;
}

export interface SkillExpertTeamContextBudget {
  catalogTokens: number;
  allMemberTokens: number;
  routedPeakTokens: number;
  estimatedSavedTokens: number;
}

export interface SkillExpertTeamRoute {
  skillDirectory: string;
  skillName: string;
  description: string;
  capabilities: string[];
  instructionPath: string;
  estimatedTokens: number;
  available: boolean;
}

export interface SkillExpertTeamInsights {
  healthStatus: "healthy" | "warning" | "error";
  healthIssues: SkillExpertTeamHealthIssue[];
  contextBudget: SkillExpertTeamContextBudget;
  routes: SkillExpertTeamRoute[];
}

export interface UpdateSkillExpertTeamRequest {
  teamId: string;
  name: string;
  description: string;
  memberDirectories?: string[];
}

export interface MergeSkillExpertTeamsRequest {
  teamIds: string[];
  name: string;
  description: string;
}

export interface SplitSkillExpertTeamRequest {
  teamId: string;
  memberDirectories: string[];
  name: string;
  description: string;
}

export interface SkillExpertTeamRevision {
  revision: number;
  operation: "edit" | "merge" | "split" | "archive" | "restore" | "rebuild";
  createdAt: number;
}

export interface ApplySkillExpertTeamsResult {
  teams: SkillExpertTeam[];
  projectionDirectories: string[];
  backupPaths: string[];
}

// ========== API ==========

export const skillsApi = {
  // ========== 统一管理 API (v3.10.0+) ==========

  /** 获取所有已安装的 Skills */
  async getInstalled(): Promise<InstalledSkill[]> {
    return await invoke("get_installed_skills");
  },

  /** 获取可恢复的 Skill 备份列表 */
  async getBackups(): Promise<SkillBackupEntry[]> {
    return await invoke("get_skill_backups");
  },

  /** 删除 Skill 备份 */
  async deleteBackup(backupId: string): Promise<boolean> {
    return await invoke("delete_skill_backup", { backupId });
  },

  /** 安装 Skill（统一安装） */
  async installUnified(
    skill: DiscoverableSkill,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await invoke("install_skill_unified", { skill, currentApp });
  },

  /** 卸载 Skill（统一卸载） */
  async uninstallUnified(id: string): Promise<SkillUninstallResult> {
    return await invoke("uninstall_skill_unified", { id });
  },

  /** 从备份恢复 Skill */
  async restoreBackup(
    backupId: string,
    currentApp: AppId,
  ): Promise<InstalledSkill> {
    return await invoke("restore_skill_backup", { backupId, currentApp });
  },

  /** 切换 Skill 的应用启用状态 */
  async toggleApp(id: string, app: AppId, enabled: boolean): Promise<boolean> {
    return await invoke("toggle_skill_app", { id, app, enabled });
  },

  /** 扫描未管理的 Skills */
  async scanUnmanaged(): Promise<UnmanagedSkill[]> {
    return await invoke("scan_unmanaged_skills");
  },

  /** 从应用目录导入 Skills */
  async importFromApps(
    imports: ImportSkillSelection[],
  ): Promise<InstalledSkill[]> {
    return await invoke("import_skills_from_apps", { imports });
  },

  /** 发现可安装的 Skills（从仓库获取） */
  async discoverAvailable(): Promise<DiscoverableSkill[]> {
    return await invoke("discover_available_skills");
  },

  /** 检查 Skills 更新 */
  async checkUpdates(): Promise<SkillUpdateInfo[]> {
    return await invoke("check_skill_updates");
  },

  /** 更新单个 Skill */
  async updateSkill(id: string): Promise<InstalledSkill> {
    return await invoke("update_skill", { id });
  },

  async getUpdatePolicy(skillId: string): Promise<SkillUpdatePolicy> {
    return await invoke("get_skill_update_policy", { skillId });
  },

  async saveUpdatePolicy(
    policy: SkillUpdatePolicy,
  ): Promise<SkillUpdatePolicy> {
    return await invoke("save_skill_update_policy", { policy });
  },

  /** 迁移 Skill 存储位置 */
  async migrateStorage(
    target: "cc_switch" | "unified",
  ): Promise<MigrationResult> {
    return await invoke("migrate_skill_storage", { target });
  },

  /** 搜索 skills.sh 公共目录 */
  async searchSkillsSh(
    query: string,
    limit: number,
    offset: number,
  ): Promise<SkillsShSearchResult> {
    return await invoke("search_skills_sh", { query, limit, offset });
  },

  /** 获取已经稳定、等待用户处理的外部 Skills 变化批次。 */
  async getPendingChangeBatches(): Promise<SkillChangeBatchSummary[]> {
    return await invoke("get_pending_skill_change_batches");
  },

  /** 忽略一个外部 Skills 变化批次。 */
  async dismissChangeBatch(id: string): Promise<void> {
    return await invoke("dismiss_skill_change_batch", { id });
  },

  /** 获取 LLM 扫描配置（不包含 API Key）。 */
  async getScanConfig(): Promise<SkillScanConfig | null> {
    return await invoke("get_skill_scan_config");
  },

  /** 保存 LLM 扫描配置；Provider 凭据仍由后端引用。 */
  async saveScanConfig(config: SkillScanConfig): Promise<SkillScanConfig> {
    return await invoke("save_skill_scan_config", { config });
  },

  /** 获取可用于扫描的 Provider 摘要，不返回 Provider 配置或凭据。 */
  async listScanProviderOptions(): Promise<SkillScanProviderOption[]> {
    return await invoke("list_skill_scan_provider_options");
  },

  /** 本地生成将发送给 LLM 的精确文件清单和费用估算。 */
  async previewChangeScan(batchId: string): Promise<SkillScanPreflight> {
    return await invoke("preview_skill_change_scan", { batchId });
  },

  /** 在清单哈希仍一致时执行扫描。 */
  async scanChangeBatch(
    batchId: string,
    expectedManifestHash: string,
  ): Promise<SkillScanReview> {
    return await invoke("scan_skill_change_batch", {
      batchId,
      expectedManifestHash,
    });
  },

  /** 获取已持久化的扫描审核结果。 */
  async getScanReview(batchId: string): Promise<SkillScanReview | null> {
    return await invoke("get_skill_scan_review", { batchId });
  },

  /** 获取 CC Switch 中已确认的专家团。 */
  async getExpertTeams(): Promise<SkillExpertTeam[]> {
    return await invoke("get_skill_expert_teams");
  },

  /** 获取可加入虚拟专家团的单 Skill。 */
  async getExpertMemberCandidates(): Promise<SkillExpertTeamMember[]> {
    return await invoke("get_skill_expert_member_candidates");
  },

  /** 修改专家团元数据；虚拟团还可调整成员。 */
  async updateExpertTeam(
    request: UpdateSkillExpertTeamRequest,
  ): Promise<SkillExpertTeam> {
    return await invoke("update_skill_expert_team", { request });
  },

  /** 合并两个或更多虚拟专家团。 */
  async mergeExpertTeams(
    request: MergeSkillExpertTeamsRequest,
  ): Promise<SkillExpertTeam> {
    return await invoke("merge_skill_expert_teams", { request });
  },

  /** 从虚拟专家团拆出一个新团队。 */
  async splitExpertTeam(
    request: SplitSkillExpertTeamRequest,
  ): Promise<SkillExpertTeam[]> {
    return await invoke("split_skill_expert_team", { request });
  },

  /** 归档虚拟专家团。 */
  async archiveExpertTeam(teamId: string): Promise<boolean> {
    return await invoke("archive_skill_expert_team", { teamId });
  },

  /** 获取专家团修订历史。 */
  async getExpertTeamRevisions(
    teamId: string,
  ): Promise<SkillExpertTeamRevision[]> {
    return await invoke("get_skill_expert_team_revisions", { teamId });
  },

  /** 恢复专家团历史版本。 */
  async restoreExpertTeamRevision(
    teamId: string,
    revision: number,
  ): Promise<SkillExpertTeam> {
    return await invoke("restore_skill_expert_team_revision", {
      teamId,
      revision,
    });
  },

  /** 从仓库重新构建上游专家团。 */
  async rebuildExpertTeam(teamId: string): Promise<SkillExpertTeam> {
    return await invoke("rebuild_skill_expert_team", { teamId });
  },

  /** 应用扫描审核中选定的专家团。 */
  async applyExpertTeams(
    batchId: string,
    selectedTeamIds: string[],
  ): Promise<ApplySkillExpertTeamsResult> {
    return await invoke("apply_skill_expert_teams", {
      request: { batchId, selectedTeamIds },
    });
  },

  /** 获取分类定义。 */
  async getCategoryDefinitions(): Promise<SkillCategoryDefinition[]> {
    return await invoke("get_skill_category_definitions");
  },

  /** 获取所有单 Skill 与专家团分类。 */
  async getClassifications(): Promise<SkillClassification[]> {
    return await invoke("get_skill_classifications");
  },

  /** 手工保存分类，并可同时锁定。 */
  async saveClassification(
    request: SaveSkillClassificationRequest,
  ): Promise<SkillClassification> {
    return await invoke("save_skill_classification", { request });
  },

  /** 使用复用的 Claude/Codex Provider 对选中实体批量分类。 */
  async classifyEntities(
    request: ClassifySkillEntitiesRequest,
  ): Promise<ClassifySkillEntitiesResult> {
    return await invoke("classify_skill_entities", { request });
  },

  // ========== 兼容旧 API ==========

  /** 获取技能列表（兼容旧 API） */
  async getAll(app: AppId = "claude"): Promise<Skill[]> {
    if (app === "claude") {
      return await invoke("get_skills");
    }
    return await invoke("get_skills_for_app", { app });
  },

  /** 安装技能（兼容旧 API） */
  async install(directory: string, app: AppId = "claude"): Promise<boolean> {
    if (app === "claude") {
      return await invoke("install_skill", { directory });
    }
    return await invoke("install_skill_for_app", { app, directory });
  },

  /** 卸载技能（兼容旧 API） */
  async uninstall(
    directory: string,
    app: AppId = "claude",
  ): Promise<SkillUninstallResult> {
    if (app === "claude") {
      return await invoke("uninstall_skill", { directory });
    }
    return await invoke("uninstall_skill_for_app", { app, directory });
  },

  // ========== 仓库管理 ==========

  /** 获取仓库列表 */
  async getRepos(): Promise<SkillRepo[]> {
    return await invoke("get_skill_repos");
  },

  /** 添加仓库 */
  async addRepo(repo: SkillRepo): Promise<boolean> {
    return await invoke("add_skill_repo", { repo });
  },

  /** 删除仓库 */
  async removeRepo(owner: string, name: string): Promise<boolean> {
    return await invoke("remove_skill_repo", { owner, name });
  },

  // ========== ZIP 安装 ==========

  /** 打开 ZIP 文件选择对话框 */
  async openZipFileDialog(): Promise<string | null> {
    return await invoke("open_zip_file_dialog");
  },

  /** 从 ZIP 文件安装 Skills */
  async installFromZip(
    filePath: string,
    currentApp: AppId,
  ): Promise<InstalledSkill[]> {
    return await invoke("install_skills_from_zip", { filePath, currentApp });
  },
};
