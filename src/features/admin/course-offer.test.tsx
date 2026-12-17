/**
 * Regressions for referenced course offers, stable reviewed sources and retryable financial
 * inputs. SDK/DOM fixtures isolate the form; actual server/data acceptance remains separate.
 */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryRouter, RouterProvider } from "react-router-dom";
import { AdminPage, CourseOfferForm } from "./admin";
import i18n from "../../lib/i18n";
import type { CourseRunJobDefaults } from "../operations/building-blocks-api";

import type { CourseTemplatePlanningBudget } from "../operations/course-building-block-schema";

const mock = vi.hoisted(() => ({
  rpc: vi.fn(),
  draftRpc: vi.fn(),
  readTopics: vi.fn(),
  source: {} as CourseRunJobDefaults,
  gross: true,
  policyConfigured: true,
  permissions: [] as string[],
  planningBudget: null as CourseTemplatePlanningBudget | null,
  scopedPricing: false,
  companyZone: null as string | null,
  accountZone: null as string | null,
  companies: [] as {
    id: string;
    name: string;
    time_zone: string;
    archived_at: string | null;
  }[],
  preview: {
    version: 3,
    audience: "marketplace",
    eligible: true,
    billable: true,
    ready: true,
  },
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "admin-actor" } } }),
}));
vi.mock("../training-block-import/admin", () => ({
  TrainingBlockImportPanel: () => <h2>Fictional import workspace</h2>,
}));
vi.mock("../operations/building-blocks", () => ({
  BuildingBlockReference: () => null,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (name: string, args?: Record<string, unknown>) => {
      const response = name.startsWith("training_offer_creator_draft")
        ? mock.draftRpc(name, args)
        : mock.rpc(name, args);
      return Object.assign(response, { abortSignal: () => response });
    },
    from: (table: string) => ({
      select: () => ({
        order: () =>
          table === "organisations"
            ? {
                order: () => ({
                  range: () => ({
                    abortSignal: async () => ({
                      data: mock.companies,
                      error: null,
                    }),
                  }),
                }),
              }
            : table === "topics"
              ? mock.readTopics()
              : Promise.resolve({ data: [], error: null }),
        eq: () => ({
          maybeSingle: async () => ({
            data: mock.accountZone ? { time_zone: mock.accountZone } : null,
            error: null,
          }),
          is: () => ({
            abortSignal: () => ({
              maybeSingle: async () => ({
                data:
                  table === "organisations" && mock.companyZone
                    ? { time_zone: mock.companyZone }
                    : null,
                error: null,
              }),
            }),
          }),
        }),
      }),
    }),
  }),
}));
const source: CourseRunJobDefaults = {
  source_revision: "a".repeat(64),
  course_run_id: "e43c039f-f76f-4254-babd-a25b18fe2e69",
  template_id: "fd963f22-537d-4b7e-a9ca-99b1d9cb3f8a",
  building_block_id: null,
  building_block_source_id: null,
  title: "Reviewed course source",
  description: "Trusted course description",
  syllabus: "Trusted syllabus",
  prerequisites: "",
  organisation_id: "675267dc-84ab-4322-8c60-50e3cf39168e",
  customer_name: "Fictional academy",
  delivery_type: "online",
  location: "Fictional classroom",
  time_zone: "Europe/Berlin",
  topic_ids: [],
  sessions: [
    {
      source_course_session_id: "5ce17217-5c4e-4bdf-b76e-4c03d2ab03dd",
      starts_at: "2038-06-07T07:00:00Z",
      ends_at: "2038-06-07T13:00:00Z",
    },
  ],
};
let cache: QueryClient;
beforeEach(async () => {
  await i18n.changeLanguage("de");
  mock.source = structuredClone(source);
  mock.gross = true;
  mock.policyConfigured = true;
  mock.permissions = ["jobs.manage", "courses.manage"];
  mock.planningBudget = null;
  mock.scopedPricing = false;
  mock.companyZone = null;
  mock.accountZone = null;
  mock.companies = [];
  mock.readTopics.mockReset().mockResolvedValue({
    data: [{ id: "topic", label_de: "Fiktives Fach", archived_at: null }],
    error: null,
  });
  mock.preview = {
    version: 3,
    audience: "marketplace",
    eligible: true,
    billable: true,
    ready: true,
  };
  mock.rpc
    .mockReset()
    .mockImplementation(
      async (name: string, args?: Record<string, unknown>) => {
        if (name === "organisation_directory") {
          if (args?.p_lookup === "companies")
            return { data: args.after ? [] : mock.companies, error: null };
          if (args?.p_lookup === "zone")
            return { data: mock.companyZone, error: null };
          return { data: [], error: null };
        }
        if (name === "session_directory") {
          if (args?.p_lookup === "topics")
            return args.after ? { data: [], error: null } : mock.readTopics();
          if (args?.p_lookup === "profile")
            return {
              data: mock.accountZone
                ? {
                    id: String(args.user),
                    display_name: "Admin",
                    active: true,
                    time_zone: mock.accountZone,
                  }
                : null,
              error: null,
            };
          return { data: [], error: null };
        }
        if (name === "get_my_permissions")
          return { data: mock.permissions, error: null };
        if (name === "commission_access")
          return {
            data: {
              can_manage_gross: mock.gross,
              can_manage_own_course_pricing: mock.scopedPricing,
              ...(mock.gross
                ? {
                    regular_lecturer_percent: 31,
                    senior_lecturer_percent: 73,
                    policy_configured: mock.policyConfigured,
                    policy_version: 1,
                  }
                : {}),
            },
            error: null,
          };
        if (name === "course_offer_publication_preview")
          return { data: mock.preview, error: null };
        if (name === "job_lifecycle")
          return {
            data: { version: 3, can_manage: true, claims: [] },
            error: null,
          };
        if (name === "manage_job_offer")
          return { data: args?.p_job_id, error: null };
        if (name === "course_template_planning_budget")
          return { data: mock.planningBudget, error: null };
        if (name === "course_run_job_defaults")
          return { data: mock.source, error: null };
        if (name === "create_capacity_job")
          return { data: "f4f59e7e-30c4-4599-80c3-f53341f45eb4", error: null };
        if (name === "create_course_run_job")
          return (args?.p_payload as Record<string, unknown>)
            .source_revision === mock.source.source_revision
            ? { data: "f4f59e7e-30c4-4599-80c3-f53341f45eb4", error: null }
            : {
                data: null,
                error: { message: "course_run_source_changed", code: "22023" },
              };
        return { data: [], error: null };
      },
    );
  // Model only the draft transport here. The existing payload tests still
  // inspect the exact command forwarded to the same authoritative creator.
  const drafts = new Map<
    string,
    {
      id: string;
      revision: number;
      updated_at: string;
      title: string;
      state: string;
      payload: Record<string, unknown> | null;
      job_id: string | null;
    }
  >();
  mock.draftRpc.mockReset().mockImplementation(async (name, args) => {
    if (name === "training_offer_creator_drafts") {
      const data = args.p_draft_id
        ? Array.from(drafts.values()).filter(
            (item) => item.id === args.p_draft_id,
          )
        : Array.from(drafts.values()).map((item) => ({
            ...item,
            payload: null,
          }));
      return { data, error: null };
    }
    const id = args.p_draft_id as string;
    if (args.p_action === "save") {
      const current = drafts.get(id);
      if (
        current &&
        Number(args.p_expected_revision) === current.revision - 1 &&
        JSON.stringify(args.p_payload) === JSON.stringify(current.payload)
      )
        return { data: current, error: null };
      if (Number(args.p_expected_revision) !== (current?.revision ?? 0))
        return { data: null, error: { code: "40001" } };
      const data = {
        id,
        revision: Number(args.p_expected_revision) + 1,
        updated_at: "2030-01-01T00:00:00Z",
        state: "editing",
        title: args.p_payload.values.title,
        payload: args.p_payload,
        job_id: null,
      };
      drafts.set(id, data);
      return { data, error: null };
    }
    const payload = args.p_payload;
    const command = {
      p_course_run_id: args.p_course_run_id,
      p_payload: payload.offer,
      p_client_id: id,
      ...(payload.commission === null
        ? {}
        : { p_platform_percent: payload.commission }),
      ...(payload.preset_id
        ? {
            p_preset_id: payload.preset_id,
            p_preset_revision: payload.preset_revision,
          }
        : {}),
    };
    const response = args.p_course_run_id
      ? await mock.rpc(
          payload.preset_id
            ? "create_training_offer_from_preset"
            : "create_course_run_job",
          command,
        )
      : await mock.rpc("create_capacity_job", {
          p_payload: payload.offer,
          p_capacity: payload.capacity,
          p_request_id: id,
          p_organisation_id: payload.organisation_id,
          ...(payload.commission === null
            ? {}
            : { p_platform_percent: payload.commission }),
        });
    if (response.error) return response;
    const data = {
      ...drafts.get(id),
      id,
      revision: Number(args.p_expected_revision) + 1,
      updated_at: "2030-01-01T00:00:00Z",
      title: payload.offer.title ?? source.title,
      state: "created",
      payload: null,
      job_id: response.data,
    };
    drafts.set(id, data);
    return { data, error: null };
  });
  cache = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
});
afterEach(() => {
  cleanup();
  cache.clear();
});

