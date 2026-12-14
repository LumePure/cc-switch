import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { SkillClassificationDialog } from "@/components/skills/SkillClassificationDialog";

const saveMock = vi.hoisted(() => vi.fn());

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
  useSkillCategoryDefinitions: () => ({
    data: [
      {
        id: "office-suite",
        description: "Office suites",
        examples: [],
        excludes: [],
      },
      {
        id: "engineering",
        description: "Engineering",
        examples: [],
        excludes: [],
      },
      {
        id: "operations",
        description: "Operations",
        examples: [],
        excludes: [],
      },
    ],
  }),
  useSaveSkillClassification: () => ({
    mutateAsync: saveMock,
    isPending: false,
  }),
}));

describe("SkillClassificationDialog", () => {
  beforeEach(() => {
    saveMock.mockReset().mockResolvedValue({});
  });

  it("saves the second-stage category, tags, and lock state", async () => {
    const user = userEvent.setup();
    const onOpenChange = vi.fn();
    render(
      <SkillClassificationDialog
        open
        target={{
          entityKind: "expert_team",
          entityId: "feishu-team",
          name: "Feishu Team",
        }}
        onOpenChange={onOpenChange}
      />,
    );

    await user.click(screen.getByRole("combobox"));
    await user.click(screen.getByRole("option", { name: "office-suite" }));
    await user.click(screen.getByRole("checkbox", { name: "engineering" }));
    await user.click(screen.getByRole("checkbox", { name: "operations" }));
    await user.type(
      screen.getByPlaceholderText("feishu, github"),
      "Feishu, lark",
    );
    await user.type(
      screen.getByPlaceholderText("documents, automation"),
      "documents, collaboration",
    );
    await user.click(
      screen.getByRole("checkbox", { name: "skillsClassification.locked" }),
    );
    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(saveMock).toHaveBeenCalledWith({
        entityKind: "expert_team",
        entityId: "feishu-team",
        primaryCategory: "office-suite",
        secondaryCategories: ["engineering", "operations"],
        platformTags: ["Feishu", "lark"],
        capabilityTags: ["documents", "collaboration"],
        locked: true,
      }),
    );
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });
});
