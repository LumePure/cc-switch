import { createRef } from "react";
import {
  render,
  screen,
  waitFor,
  act,
  fireEvent,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi, beforeEach } from "vitest";

import UnifiedSkillsPanel, {
  type UnifiedSkillsPanelHandle,
} from "@/components/skills/UnifiedSkillsPanel";
import type {
  InstalledSkill,
  SkillCategoryDefinition,
  SkillChangeBatchSummary,
  SkillClassification,
  SkillExpertTeam,
} from "@/lib/api/skills";
import { createTestQueryClient } from "../utils/testQueryClient";

const scanUnmanagedMock = vi.fn();
const toggleSkillAppMock = vi.fn();
const bulkToggleSkillAppMock = vi.fn();
const uninstallSkillMock = vi.fn();
const importSkillsMock = vi.fn();
const installFromZipMock = vi.fn();
const deleteSkillBackupMock = vi.fn();
const restoreSkillBackupMock = vi.fn();
const refetchExpertTeamsMock = vi.fn();
const refetchPendingChangeBatchesMock = vi.fn();
let pendingChangeBatchesMock: SkillChangeBatchSummary[] = [];
let installedSkillsMock: InstalledSkill[] = [];
let skillClassificationsMock: SkillClassification[] = [];
let categoryDefinitionsMock: SkillCategoryDefinition[] = [];

const healthyInsights = (
  directory: string,
  name: string,
  instructionPath: string,
): SkillExpertTeam["insights"] => ({
  healthStatus: "healthy",
  healthIssues: [],
  contextBudget: {
    catalogTokens: 20,
    allMemberTokens: 100,
    routedPeakTokens: 120,
    estimatedSavedTokens: 0,
  },
  routes: [
    {
      skillDirectory: directory,
      skillName: name,
      description: name,
      capabilities: [],
      instructionPath,
      estimatedTokens: 100,
      available: true,
    },
  ],
});

const expertTeamsMock: SkillExpertTeam[] = [
  {
    id: "team-upstream",
    name: "Repository Tools",
    description: "Repository automation capabilities",
    categories: ["engineering", "office-suite"],
    classification: {
      entityKind: "expert_team",
      entityId: "team-upstream",
      primaryCategory: "engineering",
      secondaryCategories: ["office-suite"],
      platformTags: [],
      capabilityTags: [],
      status: "classified",
      source: "ai",
      locked: false,
      taxonomyVersion: 2,
      updatedAt: 1_785_686_400,
    },
    kind: "upstream",
    upstreamKey: "owner/repository",
    projectionDirectory: "repository-expert",
    status: "active",
    insights: healthyInsights(
      "release-notes",
      "Release Notes",
      "references/catalog.yaml",
    ),
    updatedAt: 1_785_686_400,
    members: [
      {
        skillDirectory: "release-notes",
        skillName: "Release Notes",
        description: "Build release notes",
        sourceKey: "owner/repository",
        instructionPath: "references/catalog.yaml",
        capabilities: ["release-notes"],
      },
    ],
  },
  {
    id: "team-virtual",
    name: "Delivery Team",
    description: "Cross-upstream delivery capabilities",
    categories: ["operations"],
    classification: {
      entityKind: "expert_team",
      entityId: "team-virtual",
      primaryCategory: "operations",
      secondaryCategories: [],
      platformTags: [],
      capabilityTags: [],
      status: "classified",
      source: "ai",
      locked: false,
      taxonomyVersion: 2,
      updatedAt: 1_785_686_400,
    },
    kind: "virtual",
    status: "active",
    insights: healthyInsights("deploy", "Deploy", "deploy/SKILL.md"),
    updatedAt: 1_785_686_400,
    members: [
      {
        skillDirectory: "deploy",
        skillName: "Deploy",
        description: "Deploy applications",
        sourceKey: "other/repository",
        capabilities: ["deploy"],
      },
    ],
  },
];

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
  },
}));

