import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { http, HttpResponse } from "msw";
import { describe, expect, it, vi } from "vitest";
import { SkillsChangeDialog } from "@/components/skills/SkillsChangeDialog";
import type { SkillChangeBatchSummary } from "@/lib/api/skills";
import { server } from "../msw/server";
import { createTestQueryClient } from "../utils/testQueryClient";

const TAURI_ENDPOINT = "http://tauri.local";

const pendingBatch: SkillChangeBatchSummary = {
  id: "batch-1",
  status: "ready",
  changes: [
    {
      kind: "modified",
      skill: "alpha",
      changedFiles: ["skills/alpha/SKILL.md"],
    },
  ],
  firstEventAt: 10,
  lastEventAt: 20,
  readyAt: 80,
};

const respondWithPendingBatch = () => {
  server.use(
    http.post(`${TAURI_ENDPOINT}/get_pending_skill_change_batches`, () =>
      HttpResponse.json([pendingBatch]),
    ),
  );
};

const renderDialog = (enabled: boolean, onOpenSkills: () => void) => {
  const queryClient = createTestQueryClient();
  return render(
    <QueryClientProvider client={queryClient}>
      <SkillsChangeDialog enabled={enabled} onOpenSkills={onOpenSkills} />
    </QueryClientProvider>,
  );
};

describe("SkillsChangeDialog", () => {
  it("loads a persisted batch and opens Skills without dismissing it", async () => {
    respondWithPendingBatch();
    const onOpenSkills = vi.fn();

    renderDialog(true, onOpenSkills);

    expect(await screen.findByText("alpha")).toBeInTheDocument();
    fireEvent.click(screen.getByText("skillsChange.viewSkills"));

    expect(onOpenSkills).toHaveBeenCalledOnce();
    await waitFor(() =>
      expect(screen.queryByText("alpha")).not.toBeInTheDocument(),
    );
  });

  it("persists the dismiss decision before closing the batch", async () => {
    respondWithPendingBatch();
    let dismissedId: string | undefined;
    server.use(
      http.post(
        `${TAURI_ENDPOINT}/dismiss_skill_change_batch`,
        async ({ request }) => {
          dismissedId = ((await request.json()) as { id: string }).id;
          return HttpResponse.json(null);
        },
      ),
    );

    renderDialog(true, vi.fn());

    expect(await screen.findByText("alpha")).toBeInTheDocument();
    fireEvent.click(screen.getByText("skillsChange.ignore"));

    await waitFor(() => expect(dismissedId).toBe("batch-1"));
    await waitFor(() =>
      expect(screen.queryByText("alpha")).not.toBeInTheDocument(),
    );
  });

  it("does not open while a higher-priority startup dialog is active", async () => {
    respondWithPendingBatch();

    renderDialog(false, vi.fn());

    await waitFor(() =>
      expect(screen.queryByText("alpha")).not.toBeInTheDocument(),
    );
  });
});
