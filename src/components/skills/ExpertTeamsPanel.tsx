import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDown,
  FolderTree,
  GitMerge,
  GitBranch,
  Loader2,
  LockKeyhole,
  Network,
  Pencil,
  RefreshCw,
  Search,
  Settings2,
  Sparkles,
  UsersRound,
} from "lucide-react";
import { toast } from "sonner";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import {
  useClassifySkillEntities,
  useSkillExpertTeams,
} from "@/hooks/useSkills";
import {
  EXPERT_TEAM_CATEGORY_IDS,
  type SkillCategoryId,
  type SkillExpertTeam,
} from "@/lib/api/skills";
import {
  SkillClassificationDialog,
  type SkillClassificationTarget,
} from "@/components/skills/SkillClassificationDialog";
import {
  ExpertTeamManagementDialog,
  ExpertTeamMergeDialog,
  ExpertTeamSplitDialog,
} from "@/components/skills/ExpertTeamManagementDialog";

type ExpertTeamSort = "comprehensive" | "hot" | "latest";
type CategoryFilter = "all" | "unclassified" | SkillCategoryId;
type TeamStatusFilter = "active" | "archived";

const CATEGORY_FILTERS: CategoryFilter[] = [
  "all",
  "unclassified",
  ...EXPERT_TEAM_CATEGORY_IDS,
];

function formatUpdatedAt(unixSeconds: number): string {
  const date = new Date(unixSeconds * 1000);
  return Number.isNaN(date.getTime())
    ? String(unixSeconds)
    : date.toLocaleString();
}

function teamCategories(team: SkillExpertTeam): string[] {
  return (team.categories ?? []).filter((category) =>
    (EXPERT_TEAM_CATEGORY_IDS as readonly string[]).includes(category),
  );
}

function categoryLabel(
  t: (key: string, options?: Record<string, unknown>) => string,
  category: string,
): string {
  return t(`skills.expertTeams.categories.${category}`, {
    defaultValue: category,
  });
}

