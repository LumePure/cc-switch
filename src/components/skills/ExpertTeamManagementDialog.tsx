import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  Activity,
  Archive,
  CircleAlert,
  CircleCheck,
  CircleX,
  GitFork,
  GitMerge,
  History,
  Loader2,
  RefreshCw,
  RotateCcw,
  Route,
  Save,
  Search,
  UsersRound,
} from "lucide-react";
import { toast } from "sonner";
import { ConfirmDialog } from "@/components/ConfirmDialog";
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
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Textarea } from "@/components/ui/textarea";
import {
  useArchiveSkillExpertTeam,
  useMergeSkillExpertTeams,
  useRebuildSkillExpertTeam,
  useRestoreSkillExpertTeamRevision,
  useSkillExpertMemberCandidates,
  useSkillExpertTeamRevisions,
  useSplitSkillExpertTeam,
  useUpdateSkillExpertTeam,
} from "@/hooks/useSkills";
import type {
  SkillExpertTeam,
  SkillExpertTeamHealthIssue,
} from "@/lib/api/skills";

function formatUpdatedAt(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  return Number.isNaN(date.getTime())
    ? String(unixSeconds)
    : date.toLocaleString();
}

function healthIcon(status: SkillExpertTeam["insights"]["healthStatus"]) {
  if (status === "healthy") return CircleCheck;
  if (status === "warning") return CircleAlert;
  return CircleX;
}

function healthClass(status: SkillExpertTeam["insights"]["healthStatus"]) {
  if (status === "healthy") return "text-emerald-600 dark:text-emerald-400";
  if (status === "warning") return "text-amber-600 dark:text-amber-400";
  return "text-destructive";
}

function issueLabel(
  t: (key: string, options?: Record<string, unknown>) => string,
  issue: SkillExpertTeamHealthIssue,
) {
  return t(`skills.expertTeams.healthIssues.${issue.code}`, {
    directory: issue.skillDirectory,
    defaultValue: issue.code,
  });
}