it("opens teaching block import with both native permissions", async () => {
  setup("/admin/assignments?view=training-import");
  expect(
    await screen.findByRole("heading", { name: "Fictional import workspace" }),
  ).toBeVisible();
});

it("denies teaching block import without course management", async () => {
  mock.permissions = ["jobs.manage"];
  setup("/admin/assignments?view=training-import");
  expect(await screen.findByRole("alert")).toHaveTextContent(
    i18n.t("noAccess"),
  );
  expect(
    screen.queryByRole("heading", { name: "Fictional import workspace" }),
  ).not.toBeInTheDocument();
});

it("keeps standalone offer entry available before the optional topic catalogue responds", async () => {
  mock.readTopics.mockResolvedValueOnce({ data: null, error: new Error() });
  setup("/admin/assignments?create=job");
  const topicPicker = await screen.findByText("Themen des Auftrags (0)");
  expect(mock.readTopics).not.toHaveBeenCalled();
  await userEvent.click(topicPicker);
  await userEvent.click(
    await screen.findByRole("button", { name: i18n.t("retry") }),
  );
  const checkbox = await screen.findByRole("checkbox", {
    name: "Fiktives Fach",
  });
  await userEvent.click(checkbox);
  expect(checkbox).toBeChecked();
  expect(screen.getByText("Themen des Auftrags (1)")).toBeVisible();
  expect(mock.readTopics).toHaveBeenCalledTimes(2);
});

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(url = `/admin?courseRun=${source.course_run_id}`) {
  const router = createMemoryRouter(
    [
      {
        path: "*",
        element: url.startsWith("/courses?offer=") ? (
          <CourseOfferForm runId={source.course_run_id} returnToCourse />
        ) : (
          <AdminPage />
        ),
      },
    ],
    { initialEntries: [url] },
  );
  return {
    router,
    ...render(
      <QueryClientProvider client={cache}>
        <RouterProvider router={router} />
      </QueryClientProvider>,
    ),
  };
}

async function nextStep(user: ReturnType<typeof userEvent.setup>) {
  await user.click(await screen.findByRole("button", { name: "Weiter" }));
}

async function completeCourseDetails(user: ReturnType<typeof userEvent.setup>) {
  await nextStep(user);
  const total = screen.queryByRole("spinbutton", {
    name: mock.gross ? "Voller Auftragspreis gesamt" : "Gesamtvergütung",
  });
  if (total && (total as HTMLInputElement).value === "") {
    fireEvent.change(total, { target: { value: "400" } });
  }
  await nextStep(user);
}

it("keeps an edited template budget through the assignment steps and saves only a private offer draft", async () => {
  mock.planningBudget = { amount: 1250.45, currency: "EUR" };
  const user = userEvent.setup();
  setup(`/courses?offer=${source.course_run_id}`);
  const steps = within(
    await screen.findByRole("navigation", { name: "Auftrag erstellen" }),
  );
  expect(mock.readTopics).not.toHaveBeenCalled();
  expect(steps.getByRole("button", { name: "Auftragsdaten" })).toHaveAttribute(
    "aria-current",
    "step",
  );
  const title = screen.getByLabelText("Titel der Stellenanzeige");
  await user.clear(title);
  await user.type(title, "Fictional guided assignment");
  await user.click(screen.getByRole("button", { name: "Weiter" }));
  const pricing = screen.getByRole("group", {
    name: "Kundenpreis und Dozierendenhonorar",
  });
  const total = within(pricing).getByLabelText("Voller Auftragspreis gesamt");
  expect(total).toHaveValue(1250.45);
  fireEvent.change(total, { target: { value: "1120" } });
  await user.click(screen.getByRole("button", { name: "Zurück" }));
  expect(title).toHaveValue("Fictional guided assignment");
  await user.click(screen.getByRole("button", { name: "Weiter" }));
  expect(total).toHaveValue(1120);
  expect(
    screen.queryByRole("button", { name: "Zwischenstand speichern" }),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Weiter" }));
  expect(screen.getByText("Fictional guided assignment")).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          title: "Fictional guided assignment",
          gross_amount: 1120,
          gross_total_amount: 1120,
          status: "draft",
        }),
      }),
    ),
  );
});

it("asks for the price of a new course assignment and keeps its fixed total independent of unit prices", async () => {
  const user = userEvent.setup();
  setup(`/courses?offer=${source.course_run_id}`);
  await user.click(await screen.findByRole("button", { name: "Weiter" }));
  const pricing = within(
    await screen.findByRole("group", {
      name: "Kundenpreis und Dozierendenhonorar",
    }),
  );
  const total = pricing.getByLabelText("Voller Auftragspreis gesamt");
  const unit = pricing.getByLabelText("Einheit");
  const unitPriceLabel = "Voller Auftragspreis je Einheit";
  expect(unit).toHaveValue("fixed_total");
  expect(total).toHaveValue(null);
  expect(pricing.queryByLabelText(unitPriceLabel)).toBeNull();

  await user.click(screen.getByRole("button", { name: "Weiter" }));
  expect(
    await pricing.findByText("Gib einen Betrag zwischen 0 und 1.000.000 ein."),
  ).toBeVisible();

  fireEvent.change(total, { target: { value: "1120.45" } });
  await user.selectOptions(unit, "per_day");
  const dailyPrice = pricing.getByLabelText(unitPriceLabel);
  expect(dailyPrice).toHaveValue(null);
  expect(pricing.queryByLabelText("Voller Auftragspreis gesamt")).toBeNull();
  fireEvent.change(dailyPrice, { target: { value: "350" } });
  expect(
    pricing.getByText(/Berechneter Gesamtbetrag 350,00.*1 Unterrichtstag/),
  ).toBeVisible();
  await user.selectOptions(unit, "fixed_total");
  expect(pricing.queryByLabelText(unitPriceLabel)).toBeNull();
  expect(pricing.getByLabelText("Voller Auftragspreis gesamt")).toHaveValue(
    1120.45,
  );

  await user.click(screen.getByRole("button", { name: "Weiter" }));
  await user.click(
    await screen.findByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          rate_unit: "fixed_total",
          gross_amount: 1120.45,
          gross_total_amount: 1120.45,
          status: "draft",
        }),
      }),
    ),
  );
});

