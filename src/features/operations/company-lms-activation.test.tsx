/** Verify company activation capability, revision checks and the Standard fallback. */
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { MemoryRouter } from "react-router-dom";
import { internalLmsAvailabilityKey } from "../learning/platform-lms-access";
import { CompanyLmsActivation } from "./company-lms-activation";

const { rpc, readAvailability } = vi.hoisted(() => ({
  rpc: vi.fn(),
  readAvailability: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (name: string, ...args: unknown[]) =>
      name === "installation_capabilities"
        ? { abortSignal: readAvailability }
        : rpc(name, ...args),
  }),
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => true,
  requireOnline: () => undefined,
}));
const company = "7c4330cf-a7f3-469e-885a-60e67d9286e7";
const initial = {
  entitled: true,
  active: true,
  delegated: true,
  can_delegate: false,
  version: 5,
};
function show() {
  const cache = new QueryClient({
    defaultOptions: { queries: { retry: false, gcTime: 0 } },
  });
  render(
    <QueryClientProvider client={cache}>
      <MemoryRouter>
        <CompanyLmsActivation
          actor="member"
          organisationId={company}
          name="Example"
          tools={{ participants: true }}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return cache;
}
beforeEach(() => {
  readAvailability.mockResolvedValue({
    data: { edition: "internal", lms_available: true },
    error: null,
  });
});
afterEach(() => {
  cleanup();
  rpc.mockReset();
  readAvailability.mockReset();
});

it("waits for platform LMS availability before showing controls or reading company status", async () => {
  let resolveAvailability!: (available: boolean) => void;
  const pendingAvailability = new Promise<boolean>((resolve) => {
    resolveAvailability = resolve;
  });
  readAvailability.mockImplementation(async () => ({
    data: { edition: "internal", lms_available: await pendingAvailability },
    error: null,
  }));
  rpc.mockResolvedValue({ data: initial, error: null });
  const cache = show();

  expect(readAvailability).toHaveBeenCalledOnce();
  expect(screen.queryByRole("heading", { name: /Example/ })).toBeNull();
  expect(screen.queryByRole("link", { name: "Klassen verwalten" })).toBeNull();
  expect(rpc).not.toHaveBeenCalled();

  resolveAvailability(false);
  await waitFor(() =>
    expect(cache.getQueryData(internalLmsAvailabilityKey)).toBe(false),
  );
  expect(screen.queryByRole("heading", { name: /Example/ })).toBeNull();
  expect(rpc).not.toHaveBeenCalled();
});

it("uses the selected company and current revision and does not expose delegation to a company member", async () => {
  let current = initial;
  rpc.mockImplementation(async (name: string) => {
    if (name === "set_company_lms_activation")
      current = { ...initial, active: false, version: 6 };
    return { data: current, error: null };
  });
  show();
  expect(await screen.findByRole("heading", { name: /Example/ })).toBeVisible();
  expect(screen.queryByRole("checkbox")).toBeNull();
  const pause = await screen.findByRole("button", { name: /paus/i });
  expect(screen.getByText("Premium aktiv")).toBeVisible();
  await userEvent.click(pause);
  expect(rpc).toHaveBeenCalledWith("set_company_lms_activation", {
    p_field: "activation",
    p_enabled: false,
    p_expected_version: 5,
    p_organisation_id: company,
  });
  await waitFor(() =>
    expect(
      screen.getByRole("button", { name: /aktivieren|activate/i }),
    ).toBeEnabled(),
  );
  expect(screen.getByText("Premium pausiert")).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Klassen verwalten" }),
  ).toHaveAttribute("href", `/lms?view=classes&company=${company}`);
  expect(
    screen.getByRole("link", { name: "Teilnehmende verwalten" }),
  ).toHaveAttribute("href", `/lms?view=participants&company=${company}`);
});
it("offers the staff delegation control independently of an ungranted entitlement", async () => {
  rpc.mockResolvedValue({
    data: {
      ...initial,
      entitled: false,
      active: false,
      delegated: false,
      can_delegate: true,
    },
    error: null,
  });
  show();
  const delegate = await screen.findByRole("checkbox");
  expect(screen.getByText("Standard aktiv")).toBeVisible();
  expect(screen.queryByRole("button")).toBeNull();
  await userEvent.click(delegate);
  expect(rpc).toHaveBeenCalledWith("set_company_lms_activation", {
    p_field: "delegation",
    p_enabled: true,
    p_expected_version: 5,
    p_organisation_id: company,
  });
});
