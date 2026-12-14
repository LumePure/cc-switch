import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { SkillsScanDialog } from "@/components/skills/SkillsScanDialog";
import type {
  SkillChangeBatchSummary,
  SkillExpertTeam,
  SkillScanPreflight,
  SkillScanReview,
} from "@/lib/api/skills";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

vi.mock("sonner", () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}));

const { tMock } = vi.hoisted(() => ({
  tMock: vi.fn((key: string) => key),
}));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: tMock }),
}));

const batch: SkillChangeBatchSummary = {
  id: "batch-review",
  status: "review",
  changes: [
    {
      kind: "modified",
      skill: "release-notes",
      changedFiles: ["release-notes/SKILL.md"],
    },
  ],
  firstEventAt: 10,
  lastEventAt: 20,
  readyAt: 80,
};

const review: SkillScanReview = {
  batchId: batch.id,
  status: "review",
  provider: {
    appType: "codex",
    providerId: "provider-1",
    providerName: "Provider One",
    modelId: "model-1",
    protocol: "openai_chat",
  },
  manifestHash: "manifest-1",
  files: [
    {
      path: "release-notes/SKILL.md",
      skillDirectory: "release-notes",
      mode: "full",
      bytes: 100,
      chars: 100,
      sha256: "file-1",
    },
  ],
  inputChars: 100,
  estimatedInputTokens: 25,
  riskSummary: { high: 0, medium: 0, low: 0 },
  riskFindings: [],
  skills: [
    {
      directory: "release-notes",
      name: "Release Notes",
      summary: "Build release notes",
      capabilities: ["summarize", "format"],
      sourceKey: "owner/repository",
    },
  ],
  teams: [
    {
      id: "team-1",
      kind: "upstream",
      upstreamKey: "owner/repository",
      name: "Repository Tools",
      description: "Repository automation capabilities",
      memberDirectories: ["release-notes"],
      reason: "Same upstream",
      changesSkillDirectories: true,
    },
  ],
  completedAt: 100,
};

const appliedTeam: SkillExpertTeam = {
  id: "team-1",
  name: "Repository Tools",
  description: "Repository automation capabilities",
  categories: ["engineering"],
  classification: {
    entityKind: "expert_team",
    entityId: "team-1",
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
  kind: "upstream",
  upstreamKey: "owner/repository",
  projectionDirectory: "repository-expert",
  status: "active",
  insights: {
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
        skillDirectory: "release-notes",
        skillName: "Release Notes",
        description: "Build release notes",
        capabilities: ["release-notes"],
        instructionPath: "references/catalog.yaml",
        estimatedTokens: 100,
        available: true,
      },
    ],
  },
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
  updatedAt: 100,
};

describe("SkillsScanDialog", () => {
  it("labels compacted Skill files as summaries and keeps full-file sizes", async () => {
    const preflight: SkillScanPreflight = {
      batchId: batch.id,
      provider: {
        appType: "codex",
        providerId: "provider-1",
        providerName: "Provider One",
        modelId: "model-1",
        protocol: "openai_chat",
      },
      manifestHash: "manifest-preview",
      files: [
        {
          path: "release-notes/SKILL.md",
          skillDirectory: "release-notes",
          mode: "summary",
          bytes: 8_000,
          chars: 1_500,
          sha256: "summary-file",
        },
        {
          path: "release-notes/references/catalog.yaml",
          skillDirectory: "release-notes",
          mode: "full",
          bytes: 1_024,
          chars: 1_000,
          sha256: "full-file",
        },
      ],
      skippedFiles: [],
      skills: [],
      inputChars: 2_500,
      estimatedInputTokens: 625,
      estimatedUncachedInputTokens: 625,
      estimatedSavedTokens: 0,
      cachedSkillCount: 0,
      riskSummary: { high: 0, medium: 0, low: 0 },
      riskFindings: [],
    };

    server.use(
      http.post(`${TAURI_ENDPOINT}/get_skill_scan_config`, () =>
        HttpResponse.json({
          enabled: true,
          appType: "codex",
          providerId: "provider-1",
          modelId: "model-1",
          protocol: "openai_chat",
          updatedAt: 100,
        }),
      ),
      http.post(`${TAURI_ENDPOINT}/list_skill_scan_provider_options`, () =>
        HttpResponse.json([
          {
            appType: "codex",
            providerId: "provider-1",
            providerName: "Provider One",
            defaultModel: "model-1",
            hasBaseUrl: true,
            hasApiKey: true,
            recommendedForOpenaiChat: true,
          },
        ]),
      ),
      http.post(`${TAURI_ENDPOINT}/get_skill_scan_review`, () =>
        HttpResponse.json(null),
      ),
      http.post(`${TAURI_ENDPOINT}/preview_skill_change_scan`, () =>
        HttpResponse.json(preflight),
      ),
    );

    render(
      <QueryClientProvider client={createTestQueryClient()}>
        <SkillsScanDialog
          open
          batch={batch}
          onOpenChange={vi.fn()}
          onApplied={vi.fn()}
        />
      </QueryClientProvider>,
    );

    expect(
      await screen.findByText("release-notes/SKILL.md"),
    ).toBeInTheDocument();
    expect(tMock).toHaveBeenCalledWith("skillsScan.summaryChars", {
      chars: "1,500",
    });
    expect(screen.getByText("skillsScan.summaryChars")).toBeInTheDocument();
    expect(screen.getByText("1.0 KiB")).toBeInTheDocument();
    expect(screen.queryByText("7.8 KiB")).not.toBeInTheDocument();
  });

  it("applies only selected teams and updates the expert-team cache", async () => {
    let selectedTeamIds: string[] | undefined;
    server.use(
      http.post(`${TAURI_ENDPOINT}/get_skill_scan_config`, () =>
        HttpResponse.json(null),
      ),
      http.post(`${TAURI_ENDPOINT}/list_skill_scan_provider_options`, () =>
        HttpResponse.json([]),
      ),
      http.post(`${TAURI_ENDPOINT}/get_skill_scan_review`, () =>
        HttpResponse.json(review),
      ),
      http.post(
        `${TAURI_ENDPOINT}/apply_skill_expert_teams`,
        async ({ request }) => {
          const payload = (await request.json()) as {
            request: { batchId: string; selectedTeamIds: string[] };
          };
          selectedTeamIds = payload.request.selectedTeamIds;
          return HttpResponse.json({
            teams: [appliedTeam],
            projectionDirectories: ["repository-expert"],
            backupPaths: ["C:/backup/team-1"],
          });
        },
      ),
    );

    const onApplied = vi.fn();
    const queryClient = createTestQueryClient();
    render(
      <QueryClientProvider client={queryClient}>
        <SkillsScanDialog
          open
          batch={batch}
          onOpenChange={vi.fn()}
          onApplied={onApplied}
        />
      </QueryClientProvider>,
    );

    expect(await screen.findByText("Repository Tools")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("checkbox"));
    fireEvent.click(screen.getByText("skillsScan.applySelected"));

    await waitFor(() => expect(selectedTeamIds).toEqual(["team-1"]));
    expect(onApplied).toHaveBeenCalledOnce();
    expect(
      queryClient.getQueryData<SkillExpertTeam[]>(["skills", "expert-teams"]),
    ).toEqual([appliedTeam]);
  });
});