it.each([
  { unit: "per_hour" as const, amount: 100.05, total: 600.3, label: "600,30" },
  { unit: "per_day" as const, amount: 125.01, total: 125.01, label: "125,01" },
  {
    unit: "per_teaching_unit" as const,
    amount: 19.99,
    total: 159.92,
    label: "159,92",
  },
])(
  "prefills $unit from the reviewed schedule and defaults an unconfigured share to 50%",
  async ({ unit, amount, total, label }) => {
    mock.policyConfigured = false;
    mock.planningBudget = { amount, currency: "CHF", rate_unit: unit };
    const user = userEvent.setup();
    setup(`/courses?offer=${source.course_run_id}`);
    await nextStep(user);
    const pricing = within(
      screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
    );
    expect(pricing.getByLabelText("Einheit")).toHaveValue(unit);
    expect(
      pricing.getByLabelText("Voller Auftragspreis je Einheit"),
    ).toHaveValue(amount);
    expect(pricing.queryByLabelText("Voller Auftragspreis gesamt")).toBeNull();
    expect(
      pricing.getByText(`Berechneter Gesamtbetrag`, { exact: false }),
    ).toHaveTextContent(label);
    expect(pricing.getByLabelText("Währung")).toHaveValue("CHF");
    const share = pricing.getByLabelText(
      "Plattformanteil für diesen Auftrag (%)",
    );
    expect(share).toHaveValue(50);
    await user.clear(share);
    await nextStep(user);
    await user.click(
      await screen.findByRole("button", { name: "Auftragsentwurf speichern" }),
    );
    await waitFor(() =>
      expect(mock.rpc).toHaveBeenCalledWith(
        "create_course_run_job",
        expect.objectContaining({
          p_platform_percent: 50,
          p_payload: expect.objectContaining({
            rate_unit: unit,
            currency: "CHF",
            gross_amount: amount,
            gross_total_amount: total,
          }),
        }),
      ),
    );
  },
);

it("creates an offer from a teaching-unit price without a total input", async () => {
  const user = userEvent.setup();
  mock.source!.sessions[0].ends_at = "2038-06-07T08:30:00Z";
  setup(`/courses?offer=${source.course_run_id}`);
  await nextStep(user);
  const pricing = within(
    screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
  );
  await user.selectOptions(
    pricing.getByLabelText("Einheit"),
    "per_teaching_unit",
  );
  fireEvent.change(pricing.getByLabelText("Voller Auftragspreis je Einheit"), {
    target: { value: "50.01" },
  });
  expect(pricing.queryByLabelText("Voller Auftragspreis gesamt")).toBeNull();
  expect(pricing.getByText(/Berechneter Gesamtbetrag/)).toHaveTextContent(
    "100,02",
  );
  expect(pricing.getByText(/Berechneter Gesamtbetrag/)).toHaveTextContent(
    "2 UE (45 Min.)",
  );
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          gross_amount: 50.01,
          gross_total_amount: 100.02,
        }),
      }),
    ),
  );
});

it("keeps a unit-priced offer at compensation when the course has no attributable time", async () => {
  const user = userEvent.setup();
  mock.source!.sessions[0].ends_at = source.sessions[0].starts_at;
  setup(`/courses?offer=${source.course_run_id}`);
  await nextStep(user);
  const pricing = within(
    screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
  );
  await user.selectOptions(pricing.getByLabelText("Einheit"), "per_hour");
  fireEvent.change(pricing.getByLabelText("Voller Auftragspreis je Einheit"), {
    target: { value: "50" },
  });
  await nextStep(user);
  expect(
    pricing.getByText(/Ergänze gültige Beginn- und Endzeiten/),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "create_course_run_job",
    expect.anything(),
  );
});

it("keeps the fixed daily platform amount exact and counts each local teaching day once", async () => {
  mock.source.sessions.push(
    {
      source_course_session_id: "fa785f9e-4d85-48e8-a6f6-39699df90b3b",
      starts_at: "2038-06-07T14:00:00Z",
      ends_at: "2038-06-07T15:00:00Z",
    },
    {
      source_course_session_id: "f64db60a-b4ee-4659-9bc5-e2b01d44ff79",
      starts_at: "2038-06-08T07:00:00Z",
      ends_at: "2038-06-08T13:00:00Z",
    },
  );
  const user = userEvent.setup();
  setup(`/courses?offer=${source.course_run_id}`);
  await nextStep(user);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "100.01" },
  });
  await user.selectOptions(
    screen.getByLabelText("Berechnung des Plattformanteils"),
    "daily",
  );
  expect(
    screen.queryByLabelText("Plattformanteil für diesen Auftrag (%)"),
  ).toBeNull();
  fireEvent.change(
    screen.getByLabelText("Plattformanteil je Unterrichtstag (EUR)"),
    {
      target: { value: "50.01" },
    },
  );
  await nextStep(user);
  expect(
    screen.getByText(
      /gesamte Plattformanteil darf den Auftragspreis nicht übersteigen/,
    ),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();

  fireEvent.change(
    screen.getByLabelText("Plattformanteil je Unterrichtstag (EUR)"),
    {
      target: { value: "17.33" },
    },
  );
  expect(screen.getByText(/2 Unterrichtstage = 34,66/)).toBeVisible();
  const split = within(
    screen.getByRole("group", { name: "Vorschau der Vergütung" }),
  );
  expect(split.getByText(/65,35/)).toBeVisible();
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          gross_total_amount: 100.01,
          platform_share_per_teaching_day: 17.33,
        }),
      }),
    ),
  );
  expect(
    mock.rpc.mock.calls.find(([name]) => name === "create_course_run_job")?.[1],
  ).not.toHaveProperty("p_platform_percent");
});

it("converts a lecturer daily fee and percentage into saved platform shares", async () => {
  const user = userEvent.setup();
  setup(`/courses?offer=${source.course_run_id}`);
  await nextStep(user);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "500.01" },
  });
  fireEvent.change(screen.getByLabelText("Dozierendenanteil (%)"), {
    target: { value: "75" },
  });
  expect(
    screen.getByLabelText("Plattformanteil für diesen Auftrag (%)"),
  ).toHaveValue(25);
  await user.selectOptions(
    screen.getByLabelText("Berechnung des Plattformanteils"),
    "fixed",
  );
  fireEvent.change(
    screen.getByLabelText("Dozierendenhonorar je Unterrichtstag"),
    { target: { value: "333.33" } },
  );
  expect(screen.getByLabelText("Plattformanteil gesamt")).toHaveValue(166.68);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "600.01" },
  });
  expect(
    screen.getByLabelText("Dozierendenhonorar je Unterrichtstag"),
  ).toHaveValue(333.33);
  expect(screen.getByLabelText("Plattformanteil gesamt")).toHaveValue(266.68);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "500.01" },
  });
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          platform_share_fixed_total: 166.68,
        }),
      }),
    ),
  );
});

it("saves the exact remaining platform amount when the lecturer fee is entered at creation", async () => {
  const user = userEvent.setup();
  setup(`/courses?offer=${source.course_run_id}`);
  await nextStep(user);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "500.01" },
  });
  await user.selectOptions(
    screen.getByLabelText("Berechnung des Plattformanteils"),
    "fixed",
  );
  fireEvent.change(screen.getByLabelText("Dozierendenhonorar gesamt"), {
    target: { value: "333.33" },
  });
  expect(screen.getByLabelText("Plattformanteil gesamt")).toHaveValue(166.68);
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          gross_total_amount: 500.01,
          platform_share_fixed_total: 166.68,
        }),
      }),
    ),
  );
});