function ExpertTeamCard({
  team,
  selected,
  isClassifying,
  onSelectedChange,
  onClassify,
  onEditClassification,
  onManage,
}: {
  team: SkillExpertTeam;
  selected: boolean;
  isClassifying: boolean;
  onSelectedChange: (selected: boolean) => void;
  onClassify: (team: SkillExpertTeam) => void;
  onEditClassification: (team: SkillExpertTeam) => void;
  onManage: (team: SkillExpertTeam) => void;
}) {
  const { t } = useTranslation();
  const isUpstream = team.kind === "upstream";
  const TeamIcon = isUpstream ? FolderTree : Network;
  const categories = teamCategories(team);

  return (
    <article
      className={`flex min-w-0 flex-col rounded-md border bg-background p-4 transition-colors ${
        selected
          ? "border-blue-500"
          : "border-border-default hover:border-border-hover"
      } ${team.status === "archived" ? "opacity-75" : ""}`}
    >
      <div className="flex min-w-0 items-start gap-3">
        {!isUpstream && team.status === "active" && (
          <Checkbox
            checked={selected}
            onCheckedChange={(value) => onSelectedChange(value === true)}
            aria-label={t("skills.expertTeams.management.selectForMerge", {
              name: team.name,
            })}
            className="mt-3"
          />
        )}
        <div className="flex h-10 w-10 flex-none items-center justify-center rounded-md bg-muted">
          <TeamIcon className="h-5 w-5 text-muted-foreground" />
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 flex-wrap items-start gap-2">
            <h3 className="min-w-0 flex-1 break-words text-sm font-semibold">
              {team.name}
            </h3>
            <Badge variant="outline" className="font-normal">
              {isUpstream
                ? t("skills.expertTeams.upstream")
                : t("skills.expertTeams.virtual")}
            </Badge>
            <Badge
              variant={
                team.insights.healthStatus === "healthy"
                  ? "secondary"
                  : "outline"
              }
              className={
                team.insights.healthStatus === "error"
                  ? "font-normal text-destructive"
                  : team.insights.healthStatus === "warning"
                    ? "font-normal text-amber-600"
                    : "font-normal text-emerald-600"
              }
            >
              {t(`skills.expertTeams.health.${team.insights.healthStatus}`)}
            </Badge>
            {team.classification.locked && (
              <Badge variant="outline" className="gap-1 font-normal">
                <LockKeyhole className="h-3 w-3" />
                {t("skillsClassification.lockedBadge")}
              </Badge>
            )}
          </div>
          <p className="mt-1 break-words text-sm leading-5 text-muted-foreground">
            {team.description}
          </p>
        </div>
      </div>

      <div className="mt-3 flex min-h-6 flex-wrap items-center gap-1.5">
        {categories.length > 0 ? (
          categories.map((category) => (
            <Badge
              key={`${team.id}-${category}`}
              variant="secondary"
              className="font-normal"
            >
              {categoryLabel(t, category)}
            </Badge>
          ))
        ) : (
          <Badge
            variant="outline"
            className="font-normal text-muted-foreground"
          >
            {t("skillsClassification.unclassified")}
          </Badge>
        )}
        {team.classification.status === "stale" && (
          <Badge variant="outline" className="font-normal text-amber-600">
            {t("skillsClassification.stale")}
          </Badge>
        )}
        <div className="ml-auto flex items-center gap-1">
          {team.status === "active" && (
            <>
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className="h-7 w-7"
                title={
                  categories.length > 0
                    ? t("skillsClassification.reclassify")
                    : t("skillsClassification.aiClassify")
                }
                disabled={isClassifying || team.classification.locked}
                onClick={() => onClassify(team)}
              >
                {isClassifying ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Sparkles className="h-3.5 w-3.5" />
                )}
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className="h-7 w-7"
                title={t("skillsClassification.manualClassify")}
                onClick={() => onEditClassification(team)}
              >
                <Pencil className="h-3.5 w-3.5" />
              </Button>
            </>
          )}
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="h-7 w-7"
            title={t("skills.expertTeams.management.title")}
            onClick={() => onManage(team)}
          >
            <Settings2 className="h-3.5 w-3.5" />
          </Button>
        </div>
      </div>

      <div className="mt-3 grid gap-2 text-xs text-muted-foreground">
        {isUpstream ? (
          <>
            <div className="flex min-w-0 items-start gap-2">
              <GitBranch className="mt-0.5 h-3.5 w-3.5 flex-none" />
              <span className="min-w-0 break-all">
                {team.upstreamKey ?? t("common.unknown")}
              </span>
            </div>
            <div className="flex min-w-0 items-start gap-2">
              <FolderTree className="mt-0.5 h-3.5 w-3.5 flex-none" />
              <span className="min-w-0 break-all">
                {team.projectionDirectory ?? t("common.unknown")}
              </span>
            </div>
          </>
        ) : (
          <div className="flex min-w-0 items-start gap-2">
            <Network className="mt-0.5 h-3.5 w-3.5 flex-none" />
            <span>{t("skills.expertTeams.virtualNotice")}</span>
          </div>
        )}
      </div>

      <details className="group mt-4 border-t border-border-default pt-3">
        <summary className="flex cursor-pointer list-none items-center gap-2 text-xs font-medium text-foreground [&::-webkit-details-marker]:hidden">
          <UsersRound className="h-3.5 w-3.5" />
          {t("skills.expertTeams.members", {
            count: team.members.length,
          })}
          <ChevronDown className="ml-auto h-3.5 w-3.5 transition-transform group-open:rotate-180" />
        </summary>
        <div className="mt-2 divide-y divide-border-default">
          {team.members.map((member) => (
            <div
              key={`${team.id}-${member.skillDirectory}`}
              className="min-w-0 py-2 text-xs"
            >
              <p className="break-words font-medium text-foreground">
                {member.skillName}
              </p>
              <p className="mt-0.5 break-words text-muted-foreground">
                {member.description}
              </p>
              <p className="mt-0.5 break-all text-muted-foreground">
                {member.skillDirectory}
              </p>
            </div>
          ))}
        </div>
      </details>

      <p className="mt-3 text-xs text-muted-foreground">
        {t("skills.expertTeams.updatedAt", {
          time: formatUpdatedAt(team.updatedAt),
        })}
      </p>
    </article>
  );
}

