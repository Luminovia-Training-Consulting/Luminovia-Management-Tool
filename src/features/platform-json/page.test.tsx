/** The central plan editor rehearses changes and hands permanent deletions to the native worker. */
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { PlatformJsonPage } from "./platform-json-page";
import { platformPlanSchema } from "./contracts";
import {
  editableResultPlan,
  linkedPlanExample,
  platformResources,
  resourcePlan,
} from "./resources";

const services = vi.hoisted(() => ({
  roles: ["management"],
  execute: vi.fn(),
  resume: vi.fn(),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "manager" }, access_token: "fixture" },
  }),
}));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: vi.fn(),
}));
vi.mock("../../lib/queries", () => ({
  userRolesQuery: () => ({
    queryKey: ["roles", "manager"],
    queryFn: async () => services.roles,
  }),
}));
vi.mock("../../lib/online", () => ({ useOnline: () => true }));
vi.mock("./api", () => ({ executePlatformPlan: services.execute }));
vi.mock("../deletions/api", () => ({
  resumeDeletion: services.resume,
  refreshAfterDeletion: vi.fn(),
}));

const id = "32561f3d-af00-4779-bbef-ba75504d263a";
const operation = "32561f3d-af00-4779-bbef-ba75504d263b";
const fingerprint = "a".repeat(64);

function open() {
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter>
        <PlatformJsonPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  vi.clearAllMocks();
  services.roles = ["management"];
  await i18n.changeLanguage("de");
});
afterEach(cleanup);

it("uses the same request ID to apply the verified ordered plan", async () => {
  const result = {
    format: "luminovia.platform.result",
    version: 1,
    results: [],
  };
  services.execute
    .mockResolvedValueOnce({ ...result, applied: false })
    .mockResolvedValueOnce({ ...result, applied: true });
  open();
  expect(
    await screen.findByRole("button", { name: "Plan prüfen" }),
  ).toBeVisible();
  expect(screen.queryByRole("button", { name: "Plan ausführen" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Plan prüfen" }));
  fireEvent.click(
    await screen.findByRole("button", { name: "Plan ausführen" }),
  );
  expect(await screen.findByText("Plan ausgeführt.")).toBeVisible();
  expect(services.execute.mock.calls.map((call) => call[3])).toEqual([
    false,
    true,
  ]);
  expect(services.execute.mock.calls[0][2]).toBe(
    services.execute.mock.calls[1][2],
  );
  expect(services.execute.mock.calls[1][1].operations).toHaveLength(4);
});

it("requires the reviewed deletion fingerprint and a typed confirmation before resuming the worker", async () => {
  const first = { key: "company", kind: "company", action: "delete", id };
  const base = { format: "luminovia.platform.result", version: 1 };
  const queued = {
    operation_id: operation,
    id,
    status: "pending",
    kind: "organisation",
  };
  services.execute.mockResolvedValueOnce({
    ...base,
    applied: false,
    results: [
      {
        ...first,
        revision: fingerprint,
        values: { can_confirm: true, counts: { courses: 2 } },
      },
    ],
  });
  services.execute.mockResolvedValueOnce({
    ...base,
    applied: true,
    results: [{ ...first, values: queued }],
  });
  services.resume.mockResolvedValue({ ...queued, status: "completed" });
  open();
  fireEvent.change(await screen.findByRole("textbox", { name: "Plan" }), {
    target: {
      value: JSON.stringify({
        format: "luminovia.platform.plan",
        version: 1,
        operations: [first],
      }),
    },
  });
  fireEvent.click(screen.getByRole("button", { name: "Plan prüfen" }));
  const apply = await screen.findByRole("button", { name: "Plan ausführen" });
  expect(apply).toBeDisabled();
  fireEvent.change(
    screen.getByLabelText("Für das endgültige Löschen DELETE eingeben"),
    { target: { value: "DELETE" } },
  );
  fireEvent.click(apply);
  await waitFor(() => expect(services.resume).toHaveBeenCalledWith(queued));
  expect(services.execute.mock.calls[1][1].operations).toEqual([
    { ...first, revision: fingerprint, values: { confirmation: "DELETE" } },
  ]);
  expect(
    await screen.findByText("Die Löschung ist abgeschlossen."),
  ).toBeVisible();
});

it("keeps the workspace out of ordinary lecturer accounts", async () => {
  services.roles = ["lecturer"];
  open();
  expect(
    await screen.findByText(
      "Dieser Bereich ist für Management und Administration verfügbar.",
    ),
  ).toBeVisible();
  expect(services.execute).not.toHaveBeenCalled();
});

it("ships parseable templates, with a range for calendar exports and a fresh linked plan", () => {
  for (const resource of platformResources) {
    for (const action of resource.actions)
      expect(
        platformPlanSchema.safeParse(resourcePlan(resource, action)).success,
      ).toBe(true);
  }
  expect(
    platformPlanSchema.parse(linkedPlanExample).operations[3].values?.run_id,
  ).toEqual({ $ref: "course" });
  const calendar = platformResources.find(
    ({ kind }) => kind === "calendar_global",
  )!;
  expect(resourcePlan(calendar, "read").operations[0]).toMatchObject({
    values: { from: expect.any(String), to: expect.any(String) },
  });
  expect(resourcePlan(calendar, "read", id).operations[0]).toEqual({
    key: "record",
    kind: "calendar_global",
    action: "read",
    id,
  });
});

it("exports versioned edits from read results and omits unrelated metadata", () => {
  expect(
    editableResultPlan({
      format: "luminovia.platform.result",
      version: 1,
      applied: false,
      results: [
        {
          key: "company",
          kind: "company",
          action: "read",
          revision: fingerprint,
          id,
          editable: ["name"],
          values: {
            name: "Fiktives Unternehmen",
            city: "Berlin",
            revision_stamp: "internal",
          },
        },
      ],
    })?.operations,
  ).toEqual([
    {
      key: "company",
      kind: "company",
      action: "update",
      revision: fingerprint,
      id,
      values: { name: "Fiktives Unternehmen" },
    },
  ]);
});
