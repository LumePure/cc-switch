import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ExpertTeamLlmSettings } from "@/components/settings/ExpertTeamLlmSettings";

Object.defineProperty(HTMLElement.prototype, "scrollIntoView", {
  configurable: true,
  value: vi.fn(),
});

const getScanConfigMock = vi.fn();
const listScanProviderOptionsMock = vi.fn();
const saveScanConfigMock = vi.fn();
const toastSuccessMock = vi.fn();

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

vi.mock("sonner", () => ({
  toast: {
    success: (...args: unknown[]) => toastSuccessMock(...args),
    error: vi.fn(),
  },
}));

vi.mock("@/lib/api/skills", () => ({
  skillsApi: {
    getScanConfig: (...args: unknown[]) => getScanConfigMock(...args),
    listScanProviderOptions: (...args: unknown[]) =>
      listScanProviderOptionsMock(...args),
    saveScanConfig: (...args: unknown[]) => saveScanConfigMock(...args),
  },
}));

describe("ExpertTeamLlmSettings", () => {
  beforeEach(() => {
    getScanConfigMock.mockReset().mockResolvedValue(null);
    listScanProviderOptionsMock.mockReset().mockResolvedValue([
      {
        appType: "codex",
        providerId: "codex-provider",
        providerName: "Codex Reuse",
        defaultModel: "gpt-5.4",
        hasBaseUrl: true,
        hasApiKey: true,
        recommendedForOpenaiChat: true,
      },
      {
        appType: "claude",
        providerId: "claude-provider",
        providerName: "Claude Reuse",
        defaultModel: "claude-sonnet-4-5",
        hasBaseUrl: true,
        hasApiKey: true,
        recommendedForOpenaiChat: false,
      },
    ]);
    saveScanConfigMock.mockReset().mockImplementation(async (config) => ({
      ...config,
      updatedAt: 100,
    }));
    toastSuccessMock.mockReset();
  });

  it("reuses the selected provider default model and saves only its reference", async () => {
    const user = userEvent.setup();
    render(<ExpertTeamLlmSettings />);

    const enabled = await screen.findByRole("switch", {
      name: "settings.expertTeamLlm.enabled",
    });
    await user.click(enabled);
    await user.click(screen.getByRole("combobox"));
    await user.click(
      await screen.findByRole("option", { name: "Codex Reuse" }),
    );

    expect(
      screen.getByPlaceholderText("settings.expertTeamLlm.modelPlaceholder"),
    ).toHaveValue("gpt-5.4");

    await user.click(screen.getByRole("button", { name: "common.save" }));

    await waitFor(() =>
      expect(saveScanConfigMock).toHaveBeenCalledWith(
        expect.objectContaining({
          enabled: true,
          appType: "codex",
          providerId: "codex-provider",
          modelId: "gpt-5.4",
          protocol: "openai_chat",
        }),
      ),
    );
    expect(toastSuccessMock).toHaveBeenCalledWith(
      "settings.expertTeamLlm.saved",
    );
  });
});