function FeaturedTeam({
  team,
  onSelectCategory,
}: {
  team: SkillExpertTeam;
  onSelectCategory: (category: CategoryFilter) => void;
}) {
  const { t } = useTranslation();
  const category = teamCategories(team)[0];

  return (
    <article className="min-w-[240px] flex-1 rounded-md border border-border-default bg-background p-4">
      <div className="flex items-center justify-between gap-2">
        <Badge
          variant={category ? "secondary" : "outline"}
          className="font-normal"
        >
          {category
            ? categoryLabel(t, category)
            : t("skillsClassification.unclassified")}
        </Badge>
        <span className="text-xs text-muted-foreground">
          {t("skills.expertTeams.featuredMembers", {
            count: team.members.length,
          })}
        </span>
      </div>
      <h3 className="mt-3 break-words text-sm font-semibold">{team.name}</h3>
      <p className="mt-1 line-clamp-2 break-words text-sm text-muted-foreground">
        {team.description}
      </p>
      <button
        type="button"
        className="mt-3 text-xs font-medium text-blue-600 hover:underline dark:text-blue-400"
        onClick={() =>
          onSelectCategory(
            category ? (category as CategoryFilter) : "unclassified",
          )
        }
      >
        {t("skills.expertTeams.viewCategory")}
      </button>
    </article>
  );
}

