import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";

export function ExternalSkillsNotice({
  onOpenSettings,
}: {
  onOpenSettings: () => void;
}) {
  const { t } = useTranslation();
  return (
    <section className="mx-6 rounded-xl border border-border bg-card p-6 space-y-3">
      <h2 className="text-base font-semibold">
        {t("skillsManagement.external")}
      </h2>
      <p className="text-sm text-muted-foreground">
        {t("skillsManagement.description")}
      </p>
      <p className="text-sm text-muted-foreground">
        {t("skillsManagement.pageHint")}
      </p>
      <Button variant="outline" onClick={onOpenSettings}>
        {t("skillsManagement.openSettings")}
      </Button>
    </section>
  );
}
