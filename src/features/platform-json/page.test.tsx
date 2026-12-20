/** The central plan editor rehearses changes and hands permanent deletions to the native worker. */
import {
  act,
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
  permissions: ["courses.manage"],
  lmsAvailable: true,
  execute: vi.fn(),
  targets: vi.fn(),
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
  permissionsQuery: () => ({
    queryKey: ["permissions", "manager"],
    queryFn: async () => services.permissions,
  }),
  userRolesQuery: () => ({
    queryKey: ["roles", "manager"],
    queryFn: async () => services.roles,
  }),
}));
vi.mock("../../lib/online", () => ({ useOnline: () => true }));
vi.mock("../learning/platform-lms-access", () => ({
  useInternalLmsAvailability: () => services.lmsAvailable,
}));
vi.mock("./api", () => ({
  executePlatformPlan: services.execute,
  platformTargets: services.targets,
}));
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
  services.permissions = ["courses.manage"];
  services.lmsAvailable = true;
  await i18n.changeLanguage("de");
});
afterEach(cleanup);

it("preserves newer edits over a late file read and diagnoses syntax without exposing values", async () => {
  open();
  const editor = await screen.findByRole("textbox", { name: "Plan" });
  let finish!: (value: string) => void;
  const pending = new Promise<string>((resolve) => {
    finish = resolve;
  });
  const file = new File(["{}"], "old.json");
  Object.defineProperty(file, "text", { value: () => pending });
  fireEvent.change(screen.getByLabelText("JSON-Datei auswählen"), {
    target: { files: [file] },
  });
  fireEvent.change(editor, {
    target: { value: '{"privateValue": "privateFixture",}' },
  });
  await act(async () => {
    finish("{}");
    await pending;
  });
  expect(editor).toHaveValue('{"privateValue": "privateFixture",}');
  fireEvent.click(screen.getByRole("button", { name: "Plan prüfen" }));
  expect(await screen.findByText("JSON_SYNTAX")).toBeVisible();
  expect(
    screen.getByText("JSON_SYNTAX").closest("small"),
  ).not.toHaveTextContent("privateFixture");
  expect(services.execute).not.toHaveBeenCalled();
});

it("keeps shared plans available while hiding and locally rejecting disabled LMS resource types", async () => {
  services.lmsAvailable = false;
  open();
  const resource = await screen.findByRole("combobox", { name: "Bereich" });
  const kinds = [...resource.querySelectorAll("option")].map(
    (option) => option.value,
  );
  expect(kinds).toContain("company_contact");
  expect(kinds).toContain("course_readiness");
  for (const kind of [
    "company_lms",
    "company_class",
    "learning_program",
    "course_exam_configuration",
    "course_quiz_draft",
    "course_curriculum_draft",
  ]) {
    expect(kinds).not.toContain(kind);
  }

  const preview = screen.getByRole("button", { name: "Plan prüfen" });
  fireEvent.change(screen.getByRole("textbox", { name: "Plan" }), {
    target: {
      value: JSON.stringify({
        format: "luminovia.platform.plan",
        version: 1,
        operations: [
          { key: "class", kind: "company_class", action: "read", id },
        ],
      }),
    },
  });
  fireEvent.click(preview);
  expect(
    await screen.findByText(/Die Lernplattform ist derzeit ausgeschaltet/),
  ).toBeVisible();
  expect(services.execute).not.toHaveBeenCalled();
});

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

it("finds a scoped target on demand, then reuses its read revision in the update template", async () => {
  services.targets.mockResolvedValue({
    items: [{ id, label: "Beispiel GmbH" }],
    next_cursor: null,
  });
  services.execute.mockResolvedValueOnce({
    format: "luminovia.platform.result",
    version: 1,
    applied: false,
    results: [
      {
        key: "record",
        kind: "company",
        action: "read",
        id,
        revision: fingerprint,
        values: { name: "Beispiel GmbH" },
      },
    ],
  });
  open();
  const summary = await screen.findByText("Datensatz suchen und auswählen");
  expect(services.targets).not.toHaveBeenCalled();
  const details = summary.closest("details")!;
  details.open = true;
  fireEvent(details, new Event("toggle"));
  await screen.findByRole("option", { name: "Beispiel GmbH" });
  expect(services.targets).toHaveBeenCalledWith(
    expect.objectContaining({ access_token: "fixture" }),
    "company",
    "",
    null,
    expect.any(AbortSignal),
  );
  fireEvent.change(screen.getByLabelText("Datensatz auswählen"), {
    target: { value: id },
  });
  fireEvent.change(screen.getByLabelText("Aktion"), {
    target: { value: "update" },
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Leseplan für die Auswahl laden" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Plan prüfen" }));
  await screen.findByRole("button", {
    name: "Bearbeitungsplan in den Editor laden",
  });
  fireEvent.click(
    screen.getByRole("button", { name: "Vorlage in den Editor laden" }),
  );
  expect(
    JSON.parse(
      (screen.getByRole("textbox", { name: "Plan" }) as HTMLTextAreaElement)
        .value,
    ).operations[0],
  ).toMatchObject({ action: "update", id, revision: fingerprint });
});

it("links to contextual data tools without showing finance or log without their permissions", async () => {
  open();
  expect(
    await screen.findByRole("link", { name: "Kurs- und Auftragsimport" }),
  ).toHaveAttribute("href", "/courses?courseJson=import");
  expect(screen.getByRole("link", { name: "Kalender" })).toHaveAttribute(
    "href",
    "/calendar",
  );
  expect(screen.queryByRole("link", { name: "Finanzexporte" })).toBeNull();
  expect(screen.queryByRole("link", { name: "Verwaltungslog" })).toBeNull();
});
