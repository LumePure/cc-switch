import { useEffect, useMemo, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import {
  ArrowRightLeft,
  BrainCircuit,
  FileKey2,
  FilePenLine,
  FolderSearch2,
  Plus,
  Trash2,
} from "lucide-react";
import { toast } from "sonner";
import {
  skillsApi,
  SKILL_CHANGE_READY_EVENT,
  type SkillChange,
  type SkillChangeBatchSummary,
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
import { SkillsScanDialog } from "@/components/skills/SkillsScanDialog";

const changeIcon = (kind: SkillChange["kind"]) => {
  switch (kind) {
    case "added":
      return Plus;
    case "modified":
      return FilePenLine;
    case "removed":
      return Trash2;
    case "renamed":
      return ArrowRightLeft;
    case "lock_updated":
      return FileKey2;
  }
};

export function SkillsChangeDialog({
  enabled,
  onOpenSkills,
}: {
  enabled: boolean;
  onOpenSkills: () => void;
}) {
  const { t } = useTranslation();
  const [batches, setBatches] = useState<SkillChangeBatchSummary[]>([]);
  const [isDismissing, setIsDismissing] = useState(false);
  const [scanBatch, setScanBatch] = useState<SkillChangeBatchSummary | null>(
    null,
  );
  const current = batches[0] ?? null;

  useEffect(() => {
    let active = true;
    void skillsApi
      .getPendingChangeBatches()
      .then((pending) => {
        if (active) setBatches(pending);
      })
      .catch((error) => {
        console.error("Failed to load pending Skills change batches:", error);
      });

    const unlisten = listen<SkillChangeBatchSummary>(
      SKILL_CHANGE_READY_EVENT,
      (event) => {
        if (!active) return;
        setBatches((existing) => {
          const withoutDuplicate = existing.filter(
            (batch) => batch.id !== event.payload.id,
          );
          return [...withoutDuplicate, event.payload];
        });
      },
    );

    return () => {
      active = false;
      void unlisten.then((dispose) => dispose());
    };
  }, []);

  const changedFileCount = useMemo(
    () =>
      current?.changes.reduce(
        (total, change) => total + change.changedFiles.length,
        0,
      ) ?? 0,
    [current],
  );

  const deferCurrent = () => {
    if (!current) return;
    setBatches((existing) =>
      existing.filter((batch) => batch.id !== current.id),
    );
  };

  const dismissCurrent = async () => {
    if (!current || isDismissing) return;
    setIsDismissing(true);
    try {
      await skillsApi.dismissChangeBatch(current.id);
      setBatches((existing) =>
        existing.filter((batch) => batch.id !== current.id),
      );
    } catch (error) {
      toast.error(t("skillsChange.dismissFailed"), {
        description: error instanceof Error ? error.message : String(error),
      });
    } finally {
      setIsDismissing(false);
    }
  };

  const openSkills = () => {
    deferCurrent();
    onOpenSkills();
  };

  return (
    <>
      <Dialog
        open={enabled && current != null && scanBatch == null}
        onOpenChange={(open) => {
          if (!open) deferCurrent();
        }}
      >
        <DialogContent className="sm:max-w-[620px]" zIndex="top">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <FolderSearch2 className="h-5 w-5 text-blue-500" />
              {t("skillsChange.title")}
            </DialogTitle>
            <DialogDescription>
              {t("skillsChange.description")}
            </DialogDescription>
          </DialogHeader>

          {current && (
            <div className="min-h-0 space-y-4 px-6 py-5">
              <div className="grid grid-cols-2 gap-x-6 gap-y-2 text-sm">
                <span className="text-muted-foreground">
                  {t("skillsChange.changeCount")}
                </span>
                <span className="text-right font-medium">
                  {current.changes.length}
                </span>
                <span className="text-muted-foreground">
                  {t("skillsChange.fileCount")}
                </span>
                <span className="text-right font-medium">
                  {changedFileCount}
                </span>
              </div>

              <div className="max-h-[42vh] overflow-y-auto border-y border-border-default">
                {current.changes.map((change, index) => {
                  const Icon = changeIcon(change.kind);
                  const label =
                    change.kind === "renamed"
                      ? t("skillsChange.renamedLabel", {
                          from: change.previousSkill,
                          to: change.skill,
                        })
                      : change.skill || t("skillsChange.lockFile");
                  return (
                    <div
                      key={`${change.kind}-${change.skill ?? "lock"}-${index}`}
                      className="flex min-w-0 gap-3 border-b border-border-default py-3 last:border-b-0"
                    >
                      <Icon className="mt-0.5 h-4 w-4 flex-none text-muted-foreground" />
                      <div className="min-w-0 flex-1 space-y-1">
                        <div className="flex min-w-0 items-start justify-between gap-3 text-sm">
                          <span className="min-w-0 break-all font-medium">
                            {label}
                          </span>
                          <span className="flex-none text-xs text-muted-foreground">
                            {t(`skillsChange.kind.${change.kind}`)}
                          </span>
                        </div>
                        <p className="break-all text-xs text-muted-foreground">
                          {change.changedFiles.slice(0, 3).join(", ")}
                          {change.changedFiles.length > 3
                            ? t("skillsChange.moreFiles", {
                                count: change.changedFiles.length - 3,
                              })
                            : ""}
                        </p>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          <DialogFooter>
            <Button
              variant="ghost"
              onClick={deferCurrent}
              disabled={isDismissing}
            >
              {t("skillsChange.later")}
            </Button>
            <Button
              variant="outline"
              onClick={() => void dismissCurrent()}
              disabled={isDismissing}
            >
              {t("skillsChange.ignore")}
            </Button>
            <Button
              variant="outline"
              onClick={() => current && setScanBatch(current)}
              disabled={isDismissing}
            >
              <BrainCircuit className="mr-2 h-4 w-4" />
              {current?.status === "review"
                ? t("skillsChange.viewScan")
                : current?.status === "failed"
                  ? t("skillsChange.retryScan")
                  : t("skillsChange.scan")}
            </Button>
            <Button onClick={openSkills} disabled={isDismissing}>
              {t("skillsChange.viewSkills")}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <SkillsScanDialog
        open={enabled && scanBatch != null}
        batch={scanBatch}
        onOpenChange={(open) => {
          if (!open) setScanBatch(null);
        }}
        onApplied={() => {
          const appliedId = scanBatch?.id;
          setScanBatch(null);
          if (appliedId) {
            setBatches((existing) =>
              existing.filter((batch) => batch.id !== appliedId),
            );
          }
        }}
      />
    </>
  );
}