export function ExpertTeamManagementDialog({
  team,
  open,
  onOpenChange,
  onSplit,
}: {
  team: SkillExpertTeam | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onSplit: (team: SkillExpertTeam) => void;
}) {
  const { t } = useTranslation();
  const [tab, setTab] = useState("overview");
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [memberSearch, setMemberSearch] = useState("");
  const [selectedMembers, setSelectedMembers] = useState<string[]>([]);
  const [confirmArchive, setConfirmArchive] = useState(false);
  const candidatesQuery = useSkillExpertMemberCandidates(
    open && team?.kind === "virtual" && team.status === "active",
  );
  const revisionsQuery = useSkillExpertTeamRevisions(
    team?.id,
    open && tab === "history",
  );
  const updateMutation = useUpdateSkillExpertTeam();
  const archiveMutation = useArchiveSkillExpertTeam();
  const rebuildMutation = useRebuildSkillExpertTeam();
  const restoreMutation = useRestoreSkillExpertTeamRevision();

  useEffect(() => {
    if (!open || !team) return;
    setTab("overview");
    setName(team.name);
    setDescription(team.description);
    setSelectedMembers(team.members.map((member) => member.skillDirectory));
    setMemberSearch("");
  }, [open, team]);

  const filteredCandidates = useMemo(() => {
    const query = memberSearch.trim().toLocaleLowerCase();
    return (candidatesQuery.data ?? []).filter((candidate) => {
      if (!query) return true;
      return [
        candidate.skillName,
        candidate.description,
        candidate.skillDirectory,
        candidate.sourceKey,
      ]
        .filter(Boolean)
        .join(" ")
        .toLocaleLowerCase()
        .includes(query);
    });
  }, [candidatesQuery.data, memberSearch]);

  if (!team) return null;

  const isActive = team.status === "active";
  const isVirtual = team.kind === "virtual";
  const isBusy =
    updateMutation.isPending ||
    archiveMutation.isPending ||
    rebuildMutation.isPending ||
    restoreMutation.isPending;
  const HealthIcon = healthIcon(team.insights.healthStatus);

  const toggleMember = (directory: string, checked: boolean) => {
    setSelectedMembers((current) =>
      checked
        ? current.includes(directory)
          ? current
          : [...current, directory]
        : current.filter((item) => item !== directory),
    );
  };

  const save = async () => {
    try {
      await updateMutation.mutateAsync({
        teamId: team.id,
        name,
        description,
        memberDirectories: isVirtual ? selectedMembers : undefined,
      });
      toast.success(t("skills.expertTeams.management.saved"));
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skills.expertTeams.management.saveFailed"), {
        description: String(error),
      });
    }
  };

  const rebuild = async () => {
    try {
      await rebuildMutation.mutateAsync(team.id);
      toast.success(t("skills.expertTeams.management.rebuilt"));
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skills.expertTeams.management.rebuildFailed"), {
        description: String(error),
      });
    }
  };

  const archive = async () => {
    try {
      await archiveMutation.mutateAsync(team.id);
      toast.success(t("skills.expertTeams.management.archived"));
      setConfirmArchive(false);
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skills.expertTeams.management.archiveFailed"), {
        description: String(error),
      });
    }
  };

  const restore = async (revision: number) => {
    try {
      await restoreMutation.mutateAsync({ teamId: team.id, revision });
      toast.success(t("skills.expertTeams.management.restored"));
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skills.expertTeams.management.restoreFailed"), {
        description: String(error),
      });
    }
  };

  return (
    <>
      <Dialog open={open} onOpenChange={onOpenChange}>
        <DialogContent
          className="sm:max-w-[780px]"
          zIndex="top"
          aria-describedby={undefined}
        >
          <DialogHeader>
            <DialogTitle className="flex min-w-0 items-center gap-2">
              <UsersRound className="h-5 w-5 flex-none text-blue-500" />
              <span className="min-w-0 break-words">{team.name}</span>
              <Badge variant="outline" className="font-normal">
                {t(`skills.expertTeams.status.${team.status}`)}
              </Badge>
            </DialogTitle>
          </DialogHeader>

          <Tabs
            value={tab}
            onValueChange={setTab}
            className="min-h-0 px-6 py-4"
          >
            <TabsList className="grid w-full grid-cols-4">
              <TabsTrigger value="overview">
                {t("skills.expertTeams.management.tabs.overview")}
              </TabsTrigger>
              <TabsTrigger value="members">
                {t("skills.expertTeams.management.tabs.members")}
              </TabsTrigger>
              <TabsTrigger value="routing">
                {t("skills.expertTeams.management.tabs.routing")}
              </TabsTrigger>
              <TabsTrigger value="history">
                {t("skills.expertTeams.management.tabs.history")}
              </TabsTrigger>
            </TabsList>

            <div className="mt-4 max-h-[58vh] overflow-y-auto pr-1">
              <TabsContent value="overview" className="mt-0 space-y-5">
                <div className="flex flex-wrap items-center gap-3 border-b border-border-default pb-4">
                  <div
                    className={`flex items-center gap-2 ${healthClass(team.insights.healthStatus)}`}
                  >
                    <HealthIcon className="h-4 w-4" />
                    <span className="text-sm font-medium">
                      {t(
                        `skills.expertTeams.health.${team.insights.healthStatus}`,
                      )}
                    </span>
                  </div>
                  <span className="text-xs text-muted-foreground">
                    {t("skills.expertTeams.updatedAt", {
                      time: formatUpdatedAt(team.updatedAt),
                    })}
                  </span>
                </div>

                {team.insights.healthIssues.length > 0 && (
                  <div className="divide-y divide-border-default border-y border-border-default">
                    {team.insights.healthIssues.map((issue, index) => (
                      <div
                        key={`${issue.code}-${issue.skillDirectory ?? index}`}
                        className="flex items-start gap-2 py-2 text-sm"
                      >
                        <CircleAlert className="mt-0.5 h-4 w-4 flex-none text-amber-500" />
                        <span className="break-words">
                          {issueLabel(t, issue)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}

                <label className="block space-y-1.5 text-sm">
                  <span className="font-medium">
                    {t("skills.expertTeams.management.name")}
                  </span>
                  <Input
                    value={name}
                    onChange={(event) => setName(event.target.value)}
                    disabled={!isActive || isBusy}
                    maxLength={80}
                  />
                </label>
                <label className="block space-y-1.5 text-sm">
                  <span className="font-medium">
                    {t("skills.expertTeams.management.description")}
                  </span>
                  <Textarea
                    value={description}
                    onChange={(event) => setDescription(event.target.value)}
                    disabled={!isActive || isBusy}
                    maxLength={500}
                    rows={5}
                  />
                </label>

                {!isVirtual && isActive && (
                  <Button
                    type="button"
                    variant="outline"
                    className="gap-2"
                    onClick={() => void rebuild()}
                    disabled={isBusy}
                  >
                    {rebuildMutation.isPending ? (
                      <Loader2 className="h-4 w-4 animate-spin" />
                    ) : (
                      <RefreshCw className="h-4 w-4" />
                    )}
                    {t("skills.expertTeams.management.rebuild")}
                  </Button>
                )}
              </TabsContent>

              <TabsContent value="members" className="mt-0 space-y-4">
                <div className="flex items-center justify-between gap-3 border-b border-border-default pb-3">
                  <span className="text-sm font-medium">
                    {t("skills.expertTeams.members", {
                      count: isVirtual
                        ? selectedMembers.length
                        : team.members.length,
                    })}
                  </span>
                  {isVirtual && isActive && team.members.length >= 4 && (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      className="gap-1.5"
                      onClick={() => onSplit(team)}
                    >
                      <GitFork className="h-4 w-4" />
                      {t("skills.expertTeams.management.split")}
                    </Button>
                  )}
                </div>

                {isVirtual && isActive ? (
                  <>
                    <div className="relative">
                      <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
                      <Input
                        value={memberSearch}
                        onChange={(event) =>
                          setMemberSearch(event.target.value)
                        }
                        placeholder={t(
                          "skills.expertTeams.management.searchMembers",
                        )}
                        className="pl-9"
                      />
                    </div>
                    <div className="divide-y divide-border-default border-y border-border-default">
                      {candidatesQuery.isLoading ? (
                        <div className="flex h-28 items-center justify-center">
                          <Loader2 className="h-5 w-5 animate-spin text-muted-foreground" />
                        </div>
                      ) : (
                        filteredCandidates.map((candidate) => (
                          <label
                            key={candidate.skillDirectory}
                            className="flex cursor-pointer items-start gap-3 py-3"
                          >
                            <Checkbox
                              checked={selectedMembers.includes(
                                candidate.skillDirectory,
                              )}
                              onCheckedChange={(value) =>
                                toggleMember(
                                  candidate.skillDirectory,
                                  value === true,
                                )
                              }
                            />
                            <span className="min-w-0 flex-1">
                              <span className="block break-words text-sm font-medium">
                                {candidate.skillName}
                              </span>
                              <span className="mt-0.5 block break-words text-xs text-muted-foreground">
                                {candidate.description}
                              </span>
                              <span className="mt-0.5 block break-all text-xs text-muted-foreground">
                                {candidate.skillDirectory}
                              </span>
                            </span>
                          </label>
                        ))
                      )}
                    </div>
                  </>
                ) : (
                  <div className="divide-y divide-border-default border-y border-border-default">
                    {team.members.map((member) => (
                      <div key={member.skillDirectory} className="py-3">
                        <p className="break-words text-sm font-medium">
                          {member.skillName}
                        </p>
                        <p className="mt-0.5 break-words text-xs text-muted-foreground">
                          {member.description}
                        </p>
                        <p className="mt-0.5 break-all text-xs text-muted-foreground">
                          {member.skillDirectory}
                        </p>
                      </div>
                    ))}
                  </div>
                )}
              </TabsContent>

              <TabsContent value="routing" className="mt-0 space-y-5">
                <div className="grid grid-cols-2 gap-x-6 gap-y-4 border-y border-border-default py-4 sm:grid-cols-4">
                  {[
                    [
                      "catalogTokens",
                      team.insights.contextBudget.catalogTokens,
                    ],
                    [
                      "allMemberTokens",
                      team.insights.contextBudget.allMemberTokens,
                    ],
                    [
                      "routedPeakTokens",
                      team.insights.contextBudget.routedPeakTokens,
                    ],
                    [
                      "estimatedSavedTokens",
                      team.insights.contextBudget.estimatedSavedTokens,
                    ],
                  ].map(([key, value]) => (
                    <div key={String(key)} className="min-w-0">
                      <p className="text-xs text-muted-foreground">
                        {t(`skills.expertTeams.context.${key}`)}
                      </p>
                      <p className="mt-1 break-all text-lg font-semibold tabular-nums">
                        {Number(value).toLocaleString()}
                      </p>
                    </div>
                  ))}
                </div>

                <div className="divide-y divide-border-default border-y border-border-default">
                  {team.insights.routes.map((routeItem) => (
                    <div key={routeItem.skillDirectory} className="py-3">
                      <div className="flex min-w-0 items-start gap-3">
                        <Route className="mt-0.5 h-4 w-4 flex-none text-muted-foreground" />
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <p className="break-words text-sm font-medium">
                              {routeItem.skillName}
                            </p>
                            <Badge
                              variant={
                                routeItem.available ? "secondary" : "outline"
                              }
                              className="font-normal"
                            >
                              {routeItem.available
                                ? t("skills.expertTeams.routeAvailable")
                                : t("skills.expertTeams.routeMissing")}
                            </Badge>
                            <span className="text-xs tabular-nums text-muted-foreground">
                              {t("skills.expertTeams.routeTokens", {
                                count: routeItem.estimatedTokens,
                              })}
                            </span>
                          </div>
                          <p className="mt-1 break-words text-xs text-muted-foreground">
                            {routeItem.description}
                          </p>
                          <p className="mt-1 break-all font-mono text-xs text-muted-foreground">
                            {routeItem.instructionPath}
                          </p>
                        </div>
                      </div>
                    </div>
                  ))}
                </div>
              </TabsContent>

              <TabsContent value="history" className="mt-0 space-y-4">
                <div className="flex items-center justify-between border-b border-border-default pb-3">
                  <span className="flex items-center gap-2 text-sm font-medium">
                    <History className="h-4 w-4" />
                    {t("skills.expertTeams.management.history")}
                  </span>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    className="h-7 w-7"
                    title={t("common.refresh")}
                    onClick={() => void revisionsQuery.refetch()}
                    disabled={revisionsQuery.isFetching}
                  >
                    {revisionsQuery.isFetching ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : (
                      <RefreshCw className="h-3.5 w-3.5" />
                    )}
                  </Button>
                </div>

                {revisionsQuery.isLoading ? (
                  <div className="flex h-28 items-center justify-center">
                    <Loader2 className="h-5 w-5 animate-spin text-muted-foreground" />
                  </div>
                ) : (revisionsQuery.data ?? []).length === 0 ? (
                  <div className="flex h-28 flex-col items-center justify-center text-muted-foreground">
                    <History className="mb-2 h-6 w-6" />
                    <span className="text-sm">
                      {t("skills.expertTeams.management.noHistory")}
                    </span>
                  </div>
                ) : (
                  <div className="divide-y divide-border-default border-y border-border-default">
                    {(revisionsQuery.data ?? []).map((revisionItem) => (
                      <div
                        key={revisionItem.revision}
                        className="flex min-w-0 items-center gap-3 py-3"
                      >
                        <Activity className="h-4 w-4 flex-none text-muted-foreground" />
                        <div className="min-w-0 flex-1">
                          <p className="text-sm font-medium">
                            {t("skills.expertTeams.management.revision", {
                              revision: revisionItem.revision,
                            })}
                          </p>
                          <p className="mt-0.5 text-xs text-muted-foreground">
                            {t(
                              `skills.expertTeams.operations.${revisionItem.operation}`,
                            )}{" "}
                            · {formatUpdatedAt(revisionItem.createdAt)}
                          </p>
                        </div>
                        <Button
                          type="button"
                          variant="ghost"
                          size="sm"
                          className="gap-1.5"
                          disabled={restoreMutation.isPending}
                          onClick={() => void restore(revisionItem.revision)}
                        >
                          {restoreMutation.isPending &&
                          restoreMutation.variables?.revision ===
                            revisionItem.revision ? (
                            <Loader2 className="h-4 w-4 animate-spin" />
                          ) : (
                            <RotateCcw className="h-4 w-4" />
                          )}
                          {t("skills.expertTeams.management.restore")}
                        </Button>
                      </div>
                    ))}
                  </div>
                )}
              </TabsContent>
            </div>
          </Tabs>

          <DialogFooter className="flex gap-2 sm:justify-between">
            <div className="flex flex-1 items-center">
              {isVirtual && isActive && (
                <Button
                  type="button"
                  variant="destructive"
                  className="gap-2"
                  onClick={() => setConfirmArchive(true)}
                  disabled={isBusy}
                >
                  <Archive className="h-4 w-4" />
                  {t("skills.expertTeams.management.archive")}
                </Button>
              )}
            </div>
            <Button
              type="button"
              variant="ghost"
              onClick={() => onOpenChange(false)}
              disabled={isBusy}
            >
              {t("common.cancel")}
            </Button>
            {isActive && (
              <Button
                type="button"
                className="gap-2"
                onClick={() => void save()}
                disabled={
                  isBusy ||
                  !name.trim() ||
                  !description.trim() ||
                  (isVirtual && selectedMembers.length < 2)
                }
              >
                {updateMutation.isPending ? (
                  <Loader2 className="h-4 w-4 animate-spin" />
                ) : (
                  <Save className="h-4 w-4" />
                )}
                {t("common.save")}
              </Button>
            )}
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        isOpen={confirmArchive}
        title={t("skills.expertTeams.management.archive")}
        message={t("skills.expertTeams.management.archiveConfirm", {
          name: team.name,
        })}
        confirmText={t("skills.expertTeams.management.archive")}
        onConfirm={() => void archive()}
        onCancel={() => setConfirmArchive(false)}
        zIndex="alert"
      />
    </>
  );
}

export function ExpertTeamSplitDialog({
  team,
  open,
  onOpenChange,
}: {
  team: SkillExpertTeam | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const mutation = useSplitSkillExpertTeam();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");
  const [selected, setSelected] = useState<string[]>([]);

  useEffect(() => {
    if (!open) return;
    setName("");
    setDescription("");
    setSelected([]);
  }, [open, team?.id]);

  if (!team) return null;
  const remaining = team.members.length - selected.length;
  const submit = async () => {
    try {
      await mutation.mutateAsync({
        teamId: team.id,
        memberDirectories: selected,
        name,
        description,
      });
      toast.success(t("skills.expertTeams.management.splitSucceeded"));
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skills.expertTeams.management.splitFailed"), {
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
          <DialogTitle className="flex items-center gap-2">
            <GitFork className="h-5 w-5 text-blue-500" />
            {t("skills.expertTeams.management.split")}
          </DialogTitle>
        </DialogHeader>
        <div className="max-h-[62vh] space-y-4 overflow-y-auto px-6 py-4">
          <div className="grid gap-4 sm:grid-cols-2">
            <label className="space-y-1.5 text-sm">
              <span className="font-medium">
                {t("skills.expertTeams.management.name")}
              </span>
              <Input
                value={name}
                onChange={(event) => setName(event.target.value)}
              />
            </label>
            <label className="space-y-1.5 text-sm">
              <span className="font-medium">
                {t("skills.expertTeams.management.description")}
              </span>
              <Input
                value={description}
                onChange={(event) => setDescription(event.target.value)}
              />
            </label>
          </div>
          <div className="flex items-center justify-between border-b border-border-default pb-2 text-sm">
            <span>
              {t("skills.expertTeams.management.splitSelected", {
                count: selected.length,
              })}
            </span>
            <span className="text-muted-foreground">
              {t("skills.expertTeams.management.splitRemaining", {
                count: remaining,
              })}
            </span>
          </div>
          <div className="divide-y divide-border-default border-y border-border-default">
            {team.members.map((member) => (
              <label
                key={member.skillDirectory}
                className="flex cursor-pointer items-start gap-3 py-3"
              >
                <Checkbox
                  checked={selected.includes(member.skillDirectory)}
                  onCheckedChange={(value) =>
                    setSelected((current) =>
                      value === true
                        ? [...current, member.skillDirectory]
                        : current.filter(
                            (item) => item !== member.skillDirectory,
                          ),
                    )
                  }
                />
                <span className="min-w-0">
                  <span className="block break-words text-sm font-medium">
                    {member.skillName}
                  </span>
                  <span className="mt-0.5 block break-all text-xs text-muted-foreground">
                    {member.skillDirectory}
                  </span>
                </span>
              </label>
            ))}
          </div>
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            {t("common.cancel")}
          </Button>
          <Button
            className="gap-2"
            onClick={() => void submit()}
            disabled={
              mutation.isPending ||
              !name.trim() ||
              !description.trim() ||
              selected.length < 2 ||
              remaining < 2
            }
          >
            {mutation.isPending ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <GitFork className="h-4 w-4" />
            )}
            {t("skills.expertTeams.management.split")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function ExpertTeamMergeDialog({
  teams,
  open,
  onOpenChange,
}: {
  teams: SkillExpertTeam[];
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { t } = useTranslation();
  const mutation = useMergeSkillExpertTeams();
  const [name, setName] = useState("");
  const [description, setDescription] = useState("");

  useEffect(() => {
    if (!open) return;
    setName("");
    setDescription("");
  }, [open, teams.map((team) => team.id).join("|")]);

  const submit = async () => {
    try {
      await mutation.mutateAsync({
        teamIds: teams.map((team) => team.id),
        name,
        description,
      });
      toast.success(t("skills.expertTeams.management.mergeSucceeded"));
      onOpenChange(false);
    } catch (error) {
      toast.error(t("skills.expertTeams.management.mergeFailed"), {
        description: String(error),
      });
    }
  };

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent
        className="sm:max-w-[560px]"
        zIndex="top"
        aria-describedby={undefined}
      >
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <GitMerge className="h-5 w-5 text-blue-500" />
            {t("skills.expertTeams.management.merge")}
          </DialogTitle>
        </DialogHeader>
        <div className="space-y-4 px-6 py-4">
          <div className="flex flex-wrap gap-1.5">
            {teams.map((team) => (
              <Badge key={team.id} variant="secondary" className="font-normal">
                {team.name}
              </Badge>
            ))}
          </div>
          <label className="block space-y-1.5 text-sm">
            <span className="font-medium">
              {t("skills.expertTeams.management.name")}
            </span>
            <Input
              value={name}
              onChange={(event) => setName(event.target.value)}
            />
          </label>
          <label className="block space-y-1.5 text-sm">
            <span className="font-medium">
              {t("skills.expertTeams.management.description")}
            </span>
            <Textarea
              value={description}
              onChange={(event) => setDescription(event.target.value)}
              rows={4}
            />
          </label>
        </div>
        <DialogFooter>
          <Button variant="ghost" onClick={() => onOpenChange(false)}>
            {t("common.cancel")}
          </Button>
          <Button
            className="gap-2"
            onClick={() => void submit()}
            disabled={
              mutation.isPending ||
              teams.length < 2 ||
              !name.trim() ||
              !description.trim()
            }
          >
            {mutation.isPending ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <GitMerge className="h-4 w-4" />
            )}
            {t("skills.expertTeams.management.merge")}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
