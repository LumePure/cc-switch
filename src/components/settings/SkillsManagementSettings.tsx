import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Blocks } from "lucide-react";
import { ToggleRow } from "@/components/ui/toggle-row";

interface SkillsManagementSettingsProps {
  external: boolean;
  disabled?: boolean;
  onChange: (external: boolean) => Promise<boolean>;
}

export function SkillsManagementSettings({
  external,
  disabled,
  onChange,
}: SkillsManagementSettingsProps) {
  const { t } = useTranslation();
  const [saving, setSaving] = useState(false);

  return (
    <section className="space-y-2">
      <ToggleRow
        icon={<Blocks className="h-4 w-4 text-primary" />}
        title={t("skillsManagement.toggle")}
        description={t("skillsManagement.description")}
        checked={external}
        disabled={disabled || saving}
        onCheckedChange={async (value) => {
          setSaving(true);
          try {
            await onChange(value);
          } finally {
            setSaving(false);
          }
        }}
      />
      <p className="text-xs text-muted-foreground" role="status">
        {t(
          external ? "skillsManagement.external" : "skillsManagement.internal",
        )}
      </p>
      {external && (
        <p className="text-xs text-muted-foreground">
          {t("skillsManagement.returnHint")}
        </p>
      )}
    </section>
  );
}
