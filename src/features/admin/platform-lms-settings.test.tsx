import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { useInternalLmsAvailability } from "../learning/platform-lms-access";
import { PlatformLmsSettings } from "./platform-lms-settings";

const fake = vi.hoisted(() => ({ rpc: vi.fn(), getSession: vi.fn() }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: fake.rpc, auth: { getSession: fake.getSession } }),
}));
vi.mock("../../lib/online", () => ({
  requireOnline: () => undefined,
  useOnline: () => true,
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "fixture-admin" }, access_token: "fixture" },
  }),
}));

function Availability() {
  const available = useInternalLmsAvailability();
  return <output aria-label="LMS availability">{String(available)}</output>;
}

function mount() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  render(
    <MemoryRouter>
      <QueryClientProvider client={client}>
        <PlatformLmsSettings />
        <Availability />
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

it("applies the new LMS state to mounted consumers after administrator confirmation", async () => {
  await i18n.changeLanguage("en");
  const currentSession = {
    data: {
      session: { user: { id: "fixture-admin" }, access_token: "fixture" },
    },
    error: null,
  };
  let resumeSessionRead!: (value: typeof currentSession) => void;
  const privateRefresh = new Promise<typeof currentSession>((resolve) => {
    resumeSessionRead = resolve;
  });
  fake.getSession
    .mockResolvedValueOnce(currentSession)
    .mockReturnValueOnce(privateRefresh);
  fake.rpc.mockImplementation((name: string) => {
    if (name === "platform_lms_settings")
      return {
        abortSignal: vi.fn().mockResolvedValue({
          data: { enabled: true, version: 4 },
          error: null,
        }),
      };
    if (name === "installation_capabilities")
      return {
        abortSignal: vi.fn().mockResolvedValue({
          data: { edition: "internal", lms_available: true },
          error: null,
        }),
      };
    return Promise.resolve({
      data: { enabled: false, version: 5 },
      error: null,
    });
  });
  mount();
  const flag = await screen.findByRole("switch", {
    name: "Enable the LMS for the platform",
  });
  const visibility = screen.getByLabelText("LMS availability");
  await waitFor(() => expect(visibility).toHaveTextContent("true"));
  const user = userEvent.setup();
  await user.click(flag);
  expect(fake.getSession).not.toHaveBeenCalled();
  expect(visibility).toHaveTextContent("true");

  await user.click(screen.getByRole("button", { name: "Disable LMS" }));
  await waitFor(() => expect(visibility).toHaveTextContent("false"));
  expect(screen.queryByText("The setting was saved.")).toBeNull();
  await act(async () => resumeSessionRead(currentSession));
  expect(await screen.findByText("The setting was saved.")).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("set_platform_lms_enabled", {
    p_enabled: false,
    p_expected_version: 4,
  });
  expect(visibility).toHaveTextContent("false");
  expect(screen.getByText("Disabled")).toBeVisible();
});