export function ExpertTeamsPanel() {
  const { t } = useTranslation();
  const {
    data: teams = [],
    isLoading,
    isFetching,
    refetch,
  } = useSkillExpertTeams();
  const [selectedCategory, setSelectedCategory] =
    useState<CategoryFilter>("all");
  const [statusFilter, setStatusFilter] = useState<TeamStatusFilter>("active");
  const [sortBy, setSortBy] = useState<ExpertTeamSort>("comprehensive");
  const [search, setSearch] = useState("");
  const [selectedTeamIds, setSelectedTeamIds] = useState<string[]>([]);
  const [managementTarget, setManagementTarget] =
    useState<SkillExpertTeam | null>(null);
  const [splitTarget, setSplitTarget] = useState<SkillExpertTeam | null>(null);
  const [mergeOpen, setMergeOpen] = useState(false);
  const [classificationTarget, setClassificationTarget] =
    useState<SkillClassificationTarget | null>(null);
  const classifyMutation = useClassifySkillEntities();

  const activeTeams = useMemo(
    () => teams.filter((team) => team.status === "active"),
    [teams],
  );
  const archivedTeamCount = teams.length - activeTeams.length;

  useEffect(() => {
    const selectable = new Set(
      activeTeams
        .filter((team) => team.kind === "virtual")
        .map((team) => team.id),
    );
    setSelectedTeamIds((current) =>
      current.filter((teamId) => selectable.has(teamId)),
    );
  }, [activeTeams]);

  const classifyTeams = async (teamIds: string[], force: boolean) => {
    if (teamIds.length === 0) return;
    try {
      const result = await classifyMutation.mutateAsync({
        teamIds,
        skillDirectories: [],
        includeTeamMembers: true,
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

  const pendingTeamIds = activeTeams
    .filter(
      (team) =>
        !team.classification.locked &&
        team.classification.status !== "classified",
    )
    .map((team) => team.id);

  const memberCount = activeTeams.reduce(
    (total, team) => total + team.members.length,
    0,
  );

  const filteredTeams = useMemo(() => {
    const query = search.trim().toLocaleLowerCase();
    const visible = teams.filter((team) => {
      if (team.status !== statusFilter) return false;
      const categories = teamCategories(team);
      const isUnclassified = team.classification.status !== "classified";
      if (
        selectedCategory === "unclassified"
          ? !isUnclassified
          : selectedCategory !== "all" && !categories.includes(selectedCategory)
      ) {
        return false;
      }
      if (!query) return true;
      const searchable = [
        team.name,
        team.description,
        team.upstreamKey,
        team.projectionDirectory,
        ...categories,
        ...team.members.flatMap((member) => [
          member.skillName,
          member.description,
          member.skillDirectory,
        ]),
      ]
        .filter(Boolean)
        .join(" ")
        .toLocaleLowerCase();
      return searchable.includes(query);
    });

    return [...visible].sort((left, right) => {
      if (sortBy === "latest") {
        return (
          right.updatedAt - left.updatedAt ||
          left.name.localeCompare(right.name)
        );
      }
      if (sortBy === "hot") {
        return (
          right.members.length - left.members.length ||
          right.updatedAt - left.updatedAt ||
          left.name.localeCompare(right.name)
        );
      }
      const leftScore =
        left.members.length * 100 +
        (left.kind === "upstream" ? 10 : 0) +
        teamCategories(left).length;
      const rightScore =
        right.members.length * 100 +
        (right.kind === "upstream" ? 10 : 0) +
        teamCategories(right).length;
      return (
        rightScore - leftScore ||
        right.updatedAt - left.updatedAt ||
        left.name.localeCompare(right.name)
      );
    });
  }, [search, selectedCategory, sortBy, statusFilter, teams]);

  const featuredTeams = useMemo(
    () =>
      [...activeTeams]
        .sort(
          (left, right) =>
            right.members.length - left.members.length ||
            right.updatedAt - left.updatedAt ||
            left.name.localeCompare(right.name),
        )
        .slice(0, 3),
    [activeTeams],
  );

  const selectedTeams = activeTeams.filter((team) =>
    selectedTeamIds.includes(team.id),
  );

  const toggleTeamSelection = (teamId: string, selected: boolean) => {
    setSelectedTeamIds((current) =>
      selected
        ? current.includes(teamId)
          ? current
          : [...current, teamId]
        : current.filter((item) => item !== teamId),
    );
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center justify-between gap-3 pb-3">
        <div>
          <p className="text-sm text-muted-foreground">
            {t("skills.expertTeams.summaryWithArchived", {
              teams: activeTeams.length,
              members: memberCount,
              archived: archivedTeamCount,
            })}
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 gap-1 text-xs"
            onClick={() => setMergeOpen(true)}
            disabled={selectedTeams.length < 2}
          >
            <GitMerge className="h-3.5 w-3.5" />
            {t("skills.expertTeams.management.mergeSelected", {
              count: selectedTeams.length,
            })}
          </Button>
          <Button
            type="button"
            variant="outline"
            size="sm"
            className="h-7 gap-1 text-xs"
            onClick={() => void classifyTeams(pendingTeamIds, false)}
            disabled={pendingTeamIds.length === 0 || classifyMutation.isPending}
          >
            {classifyMutation.isPending ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Sparkles className="h-3.5 w-3.5" />
            )}
            {t("skillsClassification.classifyPending", {
              count: pendingTeamIds.length,
            })}
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="h-7 w-7"
            title={t("common.refresh")}
            onClick={() => void refetch()}
            disabled={isFetching}
          >
            {isFetching ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <RefreshCw className="h-3.5 w-3.5" />
            )}
          </Button>
        </div>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto overflow-x-hidden pb-24">
        {isLoading ? (
          <div className="flex h-48 items-center justify-center">
            <Loader2 className="h-5 w-5 animate-spin text-muted-foreground" />
          </div>
        ) : teams.length === 0 ? (
          <div className="flex h-48 flex-col items-center justify-center text-center">
            <UsersRound className="mb-3 h-8 w-8 text-muted-foreground" />
            <h3 className="text-sm font-medium">
              {t("skills.expertTeams.empty")}
            </h3>
            <p className="mt-1 text-sm text-muted-foreground">
              {t("skills.expertTeams.emptyDescription")}
            </p>
          </div>
        ) : (
          <div className="space-y-5">
            {statusFilter === "active" && featuredTeams.length > 0 && (
              <section className="space-y-3">
                <div className="flex items-center gap-2">
                  <Sparkles className="h-4 w-4 text-amber-500" />
                  <h2 className="text-sm font-semibold">
                    {t("skills.expertTeams.featured")}
                  </h2>
                </div>
                <div className="flex gap-3 overflow-x-auto pb-1">
                  {featuredTeams.map((team) => (
                    <FeaturedTeam
                      key={team.id}
                      team={team}
                      onSelectCategory={setSelectedCategory}
                    />
                  ))}
                </div>
              </section>
            )}

            <section className="space-y-3">
              <div className="flex min-w-0 flex-wrap items-center gap-3">
                <div className="flex h-9 items-center rounded-md border border-border-default p-0.5">
                  {(["active", "archived"] as TeamStatusFilter[]).map(
                    (status) => (
                      <button
                        key={status}
                        type="button"
                        aria-pressed={statusFilter === status}
                        className={`h-7 px-3 text-xs font-medium transition-colors ${
                          statusFilter === status
                            ? "bg-muted text-foreground"
                            : "text-muted-foreground hover:text-foreground"
                        }`}
                        onClick={() => setStatusFilter(status)}
                      >
                        {t(`skills.expertTeams.status.${status}`)}
                      </button>
                    ),
                  )}
                </div>
                <div className="relative min-w-[200px] flex-1">
                  <Search className="pointer-events-none absolute left-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" />
                  <Input
                    value={search}
                    onChange={(event) => setSearch(event.target.value)}
                    placeholder={t("skills.expertTeams.searchPlaceholder")}
                    className="pl-9"
                  />
                </div>
                <Select
                  value={sortBy}
                  onValueChange={(value) => setSortBy(value as ExpertTeamSort)}
                >
                  <SelectTrigger className="w-[132px]">
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    <SelectItem value="comprehensive">
                      {t("skills.expertTeams.sort.comprehensive")}
                    </SelectItem>
                    <SelectItem value="hot">
                      {t("skills.expertTeams.sort.hot")}
                    </SelectItem>
                    <SelectItem value="latest">
                      {t("skills.expertTeams.sort.latest")}
                    </SelectItem>
                  </SelectContent>
                </Select>
              </div>

              <div
                className="flex gap-1 overflow-x-auto border-b border-border-default pb-1"
                role="tablist"
                aria-label={t("skills.expertTeams.categoryNavigation")}
              >
                {CATEGORY_FILTERS.map((category) => (
                  <button
                    key={category}
                    type="button"
                    role="tab"
                    aria-selected={selectedCategory === category}
                    onClick={() => setSelectedCategory(category)}
                    className={`whitespace-nowrap border-b-2 px-3 py-2 text-xs font-medium transition-colors ${
                      selectedCategory === category
                        ? "border-blue-500 text-blue-600 dark:text-blue-400"
                        : "border-transparent text-muted-foreground hover:text-foreground"
                    }`}
                  >
                    {categoryLabel(t, category)}
                  </button>
                ))}
              </div>
            </section>

            {filteredTeams.length === 0 ? (
              <div className="flex h-36 flex-col items-center justify-center text-center">
                <Search className="mb-2 h-6 w-6 text-muted-foreground" />
                <p className="text-sm font-medium">
                  {t("skills.expertTeams.noMatchingTeams")}
                </p>
              </div>
            ) : (
              <div className="grid gap-3 lg:grid-cols-2">
                {filteredTeams.map((team) => (
                  <ExpertTeamCard
                    key={team.id}
                    team={team}
                    selected={selectedTeamIds.includes(team.id)}
                    isClassifying={
                      classifyMutation.isPending &&
                      classifyMutation.variables?.teamIds.includes(team.id)
                    }
                    onClassify={(selectedTeam) =>
                      void classifyTeams([selectedTeam.id], true)
                    }
                    onSelectedChange={(selected) =>
                      toggleTeamSelection(team.id, selected)
                    }
                    onEditClassification={(selectedTeam) =>
                      setClassificationTarget({
                        entityKind: "expert_team",
                        entityId: selectedTeam.id,
                        name: selectedTeam.name,
                        classification: selectedTeam.classification,
                      })
                    }
                    onManage={setManagementTarget}
                  />
                ))}
              </div>
            )}
          </div>
        )}
      </div>

      <SkillClassificationDialog
        open={classificationTarget !== null}
        target={classificationTarget}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setClassificationTarget(null);
        }}
      />
      <ExpertTeamManagementDialog
        open={managementTarget !== null}
        team={managementTarget}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setManagementTarget(null);
        }}
        onSplit={(team) => {
          setManagementTarget(null);
          setSplitTarget(team);
        }}
      />
      <ExpertTeamSplitDialog
        open={splitTarget !== null}
        team={splitTarget}
        onOpenChange={(nextOpen) => {
          if (!nextOpen) setSplitTarget(null);
        }}
      />
      <ExpertTeamMergeDialog
        open={mergeOpen}
        teams={selectedTeams}
        onOpenChange={(nextOpen) => {
          setMergeOpen(nextOpen);
          if (!nextOpen) setSelectedTeamIds([]);
        }}
      />
    </div>
  );
}
