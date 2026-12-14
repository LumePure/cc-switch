import React, { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Sparkles,
  Trash2,
  ExternalLink,
  RefreshCw,
  Loader2,
  Search,
  UsersRound,
  BrainCircuit,
  Tags,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { Badge } from "@/components/ui/badge";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { TooltipProvider } from "@/components/ui/tooltip";
import {
  type ImportSkillSelection,
  type SkillBackupEntry,
  useDeleteSkillBackup,
  useInstalledSkills,
  useSkillBackups,
  useRestoreSkillBackup,
  useBulkToggleSkillApp,
  useToggleSkillApp,
  useUninstallSkill,
  useScanUnmanagedSkills,
  useImportSkillsFromApps,
  useInstallSkillsFromZip,
  useCheckSkillUpdates,
  useUpdateSkill,
  usePendingSkillChangeBatches,
  useClassifySkillEntities,
  useSkillCategoryDefinitions,
  useSkillClassifications,
  type InstalledSkill,
  type SkillChangeBatchSummary,
  type SkillUpdateInfo,
} from "@/hooks/useSkills";
import type { SkillCategoryId, SkillClassification } from "@/lib/api/skills";
import type { AppId } from "@/lib/api/types";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import { settingsApi, skillsApi } from "@/lib/api";
import { toast } from "sonner";
import { SKILLS_APP_IDS } from "@/config/appConfig";
import { AppCountBar } from "@/components/common/AppCountBar";
import { AppToggleGroup } from "@/components/common/AppToggleGroup";
import { ListItemRow } from "@/components/common/ListItemRow";
import { ManagementListSearch } from "@/components/common/ManagementListSearch";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { ExpertTeamsPanel } from "@/components/skills/ExpertTeamsPanel";
import { SkillsScanDialog } from "@/components/skills/SkillsScanDialog";
import { SkillUpdateReviewDialog } from "@/components/skills/SkillUpdateReviewDialog";
import {
  SkillClassificationDialog,
  type SkillClassificationTarget,
} from "@/components/skills/SkillClassificationDialog";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

interface UnifiedSkillsPanelProps {
  onOpenDiscovery: () => void;
  currentApp: AppId;
}

type SkillClassificationFilter =
  | "all"
  | "unclassified"
  | "classified"
  | SkillCategoryId;

export interface UnifiedSkillsPanelHandle {
  openDiscovery: () => void;
  openImport: () => void;
  openInstallFromZip: () => void;
  openRestoreFromBackup: () => void;
  checkUpdates: () => void;
}

function formatSkillBackupDate(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  return Number.isNaN(date.getTime())
    ? String(unixSeconds)
    : date.toLocaleString();
}

const UnifiedSkillsPanel = React.forwardRef<
  UnifiedSkillsPanelHandle,
  UnifiedSkillsPanelProps
>(({ onOpenDiscovery, currentApp }, ref) => {
  const { t } = useTranslation();
  const [confirmDialog, setConfirmDialog] = useState<{
    isOpen: boolean;
    title: string;
    message: string;
    confirmText?: string;
    variant?: "destructive" | "info";
    onConfirm: () => void;
  } | null>(null);
  const [importDialogOpen, setImportDialogOpen] = useState(false);
  const [restoreDialogOpen, setRestoreDialogOpen] = useState(false);
  const [scanBatch, setScanBatch] = useState<SkillChangeBatchSummary | null>(
    null,
  );
  const [activeView, setActiveView] = useState<"installed" | "experts">(
    "installed",
  );
  const [skillClassificationFilter, setSkillClassificationFilter] =
    useState<SkillClassificationFilter>("all");
  const [classificationTarget, setClassificationTarget] =
    useState<SkillClassificationTarget | null>(null);
  const [updateReview, setUpdateReview] = useState<SkillUpdateInfo | null>(
    null,
  );
  const [searchQuery, setSearchQuery] = useState("");

  const { data: skills, isLoading } = useInstalledSkills();
  const {
    data: pendingChangeBatches = [],
    refetch: refetchPendingChangeBatches,
  } = usePendingSkillChangeBatches();
  const {
    data: skillBackups = [],
    refetch: refetchSkillBackups,
    isFetching: isFetchingSkillBackups,
  } = useSkillBackups();
  const deleteBackupMutation = useDeleteSkillBackup();
  const toggleAppMutation = useToggleSkillApp();
  const bulkToggleAppMutation = useBulkToggleSkillApp();
  const uninstallMutation = useUninstallSkill();
  const restoreBackupMutation = useRestoreSkillBackup();
  // enabled: true —— 进入 Skill 页面时自动静默扫描一次（绿点提示来源）
  const { data: unmanagedSkills, refetch: scanUnmanaged } =
    useScanUnmanagedSkills({ enabled: true });
  const importMutation = useImportSkillsFromApps();
  const installFromZipMutation = useInstallSkillsFromZip();
  const {
    data: skillUpdates,
    refetch: checkUpdates,
    isFetching: isCheckingUpdates,
  } = useCheckSkillUpdates();
  const updateSkillMutation = useUpdateSkill();
  const { data: categoryDefinitions = [] } = useSkillCategoryDefinitions();
  const { data: classifications = [] } = useSkillClassifications();
  const classifyMutation = useClassifySkillEntities();
  const [isUpdatingAll, setIsUpdatingAll] = useState(false);

  const interactionBlocked =
    toggleAppMutation.isPending ||
    bulkToggleAppMutation.isPending ||
    uninstallMutation.isPending ||
    restoreBackupMutation.isPending ||
    deleteBackupMutation.isPending ||
    importMutation.isPending ||
    installFromZipMutation.isPending ||
    updateSkillMutation.isPending ||
    isUpdatingAll ||
    isCheckingUpdates;

  const skillClassifications = useMemo(() => {
    const map = new Map<string, SkillClassification>();
    for (const classification of classifications) {
      if (classification.entityKind === "skill") {
        map.set(classification.entityId, classification);
      }
    }
    return map;
  }, [classifications]);

  const visibleSkills = useMemo(() => {
    if (!skills || skillClassificationFilter === "all") return skills ?? [];
    return skills.filter((skill) => {
      const classification = skillClassifications.get(skill.directory);
      const isClassified = classification?.status === "classified";
      if (skillClassificationFilter === "classified") return isClassified;
      if (skillClassificationFilter === "unclassified") return !isClassified;
      return (
        isClassified &&
        (classification.primaryCategory === skillClassificationFilter ||
          classification.secondaryCategories.includes(
            skillClassificationFilter,
          ))
      );
    });
  }, [skillClassificationFilter, skillClassifications, skills]);

  const filteredSkills = useMemo(() => {
    const query = searchQuery.trim().toLocaleLowerCase();
    if (!query) return visibleSkills;

    return visibleSkills.filter((skill) => {
      const searchableValues = [
        skill.name,
        skill.id,
        skill.description,
        skill.directory,
        skill.repoOwner,
        skill.repoName,
        skill.repoOwner && skill.repoName
          ? `${skill.repoOwner}/${skill.repoName}`
          : undefined,
      ];
      return searchableValues.some((value) =>
        value?.toLocaleLowerCase().includes(query),
      );
    });
  }, [searchQuery, visibleSkills]);

  const pendingSkillDirectories = useMemo(
    () =>
      (skills ?? [])
        .filter((skill) => {
          const classification = skillClassifications.get(skill.directory);
          return (
            !classification?.locked && classification?.status !== "classified"
          );
        })
        .map((skill) => skill.directory),
    [skillClassifications, skills],
  );

  const classifySkills = async (directories: string[], force: boolean) => {
    if (directories.length === 0) return;
    try {
      const result = await classifyMutation.mutateAsync({
        teamIds: [],
        skillDirectories: directories,
        includeTeamMembers: false,
        force,
      });
      toast.success(
        t("skillsClassification.aiSucceeded", {
          count: result.classifications.length,
        }),
      );
    } catch (error) {
      toast.error(t("skillsClassification.aiFailed"), {
        description: String(error),
      });
    }
  };

  const updatesMap = useMemo(() => {
    const map: Record<string, SkillUpdateInfo> = {};
    if (skillUpdates) {
      for (const u of skillUpdates) {
        map[u.id] = u;
      }
    }
    return map;
  }, [skillUpdates]);

  const enabledCounts = useMemo(() => {
    const counts = {
      claude: 0,
      "claude-desktop": 0,
      codex: 0,
      gemini: 0,
      grokbuild: 0,
      opencode: 0,
      openclaw: 0,
      hermes: 0,
    };
    if (!skills) return counts;
    skills.forEach((skill) => {
      for (const app of SKILLS_APP_IDS) {
        if (skill.apps[app]) counts[app]++;
      }
    });
    return counts;
  }, [skills]);

  const handleToggleApp = async (id: string, app: AppId, enabled: boolean) => {
    if (interactionBlocked) return;
    try {
      await toggleAppMutation.mutateAsync({ id, app, enabled });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const handleToggleAll = async (app: AppId, enabled: boolean) => {
    if (!skills || interactionBlocked) return;

    const ids = skills
      .filter((skill) => Boolean(skill.apps[app]) !== enabled)
      .map((skill) => skill.id);
    if (ids.length === 0) return;

    try {
      const result = await bulkToggleAppMutation.mutateAsync({
        ids,
        app,
        enabled,
      });
      if (result.failed.length > 0) {
        toast.error(
          t("common.bulkToggleFailed", { count: result.failed.length }),
          { description: String(result.failed[0].error) },
        );
      }
    } catch (error) {
      toast.error(t("common.bulkToggleFailed", { count: ids.length }), {
        description: String(error),
      });
    }
  };

  const pendingApp = bulkToggleAppMutation.isPending
    ? bulkToggleAppMutation.variables?.app
    : toggleAppMutation.isPending
      ? toggleAppMutation.variables?.app
      : null;

  const handleUninstall = (skill: InstalledSkill) => {
    setConfirmDialog({
      isOpen: true,
      title: t("skills.uninstall"),
      message: t("skills.uninstallConfirm", { name: skill.name }),
      onConfirm: async () => {
        try {
          // 构建 skillKey 用于更新 discoverable 缓存
          const installName =
            skill.directory.split(/[/\\]/).pop()?.toLowerCase() ||
            skill.directory.toLowerCase();
          const skillKey = `${installName}:${skill.repoOwner?.toLowerCase() || ""}:${skill.repoName?.toLowerCase() || ""}`;

          const result = await uninstallMutation.mutateAsync({
            id: skill.id,
            skillKey,
          });
          setConfirmDialog(null);
          toast.success(t("skills.uninstallSuccess", { name: skill.name }), {
            description: result.backupPath
              ? t("skills.backup.location", { path: result.backupPath })
              : undefined,
            closeButton: true,
          });
        } catch (error) {
          toast.error(t("common.error"), { description: String(error) });
        }
      },
    });
  };

  const handleOpenImport = async () => {
    try {
      const result = await scanUnmanaged();
      if (!result.data || result.data.length === 0) {
        toast.success(t("skills.noUnmanagedFound"), { closeButton: true });
        return;
      }
      setImportDialogOpen(true);
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const handleImport = async (imports: ImportSkillSelection[]) => {
    try {
      const imported = await importMutation.mutateAsync(imports);
      setImportDialogOpen(false);
      toast.success(t("skills.importSuccess", { count: imported.length }), {
        closeButton: true,
      });
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const handleInstallFromZip = async () => {
    try {
      const filePath = await skillsApi.openZipFileDialog();
      if (!filePath) return;

      const installed = await installFromZipMutation.mutateAsync({
        filePath,
        currentApp,
      });

      if (installed.length === 0) {
        toast.info(t("skills.installFromZip.noSkillsFound"), {
          closeButton: true,
        });
      } else if (installed.length === 1) {
        toast.success(
          t("skills.installFromZip.successSingle", { name: installed[0].name }),
          { closeButton: true },
        );
      } else {
        toast.success(
          t("skills.installFromZip.successMultiple", {
            count: installed.length,
          }),
          { closeButton: true },
        );
      }
    } catch (error) {
      toast.error(t("skills.installFailed"), { description: String(error) });
    }
  };

  const handleCheckUpdates = async () => {
    try {
      const result = await checkUpdates();
      const updates = result.data || [];
      let autoUpdated = 0;
      for (const update of updates) {
        if (
          update.policy.mode !== "auto" ||
          !update.policy.trusted ||
          (update.analysis?.highRiskDelta ?? 0) > 0
        ) {
          continue;
        }
        try {
          await updateSkillMutation.mutateAsync(update.id);
          autoUpdated += 1;
        } catch (error) {
          toast.error(t("skills.updateFailed"), {
            description: `${update.name}: ${String(error)}`,
          });
        }
      }
      if (updates.length === 0) {
        toast.success(t("skills.noUpdates"), { closeButton: true });
      } else {
        toast.info(t("skills.updatesFound", { count: updates.length }), {
          closeButton: true,
          description:
            autoUpdated > 0
              ? t("skillsUpdate.autoUpdated", { count: autoUpdated })
              : undefined,
        });
      }
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const handleUpdateSkill = async (skill: InstalledSkill) => {
    try {
      const updated = await updateSkillMutation.mutateAsync(skill.id);
      toast.success(t("skills.updateSuccess", { name: updated.name }), {
        closeButton: true,
      });
      setUpdateReview(null);
    } catch (error) {
      toast.error(t("skills.updateFailed"), { description: String(error) });
    }
  };

  const handleUpdateAll = async () => {
    if (!skillUpdates || skillUpdates.length === 0) return;
    setIsUpdatingAll(true);
    let successCount = 0;
    for (const update of skillUpdates) {
      try {
        await updateSkillMutation.mutateAsync(update.id);
        successCount++;
      } catch (error) {
        toast.error(t("skills.updateFailed"), {
          description: `${update.name}: ${String(error)}`,
        });
      }
    }
    setIsUpdatingAll(false);
    if (successCount > 0) {
      toast.success(t("skills.updateAllSuccess", { count: successCount }), {
        closeButton: true,
      });
    }
  };

  const handleOpenRestoreFromBackup = async () => {
    setRestoreDialogOpen(true);
    try {
      await refetchSkillBackups();
    } catch (error) {
      toast.error(t("common.error"), { description: String(error) });
    }
  };

  const handleRestoreFromBackup = async (backupId: string) => {
    try {
      const restored = await restoreBackupMutation.mutateAsync({
        backupId,
        currentApp,
      });
      setRestoreDialogOpen(false);
      toast.success(
        t("skills.restoreFromBackup.success", { name: restored.name }),
        {
          closeButton: true,
        },
      );
    } catch (error) {
      toast.error(t("skills.restoreFromBackup.failed"), {
        description: String(error),
      });
    }
  };

  const handleDeleteBackup = (backup: SkillBackupEntry) => {
    setConfirmDialog({
      isOpen: true,
      title: t("skills.restoreFromBackup.deleteConfirmTitle"),
      message: t("skills.restoreFromBackup.deleteConfirmMessage", {
        name: backup.skill.name,
      }),
      confirmText: t("skills.restoreFromBackup.delete"),
      variant: "destructive",
      onConfirm: async () => {
        try {
          await deleteBackupMutation.mutateAsync(backup.backupId);
          await refetchSkillBackups();
          setConfirmDialog(null);
          toast.success(
            t("skills.restoreFromBackup.deleteSuccess", {
              name: backup.skill.name,
            }),
            {
              closeButton: true,
            },
          );
        } catch (error) {
          toast.error(t("skills.restoreFromBackup.deleteFailed"), {
            description: String(error),
          });
        }
      },
    });
  };

  React.useImperativeHandle(ref, () => ({
    openDiscovery: onOpenDiscovery,
    openImport: handleOpenImport,
    openInstallFromZip: handleInstallFromZip,
    openRestoreFromBackup: handleOpenRestoreFromBackup,
    checkUpdates: handleCheckUpdates,
  }));

  return (
    <div className="px-6 flex flex-col flex-1 min-h-0 overflow-hidden">
      <Tabs
        value={activeView}
        onValueChange={(value) =>
          setActiveView(value as "installed" | "experts")
        }
        className="flex min-h-0 flex-1 flex-col"
      >
        <div className="flex flex-wrap items-center justify-between gap-3 pb-3">
          <TabsList>
            <TabsTrigger value="installed" className="min-w-[112px] gap-1.5">
              <Sparkles className="h-3.5 w-3.5" />
              {t("skills.expertTeams.installedTab")}
            </TabsTrigger>
            <TabsTrigger value="experts" className="min-w-[112px] gap-1.5">
              <UsersRound className="h-3.5 w-3.5" />
              {t("skills.expertTeams.tab")}
            </TabsTrigger>
          </TabsList>

          {(activeView === "installed" || pendingChangeBatches.length > 0) && (
            <div className="flex items-center gap-1.5">
              {pendingChangeBatches.length > 0 && (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  className="h-7 gap-1 whitespace-nowrap text-xs"
                  onClick={() => setScanBatch(pendingChangeBatches[0])}
                >
                  <BrainCircuit size={12} />
                  {t("skillsChange.pendingScan", {
                    count: pendingChangeBatches.length,
                  })}
                </Button>
              )}
              {activeView === "installed" && (
                <>
                  <div
                    className="transition-all duration-300 ease-out overflow-hidden"
                    style={{
                      maxWidth:
                        skillUpdates && skillUpdates.length > 0
                          ? "200px"
                          : "0px",
                      opacity: skillUpdates && skillUpdates.length > 0 ? 1 : 0,
                    }}
                  >
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="h-7 text-xs gap-1 whitespace-nowrap"
                      onClick={handleUpdateAll}
                      disabled={isUpdatingAll || updateSkillMutation.isPending}
                    >
                      {isUpdatingAll ? (
                        <Loader2 size={12} className="animate-spin" />
                      ) : (
                        <RefreshCw size={12} />
                      )}
                      {isUpdatingAll
                        ? t("skills.updatingAll")
                        : t("skills.updateAll", {
                            count: skillUpdates?.length ?? 0,
                          })}
                    </Button>
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 text-xs gap-1"
                    onClick={handleCheckUpdates}
                    disabled={
                      isCheckingUpdates || !skills || skills.length === 0
                    }
                  >
                    {isCheckingUpdates ? (
                      <Loader2 size={12} className="animate-spin" />
                    ) : (
                      <RefreshCw size={12} />
                    )}
                    {isCheckingUpdates
                      ? t("skills.checkingUpdates")
                      : t("skills.checkUpdates")}
                  </Button>
                </>
              )}
            </div>
          )}
        </div>

        <TabsContent
          value="installed"
          className="mt-0 flex min-h-0 flex-1 flex-col"
        >
          <AppCountBar
            totalLabel={t("skills.installed", { count: skills?.length || 0 })}
            counts={enabledCounts}
            appIds={SKILLS_APP_IDS}
            totalCount={skills?.length ?? 0}
            onToggleAll={handleToggleAll}
            pendingApp={pendingApp}
            disabled={interactionBlocked}
          />
          <ManagementListSearch
            value={searchQuery}
            onValueChange={setSearchQuery}
            placeholder={t("skills.installedSearchPlaceholder")}
            ariaLabel={t("skills.installedSearchAriaLabel")}
            clearLabel={t("common.clear")}
          />
          <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border-default py-2">
            <Select
              value={skillClassificationFilter}
              onValueChange={(value) =>
                setSkillClassificationFilter(value as SkillClassificationFilter)
              }
            >
              <SelectTrigger className="h-8 w-[180px] max-w-full">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">
                  {t("skillsClassification.filterAll")}
                </SelectItem>
                <SelectItem value="unclassified">
                  {t("skillsClassification.filterPending")}
                </SelectItem>
                <SelectItem value="classified">
                  {t("skillsClassification.filterClassified")}
                </SelectItem>
                {categoryDefinitions.map((category) => (
                  <SelectItem key={category.id} value={category.id}>
                    {t(`skills.expertTeams.categories.${category.id}`, {
                      defaultValue: category.id,
                    })}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="h-8 gap-1.5 text-xs"
              onClick={() =>
                void classifySkills(pendingSkillDirectories, false)
              }
              disabled={
                pendingSkillDirectories.length === 0 ||
                classifyMutation.isPending
              }
            >
              {classifyMutation.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <BrainCircuit className="h-3.5 w-3.5" />
              )}
              {t("skillsClassification.classifyPending", {
                count: pendingSkillDirectories.length,
              })}
            </Button>
          </div>
          <div className="flex-1 overflow-y-auto overflow-x-hidden pb-24">
            {isLoading ? (
              <div className="text-center py-12 text-muted-foreground">
                {t("skills.loading")}
              </div>
            ) : !skills || skills.length === 0 ? (
              <div className="text-center py-12">
                <div className="w-16 h-16 mx-auto mb-4 bg-muted rounded-full flex items-center justify-center">
                  <Sparkles size={24} className="text-muted-foreground" />
                </div>
                <h3 className="text-lg font-medium text-foreground mb-2">
                  {t("skills.noInstalled")}
                </h3>
                <p className="text-muted-foreground text-sm">
                  {t("skills.noInstalledDescription")}
                </p>
              </div>
            ) : filteredSkills.length === 0 ? (
              <div className="flex flex-col items-center justify-center py-12 text-center text-muted-foreground">
                {searchQuery.trim() ? (
                  <>
                    <Search className="mb-4 h-10 w-10 opacity-40" />
                    <p className="text-sm">
                      {t("skills.noInstalledSearchResults")}
                    </p>
                  </>
                ) : (
                  <p className="text-sm">
                    {t("skillsClassification.noMatchingSkills")}
                  </p>
                )}
              </div>
            ) : (
              <TooltipProvider delayDuration={300}>
                <div className="rounded-xl border border-border-default overflow-hidden">
                  {filteredSkills.map((skill, index) => (
                    <InstalledSkillListItem
                      key={skill.id}
                      skill={skill}
                      classification={skillClassifications.get(skill.directory)}
                      hasUpdate={!!updatesMap[skill.id]}
                      isUpdating={
                        updateSkillMutation.isPending &&
                        updateSkillMutation.variables === skill.id
                      }
                      onToggleApp={handleToggleApp}
                      onUninstall={() => handleUninstall(skill)}
                      onUpdate={() =>
                        setUpdateReview(updatesMap[skill.id] ?? null)
                      }
                      onClassify={() =>
                        void classifySkills([skill.directory], true)
                      }
                      onEditClassification={() =>
                        setClassificationTarget({
                          entityKind: "skill",
                          entityId: skill.directory,
                          name: skill.name,
                          classification: skillClassifications.get(
                            skill.directory,
                          ),
                        })
                      }
                      isClassificationPending={
                        classifyMutation.isPending &&
                        (classifyMutation.variables?.skillDirectories.includes(
                          skill.directory,
                        ) ??
                          false)
                      }
                    isLast={index === filteredSkills.length - 1}
                    actionsDisabled={interactionBlocked}
                  />
                  ))}
                </div>
              </TooltipProvider>
            )}
          </div>
        </TabsContent>

        <TabsContent
          value="experts"
          className="mt-0 flex min-h-0 flex-1 flex-col"
        >
          <ExpertTeamsPanel />
        </TabsContent>
      </Tabs>

      {confirmDialog && (
        <ConfirmDialog
          isOpen={confirmDialog.isOpen}
          title={confirmDialog.title}
          message={confirmDialog.message}
          confirmText={confirmDialog.confirmText}
          variant={confirmDialog.variant}
          zIndex="top"
          onConfirm={confirmDialog.onConfirm}
          onCancel={() => setConfirmDialog(null)}
        />
      )}

      {importDialogOpen && unmanagedSkills && (
        <ImportSkillsDialog
          skills={unmanagedSkills}
          isImporting={importMutation.isPending}
          onImport={handleImport}
          onClose={() => setImportDialogOpen(false)}
        />
      )}

      <RestoreSkillsDialog
        backups={skillBackups}
        isDeleting={deleteBackupMutation.isPending}
        isLoading={isFetchingSkillBackups}
        onDelete={handleDeleteBackup}
        isRestoring={restoreBackupMutation.isPending}
        onRestore={handleRestoreFromBackup}
        onClose={() => setRestoreDialogOpen(false)}
        open={restoreDialogOpen}
      />

      <SkillClassificationDialog
        open={classificationTarget !== null}
        target={classificationTarget}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setClassificationTarget(null);
        }}
      />

      <SkillUpdateReviewDialog
        open={updateReview !== null}
        update={updateReview}
        updating={
          updateSkillMutation.isPending &&
          updateSkillMutation.variables === updateReview?.id
        }
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setUpdateReview(null);
        }}
        onUpdate={() => {
          const skill = skills?.find((item) => item.id === updateReview?.id);
          if (skill) void handleUpdateSkill(skill);
        }}
      />

      {scanBatch && (
        <SkillsScanDialog
          open
          batch={scanBatch}
          onOpenChange={(open) => {
            if (!open) {
              setScanBatch(null);
              void refetchPendingChangeBatches();
            }
          }}
          onApplied={() => {
            setScanBatch(null);
            void refetchPendingChangeBatches();
          }}
        />
      )}
    </div>
  );
});

UnifiedSkillsPanel.displayName = "UnifiedSkillsPanel";

interface InstalledSkillListItemProps {
  skill: InstalledSkill;
  classification?: SkillClassification;
  hasUpdate?: boolean;
  isUpdating?: boolean;
  onToggleApp: (id: string, app: AppId, enabled: boolean) => void;
  onUninstall: () => void;
  onUpdate?: () => void;
  onClassify: () => void;
  onEditClassification: () => void;
  isClassificationPending?: boolean;
  isLast?: boolean;
  actionsDisabled?: boolean;
}

const InstalledSkillListItem: React.FC<InstalledSkillListItemProps> = ({
  skill,
  classification,
  hasUpdate,
  isUpdating,
  onToggleApp,
  onUninstall,
  onUpdate,
  onClassify,
  onEditClassification,
  isClassificationPending,
  isLast,
  actionsDisabled = false,
}) => {
  const { t } = useTranslation();

  const openDocs = async () => {
    if (!skill.readmeUrl) return;
    try {
      await settingsApi.openExternal(skill.readmeUrl);
    } catch {
      // ignore
    }
  };

  const sourceLabel = useMemo(() => {
    if (skill.repoOwner && skill.repoName) {
      return `${skill.repoOwner}/${skill.repoName}`;
    }
    return t("skills.local");
  }, [skill.repoOwner, skill.repoName, t]);

  return (
    <ListItemRow isLast={isLast}>
      <div className="flex-1 min-w-0">
        <div className="flex items-center gap-1.5">
          <span className="font-medium text-sm text-foreground truncate">
            {skill.name}
          </span>
          {skill.readmeUrl && (
            <button
              type="button"
              onClick={openDocs}
              className="text-muted-foreground/60 hover:text-foreground flex-shrink-0"
            >
              <ExternalLink size={12} />
            </button>
          )}
          <span className="text-xs text-muted-foreground/50 flex-shrink-0">
            {sourceLabel}
          </span>
          {hasUpdate && (
            <Badge
              variant="outline"
              className="shrink-0 text-[10px] px-1.5 py-0 h-4 border-amber-500 text-amber-600 dark:text-amber-400"
            >
              {t("skills.updateAvailable")}
            </Badge>
          )}
          <Badge
            variant={
              classification?.status === "classified" ? "secondary" : "outline"
            }
            className="h-4 shrink-0 px-1.5 py-0 text-[10px] font-normal"
          >
            {classification?.primaryCategory
              ? t(
                  `skills.expertTeams.categories.${classification.primaryCategory}`,
                  { defaultValue: classification.primaryCategory },
                )
              : t("skillsClassification.unclassified")}
          </Badge>
        </div>
        {skill.description && (
          <p
            className="text-xs text-muted-foreground truncate"
            title={skill.description}
          >
            {skill.description}
          </p>
        )}
      </div>

      <AppToggleGroup
        apps={skill.apps}
        onToggle={(app, enabled) => onToggleApp(skill.id, app, enabled)}
        appIds={SKILLS_APP_IDS}
        disabled={actionsDisabled}
      />

      <div
        className="flex-shrink-0 flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition-opacity"
        style={hasUpdate ? { opacity: 1 } : undefined}
      >
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-7 w-7 hover:text-blue-500 hover:bg-blue-100 dark:hover:text-blue-400 dark:hover:bg-blue-500/10"
          onClick={onClassify}
          disabled={isClassificationPending || classification?.locked}
          title={t("skillsClassification.aiClassify")}
        >
          {isClassificationPending ? (
            <Loader2 size={14} className="animate-spin" />
          ) : (
            <BrainCircuit size={14} />
          )}
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-7 w-7 hover:text-blue-500 hover:bg-blue-100 dark:hover:text-blue-400 dark:hover:bg-blue-500/10"
          onClick={onEditClassification}
          title={t("skillsClassification.manualClassify")}
        >
          <Tags size={14} />
        </Button>
        {hasUpdate && onUpdate && (
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="h-7 w-7 hover:text-blue-500 hover:bg-blue-100 dark:hover:text-blue-400 dark:hover:bg-blue-500/10"
            onClick={onUpdate}
            disabled={actionsDisabled || isUpdating}
            title={t("skills.update")}
          >
            {isUpdating ? (
              <Loader2 size={14} className="animate-spin" />
            ) : (
              <RefreshCw size={14} />
            )}
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-7 w-7 hover:text-red-500 hover:bg-red-100 dark:hover:text-red-400 dark:hover:bg-red-500/10"
          onClick={onUninstall}
          disabled={actionsDisabled}
          title={t("skills.uninstall")}
        >
          <Trash2 size={14} />
        </Button>
      </div>
    </ListItemRow>
  );
};

interface ImportSkillsDialogProps {
  skills: Array<{
    directory: string;
    name: string;
    description?: string;
    foundIn: string[];
    path: string;
  }>;
  isImporting: boolean;
  onImport: (imports: ImportSkillSelection[]) => void;
  onClose: () => void;
}

interface RestoreSkillsDialogProps {
  backups: SkillBackupEntry[];
  isDeleting: boolean;
  isLoading: boolean;
  isRestoring: boolean;
  onDelete: (backup: SkillBackupEntry) => void;
  onRestore: (backupId: string) => void;
  onClose: () => void;
  open: boolean;
}

const RestoreSkillsDialog: React.FC<RestoreSkillsDialogProps> = ({
  backups,
  isDeleting,
  isLoading,
  isRestoring,
  onDelete,
  onRestore,
  onClose,
  open,
}) => {
  const { t } = useTranslation();

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => !nextOpen && onClose()}>
      <DialogContent
        className="max-w-2xl max-h-[85vh] flex flex-col"
        zIndex="alert"
      >
        <DialogHeader>
          <DialogTitle>{t("skills.restoreFromBackup.title")}</DialogTitle>
          <DialogDescription>
            {t("skills.restoreFromBackup.description")}
          </DialogDescription>
        </DialogHeader>

        <div className="flex-1 overflow-y-auto px-6 py-4">
          {isLoading ? (
            <div className="py-10 text-center text-sm text-muted-foreground">
              {t("common.loading")}
            </div>
          ) : backups.length === 0 ? (
            <div className="py-10 text-center text-sm text-muted-foreground">
              {t("skills.restoreFromBackup.empty")}
            </div>
          ) : (
            <div className="space-y-3">
              {backups.map((backup) => (
                <div
                  key={backup.backupId}
                  className="rounded-xl border border-border-default bg-background/70 p-4 shadow-sm"
                >
                  <div className="flex items-start justify-between gap-4">
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <div className="font-medium text-sm text-foreground">
                          {backup.skill.name}
                        </div>
                        <div className="rounded-md bg-muted px-2 py-0.5 text-[11px] text-muted-foreground">
                          {backup.skill.directory}
                        </div>
                      </div>
                      {backup.skill.description && (
                        <div className="mt-2 text-sm text-muted-foreground">
                          {backup.skill.description}
                        </div>
                      )}
                      <div className="mt-3 space-y-1.5 text-xs text-muted-foreground">
                        <div>
                          {t("skills.restoreFromBackup.createdAt")}:{" "}
                          {formatSkillBackupDate(backup.createdAt)}
                        </div>
                        <div className="break-all" title={backup.backupPath}>
                          {t("skills.restoreFromBackup.path")}:{" "}
                          {backup.backupPath}
                        </div>
                      </div>
                    </div>

                    <div className="flex flex-col gap-2 sm:min-w-28">
                      <Button
                        type="button"
                        variant="outline"
                        onClick={() => onRestore(backup.backupId)}
                        disabled={isRestoring || isDeleting}
                      >
                        {isRestoring
                          ? t("skills.restoreFromBackup.restoring")
                          : t("skills.restoreFromBackup.restore")}
                      </Button>
                      <Button
                        type="button"
                        variant="destructive"
                        onClick={() => onDelete(backup)}
                        disabled={isRestoring || isDeleting}
                      >
                        {isDeleting
                          ? t("skills.restoreFromBackup.deleting")
                          : t("skills.restoreFromBackup.delete")}
                      </Button>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            {t("common.close")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
};

const ImportSkillsDialog: React.FC<ImportSkillsDialogProps> = ({
  skills,
  isImporting,
  onImport,
  onClose,
}) => {
  const { t } = useTranslation();
  const [selected, setSelected] = useState<Set<string>>(
    new Set(skills.map((s) => s.directory)),
  );
  const [selectedApps, setSelectedApps] = useState<
    Record<string, ImportSkillSelection["apps"]>
  >(() =>
    Object.fromEntries(
      skills.map((skill) => [
        skill.directory,
        {
          claude: skill.foundIn.includes("claude"),
          codex: skill.foundIn.includes("codex"),
          gemini: skill.foundIn.includes("gemini"),
          grokbuild: skill.foundIn.includes("grokbuild"),
          opencode: skill.foundIn.includes("opencode"),
          openclaw: false,
          hermes: skill.foundIn.includes("hermes"),
        },
      ]),
    ),
  );

  const toggleSelect = (directory: string) => {
    const newSelected = new Set(selected);
    if (newSelected.has(directory)) {
      newSelected.delete(directory);
    } else {
      newSelected.add(directory);
    }
    setSelected(newSelected);
  };

  const handleImport = () => {
    onImport(
      Array.from(selected).map((directory) => ({
        directory,
        apps: selectedApps[directory] ?? {
          claude: false,
          codex: false,
          gemini: false,
          grokbuild: false,
          opencode: false,
          openclaw: false,
          hermes: false,
        },
      })),
    );
  };

  return (
    <TooltipProvider delayDuration={300}>
      <div className="fixed inset-0 bg-black/50 flex items-center justify-center z-50">
        <div className="bg-background rounded-xl p-6 max-w-lg w-full mx-4 shadow-xl max-h-[80vh] flex flex-col">
          <h2 className="text-lg font-semibold mb-2">{t("skills.import")}</h2>
          <p className="text-sm text-muted-foreground mb-4">
            {t("skills.importDescription")}
          </p>

          <div className="flex-1 overflow-y-auto space-y-2 mb-4">
            {skills.map((skill) => (
              <div
                key={skill.directory}
                className="flex items-start gap-3 p-3 rounded-lg border hover:bg-muted"
              >
                <input
                  type="checkbox"
                  checked={selected.has(skill.directory)}
                  onChange={() => toggleSelect(skill.directory)}
                  className="mt-1"
                />
                <div className="flex-1 min-w-0">
                  <div className="font-medium">{skill.name}</div>
                  {skill.description && (
                    <div className="text-sm text-muted-foreground line-clamp-1">
                      {skill.description}
                    </div>
                  )}
                  <div className="mt-2">
                    <AppToggleGroup
                      apps={
                        selectedApps[skill.directory] ?? {
                          claude: false,
                          codex: false,
                          gemini: false,
                          grokbuild: false,
                          opencode: false,
                          openclaw: false,
                          hermes: false,
                        }
                      }
                      onToggle={(app, enabled) => {
                        setSelectedApps((prev) => ({
                          ...prev,
                          [skill.directory]: {
                            ...(prev[skill.directory] ?? {
                              claude: false,
                              codex: false,
                              gemini: false,
                              grokbuild: false,
                              opencode: false,
                              openclaw: false,
                              hermes: false,
                            }),
                            [app]: enabled,
                          },
                        }));
                      }}
                      appIds={SKILLS_APP_IDS}
                    />
                  </div>
                  <div
                    className="text-xs text-muted-foreground/50 mt-1 truncate"
                    title={skill.path}
                  >
                    {skill.path}
                  </div>
                </div>
              </div>
            ))}
          </div>

          <div className="flex justify-end gap-3">
            <Button variant="outline" onClick={onClose} disabled={isImporting}>
              {t("common.cancel")}
            </Button>
            <Button
              onClick={handleImport}
              disabled={selected.size === 0 || isImporting}
            >
              {t("skills.importSelected", { count: selected.size })}
            </Button>
          </div>
        </div>
      </div>
    </TooltipProvider>
  );
};

export default UnifiedSkillsPanel;