it("creates two per-position allocations sharing the trusted schedule and a single request identity", async () => {
  mock.planningBudget = { amount: 1250.45, currency: "AUD" };
  const user = userEvent.setup();
  setup();
  await screen.findByRole(
    "heading",
    { name: "Auftrag aus diesem Kurs" },
    { timeout: 5000 },
  );
  expect(screen.getByRole("heading", { name: source.title })).toBeVisible();
  expect(
    screen.getByRole("heading", { name: "Geplante Kurstermine" }),
  ).toBeVisible();
  const title = screen.getByLabelText("Titel der Stellenanzeige");
  const description = screen.getByLabelText("Beschreibung der Stellenanzeige");
  expect(title).toHaveValue(source.title);
  expect(description).toHaveValue(source.description);
  fireEvent.change(title, { target: { value: "Fictional listing title" } });
  fireEvent.change(description, {
    target: { value: "Fictional listing copy" },
  });
  fireEvent.change(screen.getByLabelText("Konditionen (optional)"), {
    target: { value: "Agreed course teaching terms" },
  });
  await nextStep(user);
  const pricing = screen.getByRole("group", {
    name: "Kundenpreis und Dozierendenhonorar",
  });
  expect(pricing).toBeVisible();
  expect(
    within(pricing).getByLabelText("Voller Auftragspreis gesamt"),
  ).toHaveValue(1250.45);
  expect(within(pricing).getByLabelText("Währung")).toHaveValue("AUD");
  expect(within(pricing).getByLabelText("Einheit")).toHaveValue("fixed_total");
  expect(
    screen.queryByRole("button", { name: "Zu Preis und Honorar" }),
  ).not.toBeInTheDocument();
  expect(
    within(pricing).getByText(/berechnete Dozierendenhonorar/),
  ).toBeVisible();
  expect(
    within(pricing).getByLabelText("Voller Auftragspreis gesamt"),
  ).toHaveAttribute("id", "job-total");
  expect(screen.queryByText(/Als Entwurf gespeichert/)).not.toBeInTheDocument();

  expect(
    screen.queryByRole("spinbutton", { name: "Dozierendenplätze" }),
  ).not.toBeInTheDocument();
  await user.selectOptions(screen.getByLabelText("Einheit"), "fixed_total");
  await user.selectOptions(screen.getByLabelText("Währung"), "CHF");
  const total = screen.getByLabelText("Voller Auftragspreis gesamt");
  fireEvent.change(total, { target: { value: "1000" } });
  await nextStep(user);
  let finishRefresh!: () => void;
  const refresh = new Promise<void>((resolve) => {
    finishRefresh = resolve;
  });
  const invalidation = vi
    .spyOn(cache, "invalidateQueries")
    .mockReturnValue(refresh);
  try {
    await user.click(
      screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
    );
    expect(
      await screen.findByText(/Als Entwurf gespeichert\. Du kannst/),
    ).toBeVisible();
    const link = screen.getByRole("link", {
      name: "Entwurf öffnen",
    });
    expect(link).toHaveAttribute(
      "href",
      "/jobs/f4f59e7e-30c4-4599-80c3-f53341f45eb4",
    );
    expect(invalidation).toHaveBeenCalledWith({ queryKey: ["job-board"] });
  } finally {
    invalidation.mockRestore();
    finishRefresh();
  }
  const calls = mock.rpc.mock.calls.filter(
    ([name]) => name === "create_course_run_job",
  );
  expect(calls).toHaveLength(1);
  expect(calls[0][1]).toMatchObject({
    p_course_run_id: source.course_run_id,
    p_payload: {
      source_revision: source.source_revision,
      title: "Fictional listing title",
      description: "Fictional listing copy",
      status: "draft",
      gross_amount: 1000,
      gross_total_amount: 1000,
      currency: "CHF",
    },
  });
  expect(calls[0][1].p_payload).not.toHaveProperty("sessions");
  expect(calls[0][1].p_payload).not.toHaveProperty("capacity");
  expect(calls[0][1]).not.toHaveProperty("p_platform_percent");
  expect(calls[0][1].p_payload).not.toHaveProperty("customer_name");
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();
});

it("retains the reviewed source during background changes and shows a stale-preview rejection without losing fee input", async () => {
  const user = userEvent.setup();
  setup();
  await screen.findByRole("heading", { name: "Auftrag aus diesem Kurs" });
  fireEvent.change(screen.getByLabelText("Konditionen (optional)"), {
    target: { value: "Reviewed source terms" },
  });
  await nextStep(user);
  const total = screen.getByLabelText("Voller Auftragspreis gesamt");
  fireEvent.change(total, { target: { value: "1400" } });
  expect(total).toHaveValue(1400);
  mock.source = {
    ...mock.source,
    title: "Changed remotely",
    source_revision: "b".repeat(64),
  };
  await act(async () => {
    await cache.invalidateQueries({
      queryKey: ["operations", "run-job-defaults"],
    });
  });
  expect(screen.getByRole("heading", { name: source.title })).toBeVisible();
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await screen.findByText(
    "Der Kurs wurde seit dieser Vorschau geändert. Prüfe den aktuellen Kurs und öffne sein Auftragsformular erneut.",
  );
  expect(total).toHaveValue(1400);
  expect(
    screen.queryByRole("link", { name: "Entwurf öffnen" }),
  ).not.toBeInTheDocument();
  expect(
    mock.rpc.mock.calls.find(([name]) => name === "create_course_run_job")?.[1]
      .p_payload.source_revision,
  ).toBe(source.source_revision);
});

it("keeps fixed-total net offers consistent for management without submitting gross or a null commission parameter", async () => {
  mock.gross = false;
  const user = userEvent.setup();
  setup();
  await screen.findByRole("heading", { name: "Auftrag aus diesem Kurs" });
  await user.type(
    screen.getByLabelText("Konditionen (optional)"),
    "Management net offer",
  );
  await nextStep(user);
  const pricing = screen.getByRole("group", { name: "Dozierendenhonorar" });
  expect(pricing).toBeVisible();
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "course_template_planning_budget",
    expect.anything(),
  );
  expect(
    screen.queryByRole("button", { name: "Zum Dozierendenhonorar" }),
  ).not.toBeInTheDocument();
  expect(within(pricing).getByLabelText("Gesamtvergütung")).toBeVisible();
  expect(
    within(pricing).queryByLabelText("Voller Auftragspreis gesamt"),
  ).not.toBeInTheDocument();

  await user.selectOptions(screen.getByLabelText("Einheit"), "fixed_total");
  const total = screen.getByLabelText("Gesamtvergütung");
  await user.clear(total);
  await user.type(total, "750");
  expect(screen.queryByLabelText("Honorar")).not.toBeInTheDocument();
  expect(
    screen.queryByLabelText(/Plattformanteil für diesen Auftrag/),
  ).not.toBeInTheDocument();
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(
      mock.rpc.mock.calls.some(([name]) => name === "create_course_run_job"),
    ).toBe(true),
  );
  const args = mock.rpc.mock.calls.find(
    ([name]) => name === "create_course_run_job",
  )![1];
  expect(args).not.toHaveProperty("p_platform_percent");
  expect(args.p_payload).toMatchObject({ amount: 750, total_amount: 750 });
  expect(args.p_payload).not.toHaveProperty("gross_amount");
  expect(args.p_payload).not.toHaveProperty("capacity");
});

it("saves a scoped management override and previews the lecturer fee and platform share", async () => {
  mock.gross = false;
  mock.scopedPricing = true;
  const user = userEvent.setup();
  setup();
  await screen.findByRole("heading", { name: "Auftrag aus diesem Kurs" });
  await user.type(
    screen.getByLabelText("Konditionen (optional)"),
    "Explicit course terms",
  );
  await nextStep(user);
  const rate = screen.getByRole("spinbutton", {
    name: "Plattformanteil für diesen Auftrag (%)",
  });
  expect(
    screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
  ).toContainElement(rate);
  expect(rate).toHaveValue(50);
  await user.clear(rate);
  await user.type(rate, "32.25");
  expect(
    screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
  ).toContainElement(rate);

  await user.selectOptions(screen.getByLabelText("Einheit"), "fixed_total");
  const gross = screen.getByLabelText("Voller Auftragspreis gesamt");
  await user.clear(gross);
  await user.type(gross, "1000");
  expect(screen.getByText(/677,50/)).toBeVisible();
  expect(screen.getByText(/322,50/)).toBeVisible();
  expect(screen.queryByText(/Standardanteil/)).not.toBeInTheDocument();
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await screen.findByText(/Als Entwurf gespeichert\. Du kannst/);
  expect(mock.rpc).toHaveBeenCalledWith(
    "create_course_run_job",
    expect.objectContaining({
      p_platform_percent: 32.25,
      p_payload: expect.objectContaining({
        gross_amount: 1000,
        gross_total_amount: 1000,
      }),
    }),
  );
});

