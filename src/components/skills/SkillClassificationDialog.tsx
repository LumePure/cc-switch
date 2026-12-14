import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Loader2, LockKeyhole, Tags } from "lucide-react";
import { toast } from "sonner";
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
import {
  useSaveSkillClassification,
  useSkillCategoryDefinitions,
} from "@/hooks/useSkills";
import type { SkillCategoryId, SkillClassification } from "@/lib/api/skills";

export interface SkillClassificationTarget {
  entityKind: "skill" | "expert_team";
  entityId: string;
  name: string;
  classification?: SkillClassification;
}

function parseTags(value: string): string[] {
  return value
    .split(/[\n,，]/)
    .map((tag) => tag.trim())
    .filter(Boolean);
}

export function SkillClassificationDialog({
  open,
  target,
  onOpenChange,
}: {
  open: boolean;
  target: SkillClassificationTarget | null;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const { data: definitions = [] } = useSkillCategoryDefinitions();
  const saveMutation = useSaveSkillClassification();
  const [primary, setPrimary] = useState<SkillCategoryId | "">("");
  const [secondary, setSecondary] = useState<SkillCategoryId[]>([]);
  const [platformTags, setPlatformTags] = useState("");
  const [capabilityTags, setCapabilityTags] = useState("");
  const [locked, setLocked] = useState(false);

  useEffect(() => {
    if (!open || !target) return;
    const current = target.classification;
    setPrimary(current?.primaryCategory ?? "");
    setSecondary(current?.secondaryCategories ?? []);
    setPlatformTags(current?.platformTags.join(", ") ?? "");
    setCapabilityTags(current?.capabilityTags.join(", ") ?? "");
    setLocked(current?.locked ?? false);
  }, [open, target]);

  const availableSecondary = useMemo(
    () => definitions.filter((definition) => definition.id !== primary),
    [definitions, primary],
  );

  const toggleSecondary = (category: SkillCategoryId, checked: boolean) => {
    setSecondary((current) => {
      if (!checked) return current.filter((item) => item !== category);
      if (current.includes(category) || current.length >= 2) return current;
      return [...current, category];
    });
  };

  const save = async () => {
    if (!target || !primary) return;
    try {
      await saveMutation.mutateAsync({
        entityKind: target.entityKind,
        entityId: target.entityId,
        primaryCategory: primary,
        secondaryCategories: secondary.filter((item) => item !== primary),
        platformTags: parseTags(platformTags),
        capabilityTags: parseTags(capabilityTags),
        locked,
      });
      toast.success(t("skillsClassification.saved"));
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skillsClassification.saveFailed"), {
        description: String(error),
      });
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="sm:max-w-[620px]"
        zIndex="top"
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="flex min-w-0 items-center gap-2">
            <Tags className="h-5 w-5 flex-none text-blue-500" />
            <span className="min-w-0 break-words">
              {t("skillsClassification.title", { name: target?.name ?? "" })}
            </span>
          </DialogTitle>
        </DialogHeader>

        <div className="space-y-5 px-6 py-5">
          <label className="block space-y-1.5 text-sm">
            <span className="font-medium">
              {t("skillsClassification.primary")}
            </span>
            <Select
              value={primary}
              onValueChange={(value) => {
                const category = value as SkillCategoryId;
                setPrimary(category);
                setSecondary((current) =>
                  current.filter((item) => item !== category),
                );
              }}
            >
              <SelectTrigger>
                <SelectValue
                  placeholder={t("skillsClassification.selectCategory")}
                />
              </SelectTrigger>
              <SelectContent>
                {definitions.map((definition) => (
                  <SelectItem key={definition.id} value={definition.id}>
                    {t(`skills.expertTeams.categories.${definition.id}`, {
                      defaultValue: definition.id,
                    })}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </label>

          <fieldset className="space-y-2">
            <legend className="text-sm font-medium">
              {t("skillsClassification.secondary")}
            </legend>
            <div className="grid gap-2 sm:grid-cols-2">
              {availableSecondary.map((definition) => {
                const checked = secondary.includes(definition.id);
                return (
                  <label
                    key={definition.id}
                    className="flex min-w-0 items-center gap-2 text-sm"
                  >
                    <Checkbox
                      checked={checked}
                      disabled={!checked && secondary.length >= 2}
                      onCheckedChange={(value) =>
                        toggleSecondary(definition.id, value === true)
                      }
                    />
                    <span className="min-w-0 break-words">
                      {t(`skills.expertTeams.categories.${definition.id}`, {
                        defaultValue: definition.id,
                      })}
                    </span>
                  </label>
                );
              })}
            </div>
          </fieldset>

          <div className="grid gap-4 sm:grid-cols-2">
            <label className="space-y-1.5 text-sm">
              <span className="font-medium">
                {t("skillsClassification.platformTags")}
              </span>
              <Input
                value={platformTags}
                onChange={(event) => setPlatformTags(event.target.value)}
                placeholder="feishu, github"
              />
            </label>
            <label className="space-y-1.5 text-sm">
              <span className="font-medium">
                {t("skillsClassification.capabilityTags")}
              </span>
              <Input
                value={capabilityTags}
                onChange={(event) => setCapabilityTags(event.target.value)}
                placeholder="documents, automation"
              />
            </label>
          </div>

          <label className="flex items-center gap-2 text-sm">
            <Checkbox
              checked={locked}
              onCheckedChange={(value) => setLocked(value === true)}
            />
            <LockKeyhole className="h-4 w-4 text-muted-foreground" />
            <span>{t("skillsClassification.locked")}</span>
          </label>
        </div>

        <DialogFooter>
          <Button
            variant="ghost"
            onClick={() => onOpenChange(false)}
            disabled={saveMutation.isPending}
          >
            {t("common.cancel")}
          </Button>
          <Button
            onClick={() => void save()}
            disabled={!primary || saveMutation.isPending}
          >
            {saveMutation.isPending && (
              <Loader2 className="mr-2 h-4 w-4 animate-spin" />
            )}
            {t("common.save")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
