import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  ExpertTeamManagementDialog,
  ExpertTeamSplitDialog,
} from "@/components/skills/ExpertTeamManagementDialog";
import type { SkillExpertTeam, SkillExpertTeamMember } from "@/lib/api/skills";

const mocks = vi.hoisted(() => ({
  update: vi.fn(),
  split: vi.fn(),
  archive: vi.fn(),
  rebuild: vi.fn(),
  restore: vi.fn(),
  refetchRevisions: vi.fn(),
  state: {
    candidates: [] as SkillExpertTeamMember[],
    revisions: [] as Array<{
      revision: number;
      operation: string;
      createdAt: number;
    }>,
  },
}));

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, options?: Record<string, unknown>) =>
      (options?.defaultValue as string | undefined) ?? key,
  }),
}));

vi.mock("@/hooks/useSkills", () => ({
  useSkillExpertMemberCandidates: () => ({
    data: mocks.state.candidates,
    isLoading: false,
  }),
  useSkillExpertTeamRevisions: () => ({
    data: mocks.state.revisions,
    isLoading: false,
    isFetching: false,
    refetch: mocks.refetchRevisions,
  }),
  useUpdateSkillExpertTeam: () => ({
    mutateAsync: mocks.update,
    isPending: false,
  }),
  useMergeSkillExpertTeams: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useSplitSkillExpertTeam: () => ({
    mutateAsync: mocks.split,
    isPending: false,
  }),
  useArchiveSkillExpertTeam: () => ({
    mutateAsync: mocks.archive,
    isPending: false,
  }),
  useRestoreSkillExpertTeamRevision: () => ({
    mutateAsync: mocks.restore,
    isPending: false,
    variables: undefined,
  }),
  useRebuildSkillExpertTeam: () => ({
    mutateAsync: mocks.rebuild,
    isPending: false,
  }),
}));

function member(directory: string, source: string): SkillExpertTeamMember {
  return {
    skillDirectory: directory,
    skillName: directory.toUpperCase(),
    description: `${directory} capabilities`,
    sourceKey: source,
    capabilities: [`${directory}-capability`],
  };
}

function team(
  kind: "virtual" | "upstream",
  status: "active" | "archived" = "active",
): SkillExpertTeam {
  const members = [
    member("alpha", "github:a/repo"),
    member("beta", "github:b/repo"),
    member("gamma", "github:c/repo"),
    member("delta", "github:d/repo"),
  ];
  return {
    id: `${kind}-team`,
    name: kind === "virtual" ? "Virtual Team" : "Upstream Team",
    description: "Cross-source expert capabilities",
    categories: ["engineering"],
    classification: {
      entityKind: "expert_team",
      entityId: `${kind}-team`,
      primaryCategory: "engineering",
      secondaryCategories: [],
      platformTags: [],
      capabilityTags: [],
      status: "classified",
      source: "ai",
      locked: false,
      taxonomyVersion: 2,
      updatedAt: 100,
    },
    kind,
    upstreamKey: kind === "upstream" ? "github:owner/repo" : undefined,
    projectionDirectory: kind === "upstream" ? "upstream-expert" : undefined,
    status,
    members,
    insights: {
      healthStatus: "healthy",
      healthIssues: [],
      contextBudget: {
        catalogTokens: 100,
        allMemberTokens: 1_000,
        routedPeakTokens: 400,
        estimatedSavedTokens: 600,
      },
      routes: members.map((item) => ({
        skillDirectory: item.skillDirectory,
        skillName: item.skillName,
        description: item.description,
        capabilities: item.capabilities,
        instructionPath: `${item.skillDirectory}/SKILL.md`,
        estimatedTokens: 300,
        available: true,
      })),
    },
    updatedAt: 100,
  };
}

describe("ExpertTeamManagementDialog", () => {
  beforeEach(() => {
    mocks.update.mockReset().mockResolvedValue(team("virtual"));
    mocks.split.mockReset().mockResolvedValue([]);
    mocks.archive.mockReset().mockResolvedValue(true);
    mocks.rebuild.mockReset().mockResolvedValue(team("upstream"));
    mocks.restore.mockReset().mockResolvedValue(team("virtual"));
    mocks.refetchRevisions.mockReset();
    mocks.state.candidates = [
      ...team("virtual").members,
      member("epsilon", "github:e/repo"),
    ];
    mocks.state.revisions = [];
  });

  it("saves virtual-team metadata and adjusted members", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    render(
      <ExpertTeamManagementDialog
        team={team("virtual")}
        open
        onOpenChange={onOpenChange}
        onSplit={vi.fn()}
      />,
    );

    const nameInput = screen.getByDisplayValue("Virtual Team");
    await user.clear(nameInput);
    await user.type(nameInput, "Edited Team");
    await user.click(
      screen.getByRole("tab", {
        name: "skills.expertTeams.management.tabs.members",
      }),
    );
    await user.click(screen.getAllByRole("checkbox").at(-1)!);
    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(mocks.update).toHaveBeenCalledWith({
        teamId: "virtual-team",
        name: "Edited Team",
        description: "Cross-source expert capabilities",
        memberDirectories: ["alpha", "beta", "gamma", "delta", "epsilon"],
      }),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("rebuilds an upstream team from its source", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    render(
      <ExpertTeamManagementDialog
        team={team("upstream")}
        open
        onOpenChange={onOpenChange}
        onSplit={vi.fn()}
      />,
    );

    await user.click(
      screen.getByRole("button", {
        name: "skills.expertTeams.management.rebuild",
      }),
    );

    await waitFor(() =>
      expect(mocks.rebuild).toHaveBeenCalledWith("upstream-team"),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("restores an archived team from history", async () => {
    const user = userEvent.setup();
    mocks.state.revisions = [
      { revision: 3, operation: "archive", createdAt: 100 },
    ];
    const onOpenChange = vi.fn();
    render(
      <ExpertTeamManagementDialog
        team={team("virtual", "archived")}
        open
        onOpenChange={onOpenChange}
        onSplit={vi.fn()}
      />,
    );

    await user.click(
      screen.getByRole("tab", {
        name: "skills.expertTeams.management.tabs.history",
      }),
    );
    await user.click(
      await screen.findByRole("button", {
        name: "skills.expertTeams.management.restore",
      }),
    );

    await waitFor(() =>
      expect(mocks.restore).toHaveBeenCalledWith({
        teamId: "virtual-team",
        revision: 3,
      }),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});

describe("ExpertTeamSplitDialog", () => {
  it("submits a valid two-and-two split", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    render(
      <ExpertTeamSplitDialog
        team={team("virtual")}
        open
        onOpenChange={onOpenChange}
      />,
    );

    const inputs = screen.getAllByRole("textbox");
    await user.type(inputs[0], "Split Team");
    await user.type(inputs[1], "Split capabilities");
    const checkboxes = screen.getAllByRole("checkbox");
    await user.click(checkboxes[0]);
    await user.click(checkboxes[1]);
    await user.click(
      screen.getByRole("button", {
        name: "skills.expertTeams.management.split",
      }),
    );

    await waitFor(() =>
      expect(mocks.split).toHaveBeenCalledWith({
        teamId: "virtual-team",
        memberDirectories: ["alpha", "beta"],
        name: "Split Team",
        description: "Split capabilities",
      }),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});
