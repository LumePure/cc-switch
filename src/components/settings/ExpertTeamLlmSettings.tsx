import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { BrainCircuit, Loader2, Save } from "lucide-react";
import { toast } from "sonner";
import {
  skillsApi,
  type AppType,
  type SkillScanConfig,
  type SkillScanProviderOption,
} from "@/lib/api/skills";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Switch } from "@/components/ui/switch";
import { cn } from "@/lib/utils";

type ScanAppType = Extract<AppType, "claude" | "codex">;

const SCAN_APPS: ScanAppType[] = ["claude", "codex"];

const EMPTY_CONFIG: SkillScanConfig = {
  enabled: false,
  appType: "codex",
  providerId: "",
  modelId: "",
  protocol: "openai_chat",
  updatedAt: 0,
};

const isScanApp = (appType: AppType): appType is ScanAppType =>
  appType === "claude" || appType === "codex";

export function ExpertTeamLlmSettings() {
  const { t } = useTranslation();
  const [config, setConfig] = useState<SkillScanConfig>(EMPTY_CONFIG);
  const [providers, setProviders] = useState<SkillScanProviderOption[]>([]);
  const [isLoading, setIsLoading] = useState(true);
  const [isSaving, setIsSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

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
    let active = true;
    setIsLoading(true);
    setError(null);

    void Promise.all([
      skillsApi.getScanConfig(),
      skillsApi.listScanProviderOptions(),
    ])
      .then(([storedConfig, providerOptions]) => {
        if (!active) return;
        setProviders(providerOptions);
        if (storedConfig && isScanApp(storedConfig.appType)) {
          setConfig(storedConfig);
        } else {
          setConfig(EMPTY_CONFIG);
        }
      })
      .catch((loadError) => {
        if (!active) return;
        setError(
          loadError instanceof Error ? loadError.message : String(loadError),
        );
      })
      .finally(() => {
        if (active) setIsLoading(false);
      });

    return () => {
      active = false;
    };
  }, []);

  const changeApp = (appType: ScanAppType) => {
    setConfig((current) => ({
      ...current,
      appType,
      providerId: current.appType === appType ? current.providerId : "",
      modelId: current.appType === appType ? current.modelId : "",
    }));
    setError(null);
  };

  const changeProvider = (providerId: string) => {
    const provider = appProviders.find(
      (option) => option.providerId === providerId,
    );
    setConfig((current) => ({
      ...current,
      providerId,
      modelId: provider?.defaultModel ?? "",
    }));
    setError(null);
  };

  const canSave =
    !isSaving &&
    !isLoading &&
    (!config.enabled ||
      (config.providerId.trim() !== "" &&
        config.modelId.trim() !== "" &&
        selectedProvider?.hasBaseUrl === true &&
        selectedProvider.hasApiKey));

  const save = async () => {
    if (!canSave) return;
    setIsSaving(true);
    setError(null);
    try {
      const saved = await skillsApi.saveScanConfig({
        ...config,
        providerId: config.providerId.trim(),
        modelId: config.modelId.trim(),
      });
      setConfig(saved);
      toast.success(t("settings.expertTeamLlm.saved"));
    } catch (saveError) {
      const message =
        saveError instanceof Error ? saveError.message : String(saveError);
      setError(message);
      toast.error(t("settings.expertTeamLlm.saveFailed"), {
        description: message,
      });
    } finally {
      setIsSaving(false);
    }
  };

  return (
    <section className="space-y-3">
      <header className="flex items-start gap-2">
        <BrainCircuit className="mt-0.5 h-4 w-4 flex-none text-primary" />
        <div className="space-y-1">
          <h3 className="text-sm font-medium">
            {t("settings.expertTeamLlm.title")}
          </h3>
          <p className="text-xs text-muted-foreground">
            {t("settings.expertTeamLlm.description")}
          </p>
        </div>
      </header>

      <div className="overflow-hidden rounded-lg border border-border-default bg-card/40">
        <div className="flex items-center justify-between gap-4 p-4">
          <div className="min-w-0 space-y-1">
            <p className="text-sm font-medium">
              {t("settings.expertTeamLlm.enabled")}
            </p>
            <p className="text-xs text-muted-foreground">
              {t("settings.expertTeamLlm.enabledDescription")}
            </p>
          </div>
          {isLoading ? (
            <Loader2 className="h-5 w-5 flex-none animate-spin text-muted-foreground" />
          ) : (
            <Switch
              checked={config.enabled}
              onCheckedChange={(enabled) =>
                setConfig((current) => ({ ...current, enabled }))
              }
              aria-label={t("settings.expertTeamLlm.enabled")}
            />
          )}
        </div>

        <div
          className={cn(
            "space-y-4 border-t border-border-default p-4 transition-opacity",
            !config.enabled && "opacity-55",
          )}
        >
          <div className="grid gap-4 sm:grid-cols-2">
            <div className="space-y-1.5">
              <span className="text-sm font-medium">
                {t("settings.expertTeamLlm.app")}
              </span>
              <div className="grid grid-cols-2 gap-1 rounded-md border border-border-default bg-background p-1">
                {SCAN_APPS.map((appType) => (
                  <Button
                    key={appType}
                    type="button"
                    size="sm"
                    variant={config.appType === appType ? "default" : "ghost"}
                    className="min-w-0"
                    onClick={() => changeApp(appType)}
                    disabled={!config.enabled || isLoading || isSaving}
                    aria-pressed={config.appType === appType}
                  >
                    {t(`settings.expertTeamLlm.${appType}`)}
                  </Button>
                ))}
              </div>
            </div>

            <label className="space-y-1.5 text-sm">
              <span className="font-medium">
                {t("settings.expertTeamLlm.provider")}
              </span>
              <Select
                value={config.providerId}
                onValueChange={changeProvider}
                disabled={!config.enabled || isLoading || isSaving}
              >
                <SelectTrigger>
                  <SelectValue
                    placeholder={t("settings.expertTeamLlm.selectProvider")}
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
            </label>

            <label className="space-y-1.5 text-sm sm:col-span-2">
              <span className="font-medium">
                {t("settings.expertTeamLlm.model")}
              </span>
              <Input
                value={config.modelId}
                onChange={(event) =>
                  setConfig((current) => ({
                    ...current,
                    modelId: event.target.value,
                  }))
                }
                placeholder={t("settings.expertTeamLlm.modelPlaceholder")}
                disabled={!config.enabled || isLoading || isSaving}
              />
            </label>
          </div>

          {config.enabled && appProviders.length === 0 && (
            <p className="text-xs text-muted-foreground">
              {t("settings.expertTeamLlm.noProviders")}
            </p>
          )}
          {config.enabled &&
            selectedProvider &&
            (!selectedProvider.hasBaseUrl || !selectedProvider.hasApiKey) && (
              <p className="text-xs text-destructive">
                {t("settings.expertTeamLlm.providerMissingCredentials")}
              </p>
            )}

          <div className="flex items-center justify-between gap-4 border-t border-border-default pt-4">
            <div className="text-xs text-muted-foreground">
              {t("settings.expertTeamLlm.protocol")}: OpenAI Chat Completions
            </div>
            <Button
              type="button"
              size="sm"
              onClick={() => void save()}
              disabled={!canSave}
            >
              {isSaving ? (
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
              ) : (
                <Save className="mr-2 h-4 w-4" />
              )}
              {t("common.save")}
            </Button>
          </div>

          {error && (
            <p className="break-words text-xs text-destructive">{error}</p>
          )}
        </div>
      </div>
    </section>
  );
}