vi.mock("@/hooks/useSkills", () => ({
  useInstalledSkills: () => ({
    data: installedSkillsMock,
    isLoading: false,
  }),
  useSkillExpertTeams: () => ({
    data: expertTeamsMock,
    isLoading: false,
    isFetching: false,
    refetch: refetchExpertTeamsMock,
  }),
  useSkillExpertMemberCandidates: () => ({
    data: [],
    isLoading: false,
  }),
  useSkillExpertTeamRevisions: () => ({
    data: [],
    isLoading: false,
    isFetching: false,
    refetch: vi.fn(),
  }),
  useUpdateSkillExpertTeam: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useMergeSkillExpertTeams: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useSplitSkillExpertTeam: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useArchiveSkillExpertTeam: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useRestoreSkillExpertTeamRevision: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useRebuildSkillExpertTeam: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useClassifySkillEntities: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useSkillClassifications: () => ({ data: skillClassificationsMock }),
  useSkillCategoryDefinitions: () => ({ data: categoryDefinitionsMock }),
  useSaveSkillClassification: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  useSaveSkillUpdatePolicy: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
  usePendingSkillChangeBatches: () => ({
    data: pendingChangeBatchesMock,
    refetch: refetchPendingChangeBatchesMock,
  }),
  useSkillBackups: () => ({
    data: [],
    refetch: vi.fn(),
    isFetching: false,
  }),
  useDeleteSkillBackup: () => ({
    mutateAsync: deleteSkillBackupMock,
    isPending: false,
  }),
  useToggleSkillApp: () => ({
    mutateAsync: toggleSkillAppMock,
  }),
  useBulkToggleSkillApp: () => ({
    mutateAsync: bulkToggleSkillAppMock,
    isPending: false,
    variables: undefined,
  }),
  useRestoreSkillBackup: () => ({
    mutateAsync: restoreSkillBackupMock,
    isPending: false,
  }),
  useUninstallSkill: () => ({
    mutateAsync: uninstallSkillMock,
  }),
  useScanUnmanagedSkills: () => ({
    data: [
      {
        directory: "shared-skill",
        name: "Shared Skill",
        description: "Imported from Grok Build",
        foundIn: ["grokbuild"],
        path: "/tmp/shared-skill",
      },
    ],
    refetch: scanUnmanagedMock,
  }),
  useImportSkillsFromApps: () => ({
    mutateAsync: importSkillsMock,
  }),
  useInstallSkillsFromZip: () => ({
    mutateAsync: installFromZipMock,
  }),
  useCheckSkillUpdates: () => ({
    data: [],
    refetch: vi.fn(),
    isFetching: false,
  }),
  useUpdateSkill: () => ({
    mutateAsync: vi.fn(),
    isPending: false,
  }),
}));

