import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import {
  AlertTriangle,
  BrainCircuit,
  FileText,
  FolderCog,
  Loader2,
  Network,
  RefreshCw,
  ScanSearch,
  ShieldAlert,
} from "lucide-react";
import { toast } from "sonner";
import {
  skillsApi,
  type AppType,
  type SkillChangeBatchSummary,
  type SkillScanConfig,
  type SkillScanPreflight,
  type SkillScanProviderOption,
  type SkillScanReview,
} from "@/lib/api/skills";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Checkbox } from "@/components/ui/checkbox";
import { Badge } from "@/components/ui/badge";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";

const DEFAULT_CONFIG: SkillScanConfig = {
  enabled: true,
  appType: "codex",
  providerId: "",
  modelId: "",
  protocol: "openai_chat",
  updatedAt: 0,
};

const SUPPORTED_APPS: AppType[] = ["claude", "codex"];

type Phase = "config" | "preview" | "scanning" | "review";

const formatBytes = (value: number) => {
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KiB`;
  return `${(value / 1024 / 1024).toFixed(1)} MiB`;
};

export function SkillsScanDialog({
  open,
  batch,
  onOpenChange,
  onApplied,
}: {
  open: boolean;
  batch: SkillChangeBatchSummary | null;
  onOpenChange: (open: boolean) => void;
  onApplied: () => void;
}) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const [phase, setPhase] = useState<Phase>("config");
  const [config, setConfig] = useState<SkillScanConfig>(DEFAULT_CONFIG);
  const [providers, setProviders] = useState<SkillScanProviderOption[]>([]);
  const [preflight, setPreflight] = useState<SkillScanPreflight | null>(null);
  const [review, setReview] = useState<SkillScanReview | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [selectedTeamIds, setSelectedTeamIds] = useState<Set<string>>(
    new Set(),
  );

  const appProviders = useMemo(
    () => providers.filter((provider) => provider.appType === config.appType),
    [config.appType, providers],
  );
  const selectedProvider = useMemo(
    () =>
      appProviders.find(
        (provider) => provider.providerId === config.providerId,
      ) ?? null,
    [appProviders, config.providerId],
  );

  useEffect(() => {
    if (!open || !batch) return;
    let active = true;
    setIsLoading(true);
    setError(null);
    setPreflight(null);
    setReview(null);
    setSelectedTeamIds(new Set());

    void Promise.all([
      skillsApi.getScanConfig(),
      skillsApi.listScanProviderOptions(),
      skillsApi.getScanReview(batch.id),
    ])
      .then(async ([storedConfig, providerOptions, storedReview]) => {
        if (!active) return;
        const nextConfig = storedConfig ?? DEFAULT_CONFIG;
        setConfig(nextConfig);
        setProviders(providerOptions);
        if (storedReview) {
          setReview(storedReview);
          setSelectedTeamIds(new Set());
          setPhase("review");
          return;
        }
        if (storedConfig?.enabled) {
          try {
            const preview = await skillsApi.previewChangeScan(batch.id);
            if (!active) return;
            setPreflight(preview);
            setPhase("preview");
          } catch (previewError) {
            if (!active) return;
            setError(
              previewError instanceof Error
                ? previewError.message
                : String(previewError),
            );
            setPhase("config");
          }
        } else {
          setPhase("config");
        }
      })
      .catch((loadError) => {
        if (!active) return;
        setError(
          loadError instanceof Error ? loadError.message : String(loadError),
        );
        setPhase("config");
      })
      .finally(() => {
        if (active) setIsLoading(false);
      });

    return () => {
      active = false;
    };
  }, [batch, open]);

  const updateApp = (appType: AppType) => {
    setConfig((current) => ({
      ...current,
      appType,
      providerId: current.appType === appType ? current.providerId : "",
      modelId: current.appType === appType ? current.modelId : "",
    }));
    setPreflight(null);
    setPhase("config");
  };

  const saveAndPreview = async () => {
    if (!batch || isLoading) return;
    setIsLoading(true);
    setError(null);
    try {
      const saved = await skillsApi.saveScanConfig({
        ...config,
        enabled: true,
        modelId: config.modelId.trim(),
        inputPricePerMillion: config.inputPricePerMillion?.trim() || undefined,
      });
      setConfig(saved);
      const preview = await skillsApi.previewChangeScan(batch.id);
      setPreflight(preview);
      setPhase("preview");
    } catch (saveError) {
      setError(
        saveError instanceof Error ? saveError.message : String(saveError),
      );
    } finally {
      setIsLoading(false);
    }
  };

  const runScan = async () => {
    if (!batch || !preflight || isLoading) return;
    setIsLoading(true);
    setError(null);
    setPhase("scanning");
    try {
      const result = await skillsApi.scanChangeBatch(
        batch.id,
        preflight.manifestHash,
      );
      setReview(result);
      setSelectedTeamIds(new Set());
      setPhase("review");
    } catch (scanError) {
      const message =
        scanError instanceof Error ? scanError.message : String(scanError);
      setError(message);
      setPhase("preview");
      toast.error(t("skillsScan.scanFailed"), { description: message });
    } finally {
      setIsLoading(false);
    }
  };

  const applyTeams = async () => {
    if (!batch || !review || isLoading) return;
    setIsLoading(true);
    setError(null);
    try {
      const result = await skillsApi.applyExpertTeams(batch.id, [
        ...selectedTeamIds,
      ]);
      queryClient.setQueryData(["skills", "expert-teams"], result.teams);
      await queryClient.invalidateQueries({
        queryKey: ["skills", "installed"],
      });
      toast.success(t("skillsScan.applySucceeded"), {
        description:
          result.backupPaths.length > 0
            ? t("skillsScan.backupCreated", {
                path: result.backupPaths[0],
              })
            : undefined,
      });
      onApplied();
    } catch (applyError) {
      const message =
        applyError instanceof Error ? applyError.message : String(applyError);
      setError(message);
      toast.error(t("skillsScan.applyFailed"), { description: message });
    } finally {
      setIsLoading(false);
    }
  };

  const canPreview =
    config.providerId.trim() !== "" &&
    config.modelId.trim() !== "" &&
    selectedProvider?.hasBaseUrl === true &&
    selectedProvider.hasApiKey;

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-[760px]" zIndex="top">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <BrainCircuit className="h-5 w-5 text-blue-500" />
            {t("skillsScan.title")}
          </DialogTitle>
          <DialogDescription>{t("skillsScan.description")}</DialogDescription>
        </DialogHeader>

        <div className="min-h-0 overflow-y-auto px-6 py-5">
          {isLoading && phase === "config" ? (
            <div className="flex h-40 items-center justify-center">
              <Loader2 className="h-5 w-5 animate-spin text-muted-foreground" />
            </div>
          ) : phase === "config" || phase === "preview" ? (
            <div className="space-y-5">
              <div className="grid gap-4 border-b border-border-default pb-5 sm:grid-cols-2">
                <label className="space-y-1.5 text-sm">
                  <span className="font-medium">{t("skillsScan.app")}</span>
                  <Select
                    value={config.appType}
                    onValueChange={(value) => updateApp(value as AppType)}
                    disabled={isLoading}
                  >
                    <SelectTrigger>
                      <SelectValue />
                    </SelectTrigger>
                    <SelectContent>
                      {SUPPORTED_APPS.map((app) => (
                        <SelectItem key={app} value={app}>
                          {app}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                </label>

                <label className="space-y-1.5 text-sm">
                  <span className="font-medium">
                    {t("skillsScan.provider")}
                  </span>
                  <Select
                    value={config.providerId}
                    onValueChange={(providerId) => {
                      const provider = appProviders.find(
                        (option) => option.providerId === providerId,
                      );
                      setConfig((current) => ({
                        ...current,
                        providerId,
                        modelId: provider?.defaultModel ?? "",
                      }));
                      setPreflight(null);
                      setPhase("config");
                    }}
                    disabled={isLoading || appProviders.length === 0}
                  >
                    <SelectTrigger>
                      <SelectValue
                        placeholder={t("skillsScan.selectProvider")}
                      />
                    </SelectTrigger>
                    <SelectContent>
                      {appProviders.map((provider) => (
                        <SelectItem
                          key={provider.providerId}
                          value={provider.providerId}
                          disabled={!provider.hasBaseUrl || !provider.hasApiKey}
                        >
                          {provider.providerName}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                  {selectedProvider &&
                    (!selectedProvider.hasBaseUrl ||
                      !selectedProvider.hasApiKey) && (
                      <span className="text-xs text-destructive">
                        {t("skillsScan.providerMissingCredentials")}
                      </span>
                    )}
                </label>

                <label className="space-y-1.5 text-sm">
                  <span className="font-medium">{t("skillsScan.model")}</span>
                  <Input
                    value={config.modelId}
                    onChange={(event) => {
                      setConfig((current) => ({
                        ...current,
                        modelId: event.target.value,
                      }));
                      setPreflight(null);
                      setPhase("config");
                    }}
                    placeholder={t("skillsScan.modelPlaceholder")}
                    disabled={isLoading}
                  />
                </label>

                <label className="space-y-1.5 text-sm">
                  <span className="font-medium">
                    {t("skillsScan.inputPrice")}
                  </span>
                  <Input
                    type="number"
                    min="0"
                    step="0.000001"
                    value={config.inputPricePerMillion ?? ""}
                    onChange={(event) => {
                      setConfig((current) => ({
                        ...current,
                        inputPricePerMillion: event.target.value || undefined,
                      }));
                      setPreflight(null);
                      setPhase("config");
                    }}
                    placeholder={t("skillsScan.optional")}
                    disabled={isLoading}
                  />
                </label>
              </div>

              <div className="flex items-center justify-between gap-4 text-sm">
                <span className="text-muted-foreground">
                  {t("skillsScan.protocol")}
                </span>
                <span className="font-medium">
                  {t("skillsScan.openaiChat")}
                </span>
              </div>

              {preflight && (
                <div className="space-y-4 border-t border-border-default pt-5">
                  <div className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm sm:grid-cols-4">
                    <span className="text-muted-foreground">
                      {t("skillsScan.characters")}
                    </span>
                    <span className="text-right font-medium">
                      {preflight.inputChars.toLocaleString()}
                    </span>
                    <span className="text-muted-foreground">
                      {t("skillsScan.tokens")}
                    </span>
                    <span className="text-right font-medium">
                      {preflight.estimatedInputTokens.toLocaleString()}
                    </span>
                    <span className="text-muted-foreground">
                      {t("skillsScan.tokensWithoutCache")}
                    </span>
                    <span className="text-right font-medium">
                      {preflight.estimatedUncachedInputTokens.toLocaleString()}
                    </span>
                    <span className="text-muted-foreground">
                      {t("skillsScan.tokensSaved")}
                    </span>
                    <span className="text-right font-medium text-emerald-600 dark:text-emerald-400">
                      {preflight.estimatedSavedTokens.toLocaleString()}
                    </span>
                    <span className="text-muted-foreground">
                      {t("skillsScan.files")}
                    </span>
                    <span className="text-right font-medium">
                      {preflight.files.length}
                    </span>
                    <span className="text-muted-foreground">
                      {t("skillsScan.cost")}
                    </span>
                    <span className="text-right font-medium">
                      {preflight.estimatedInputCost
                        ? `$${preflight.estimatedInputCost}`
                        : t("skillsScan.unknownCost")}
                    </span>
                  </div>

                  {preflight.cachedSkillCount > 0 && (
                    <p className="text-xs text-emerald-600 dark:text-emerald-400">
                      {t("skillsScan.cachedSkills", {
                        count: preflight.cachedSkillCount,
                      })}
                    </p>
                  )}

                  {preflight.riskFindings.length > 0 && (
                    <details className="border-y border-border-default py-3">
                      <summary className="flex cursor-pointer list-none items-center gap-2 text-sm font-medium [&::-webkit-details-marker]:hidden">
                        <ShieldAlert className="h-4 w-4 text-amber-500" />
                        {t("skillsScan.riskSummary", {
                          high: preflight.riskSummary.high,
                          medium: preflight.riskSummary.medium,
                          low: preflight.riskSummary.low,
                        })}
                      </summary>
                      <div className="mt-3 max-h-40 divide-y divide-border-default overflow-y-auto">
                        {preflight.riskFindings.map((finding) => (
                          <div
                            key={`${finding.skillDirectory}-${finding.path}-${finding.category}`}
                            className="flex min-w-0 items-start gap-2 py-2 text-xs"
                          >
                            <Badge
                              variant="outline"
                              className={
                                finding.severity === "high"
                                  ? "border-red-500 text-red-600"
                                  : finding.severity === "medium"
                                    ? "border-amber-500 text-amber-600"
                                    : "text-muted-foreground"
                              }
                            >
                              {t(`skillsScan.riskSeverity.${finding.severity}`)}
                            </Badge>
                            <span className="min-w-0 flex-1 break-all">
                              {finding.skillDirectory}/{finding.path}
                            </span>
                            <span className="flex-none text-muted-foreground">
                              {t(`skillsScan.riskCategory.${finding.category}`)}
                            </span>
                          </div>
                        ))}
                      </div>
                    </details>
                  )}

                  <div className="max-h-[30vh] overflow-y-auto border-y border-border-default">
                    {preflight.files.length === 0 ? (
                      <p className="py-4 text-sm text-muted-foreground">
                        {t("skillsScan.noFiles")}
                      </p>
                    ) : (
                      preflight.files.map((file) => (
                        <div
                          key={file.path}
                          className="flex min-w-0 items-start gap-3 border-b border-border-default py-3 last:border-b-0"
                        >
                          <FileText className="mt-0.5 h-4 w-4 flex-none text-muted-foreground" />
                          <span className="min-w-0 flex-1 break-all text-sm">
                            {file.path}
                          </span>
                          <span className="flex-none text-xs text-muted-foreground">
                            {file.mode === "summary"
                              ? t("skillsScan.summaryChars", {
                                  chars: file.chars.toLocaleString(),
                                })
                              : formatBytes(file.bytes)}
                          </span>
                        </div>
                      ))
                    )}
                  </div>

                  {preflight.skippedFiles.length > 0 && (
                    <div className="flex items-start gap-2 text-xs text-amber-600 dark:text-amber-400">
                      <AlertTriangle className="mt-0.5 h-4 w-4 flex-none" />
                      <span>
                        {t("skillsScan.skippedFiles", {
                          count: preflight.skippedFiles.length,
                        })}
                      </span>
                    </div>
                  )}
                </div>
              )}
            </div>
          ) : phase === "scanning" ? (
            <div className="flex h-56 flex-col items-center justify-center gap-3 text-sm text-muted-foreground">
              <Loader2 className="h-6 w-6 animate-spin text-blue-500" />
              <span>{t("skillsScan.scanning")}</span>
            </div>
          ) : review ? (
            <div className="space-y-5">
              <div className="space-y-3">
                <h3 className="flex items-center gap-2 text-sm font-semibold">
                  <ScanSearch className="h-4 w-4" />
                  {t("skillsScan.skillResults")}
                </h3>
                <div className="divide-y divide-border-default border-y border-border-default">
                  {review.skills.map((skill) => (
                    <div key={skill.directory} className="space-y-1.5 py-3">
                      <div className="flex min-w-0 items-start justify-between gap-4">
                        <span className="min-w-0 break-all text-sm font-medium">
                          {skill.name}
                        </span>
                        <span className="flex-none text-xs text-muted-foreground">
                          {skill.directory}
                        </span>
                      </div>
                      <p className="text-sm text-muted-foreground">
                        {skill.summary}
                      </p>
                      <p className="break-words text-xs text-muted-foreground">
                        {skill.capabilities.join(" · ")}
                      </p>
                    </div>
                  ))}
                </div>
              </div>

              <div className="space-y-3">
                <h3 className="flex items-center gap-2 text-sm font-semibold">
                  <Network className="h-4 w-4" />
                  {t("skillsScan.teamSuggestions")}
                </h3>
                {review.teams.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    {t("skillsScan.noTeams")}
                  </p>
                ) : (
                  <div className="divide-y divide-border-default border-y border-border-default">
                    {review.teams.map((team) => (
                      <label
                        key={team.id}
                        className="flex cursor-pointer items-start gap-3 py-3"
                      >
                        <Checkbox
                          checked={selectedTeamIds.has(team.id)}
                          onCheckedChange={(checked) => {
                            setSelectedTeamIds((current) => {
                              const next = new Set(current);
                              if (checked === true) next.add(team.id);
                              else next.delete(team.id);
                              return next;
                            });
                          }}
                          disabled={isLoading}
                          className="mt-0.5"
                        />
                        <div className="flex min-w-0 items-start gap-3">
                          {team.changesSkillDirectories ? (
                            <FolderCog className="mt-0.5 h-4 w-4 flex-none text-amber-500" />
                          ) : (
                            <Network className="mt-0.5 h-4 w-4 flex-none text-blue-500" />
                          )}
                          <div className="min-w-0 flex-1">
                            <div className="flex min-w-0 items-start justify-between gap-3">
                              <span className="min-w-0 break-words text-sm font-medium">
                                {team.name}
                              </span>
                              <span className="flex-none text-xs text-muted-foreground">
                                {team.changesSkillDirectories
                                  ? t("skillsScan.changesDirectories")
                                  : t("skillsScan.ccSwitchOnly")}
                              </span>
                            </div>
                            <p className="mt-1 text-sm text-muted-foreground">
                              {team.description}
                            </p>
                            <p className="mt-1 break-all text-xs text-muted-foreground">
                              {team.memberDirectories.join(", ")}
                            </p>
                          </div>
                        </div>
                      </label>
                    ))}
                  </div>
                )}
              </div>
            </div>
          ) : null}

          {error && (
            <div className="mt-4 flex items-start gap-2 border-t border-border-default pt-4 text-sm text-destructive">
              <AlertTriangle className="mt-0.5 h-4 w-4 flex-none" />
              <span className="min-w-0 break-words">{error}</span>
            </div>
          )}
        </div>

        <DialogFooter>
          <Button
            variant="ghost"
            onClick={() => onOpenChange(false)}
            disabled={isLoading}
          >
            {t("common.close")}
          </Button>
          {(phase === "config" || phase === "preview") && (
            <Button
              variant={preflight ? "outline" : "default"}
              onClick={() => void saveAndPreview()}
              disabled={!canPreview || isLoading}
            >
              {isLoading ? (
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
              ) : preflight ? (
                <RefreshCw className="mr-2 h-4 w-4" />
              ) : (
                <ScanSearch className="mr-2 h-4 w-4" />
              )}
              {preflight
                ? t("skillsScan.refreshPreview")
                : t("skillsScan.preview")}
            </Button>
          )}
          {phase === "preview" && preflight && (
            <Button onClick={() => void runScan()} disabled={isLoading}>
              <BrainCircuit className="mr-2 h-4 w-4" />
              {t("skillsScan.start")}
            </Button>
          )}
          {phase === "review" && review && (
            <Button onClick={() => void applyTeams()} disabled={isLoading}>
              {isLoading ? (
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
              ) : (
                <FolderCog className="mr-2 h-4 w-4" />
              )}
              {review.teams.length === 0
                ? t("skillsScan.finishBatch")
                : t("skillsScan.applySelected", {
                    count: selectedTeamIds.size,
                  })}
            </Button>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
