import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { FileDiff, Loader2, ShieldAlert } from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { useSaveSkillUpdatePolicy } from "@/hooks/useSkills";
import type {
  SkillUpdateInfo,
  SkillUpdatePolicy,
  SkillUpdatePolicyMode,
} from "@/lib/api/skills";

export function SkillUpdateReviewDialog({
  update,
  open,
  updating,
  onOpenChange,
  onUpdate,
}: {
  update: SkillUpdateInfo | null;
  open: boolean;
  updating: boolean;
  onOpenChange: (open: boolean) => void;
  onUpdate: () => void;
}) {
  const { t } = useTranslation();
  const savePolicyMutation = useSaveSkillUpdatePolicy();
  const [policy, setPolicy] = useState<SkillUpdatePolicy | null>(null);

  useEffect(() => {
    if (!open || !update) return;
    setPolicy(update.policy);
  }, [open, update]);

  const changeMode = (mode: SkillUpdatePolicyMode) => {
    if (!update) return;
    setPolicy((current) => ({
      ...(current ?? update.policy),
      mode,
      pinnedRef: mode === "pinned" ? current?.pinnedRef : undefined,
      ignoredHash: mode === "ignore" ? update.remoteHash : undefined,
      trusted: mode === "auto" ? (current?.trusted ?? false) : false,
    }));
  };

  const savePolicy = async () => {
    if (!policy) return;
    try {
      const saved = await savePolicyMutation.mutateAsync(policy);
      setPolicy(saved);
      toast.success(t("skillsUpdate.policySaved"));
    } catch (error) {
      toast.error(t("skillsUpdate.policySaveFailed"), {
        description: String(error),
      });
    }
  };

  const analysis = update?.analysis;
  const canSavePolicy =
    policy !== null &&
    (policy.mode !== "pinned" || Boolean(policy.pinnedRef?.trim()));

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-[720px]" zIndex="top">
        <DialogHeader>
          <DialogTitle className="flex min-w-0 items-center gap-2">
            <FileDiff className="h-5 w-5 flex-none text-blue-500" />
            <span className="min-w-0 break-words">
              {t("skillsUpdate.title", { name: update?.name ?? "" })}
            </span>
          </DialogTitle>
        </DialogHeader>

        <div className="space-y-5 px-6 py-5">
          <div className="grid gap-3 sm:grid-cols-[180px_1fr] sm:items-center">
            <span className="text-sm font-medium">
              {t("skillsUpdate.policy")}
            </span>
            <Select
              value={policy?.mode ?? "review"}
              onValueChange={(value) =>
                changeMode(value as SkillUpdatePolicyMode)
              }
            >
              <SelectTrigger>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {(["review", "auto", "pinned", "ignore"] as const).map(
                  (mode) => (
                    <SelectItem key={mode} value={mode}>
                      {t(`skillsUpdate.policyMode.${mode}`)}
                    </SelectItem>
                  ),
                )}
              </SelectContent>
            </Select>
          </div>

          {policy?.mode === "pinned" && (
            <Input
              value={policy.pinnedRef ?? ""}
              onChange={(event) =>
                setPolicy((current) =>
                  current
                    ? { ...current, pinnedRef: event.target.value }
                    : current,
                )
              }
              placeholder={t("skillsUpdate.pinnedRef")}
            />
          )}
          {policy?.mode === "auto" && (
            <label className="flex items-center gap-2 text-sm">
              <Checkbox
                checked={policy.trusted}
                onCheckedChange={(value) =>
                  setPolicy((current) =>
                    current ? { ...current, trusted: value === true } : current,
                  )
                }
              />
              <span>{t("skillsUpdate.trusted")}</span>
            </label>
          )}

          <div className="flex justify-end">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => void savePolicy()}
              disabled={!canSavePolicy || savePolicyMutation.isPending}
            >
              {savePolicyMutation.isPending && (
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
              )}
              {t("skillsUpdate.savePolicy")}
            </Button>
          </div>

          {analysis ? (
            <>
              <div className="flex flex-wrap items-center gap-2 text-sm">
                <ShieldAlert className="h-4 w-4 text-amber-500" />
                <span>
                  {t("skillsUpdate.riskDelta", {
                    local: analysis.localRiskSummary.high,
                    remote: analysis.remoteRiskSummary.high,
                  })}
                </span>
                {analysis.highRiskDelta > 0 && (
                  <Badge
                    variant="outline"
                    className="border-red-500 text-red-600"
                  >
                    {t("skillsUpdate.highRiskIncreased", {
                      count: analysis.highRiskDelta,
                    })}
                  </Badge>
                )}
              </div>

              <div className="max-h-[38vh] divide-y divide-border-default overflow-y-auto border-y border-border-default">
                {analysis.fileChanges.length === 0 ? (
                  <p className="py-4 text-sm text-muted-foreground">
                    {t("skillsUpdate.noFileDiff")}
                  </p>
                ) : (
                  analysis.fileChanges.map((change) => (
                    <div
                      key={`${change.kind}-${change.previousPath ?? ""}-${change.path}`}
                      className="flex min-w-0 items-start gap-3 py-2 text-sm"
                    >
                      <Badge
                        variant="outline"
                        className="flex-none font-normal"
                      >
                        {t(`skillsUpdate.changeKind.${change.kind}`)}
                      </Badge>
                      <span className="min-w-0 break-all">
                        {change.previousPath
                          ? `${change.previousPath} -> ${change.path}`
                          : change.path}
                      </span>
                    </div>
                  ))
                )}
              </div>
            </>
          ) : (
            <p className="text-sm text-muted-foreground">
              {t("skillsUpdate.diffUnavailable")}
            </p>
          )}
        </div>

        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            {t("common.close")}
          </Button>
          <Button onClick={onUpdate} disabled={updating}>
            {updating && <Loader2 className="mr-2 h-4 w-4 animate-spin" />}
            {t("skills.update")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