it("reviews a saved offer before publication and uses a fresh save key for a second offer", async () => {
  const user = userEvent.setup();
  setup();
  for (let attempt = 0; attempt < 2; attempt++) {
    mock.preview.eligible = attempt === 0;
    await completeCourseDetails(user);
    await user.click(
      await screen.findByRole("button", {
        name: "Veröffentlichung prüfen",
      }),
    );
    const preview = within(
      await screen.findByRole("dialog", { name: "Ausschreibung prüfen" }),
    );
    expect(
      await preview.findByText("Der Auftrag kann veröffentlicht werden."),
    ).toBeVisible();
    expect(
      preview.getByText(
        attempt === 0
          ? /Mindestens eine geeignete Lehrkraft/
          : /Die Vorschau hat für den gesamten Zeitraum/,
      ),
    ).toBeVisible();
    await user.click(
      await screen.findByRole("button", {
        name: "In der Stellenbörse veröffentlichen",
      }),
    );
    await screen.findByText("Auftrag in der Stellenbörse veröffentlicht.");
    if (attempt === 0) {
      await user.click(
        screen.getByRole("button", {
          name: "Weiteren Auftrag für diesen Kurs erstellen",
        }),
      );
    }
  }
  const calls = mock.rpc.mock.calls.filter(
    ([name]) => name === "create_course_run_job",
  );
  expect(calls).toHaveLength(2);
  expect(calls[0][1].p_payload).toMatchObject({ terms: "", status: "draft" });
  expect(calls[1][1].p_client_id).not.toBe(calls[0][1].p_client_id);
});

it("guides a jobs-only manager through standalone schedule validation and explicit publication", async () => {
  mock.permissions = ["jobs.manage"];
  const user = userEvent.setup();
  setup("/admin/assignments?create=job");

  const steps = within(
    await screen.findByRole("navigation", { name: "Auftrag erstellen" }),
  );
  expect(steps.getByRole("button", { name: "Auftragsdaten" })).toHaveAttribute(
    "aria-current",
    "step",
  );
  expect(
    steps.getByRole("button", { name: "Prüfen und speichern" }),
  ).toBeDisabled();
  expect(
    screen.queryByRole("spinbutton", { name: "Dozierendenplätze" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();

  fireEvent.change(screen.getByLabelText("Titel der Stellenanzeige"), {
    target: { value: "Fictional wizard offer" },
  });
  fireEvent.change(screen.getByLabelText("Unternehmen", { exact: true }), {
    target: { value: "Fictional wizard customer" },
  });
  fireEvent.change(screen.getByLabelText("Konditionen"), {
    target: { value: "Fictional agreed terms" },
  });
  const firstStart = screen.getByLabelText("Beginn 1");
  const validStart = (firstStart as HTMLInputElement).value;
  fireEvent.change(firstStart, { target: { value: "" } });
  await nextStep(user);
  expect(firstStart).toHaveFocus();
  expect(steps.getByRole("button", { name: "Auftragsdaten" })).toHaveAttribute(
    "aria-current",
    "step",
  );

  const firstEnd = screen.getByLabelText("Ende 1");
  fireEvent.change(firstStart, {
    target: { value: (firstEnd as HTMLInputElement).value },
  });
  await nextStep(user);
  expect(steps.getByRole("button", { name: "Auftragsdaten" })).toHaveAttribute(
    "aria-current",
    "step",
  );
  await waitFor(() => expect(firstEnd).toHaveFocus());
  expect(firstEnd).toHaveAttribute("aria-invalid", "true");
  expect(firstEnd).toHaveAccessibleDescription(
    "Wähle ein Ende nach dem Beginn.",
  );
  fireEvent.change(firstStart, { target: { value: validStart } });

  fireEvent.change(screen.getByLabelText("Beginn 5"), {
    target: { value: validStart },
  });
  fireEvent.change(screen.getByLabelText("Ende 5"), {
    target: { value: (firstEnd as HTMLInputElement).value },
  });
  await nextStep(user);
  const schedule = screen.getByRole("group", { name: "Termine" });
  await waitFor(() => expect(schedule).toHaveFocus());
  expect(schedule).toHaveAccessibleDescription(
    "Termine dürfen sich nicht überschneiden. Prüfe Beginn und Ende.",
  );

  screen.getByRole("button", { name: "Entfernen 5" }).focus();
  await user.keyboard("{Enter}");
  await waitFor(() => expect(screen.getByLabelText("Beginn 4")).toHaveFocus());
  await nextStep(user);
  expect(
    screen.getByRole("heading", { name: "Besetzung und Vergütung" }),
  ).toHaveFocus();
  expect(screen.getByLabelText("Einheit")).toHaveValue("fixed_total");
  expect(screen.getByLabelText("Voller Auftragspreis gesamt")).toHaveValue(
    null,
  );
  await nextStep(user);
  expect(
    screen.getByRole("heading", { name: "Besetzung und Vergütung" }),
  ).toBeVisible();
  fireEvent.change(
    screen.getByRole("spinbutton", { name: "Voller Auftragspreis gesamt" }),
    {
      target: { value: "1600" },
    },
  );
  await nextStep(user);
  const review = within(
    screen.getByRole("region", { name: "Prüfen und speichern" }),
  );
  expect(review.getByText("4 Termine")).toBeVisible();
  expect(review.getByText(/1\.600,00/)).toBeVisible();
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "create_capacity_job",
    expect.anything(),
  );
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "manage_job_offer",
    expect.anything(),
  );

  await user.click(
    screen.getByRole("button", { name: "Veröffentlichung prüfen" }),
  );
  const dialog = within(
    await screen.findByRole("dialog", { name: "Ausschreibung prüfen" }),
  );
  const publish = await dialog.findByRole("button", {
    name: "In der Stellenbörse veröffentlichen",
  });
  expect(mock.rpc).toHaveBeenCalledWith(
    "create_capacity_job",
    expect.objectContaining({
      p_payload: expect.objectContaining({
        status: "draft",
        gross_total_amount: 1600,
      }),
    }),
  );
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "course_offer_publication_preview",
    expect.anything(),
  );
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "manage_job_offer",
    expect.anything(),
  );
  await user.click(publish);
  expect(
    await screen.findByText("Auftrag in der Stellenbörse veröffentlicht."),
  ).toBeVisible();
  expect(mock.rpc).toHaveBeenCalledWith(
    "manage_job_offer",
    expect.objectContaining({
      p_action: "published",
      p_expected_version: 3,
    }),
  );
});

it("recalculates a daily lecturer fee when a teaching day is removed", async () => {
  mock.companies = [
    {
      id: source.organisation_id!,
      name: source.customer_name,
      time_zone: "Europe/Berlin",
      archived_at: null,
    },
  ];
  const user = userEvent.setup();
  setup("/admin?create=job");
  await user.selectOptions(
    await screen.findByLabelText("Unternehmenszuordnung"),
    source.organisation_id!,
  );
  await user.type(
    screen.getByLabelText("Titel der Stellenanzeige"),
    "Example offer",
  );
  await user.type(screen.getByLabelText("Konditionen"), "Example terms");
  await nextStep(user);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "1500" },
  });
  await user.selectOptions(
    screen.getByLabelText("Berechnung des Plattformanteils"),
    "fixed",
  );
  fireEvent.change(
    screen.getByLabelText("Dozierendenhonorar je Unterrichtstag"),
    { target: { value: "100" } },
  );
  expect(screen.getByLabelText("Plattformanteil gesamt")).toHaveValue(1000);
  await user.click(screen.getByRole("button", { name: "Zurück" }));
  await user.click(screen.getByRole("button", { name: "Entfernen 5" }));
  await nextStep(user);
  expect(
    screen.getByLabelText("Dozierendenhonorar je Unterrichtstag"),
  ).toHaveValue(100);
  expect(screen.getByLabelText("Plattformanteil gesamt")).toHaveValue(1100);
});