describe("UnifiedSkillsPanel", () => {
  beforeEach(() => {
    scanUnmanagedMock.mockResolvedValue({
      data: [
        {
          directory: "shared-skill",
          name: "Shared Skill",
          description: "Imported from Grok Build",
          foundIn: ["grokbuild"],
          path: "/tmp/shared-skill",
        },
      ],
    });
    toggleSkillAppMock.mockReset();
    bulkToggleSkillAppMock.mockReset();
    uninstallSkillMock.mockReset();
    importSkillsMock.mockReset();
    installFromZipMock.mockReset();
    deleteSkillBackupMock.mockReset();
    restoreSkillBackupMock.mockReset();
    refetchExpertTeamsMock.mockReset();
    refetchPendingChangeBatchesMock.mockReset();
    pendingChangeBatchesMock = [];
    installedSkillsMock = [];
    skillClassificationsMock = [];
    categoryDefinitionsMock = [];
  });

  it("opens the import dialog without crashing when app toggles render", async () => {
    const ref = createRef<UnifiedSkillsPanelHandle>();

    render(
      <UnifiedSkillsPanel
        ref={ref}
        onOpenDiscovery={() => {}}
        currentApp="claude"
      />,
    );

    await act(async () => {
      await ref.current?.openImport();
    });

    await waitFor(() => {
      expect(screen.getByText("skills.import")).toBeInTheDocument();
      expect(screen.getByText("Shared Skill")).toBeInTheDocument();
      expect(screen.getByText("/tmp/shared-skill")).toBeInTheDocument();
    });

    await act(async () => {
      screen.getByText("skills.importSelected").click();
    });

    await waitFor(() => {
      expect(importSkillsMock).toHaveBeenCalledWith([
        {
          directory: "shared-skill",
          apps: expect.objectContaining({ grokbuild: true }),
        },
      ]);
    });
  });

  it("shows persisted upstream and virtual expert teams", async () => {
    const user = userEvent.setup();
    render(
      <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
    );

    await user.click(
      screen.getByRole("tab", { name: "skills.expertTeams.tab" }),
    );

    expect(
      (await screen.findAllByText("Repository Tools")).length,
    ).toBeGreaterThan(0);
    expect(screen.getByText("owner/repository")).toBeInTheDocument();
    expect(screen.getByText("repository-expert")).toBeInTheDocument();
    expect(screen.getAllByText("Delivery Team").length).toBeGreaterThan(0);
    expect(
      screen.getByText("skills.expertTeams.virtualNotice"),
    ).toBeInTheDocument();

    fireEvent.click(screen.getAllByText("skills.expertTeams.members")[0]);
    expect(screen.getByText("Release Notes")).toBeVisible();
  });

  it("filters expert teams through the category navigation", async () => {
    const user = userEvent.setup();
    render(
      <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
    );

    await user.click(
      screen.getByRole("tab", { name: "skills.expertTeams.tab" }),
    );
    expect(
      screen.getAllByRole("heading", { name: "Repository Tools" }),
    ).toHaveLength(2);

    await user.click(
      screen.getByRole("tab", {
        name: "operations",
      }),
    );

    expect(
      screen.getAllByRole("heading", { name: "Repository Tools" }),
    ).toHaveLength(1);
    expect(
      screen.getAllByRole("heading", { name: "Delivery Team" }),
    ).toHaveLength(2);

    await user.click(
      screen.getByRole("tab", {
        name: "office-suite",
      }),
    );

    expect(
      screen.getAllByRole("heading", { name: "Repository Tools" }),
    ).toHaveLength(2);
    expect(
      screen.getAllByRole("heading", { name: "Delivery Team" }),
    ).toHaveLength(1);
  });

  it("filters standalone Skills by their concrete category", async () => {
    installedSkillsMock = [
      {
        id: "skill:engineering",
        name: "Engineering Skill",
        directory: "engineering-skill",
        apps: {
          claude: false,
          codex: false,
          gemini: false,
          opencode: false,
          openclaw: false,
          hermes: false,
        },
        installedAt: 1,
        updatedAt: 1,
      },
      {
        id: "skill:office",
        name: "Office Skill",
        directory: "office-skill",
        apps: {
          claude: false,
          codex: false,
          gemini: false,
          opencode: false,
          openclaw: false,
          hermes: false,
        },
        installedAt: 1,
        updatedAt: 1,
      },
    ];
    skillClassificationsMock = [
      {
        entityKind: "skill",
        entityId: "engineering-skill",
        primaryCategory: "engineering",
        secondaryCategories: [],
        platformTags: [],
        capabilityTags: [],
        status: "classified",
        source: "ai",
        locked: false,
        taxonomyVersion: 2,
        updatedAt: 1,
      },
      {
        entityKind: "skill",
        entityId: "office-skill",
        primaryCategory: "office-suite",
        secondaryCategories: [],
        platformTags: ["feishu"],
        capabilityTags: [],
        status: "classified",
        source: "ai",
        locked: false,
        taxonomyVersion: 2,
        updatedAt: 1,
      },
    ];
    categoryDefinitionsMock = [
      {
        id: "engineering",
        description: "Engineering",
        examples: [],
        excludes: [],
      },
      {
        id: "office-suite",
        description: "Office suite",
        examples: [],
        excludes: [],
      },
    ];
    const user = userEvent.setup();
    render(
      <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />,
    );

    expect(screen.getByText("Engineering Skill")).toBeInTheDocument();
    expect(screen.getByText("Office Skill")).toBeInTheDocument();
    await user.click(screen.getByRole("combobox"));
    await user.click(screen.getByRole("option", { name: "office-suite" }));

    expect(screen.queryByText("Engineering Skill")).not.toBeInTheDocument();
    expect(screen.getByText("Office Skill")).toBeInTheDocument();
  });

  it("reopens a deferred Skills change batch from the Skills page", async () => {
    pendingChangeBatchesMock = [
      {
        id: "batch-deferred",
        status: "ready",
        changes: [
          {
            kind: "modified",
            skill: "shared-skill",
            changedFiles: ["skills/shared-skill/SKILL.md"],
          },
        ],
        firstEventAt: 10,
        lastEventAt: 20,
        readyAt: 80,
      },
    ];
    const user = userEvent.setup();

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />
      </QueryClientProvider>,
    );

    await user.click(
      screen.getByRole("button", { name: "skillsChange.pendingScan" }),
    );

    expect(await screen.findByText("skillsScan.title")).toBeInTheDocument();
  });

  it("filters installed skills by searchable metadata", async () => {
    installedSkillsMock = [
      {
        id: "skill:alpha",
        name: "Alpha Writer",
        description: "Office automation",
        directory: "alpha-writer",
        repoOwner: "acme",
        repoName: "tools",
        apps: { claude: false, codex: false, gemini: false, opencode: false, openclaw: false, hermes: false },
        installedAt: 1,
        updatedAt: 1,
      },
      {
        id: "skill:beta",
        name: "Beta Deploy",
        description: "Engineering automation",
        directory: "beta-deploy",
        repoOwner: "other",
        repoName: "infra",
        apps: { claude: false, codex: false, gemini: false, opencode: false, openclaw: false, hermes: false },
        installedAt: 1,
        updatedAt: 1,
      },
    ];

    const user = userEvent.setup();
    render(<UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />);

    expect(screen.getByText("Alpha Writer")).toBeInTheDocument();
    expect(screen.getByText("Beta Deploy")).toBeInTheDocument();
    await user.type(screen.getByRole("textbox"), "infra");

    expect(screen.queryByText("Alpha Writer")).not.toBeInTheDocument();
    expect(screen.getByText("Beta Deploy")).toBeInTheDocument();
  });

  it("runs bulk app toggles through the serial mutation", async () => {
    installedSkillsMock = [
      {
        id: "skill:alpha",
        name: "Alpha",
        directory: "alpha",
        apps: { claude: false, codex: false, gemini: false, opencode: false, openclaw: false, hermes: false },
        installedAt: 1,
        updatedAt: 1,
      },
      {
        id: "skill:beta",
        name: "Beta",
        directory: "beta",
        apps: { claude: false, codex: false, gemini: false, opencode: false, openclaw: false, hermes: false },
        installedAt: 1,
        updatedAt: 1,
      },
    ];
    bulkToggleSkillAppMock.mockResolvedValue({ succeeded: ["skill:alpha", "skill:beta"], failed: [] });

    const user = userEvent.setup();
    render(<UnifiedSkillsPanel onOpenDiscovery={() => {}} currentApp="claude" />);
    await user.click(screen.getAllByRole("checkbox", { name: "common.enableAllForApp" })[0]);

    await waitFor(() => {
      expect(bulkToggleSkillAppMock).toHaveBeenCalledWith({
        ids: ["skill:alpha", "skill:beta"],
        app: "claude",
        enabled: true,
      });
    });
  });
});