it("links a standalone offer to the selected company and uses its zone for the deadline", async () => {
  const organisation = {
    id: source.organisation_id!,
    name: source.customer_name,
    time_zone: "Australia/Brisbane",
    archived_at: null,
  };
  mock.companies = [organisation];
  mock.accountZone = "Europe/Berlin";
  const user = userEvent.setup();
  setup("/admin?create=job");
  const selector = await screen.findByLabelText("Unternehmenszuordnung");
  await user.selectOptions(selector, organisation.id);
  expect(screen.getByLabelText("Unternehmen", { exact: true })).toHaveValue(
    organisation.name,
  );
  await user.type(
    screen.getByLabelText("Titel der Stellenanzeige", { exact: true }),
    "Fictional independent offer",
  );
  await user.type(
    screen.getByLabelText("Konditionen", { exact: true }),
    "Fictional terms",
  );
  await nextStep(user);
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis gesamt"), {
    target: { value: "1500" },
  });
  await nextStep(user);
  expect(screen.getByLabelText("Übernahmefrist")).toHaveAccessibleDescription(
    /Australia\/Brisbane/,
  );
  expect(
    screen.queryByRole("checkbox", {
      name: "Nur für eigene Dozierende ausschreiben",
    }),
  ).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_capacity_job",
      expect.objectContaining({
        p_organisation_id: organisation.id,
        p_payload: expect.objectContaining({
          customer_name: organisation.name,
        }),
      }),
    ),
  );
});

it("hides internal staffing for a company without a roster", async () => {
  const user = userEvent.setup();
  setup();
  await nextStep(user);
  expect(
    screen.queryByRole("group", { name: "Auftrag konfigurieren" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByText(/Ordne dem Unternehmen mindestens/),
  ).not.toBeInTheDocument();
});

it("blocks a course configured for internal staffing when its roster is empty", async () => {
  const user = userEvent.setup();
  mock.source.company_only_course = true;
  setup();
  await nextStep(user);
  await nextStep(user);
  expect(
    await screen.findByText(/Ordne dem Unternehmen mindestens/),
  ).toBeVisible();
  expect(
    screen.queryByRole("checkbox", {
      name: "Nur für eigene Dozierende ausschreiben",
    }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Veröffentlichung prüfen" }),
  ).not.toBeInTheDocument();
});

it("uses the linked company zone for the default and sends that deadline as an instant", async () => {
  mock.companyZone = "Australia/Brisbane";
  mock.accountZone = "Europe/London";
  const user = userEvent.setup();
  setup();
  await completeCourseDetails(user);
  const deadline = await screen.findByLabelText("Übernahmefrist");
  await waitFor(() => expect(deadline).toHaveValue("2038-05-31T23:59"));
  expect(deadline).toHaveAccessibleDescription(/Australia\/Brisbane/);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          claim_deadline: "2038-05-31T13:59:00.000Z",
        }),
      }),
    ),
  );
});

it("uses the account zone when company metadata is unavailable and keeps a manual deadline", async () => {
  mock.accountZone = "America/Los_Angeles";
  const user = userEvent.setup();
  const first = setup();
  await completeCourseDetails(user);
  const deadline = await screen.findByLabelText("Übernahmefrist");
  await waitFor(() =>
    expect(
      cache.getQueryState([
        "offer-company-zone",
        "admin-actor",
        source.organisation_id,
      ]),
    ).toMatchObject({ status: "success", data: null }),
  );
  await waitFor(() =>
    expect(deadline).toHaveAccessibleDescription(/America\/Los_Angeles/),
  );
  expect(deadline).toHaveValue("2038-05-31T23:59");
  fireEvent.change(deadline, { target: { value: "2038-06-03T18:00" } });
  expect(
    await screen.findByText("Entwurf auf dem Server gespeichert."),
  ).toBeVisible();
  expect(mock.draftRpc.mock.calls).toContainEqual([
    "training_offer_creator_draft_action",
    expect.objectContaining({
      p_action: "save",
      p_payload: expect.objectContaining({
        values: expect.objectContaining({
          claim_deadline: "2038-06-03T18:00",
          claim_deadline_time_zone: "America/Los_Angeles",
        }),
      }),
    }),
  ]);
  first.unmount();
  mock.companyZone = "Australia/Brisbane";
  setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Gespeicherte Angebotsentwürfe",
    }),
  );
  await user.click(screen.getByRole("button", { name: "Weiterbearbeiten" }));
  await completeCourseDetails(user);
  const restored = await screen.findByLabelText("Übernahmefrist");
  expect(restored).toHaveValue("2038-06-03T18:00");
  expect(restored).toHaveAccessibleDescription(/America\/Los_Angeles/);
});

it("saves a roster-only draft without prices and requires reviewing its eligibility", async () => {
  const user = userEvent.setup();
  mock.source.has_company_lecturers = true;
  mock.preview = {
    version: 8,
    audience: "company",
    eligible: false,
    billable: false,
    ready: true,
  };
  setup();
  await nextStep(user);
  await user.click(
    await screen.findByRole("checkbox", {
      name: "Nur für eigene Dozierende ausschreiben",
    }),
  );
  expect(
    screen.queryByLabelText("Voller Auftragspreis gesamt"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", {
      name: /Zu Preis und Honorar|Zum Dozierendenhonorar/,
    }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByLabelText("Gültiger Rahmenvertrag erforderlich"),
  ).not.toBeInTheDocument();
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Veröffentlichung prüfen" }),
  );
  await screen.findByText(/Die Vorschau hat für den gesamten Zeitraum/);
  expect(
    screen.getByText("Der Auftrag kann veröffentlicht werden."),
  ).toBeVisible();
  expect(
    within(screen.getByRole("dialog")).getByText(
      "Kein Honorar und keine Rechnung im Portal",
    ),
  ).toBeVisible();
  const create = mock.rpc.mock.calls.find(
    ([name]) => name === "create_course_run_job",
  )?.[1];
  expect(create?.p_payload).toMatchObject({
    own_lecturers_only: true,
    status: "draft",
  });
  expect(create?.p_payload).not.toHaveProperty("gross_amount");
  expect(create?.p_payload).not.toHaveProperty("requires_contract");
  expect(
    mock.rpc.mock.calls.some(([name]) => name === "manage_job_offer"),
  ).toBe(false);
  await user.click(
    screen.getByRole("button", {
      name: "Interne Ausschreibung veröffentlichen",
    }),
  );
  await screen.findByText("Interne Ausschreibung veröffentlicht.");
  expect(mock.rpc).toHaveBeenCalledWith(
    "manage_job_offer",
    expect.objectContaining({ p_expected_version: 8 }),
  );
});

it("opens the existing draft when another tab saved it first", async () => {
  const respond = mock.rpc.getMockImplementation()!;
  const draft = "f4f59e7e-30c4-4599-80c3-f53341f45eb4";
  mock.rpc.mockImplementation((name, args) =>
    name === "create_course_run_job"
      ? Promise.resolve({
          data: null,
          error: {
            message: "course_run_draft_exists",
            code: "23505",
            details: draft,
          },
        })
      : respond(name, args),
  );
  const user = userEvent.setup();
  setup();
  await completeCourseDetails(user);
  await user.click(
    await screen.findByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  expect(
    await screen.findByRole("link", { name: "Entwurf öffnen" }),
  ).toHaveAttribute("href", `/jobs/${draft}`);
});

it("publishes the saved draft using its ID and version without creating another offer", async () => {
  const user = userEvent.setup();
  setup();
  await completeCourseDetails(user);
  await user.click(
    await screen.findByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await user.click(
    await screen.findByRole("button", { name: "Ausschreibung prüfen" }),
  );
  await user.click(
    await screen.findByRole("button", {
      name: "In der Stellenbörse veröffentlichen",
    }),
  );
  await screen.findByText("Auftrag in der Stellenbörse veröffentlicht.");
  expect(
    mock.rpc.mock.calls.filter(([name]) => name === "create_course_run_job"),
  ).toHaveLength(1);
  expect(mock.rpc).toHaveBeenCalledWith(
    "manage_job_offer",
    expect.objectContaining({
      p_job_id: "f4f59e7e-30c4-4599-80c3-f53341f45eb4",
      p_action: "published",
      p_expected_version: 3,
      p_payload: {},
    }),
  );
});

it("keeps a company course offer in draft when the publication preview lacks teaching content", async () => {
  const user = userEvent.setup();
  const respond = mock.rpc.getMockImplementation()!;
  mock.rpc.mockImplementation((name, args) =>
    name === "course_offer_publication_preview"
      ? Promise.resolve({
          data: { ...mock.preview, ready: false, content_ready: false },
          error: null,
        })
      : respond(name, args),
  );

  setup();
  await completeCourseDetails(user);
  await user.click(
    await screen.findByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await user.click(
    await screen.findByRole("button", { name: "Ausschreibung prüfen" }),
  );

  expect(
    await screen.findByText(
      /Ergänze vor der Veröffentlichung eine Kursbeschreibung/,
    ),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "In der Stellenbörse veröffentlichen" }),
  ).toBeDisabled();
  expect(
    mock.rpc.mock.calls.some(([name]) => name === "manage_job_offer"),
  ).toBe(false);
});

it("copies customer pricing only on explicit application and submits the exact preset revision", async () => {
  const user = userEvent.setup();
  const presetId = "070f8ac2-a4d3-4da8-ad77-864ac187780e";
  const previous = mock.rpc.getMockImplementation()!;
  mock.rpc.mockImplementation(
    async (name: string, args?: Record<string, unknown>) => {
      if (name === "training_commercial_presets")
        return {
          data: [
            {
              id: presetId,
              name: "Fiktive Kundenvorlage",
              currency: "CHF",
              revision: 3,
              base_rate: "50.01",
              rate_unit: "per_teaching_unit",
              configuration: { unit_minutes: 30, components: [] },
            },
          ],
          error: null,
        };
      if (name === "create_training_offer_from_preset")
        return { data: "f4f59e7e-30c4-4599-80c3-f53341f45eb4", error: null };
      return previous(name, args);
    },
  );
  setup();
  await screen.findByRole("heading", { name: "Auftrag aus diesem Kurs" });
  await nextStep(user);
  const total = screen.getByLabelText("Voller Auftragspreis gesamt");
  await user.clear(total);
  await user.type(total, "550");
  await user.click(screen.getByText("Kundenvorlagen", { exact: true }));
  const choice = await screen.findByRole("option", {
    name: "Fiktive Kundenvorlage (CHF)",
  });
  await user.selectOptions(screen.getByLabelText("Vorlage wählen"), choice);
  expect(total).toHaveValue(550);
  await user.click(
    screen.getByRole("button", { name: "Kundenvorlage übernehmen" }),
  );
  expect(total).not.toBeInTheDocument();
  expect(screen.getByText(/Berechneter Gesamtbetrag/)).toHaveTextContent(
    "600,12",
  );
  expect(screen.getByLabelText("Währung")).toHaveValue("CHF");
  expect(screen.getByLabelText("Einheit")).toHaveValue("per_teaching_unit");
  fireEvent.change(screen.getByLabelText("Pause in Minuten · Termin 1"), {
    target: { value: "30" },
  });
  expect(
    screen.getByText(/Entferne die Preisvorlage oder die Angaben/),
  ).toBeVisible();
  await nextStep(user);
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("button", { name: "Einheiten und Pausen entfernen" }),
  );
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_training_offer_from_preset",
      expect.objectContaining({
        p_course_run_id: source.course_run_id,
        p_preset_id: presetId,
        p_preset_revision: 3,
        p_payload: expect.objectContaining({
          currency: "CHF",
          gross_amount: 50.01,
          gross_total_amount: 600.12,
          status: "draft",
        }),
      }),
    ),
  );
  expect(
    mock.rpc.mock.calls.some(([name]) => name === "create_course_run_job"),
  ).toBe(false);
});

it("saves an incomplete offer and restores it from the owned draft library after a remount", async () => {
  const user = userEvent.setup();
  const first = setup();
  const input = await screen.findByLabelText("Titel der Stellenanzeige");
  await user.clear(input);
  await user.type(input, "Fictional resumed offer");
  await screen.findByText("Entwurf auf dem Server gespeichert.");
  first.unmount();

  setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Gespeicherte Angebotsentwürfe",
    }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Gespeicherte Angebotsentwürfe" }),
  );
  expect(await dialog.findByText("Fictional resumed offer")).toBeVisible();
  await user.click(dialog.getByRole("button", { name: "Weiterbearbeiten" }));
  expect(await screen.findByLabelText("Titel der Stellenanzeige")).toHaveValue(
    "Fictional resumed offer",
  );
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "create_course_run_job",
    expect.anything(),
  );
});

it("waits for the exact pending offer edit before following ordinary navigation", async () => {
  const transport = mock.draftRpc.getMockImplementation()!;
  let acknowledge!: () => void;
  const receipt = new Promise<void>((resolve) => {
    acknowledge = resolve;
  });
  mock.draftRpc.mockImplementation(async (name, args) => {
    if (args.p_action === "save") await receipt;
    return transport(name, args);
  });
  const { router } = setup("/admin/assignments?create=job");
  const input = await screen.findByLabelText("Titel der Stellenanzeige");
  fireEvent.change(input, {
    target: { value: "Fictional preserved before navigation" },
  });
  await userEvent.click(
    screen.getByRole("link", { name: "Zur Auftragsübersicht" }),
  );
  expect(
    screen.getByRole("dialog", { name: "Auftragsentwurf schließen?" }),
  ).toBeVisible();
  expect(router.state.location.search).toBe("?create=job");
  expect(input).toHaveValue("Fictional preserved before navigation");
  acknowledge();
  await waitFor(() => expect(router.state.location.search).toBe(""));
  const save = mock.draftRpc.mock.calls.find(
    ([, args]) => args.p_action === "save",
  );
  expect(save?.[1].p_payload.values.title).toBe(
    "Fictional preserved before navigation",
  );
});

it("keeps pending edits when the user cancels starting a different saved draft", async () => {
  const transport = mock.draftRpc.getMockImplementation()!;
  mock.draftRpc.mockImplementation(async (name, args) =>
    args.p_action === "save"
      ? { data: null, error: { code: "40001" } }
      : transport(name, args),
  );
  setup();
  const input = await screen.findByLabelText("Titel der Stellenanzeige");
  fireEvent.change(input, {
    target: { value: "Fictional local title to keep" },
  });
  await userEvent.click(
    screen.getByRole("button", { name: "Gespeicherte Angebotsentwürfe" }),
  );
  await userEvent.click(
    screen.getByRole("button", { name: "Neuen Entwurf beginnen" }),
  );
  const review = screen.getByRole("dialog", {
    name: "Auftragsentwurf schließen?",
  });
  await userEvent.click(
    within(review).getByRole("button", { name: "Weiterbearbeiten" }),
  );
  expect(review).not.toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
  expect(input).toHaveValue("Fictional local title to keep");
});

it("recovers a dropped save receipt before saving newer offer edits", async () => {
  const transport = mock.draftRpc.getMockImplementation()!;
  mock.draftRpc.mockImplementation(async (name, args) => {
    const response = await transport(name, args);
    if (args.p_action === "save" && args.p_expected_revision === 0)
      return { data: null, error: { message: "Connection lost" }, status: 0 };
    return response;
  });
  const user = userEvent.setup();
  setup();
  const input = await screen.findByLabelText("Titel der Stellenanzeige");
  fireEvent.change(input, { target: { value: "First fictional title" } });
  await screen.findByText(/Der Vorgang konnte nicht bestätigt werden/);

  mock.draftRpc.mockImplementation(transport);
  const retry = screen.getByRole("button", { name: "Speichern wiederholen" });
  fireEvent.change(input, { target: { value: "Updated fictional title" } });
  await user.click(retry);
  await screen.findByText("Entwurf auf dem Server gespeichert.");
  const saves = mock.draftRpc.mock.calls
    .filter(([, args]) => args.p_action === "save")
    .map(([, args]) => [args.p_expected_revision, args.p_payload.values.title]);
  expect(saves).toEqual([
    [0, "First fictional title"],
    [0, "First fictional title"],
    [1, "Updated fictional title"],
  ]);
});

it("keeps a conflicted offer open when its saved revision cannot be reloaded", async () => {
  const user = userEvent.setup();
  setup();
  const input = await screen.findByLabelText("Titel der Stellenanzeige");
  fireEvent.change(input, { target: { value: "First fictional title" } });
  await screen.findByText(
    "Entwurf auf dem Server gespeichert.",
    {},
    { timeout: 5000 },
  );
  const [, original] = mock.draftRpc.mock.calls.find(
    ([, args]) => args.p_action === "save",
  )!;
  const transport = mock.draftRpc.getMockImplementation()!;
  await transport("training_offer_creator_draft_action", {
    ...original,
    p_expected_revision: 1,
    p_payload: {
      ...original.p_payload,
      values: { ...original.p_payload.values, title: "Concurrent title" },
    },
  });
  await user.clear(input);
  await user.type(input, "Unsaved local title");
  const reload = await screen.findByRole(
    "button",
    { name: "Gespeicherten Stand laden" },
    { timeout: 5000 },
  );
  mock.draftRpc.mockImplementation(async (name, args) =>
    name === "training_offer_creator_drafts" && args.p_draft_id
      ? { data: null, error: { message: "Unavailable" } }
      : transport(name, args),
  );
  await user.click(reload);
  expect(
    await screen.findByText(
      /Der gespeicherte Stand konnte nicht geladen werden/,
    ),
  ).toBeVisible();
  expect(input).toHaveValue("Unsaved local title");
  expect(reload).toBeEnabled();
  mock.draftRpc.mockImplementation(transport);
  await user.click(reload);
  await waitFor(() =>
    expect(screen.getByLabelText("Titel der Stellenanzeige")).toHaveValue(
      "Concurrent title",
    ),
  );
  expect(reload).not.toBeInTheDocument();
});

it("stores adjusted teaching quantities as a fixed total with schedule details in the terms", async () => {
  const user = userEvent.setup();
  setup(`/courses?offer=${source.course_run_id}`);
  await user.click(await screen.findByRole("button", { name: "Weiter" }));
  const pricing = within(
    screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
  );
  await user.selectOptions(
    pricing.getByLabelText("Einheit"),
    "per_teaching_unit",
  );
  fireEvent.change(pricing.getByLabelText("Voller Auftragspreis je Einheit"), {
    target: { value: "100" },
  });
  fireEvent.change(pricing.getByLabelText("Unterrichtseinheiten · Termin 1"), {
    target: { value: "5" },
  });
  fireEvent.change(pricing.getByLabelText("Pause in Minuten · Termin 1"), {
    target: { value: "30" },
  });
  await user.click(screen.getByRole("button", { name: "Weiter" }));
  await user.click(
    await screen.findByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          rate_unit: "fixed_total",
          gross_amount: 500,
          gross_total_amount: 500,
          terms: expect.stringContaining(
            "5 Unterrichtseinheiten, 30 Minuten Pause",
          ),
        }),
      }),
    ),
  );
});

it("validates and saves break windows and a daily teaching unit cap", async () => {
  const user = userEvent.setup();
  const first = setup(`/courses?offer=${source.course_run_id}`);
  await nextStep(user);
  await user.selectOptions(
    screen.getByLabelText("Einheit"),
    "per_teaching_unit",
  );
  fireEvent.change(screen.getByLabelText("Voller Auftragspreis je Einheit"), {
    target: { value: "100" },
  });
  fireEvent.change(
    screen.getByLabelText("Maximale Unterrichtseinheiten pro Tag (optional)"),
    { target: { value: "5" } },
  );
  const add = screen.getByRole("button", {
    name: "Pausenfenster hinzufügen · Termin 1",
  });
  await user.click(add);
  fireEvent.change(screen.getByLabelText("Pausenbeginn · 1.1"), {
    target: { value: "10:00" },
  });
  fireEvent.change(screen.getByLabelText("Pausenende · 1.1"), {
    target: { value: "10:30" },
  });
  await user.click(add);
  fireEvent.change(screen.getByLabelText("Pausenbeginn · 1.2"), {
    target: { value: "12:00" },
  });
  fireEvent.change(screen.getByLabelText("Pausenende · 1.2"), {
    target: { value: "12:30" },
  });
  expect(screen.getByText(/Berechneter Gesamtbetrag/)).toHaveTextContent(
    "500,00",
  );
  await waitFor(() =>
    expect(mock.draftRpc).toHaveBeenCalledWith(
      "training_offer_creator_draft_action",
      expect.objectContaining({
        p_action: "save",
        p_payload: expect.objectContaining({
          values: expect.objectContaining({
            max_units_per_day: "5",
            pricing_adjustments: [
              expect.objectContaining({
                breaks: [
                  { start: "10:00", end: "10:30" },
                  { start: "12:00", end: "12:30" },
                ],
              }),
            ],
          }),
        }),
      }),
    ),
  );
  first.unmount();
  setup(`/courses?offer=${source.course_run_id}`);
  await user.click(
    await screen.findByRole("button", {
      name: "Gespeicherte Angebotsentwürfe",
    }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Gespeicherte Angebotsentwürfe" }),
  );
  await user.click(
    await dialog.findByRole("button", { name: "Weiterbearbeiten" }),
  );
  await nextStep(user);
  expect(
    screen.getByLabelText("Maximale Unterrichtseinheiten pro Tag (optional)"),
  ).toHaveValue(5);
  expect(screen.getByLabelText("Pausenbeginn · 1.1")).toHaveValue("10:00");
  expect(screen.getByLabelText("Pausenende · 1.2")).toHaveValue("12:30");
  fireEvent.change(screen.getByLabelText("Pause in Minuten · Termin 1"), {
    target: { value: "30" },
  });
  expect(screen.getByText(/nicht zusammen mit Pausenminuten/)).toBeVisible();
  await nextStep(user);
  expect(
    screen.queryByRole("button", { name: "Auftragsentwurf speichern" }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByLabelText("Pause in Minuten · Termin 1"), {
    target: { value: "" },
  });
  await nextStep(user);
  await user.click(
    screen.getByRole("button", { name: "Auftragsentwurf speichern" }),
  );
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_course_run_job",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          gross_total_amount: 500,
          rate_unit: "fixed_total",
          terms: expect.stringContaining("10:00–10:30, 12:00–12:30"),
        }),
      }),
    ),
  );
});

it("restores teaching units and breaks from a saved course offer draft", async () => {
  const user = userEvent.setup();
  const first = setup(`/courses?offer=${source.course_run_id}`);
  await user.click(await screen.findByRole("button", { name: "Weiter" }));
  const pricing = within(
    screen.getByRole("group", { name: "Kundenpreis und Dozierendenhonorar" }),
  );
  await user.selectOptions(
    pricing.getByLabelText("Einheit"),
    "per_teaching_unit",
  );
  fireEvent.change(pricing.getByLabelText("Voller Auftragspreis je Einheit"), {
    target: { value: "100" },
  });
  fireEvent.change(pricing.getByLabelText("Unterrichtseinheiten · Termin 1"), {
    target: { value: "5" },
  });
  fireEvent.change(pricing.getByLabelText("Pause in Minuten · Termin 1"), {
    target: { value: "30" },
  });
  await waitFor(() =>
    expect(mock.draftRpc).toHaveBeenCalledWith(
      "training_offer_creator_draft_action",
      expect.objectContaining({
        p_action: "save",
        p_payload: expect.objectContaining({
          values: expect.objectContaining({
            pricing_adjustments: [{ units: "5", breakMinutes: "30" }],
          }),
        }),
      }),
    ),
  );
  first.unmount();
  setup(`/courses?offer=${source.course_run_id}`);
  await user.click(
    await screen.findByRole("button", {
      name: "Gespeicherte Angebotsentwürfe",
    }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Gespeicherte Angebotsentwürfe" }),
  );
  await user.click(
    await dialog.findByRole("button", { name: "Weiterbearbeiten" }),
  );
  await user.click(await screen.findByRole("button", { name: "Weiter" }));
  expect(screen.getByLabelText("Unterrichtseinheiten · Termin 1")).toHaveValue(
    5,
  );
  expect(screen.getByLabelText("Pause in Minuten · Termin 1")).toHaveValue(30);
});
