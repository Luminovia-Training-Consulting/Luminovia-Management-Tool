/**
 * Protect actual course forms against timestamp truncation and false saves.
 * Fictional rows and controlled transport replies isolate the UI contract;
 * real database authorization and native/browser acceptance remain separate.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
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
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  createMemoryRouter,
  RouterProvider,
  useLocation,
} from "react-router-dom";
import i18n from "../../lib/i18n";
import type { Topic } from "../../lib/types";
import { spreadsheetXlsxTemplate } from "../learning/attendance-xlsx";
import { CoursesPage } from "./courses";
import { PermanentDeletionProvider } from "../deletions/deletions";
import type { ChangeCandidate } from "../changes/api";
import type { JobLifecycle } from "../jobs/lifecycle-api";
import {
  buildingBlockCodesQuery,
  runsQuery,
  type BuildingBlock,
  type CourseRun,
  type Organisation,
  type Template,
} from "./data";

// Each cache belongs to a fictional manager; no service or account is contacted.
const actor = "fictional-course-manager";
const currentSession = {
  user: { id: actor },
  access_token: "fictional-current-token",
};
const templateId = "c1000000-0000-4000-8000-000000000001";
const runId = "c2000000-0000-4000-8000-000000000001";
const jobId = "c2100000-0000-4000-8000-000000000001";
const claimId = "c2200000-0000-4000-8000-000000000001";
const companyId = "c2300000-0000-4000-8000-000000000001";
const job = { id: jobId, title: "Fictional active order", status: "published" };
const organisation: Organisation = {
  id: companyId,
  name: "Fictional company",
  country: null,
  time_zone: "Europe/Berlin",
  industry: "",
  city: "",
  tags: [],
  archived_at: null,
};
const protectedLifecycle: JobLifecycle = {
  version: 4,
  can_manage: true,
  can_edit: false,
  can_duplicate: true,
  claims: [],
};
const state = vi.hoisted(() => ({
  nativeRead: vi.fn(),
  rpc: vi.fn(),
  accountRequest: vi.fn(),
  from: vi.fn(),
  select: vi.fn(),
  online: true,
  internalLms: true,
  series: null as unknown,
  tables: {} as Record<string, unknown[]>,
  metadata: {} as Record<
    string,
    () => Promise<{ data: unknown[] | null; error: Error | null }>
  >,
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: currentSession }),
}));
// PostgREST header setters are chainable and execution happens on await.
function courseRpc(name: string, ...args: unknown[]) {
  const request = state.rpc(name, ...args);
  if (
    !["save_course_template", "save_course_run"].includes(name) ||
    !request ||
    request.setHeader
  )
    return request;
  return Object.assign(request, { setHeader: () => request });
}
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: async () => ({
    client: { rpc: courseRpc },
    session: { access_token: "fictional-current-token" },
  }),
}));
vi.mock("../accounts/api", () => ({ accountRequest: state.accountRequest }));
vi.mock("../learning/platform-lms-access", () => ({
  useInternalLmsAvailability: () => state.internalLms,
}));
// These fixtures exercise paginated Supabase table reads during staged rollout.
vi.mock("../../lib/native-read", () => ({ nativeRead: state.nativeRead }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: courseRpc,
    from: state.from,
    auth: {
      getSession: async () => ({
        data: { session: currentSession },
        error: null,
      }),
    },
  }),
}));

const template: Template = {
  id: templateId,
  title: "Fictional Linux course",
  description: "Authored course description",
  syllabus: "Processes and files",
  prerequisites: "Basic shell use",
  archived_at: null,
  building_block_id: null,
  building_block_source_id: null,
  course_template_topics: [],
};
const run: CourseRun = {
  id: runId,
  template_id: templateId,
  organisation_id: null,
  time_zone: "Europe/Berlin",
  delivery_type: "online",
  venue: "Fictional classroom",
  published: false,
  archived_at: null,
  course_sessions: [
    {
      id: "c3000000-0000-4000-8000-000000000001",
      starts_at: "2030-04-01T07:00:00.000Z",
      ends_at: "2030-04-01T08:00:00.000Z",
    },
  ],
};
async function openCourseOperations(
  view = screen.getByRole("link", { name: "Kurs ansehen" }),
) {
  const actions = within(
    view.closest(".course-card-actions, .course-offer-row-actions") ??
      view.parentElement!,
  );
  const more = actions.getByText("Weitere Aktionen", { selector: "summary" });
  if (!more.closest("details")?.open) await userEvent.click(more);
  await userEvent.click(
    actions.getByRole("button", { name: "Kursverwaltung öffnen" }),
  );
}

async function openRunEditor() {
  await openCourseOperations();
  const details = await screen.findByRole("dialog");
  await userEvent.click(
    within(details).getByRole("button", { name: "Bearbeiten" }),
  );
  return screen.getByRole("dialog", { name: "Bearbeiten" });
}

async function editSingleSession(starts_at: string, ends_at: string) {
  const session = { ...run.course_sessions[0], starts_at, ends_at };
  renderCourses({ runs: [{ ...run, course_sessions: [session] }] });
  return openRunEditor();
}

function runSaveButton(dialog: HTMLElement) {
  return within(dialog).getByRole("button", {
    name: /^(Speichern|Entwurf speichern)$/,
  });
}

const clients: QueryClient[] = [];

function LocationProbe() {
  const location = useLocation();
  return (
    <output data-testid="course-route">
      {location.pathname}
      {location.search}
    </output>
  );
}

/** Emulate the optional relations returned by PostgREST; a null fixture relation is a denied read. */
function embeddedRuns(
  runs: CourseRun[],
  templates: Template[],
  organisations: Organisation[],
  fullTemplate: boolean,
) {
  return runs.map((entry) => {
    const template =
      entry.course_templates === undefined
        ? (templates.find(({ id }) => id === entry.template_id) ?? null)
        : entry.course_templates;
    const summary = template && { ...template };
    if (summary && !fullTemplate) {
      Reflect.deleteProperty(summary, "syllabus");
      Reflect.deleteProperty(summary, "prerequisites");
    }
    return {
      ...entry,
      course_templates: fullTemplate ? template : undefined,
      course_template_summary: fullTemplate ? undefined : summary,
      organisations:
        entry.organisations === undefined
          ? (organisations.find(({ id }) => id === entry.organisation_id) ??
            null)
          : entry.organisations,
    };
  });
}

/** Mount the production page with actor-scoped query data and real form/dialog state. */
// The catalogue loads the private draft index on mount, before any form action.
function courseCalls() {
  return state.rpc.mock.calls.filter(
    ([name, args]) =>
      name !== "course_creator_drafts" || args?.p_draft_id !== null,
  );
}

function renderCourses({
  permissions = ["courses.manage"],
  roles = [] as string[],
  templates = [template],
  runs = [] as CourseRun[],
  blocks = [] as BuildingBlock[],
  topics = [] as Topic[],
  organisations = [] as Organisation[],
  lifecycle = protectedLifecycle,
  changeCandidates = [] as ChangeCandidate[],
  path = "/courses",
  coldStart = false,
  coldDirectories = false,
  ownsDeleteDialog = false,
} = {}) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  clients.push(client);
  state.tables = {
    course_templates: templates,
    course_runs: runs,
    organisations,
    building_blocks: blocks,
    topics,
  };
  if (!coldDirectories) {
    client.setQueryData(["operations", "templates", actor], templates);
    client.setQueryData(["operations", "organisations", actor], organisations);
    for (const { id } of organisations)
      client.setQueryData(
        ["operations", "templates", actor, id],
        templates.filter((item) => item.owner_organisation_id === id),
      );
    client.setQueryData(["topics"], topics);
  }
  if (blocks.length)
    client.setQueryData(buildingBlockCodesQuery(actor).queryKey, blocks);
  if (!coldStart && !coldDirectories) {
    const teaching =
      !permissions.includes("courses.manage") &&
      roles.some((role) => role === "lecturer" || role === "senior_lecturer");
    const withAssignments =
      (permissions.includes("courses.manage") &&
        permissions.includes("jobs.manage")) ||
      (!permissions.includes("courses.manage") &&
        (roles.includes("client") || teaching));
    client.setQueryData(
      runsQuery(actor, withAssignments, false, teaching).queryKey,
      runs,
    );
    if (roles.includes("client"))
      client.setQueryData(
        runsQuery(actor, withAssignments, true).queryKey,
        embeddedRuns(runs, templates, organisations, false),
      );
  }
  if (!coldStart) {
    client.setQueryData(["permissions", actor], permissions);
  }
  client.setQueryData(["user-roles", actor], roles);
  client.setQueryData(["client-organisations", actor], organisations);
  for (const run of runs)
    for (const job of run.jobs ?? [])
      client.setQueryData(["job-lifecycle", actor, job.id], lifecycle);
  client.setQueryData(["changeable-assignments", actor], changeCandidates);
  const router = createMemoryRouter(
    [
      {
        path: "*",
        element: (
          <>
            {ownsDeleteDialog ? (
              <PermanentDeletionProvider>
                <CoursesPage />
              </PermanentDeletionProvider>
            ) : (
              <CoursesPage />
            )}
            <LocationProbe />
          </>
        ),
      },
    ],
    { initialEntries: [path] },
  );
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  return client;
}

/** Open a genuine new-run dialog through its visible management control. */
async function newRun(useExistingTemplate = true) {
  await userEvent.click(screen.getByRole("button", { name: "Kurs anlegen" }));
  const dialog = screen.getByRole("dialog", { name: "Kurs anlegen" });
  expect(dialog).toHaveAttribute("data-wide", "true");
  if (useExistingTemplate)
    await userEvent.selectOptions(
      within(dialog).getByLabelText("Kursvorlage"),
      templateId,
    );
  return dialog;
}

/** Switch the visible step through the shared editor navigation. */
async function courseStep(
  dialog: ReturnType<typeof within>,
  step: "Kursdaten" | "Durchführung" | "Termine" | "Prüfen und speichern",
) {
  await userEvent.click(
    await dialog.findByRole("button", { name: step, exact: true }),
  );
}

/** Change only the requested row's minute inputs, keeping React Hook Form ownership. */
function interval(dialog: HTMLElement, start: string, end: string, index = 1) {
  fireEvent.change(
    within(dialog).getByLabelText(`Beginn ${index}`, { exact: true }),
    {
      target: { value: start },
    },
  );
  fireEvent.change(
    within(dialog).getByLabelText(`Ende ${index}`, { exact: true }),
    {
      target: { value: end },
    },
  );
}

beforeEach(async () => {
  vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  await i18n.changeLanguage("de");
  state.online = true;
  state.internalLms = true;
  state.series = null;
  state.metadata = {};
  vi.spyOn(navigator, "onLine", "get").mockImplementation(() => state.online);
  state.rpc.mockReset();
  state.nativeRead.mockReset();
  state.rpc.mockImplementation((name: string) => {
    if (name === "import_table_row")
      return { setHeader: async () => ({ data: true, error: null }) };
    if (name === "course_card_readiness")
      return { abortSignal: async () => ({ data: [], error: null }) };
    if (name === "course_template_planning_budget")
      return Promise.resolve({ data: null, error: null });
    if (name === "course_creator_drafts")
      return { abortSignal: async () => ({ data: [], error: null }) };
    if (name === "course_series_for_run")
      return { abortSignal: async () => ({ data: state.series, error: null }) };
    if (name === "training_block_review")
      return { abortSignal: async () => ({ data: null, error: null }) };
    if (name === "job_lifecycle")
      return {
        abortSignal: async () => ({ data: protectedLifecycle, error: null }),
      };
    if (name === "course_offer_publication_preview")
      return {
        abortSignal: async () => ({
          data: {
            version: protectedLifecycle.version,
            audience: "marketplace",
            billable: true,
            eligible: true,
            ready: true,
          },
          error: null,
        }),
      };
    if (
      name === "company_course_assignments" ||
      name === "changeable_assignments"
    )
      return { abortSignal: async () => ({ data: [], error: null }) };
    return Promise.resolve({ data: runId, error: null });
  });
  state.accountRequest.mockReset().mockImplementation(async (path: string) => {
    if (path === "deletions/access") return { can_admin: false, kinds: [] };
    if (path === "deletions/operations") return { items: [] };
    throw new Error("Unexpected account request");
  });
  state.from.mockReset();
  state.select.mockReset();
  state.from.mockImplementation((table: string) => {
    let rows = state.tables[table] ?? [];
    const metadata = state.metadata[table];
    let exactRunId: string | undefined;
    let linkedTemplateId: string | undefined;
    const query = {
      select: (projection: string) => {
        state.select(table, projection);
        if (
          table === "course_runs" &&
          projection.includes("course_templates(") &&
          projection.includes("organisations(name,archived_at)")
        )
          rows = embeddedRuns(
            rows as CourseRun[],
            (state.tables.course_templates ?? []) as Template[],
            (state.tables.organisations ?? []) as Organisation[],
            !projection.includes("course_template_summary:"),
          );
        return query;
      },
      order: () => query,
      limit: () => query,
      eq: (column: string, value: string) => {
        if (table === "course_runs" && column === "id") {
          exactRunId = value;
          rows = (rows as CourseRun[]).filter(({ id }) => id === exactRunId);
        }
        if (table === "course_runs" && column === "organisation_id") {
          rows = (rows as CourseRun[]).filter(
            ({ organisation_id }) => organisation_id === value,
          );
        }
        if (table === "course_runs" && column === "template_id") {
          linkedTemplateId = value;
          rows = (rows as CourseRun[]).filter(
            ({ template_id }) => template_id === linkedTemplateId,
          );
        }
        if (table === "course_templates" && column === "owner_organisation_id")
          rows = (rows as Template[]).filter(
            (row) => row.owner_organisation_id === value,
          );
        return query;
      },
      lte: (column: string, value: string) => {
        if (table === "course_runs" && column === "created_at")
          rows = (rows as CourseRun[]).filter(
            ({ created_at }) => created_at !== undefined && created_at <= value,
          );
        return query;
      },
      or: (filter: string) => {
        const match = /^created_at\.lt\.([^,]+),id\.gt\.(.+)$/.exec(filter);
        if (table !== "course_runs" || !match)
          throw new Error("Unexpected course directory cursor");
        const [, time, id] = match;
        rows = (rows as CourseRun[]).filter(
          (entry) =>
            (entry.created_at !== undefined && entry.created_at < time) ||
            entry.id > id,
        );
        return query;
      },
      range: (from: number, to: number) => ({
        abortSignal: async () =>
          (exactRunId
            ? state.metadata.course_run_exact?.()
            : linkedTemplateId
              ? state.metadata.template_linked_runs?.()
              : metadata?.()) ?? {
            data: structuredClone(rows.slice(from, to + 1)),
            error: null,
          },
      }),
      then: (
        resolve: (result: {
          data: unknown[] | null;
          error: Error | null;
        }) => unknown,
      ) =>
        (metadata?.() ?? Promise.resolve({ data: rows, error: null })).then(
          resolve,
        ),
    };
    return query;
  });
});

afterEach(() => {
  vi.unstubAllEnvs();
  // Release observers and the online-state override; no retries survive a case.
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  onlineManager.setOnline(true);
  vi.restoreAllMocks();
});

it("keeps unconfirmed course creator edits when closing or reloading by mistake", async () => {
  renderCourses({ path: `/courses?creator=${runId}&startCreator=1` });
  const creator = await screen.findByRole("dialog", {
    name: "Kurs- und Auftragsassistent starten",
  });
  const fields = within(creator);
  // This is the first lazy creator and autosave module load in this suite.
  const title = await fields.findByRole(
    "textbox",
    { name: "Titel" },
    { timeout: 5000 },
  );
  await fields.findByText("Änderungen werden automatisch gespeichert.");
  await act(async () => {
    state.online = false;
    window.dispatchEvent(new Event("offline"));
  });
  fireEvent.change(title, { target: { value: "Fictional unsaved course" } });
  const unload = new Event("beforeunload", { cancelable: true });
  expect(window.dispatchEvent(unload)).toBe(false);

  await userEvent.click(fields.getByRole("button", { name: "Schließen" }));
  const confirmation = within(
    await screen.findByRole("dialog", {
      name: "Kursassistent schließen?",
    }),
  );
  await userEvent.click(
    confirmation.getByRole("button", { name: "Weiterbearbeiten" }),
  );
  expect(title).toHaveValue("Fictional unsaved course");

  await userEvent.click(fields.getByRole("button", { name: "Schließen" }));
  await userEvent.click(
    await screen.findByRole("button", { name: "Trotzdem schließen" }),
  );
  expect(creator).not.toBeInTheDocument();
  expect(
    window.dispatchEvent(new Event("beforeunload", { cancelable: true })),
  ).toBe(true);
});

it("recovers a server-saved creator draft and confirms the course with its recorded revision", async () => {
  const draftId = "c3490000-0000-4000-8000-000000000001";
  let payload: unknown = null;
  let revision = 0;
  let created = false;
  const receipt = () => ({
    id: draftId,
    title: "Fictional creator draft",
    revision,
    updated_at: "2030-01-01T00:00:00Z",
    state: created ? "created" : "editing",
    course_run_id: created ? runId : null,
    next_action: created ? "course" : null,
    payload: created ? null : payload,
  });
  const sharedRpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      if (name === "course_creator_drafts") {
        return {
          abortSignal: async () => ({
            data: revision ? [receipt()] : [],
            error: null,
          }),
        };
      }
      if (name === "course_creator_draft_action") {
        expect(args.p_draft_id).toBe(draftId);
        expect(args.p_expected_revision).toBe(revision);
        revision += 1;
        if (args.p_action === "save") payload = args.p_payload;
        if (args.p_action === "create_course") created = true;
        return Promise.resolve({ data: receipt(), error: null });
      }
      return sharedRpc(name, args);
    },
  );
  const path = `/courses?creator=${draftId}&startCreator=1`;
  const client = renderCourses({ path });
  const dialog = await screen.findByRole("dialog", {
    name: "Kurs- und Auftragsassistent starten",
  });
  await userEvent.selectOptions(
    await within(dialog).findByLabelText("Kursvorlage"),
    templateId,
  );
  interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00");
  await within(dialog).findByText(
    "Entwurf auf dem Server gespeichert.",
    {},
    { timeout: 5000 },
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_course_run",
    expect.anything(),
  );
  cleanup();
  client.clear();

  renderCourses();
  expect(
    await screen.findByText(
      "Kurs- und Auftragsentwürfe",
      {},
      { timeout: 5000 },
    ),
  ).toBeVisible();
  await userEvent.click(
    await screen.findByRole("button", { name: "Weiterbearbeiten" }),
  );
  const recovered = await screen.findByRole("dialog", {
    name: "Kurs- und Auftragsassistent starten",
  });
  await waitFor(() =>
    expect(
      within(recovered).getByLabelText("Beginn 1", { exact: true }),
    ).toHaveValue("2030-04-01T09:00"),
  );
  expect(within(recovered).getByLabelText("Kursvorlage")).toHaveValue(
    templateId,
  );
  await courseStep(within(recovered), "Prüfen und speichern");
  await userEvent.click(
    within(recovered).getByRole("button", { name: "Entwurf speichern" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("course_creator_draft_action", {
      p_action: "create_course",
      p_draft_id: draftId,
      p_expected_revision: expect.any(Number),
      p_payload: expect.objectContaining({
        run: expect.objectContaining({
          template_id: templateId,
          sessions: [
            {
              starts_at: "2030-04-01T07:00:00.000Z",
              ends_at: "2030-04-01T08:00:00.000Z",
            },
          ],
        }),
        next_action: "course",
      }),
    }),
  );
  expect(created).toBe(true);
});

const calendarPlanPath =
  "/courses?planFrom=2030-03-30T09%3A00&planUntil=2030-03-30T09%3A30&planZone=Australia%2FBrisbane";

it("opens and cancels a prefilled course draft from the calendar without saving", async () => {
  renderCourses({ path: calendarPlanPath });
  const draft = within(await screen.findByRole("dialog"));
  expect(draft.getByLabelText("Zeitzone")).toHaveValue("Australia/Brisbane");
  expect(draft.getByLabelText("Beginn 1")).toHaveValue("2030-03-30T09:00");
  expect(draft.getByLabelText("Ende 1")).toHaveValue("2030-03-30T09:30");
  await userEvent.keyboard("{Escape}");
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.getByTestId("course-route")).toHaveTextContent(/^\/courses$/);
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_course_run",
    expect.anything(),
  );
});

it("ignores a calendar draft link without course-management permission", async () => {
  renderCourses({ permissions: [], path: calendarPlanPath });
  await screen.findByRole("heading", { level: 1 });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it.each(["lecturer", "senior_lecturer"])(
  "shows the course list and a direct materials link to %s",
  async (role) => {
    renderCourses({ roles: [role], permissions: [], runs: [run] });

    expect(
      await screen.findByRole("heading", { name: "Meine Kurse" }),
    ).toBeVisible();
    expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
    expect(screen.queryByRole("link", { name: "Meine Kurse" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Aufträge" })).toBeNull();
    expect(screen.getByRole("searchbox", { name: "Suchen" })).toBeVisible();
    expect(
      screen.queryByRole("button", { name: /Planung und Import|Kursplanung/ }),
    ).toBeNull();
    expect(
      screen.getByRole("link", { name: "Kursmaterialien" }),
    ).toHaveAttribute("href", "/learning?view=materials");
    expect(screen.queryByRole("button", { name: "Kurs anlegen" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: "JSON importieren" }),
    ).toBeNull();
  },
);

it("hides course tools when the account has no available actions", async () => {
  renderCourses({ roles: ["client"], permissions: [] });
  await screen.findByRole("heading", { name: "Kurse und Aufträge" });
  expect(
    screen.queryByRole("button", { name: /Planung und Import|Kursplanung/ }),
  ).toBeNull();
  expect(screen.queryByRole("link", { name: "Meine Kurse" })).toBeNull();
});

it.each([
  { role: "admin", permissions: ["courses.manage", "jobs.manage"] },
  { role: "management", permissions: ["courses.manage"] },
  { role: "client", permissions: [] },
])(
  "opens a $role import bookmark before the course directories and restores planning on close",
  async ({ role, permissions }) => {
    if (role === "admin") state.internalLms = false;
    let finishTemplates!: (result: { data: Template[]; error: null }) => void;
    const templateDirectory = new Promise<{ data: Template[]; error: null }>(
      (resolve) => {
        finishTemplates = resolve;
      },
    );
    state.metadata.course_templates = () => templateDirectory;
    renderCourses({
      roles: [role],
      permissions,
      organisations: [organisation],
      coldDirectories: true,
      path: "/courses?tab=templates&courseJson=import",
    });
    const dialog = await screen.findByRole(
      "dialog",
      {
        name: "JSON importieren",
      },
      { timeout: 5000 },
    );
    expect(state.from).not.toHaveBeenCalledWith("course_templates");
    expect(state.from).not.toHaveBeenCalledWith("course_runs");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Schließen" }),
    );
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      "/courses?tab=templates",
    );
    await act(async () => {
      finishTemplates({ data: [template], error: null });
    });
    const planning = await screen.findByRole("button", {
      name: "Planung und Import",
    });
    expect(planning).toHaveAttribute("aria-expanded", "false");
    await waitFor(() => expect(planning).toHaveFocus());
    expect(
      screen.queryByRole("button", { name: "JSON importieren" }),
    ).not.toBeInTheDocument();
    expect(state.from).toHaveBeenCalledWith("course_templates");
  },
);

it("keeps the reviewed company draft revision until the editor is closed and opened again", async () => {
  const original = state.rpc.getMockImplementation()!;
  const source = { ...template, owner_organisation_id: companyId };
  let allowExactRead!: () => void;
  const heldRead = new Promise<void>((resolve) => {
    allowExactRead = resolve;
  });
  const exactRun = vi.fn(async () => {
    await heldRead;
    return {
      data: [
        {
          ...run,
          organisation_id: companyId,
          course_templates: source,
          organisations: organisation,
        },
      ],
      error: null,
    };
  });
  state.metadata.course_run_exact = exactRun;
  const firstVersion = "a".repeat(64);
  const secondVersion = "b".repeat(64);
  let version = firstVersion;
  let latestVenue = "Fictional freshly reviewed room";
  const savedRevisions: string[] = [];
  state.rpc.mockImplementation((name: string, ...args: unknown[]) => {
    if (name === "company_course_draft_access")
      return Promise.resolve({ data: true, error: null });
    if (name === "company_course_draft_snapshot")
      return {
        setHeader: async () => ({
          data: {
            revision: version,
            run: {
              ...run,
              organisation_id: companyId,
              creation_origin: "company",
              teaching_language: null,
              venue: latestVenue,
            },
          },
          error: null,
        }),
      };
    if (name === "save_course_run")
      return {
        setHeader: () => ({
          setHeader: async () => {
            const { p_payload } = args[0] as {
              p_payload: { expected_revision: string };
            };
            savedRevisions.push(p_payload.expected_revision);
            return p_payload.expected_revision === version
              ? { data: runId, error: null }
              : {
                  data: null,
                  error: { code: "PT409", message: "Company draft changed" },
                };
          },
        }),
      };
    return original(name, ...args);
  });
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [source],
    runs: [{ ...run, organisation_id: companyId }],
  });
  const card = within(
    (await screen.findByRole("heading", { name: source.title })).closest(
      "article",
    )!,
  );
  expect(exactRun).not.toHaveBeenCalled();
  const viewLink = card.getByRole("link", { name: "Kurs ansehen" });
  const newTab = card.getByRole("link", { name: "Kurs in neuem Tab öffnen" });
  expect(newTab).toHaveAttribute("target", "_blank");
  expect(newTab).toHaveAttribute("rel", "noopener noreferrer");
  expect(newTab.getAttribute("href")).toBe(viewLink.getAttribute("href"));
  await userEvent.click(viewLink);
  await waitFor(() => expect(exactRun).toHaveBeenCalledTimes(1));
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await act(async () => allowExactRead());
  const course = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(course.getByText(source.syllabus)).toBeVisible();
  expect(course.getByText(source.prerequisites)).toBeVisible();
  await userEvent.click(
    await course.findByRole("button", { name: "Bearbeiten" }),
  );
  const editor = within(
    await screen.findByRole("dialog", { name: "Bearbeiten" }),
  );
  expect(await editor.findByText(organisation.name)).toBeVisible();
  expect(editor.queryByRole("combobox", { name: "Kursvorlage" })).toBeNull();
  expect(editor.getByRole("checkbox", { name: "Archiviert" })).toBeEnabled();
  const venue = editor.getByRole("textbox", { name: "Ort / Zugangslink" });
  expect(venue).toHaveValue(latestVenue);
  expect(state.rpc).toHaveBeenCalledWith("company_course_draft_access", {
    p_organisation_id: companyId,
    p_run_id: runId,
  });
  expect(state.rpc).toHaveBeenCalledWith("company_course_draft_snapshot", {
    p_organisation_id: companyId,
    p_run_id: runId,
  });

  // Another editor has saved before this version's form attempts to commit.
  version = secondVersion;
  latestVenue = "Fictional room saved in another editor";
  fireEvent.change(venue, { target: { value: "Fictional unsaved room" } });
  await userEvent.click(editor.getByRole("button", { name: "Speichern" }));
  expect(
    await editor.findByText(/Dieser Firmenentwurf wurde inzwischen geändert/),
  ).toBeVisible();
  expect(venue).toHaveValue("Fictional unsaved room");
  expect(savedRevisions).toEqual([firstVersion]);

  await userEvent.click(editor.getByRole("button", { name: "Schließen" }));
  const close = within(
    await screen.findByRole("dialog", { name: /Kursänderungen verwerfen/i }),
  );
  await userEvent.click(
    close.getByRole("button", { name: /Änderungen verwerfen/i }),
  );
  await userEvent.click(
    await course.findByRole("button", { name: "Bearbeiten" }),
  );
  const reopened = within(
    await screen.findByRole("dialog", { name: "Bearbeiten" }),
  );
  expect(
    await reopened.findByRole("textbox", { name: "Ort / Zugangslink" }),
  ).toHaveValue(latestVenue);
  await userEvent.click(reopened.getByRole("button", { name: "Speichern" }));
  await waitFor(() =>
    expect(savedRevisions).toEqual([firstVersion, secondVersion]),
  );
});

it("does not use a warm company catalogue card when exact access has been revoked", async () => {
  const deniedRun = vi.fn(async () => ({
    data: null,
    error: Object.assign(new Error("Permission denied"), { code: "42501" }),
  }));
  state.metadata.course_run_exact = deniedRun;
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [{ ...template, owner_organisation_id: companyId }],
    runs: [{ ...run, organisation_id: companyId }],
  });
  const card = within(
    (await screen.findByRole("heading", { name: template.title })).closest(
      "article",
    )!,
  );
  await userEvent.click(card.getByRole("link", { name: "Kurs ansehen" }));
  expect(
    await screen.findByText("Dieser Kurslink ist nicht verfügbar."),
  ).toBeVisible();
  expect(deniedRun).toHaveBeenCalledTimes(1);
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.queryByText(template.syllabus)).not.toBeInTheDocument();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "company_course_draft_access",
    expect.anything(),
  );
});

it("keeps lecturer courses and their details usable while supplemental directories load or fail", async () => {
  const user = userEvent.setup();
  let resolveOrganisations!: (organisations: Organisation[]) => void;
  const directory = new Promise<Organisation[]>((resolve) => {
    resolveOrganisations = resolve;
  });
  state.metadata.organisations = vi
    .fn()
    .mockResolvedValueOnce({
      data: null,
      error: new Error("temporary failure"),
    })
    .mockImplementation(async () => ({
      data: await directory,
      error: null,
    }));
  const source = {
    ...template,
    course_template_topics: [{ topic_id: "linux" }],
  };
  renderCourses({
    permissions: [],
    roles: ["lecturer"],
    coldDirectories: true,
    templates: [source],
    runs: [{ ...run, organisation_id: companyId, published: true }],
  });

  expect(
    await screen.findByRole("heading", { name: source.title }),
  ).toBeVisible();
  expect(screen.getByText("Organisationsname nicht verfügbar")).toBeVisible();
  expect(await screen.findByRole("alert")).toHaveTextContent(
    /Zusatzinformationen zu Kursen konnten nicht geladen werden/,
  );
  const search = screen.getByRole("searchbox");
  fireEvent.change(search, { target: { value: run.venue } });
  await user.click(screen.getByRole("link", { name: "Kurs ansehen" }));

  const details = await screen.findByRole("dialog", { name: source.title });
  expect(within(details).getByText(source.description)).toBeVisible();
  await user.click(within(details).getByText("Lehrplan", { exact: true }));
  expect(within(details).getByText(source.syllabus)).toBeVisible();
  expect(
    within(details).queryByRole("button", { name: "Bearbeiten" }),
  ).toBeNull();
  expect(screen.getByTestId("course-route")).toHaveTextContent(`?run=${runId}`);
  await user.keyboard("{Escape}");
  await user.click(screen.getByRole("button", { name: "Erneut versuchen" }));
  expect(
    await screen.findByText("Organisationsname wird geladen"),
  ).toBeVisible();
  expect(state.metadata.organisations).toHaveBeenCalledTimes(2);
  await user.clear(search);
  fireEvent.change(search, { target: { value: organisation.name } });
  expect(
    await screen.findByText(/Organisationsnamen werden noch geladen/),
  ).toBeVisible();
  await act(async () => resolveOrganisations([organisation]));
  expect(await screen.findByText("Fictional company")).toBeVisible();
  expect(search).toHaveValue(organisation.name);
});

it("continues to require directory metadata for course management", async () => {
  state.metadata.organisations = async () => ({
    data: null,
    error: new Error("temporary failure"),
  });
  renderCourses({ coldDirectories: true, runs: [run] });

  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.queryByRole("button", { name: "Kurs anlegen" })).toBeNull();
  expect(screen.queryByRole("heading", { name: template.title })).toBeNull();
});

it("filters the visible course list by time without requiring administrative permission", async () => {
  const user = userEvent.setup();
  const now = Date.now();
  const span = (before: number, after: number) => [
    {
      id: run.course_sessions[0].id,
      starts_at: new Date(now + before * 60_000).toISOString(),
      ends_at: new Date(now + after * 60_000).toISOString(),
    },
  ];
  const fixtures = [
    { title: "Fictional ongoing course", sessions: span(-10, 10) },
    { title: "Fictional upcoming course", sessions: span(10, 20) },
    { title: "Fictional past course", sessions: span(-20, -10) },
  ];
  renderCourses({
    permissions: [],
    templates: fixtures.map(({ title }, index) => ({
      ...template,
      id: `template-${index}`,
      title,
    })),
    runs: fixtures.map(({ sessions }, index) => ({
      ...run,
      id: `run-${index}`,
      template_id: `template-${index}`,
      published: true,
      course_sessions: sessions,
    })),
  });

  // The accent and text come from the same authorized course data and date phase.
  for (const [index, [tone, label]] of [
    ["mint", "Läuft"],
    ["blue", "Bevorstehend"],
    ["violet", "Termine vergangen"],
  ].entries()) {
    const card = screen
      .getByRole("heading", { name: fixtures[index].title })
      .closest("article")!;
    expect(card).toHaveAttribute("data-tone", tone);
    expect(within(card).getByText(label)).toBeVisible();
    expect(within(card).queryByText("Herkunft unbekannt")).toBeNull();
  }

  const filterTrigger = screen.getByText("Filter", { selector: "summary" });
  await user.click(filterTrigger);
  const period = screen.getByRole("combobox", {
    name: "Kurse nach Zeitraum filtern",
  });
  expect(period).toBeVisible();
  for (const [index, option] of [
    "current",
    "upcoming",
    "completed",
  ].entries()) {
    await user.selectOptions(period, option);
    expect(
      screen.getByRole("heading", { name: fixtures[index].title }),
    ).toBeVisible();
    for (const [other, fixture] of fixtures.entries()) {
      if (other !== index)
        expect(
          screen.queryByRole("heading", { name: fixture.title }),
        ).toBeNull();
    }
  }
  period.focus();
  await user.keyboard("{Escape}");
  expect(filterTrigger).toHaveFocus();
  expect(period).not.toBeVisible();
});

it("opens the exact course schedule from a blocked deletion and focuses its dates", async () => {
  const user = userEvent.setup();
  state.accountRequest.mockImplementation(async (path: string) => {
    if (path === "deletions/access")
      return { can_admin: true, kinds: ["course_run"] };
    if (path === "deletions/operations") return { items: [] };
    if (path === "deletions/preview")
      return {
        plan_id: "fictional-preview",
        kind: "course_run",
        id: runId,
        label: template.title,
        counts: { "public.course_runs": 1 },
        blockers: [
          { code: "referenced", kind: "public.course_sessions", count: 1 },
        ],
        can_confirm: false,
        expires_at: "2099-01-01T00:00:00Z",
      };
    throw new Error("Deletion must stay blocked");
  });
  renderCourses({ runs: [{ ...run, published: true }] });
  await user.click(
    await screen.findByRole("button", {
      name: `Kurs löschen: ${template.title}`,
    }),
  );
  expect(await screen.findByText(/Löschung derzeit gesperrt/)).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Jetzt unwiderruflich löschen" }),
  ).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Zu den Kursterminen" }));
  const editor = within(
    await screen.findByRole("dialog", { name: "Bearbeiten" }),
  );
  const dates = await editor.findByRole("group", { name: "Termine" });
  await waitFor(() => expect(dates).toHaveFocus());
  expect(within(dates).getByLabelText("Beginn 1")).toHaveValue(
    "2030-04-01T09:00",
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_course_run",
    expect.anything(),
  );
});

it("keeps edited dates until dismissal is confirmed and returns to the same course", async () => {
  const user = userEvent.setup();
  renderCourses({ runs: [run], path: `/courses?run=${runId}` });
  const detail = await screen.findByRole("dialog", { name: template.title });
  const trigger = within(detail).getByRole("button", { name: "Bearbeiten" });
  await user.click(trigger);
  const editor = await screen.findByRole("dialog", { name: "Bearbeiten" });
  const startsAt = within(editor).getByLabelText("Beginn 1");
  fireEvent.change(startsAt, { target: { value: "2030-04-01T10:00" } });

  await user.keyboard("{Escape}");
  const confirmation = await screen.findByRole("dialog", {
    name: "Kursänderungen verwerfen?",
  });
  await user.keyboard("{Escape}");
  expect(confirmation).not.toBeInTheDocument();
  expect(startsAt).toHaveValue("2030-04-01T10:00");

  await user.keyboard("{Escape}");
  await user.click(
    await screen.findByRole("button", {
      name: "Ungespeicherte Änderungen verwerfen",
    }),
  );
  expect(editor).not.toBeInTheDocument();
  expect(detail).toBeVisible();
  await waitFor(() => expect(trigger).toHaveFocus());

  await user.click(trigger);
  expect(await screen.findByLabelText("Beginn 1")).toHaveValue(
    "2030-04-01T09:00",
  );
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog", { name: "Bearbeiten" })).toBeNull();
  expect(detail).toBeVisible();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_course_run",
    expect.anything(),
  );
});

it("opens saved series editing for a company in the course detail dialog", async () => {
  state.series = {
    revision: "a".repeat(64),
    time_zone: run.time_zone,
    runs: [
      { id: runId, editable: true, pattern: null, sessions: [] },
      {
        id: "c2000000-0000-4000-8000-000000000002",
        editable: false,
        pattern: null,
        sessions: [],
      },
    ],
  };
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [{ ...template, owner_organisation_id: companyId }],
    runs: [{ ...run, organisation_id: companyId }],
    path: `/courses?run=${runId}`,
  });

  const dialog = within(await screen.findByRole("dialog"));
  await userEvent.click(await dialog.findByText("Serienmuster bearbeiten"));
  expect(
    dialog.getByRole("checkbox", { name: "Muster für Durchlauf 1 ändern" }),
  ).toBeEnabled();
  expect(
    dialog.getByRole("checkbox", { name: "Muster für Durchlauf 2 ändern" }),
  ).toBeDisabled();
  expect(state.rpc).toHaveBeenCalledWith("course_series_for_run", {
    p_course_id: runId,
  });
  expect(
    state.rpc.mock.calls.some(([name]) => name === "revise_course_series"),
  ).toBe(false);
});

it("lists one template library and only shows the signed-in company's owned templates", async () => {
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [
      {
        ...template,
        title: "Own company template",
        owner_organisation_id: companyId,
      },
      {
        ...template,
        id: runId,
        title: "Other company template",
        owner_organisation_id: runId,
      },
    ],
  });
  await userEvent.click(
    await screen.findByRole("button", { name: "Vorlagen" }),
  );
  expect(
    screen.getByRole("heading", { name: "Own company template" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Other company template" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Kursbausteine" }),
  ).not.toBeInTheDocument();
});

it.each([
  "/courses?tab=templates",
  `/courses?tab=templates&template=${templateId}`,
])(
  "starts and restores the manager creator from an authorised template (%s)",
  async (path) => {
    let stored: unknown;
    const sharedRpc = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation(
      (name: string, args: Record<string, unknown>) => {
        if (name === "comment_context")
          return {
            abortSignal: async () => ({
              data: { can_post: true, can_moderate: true },
              error: null,
            }),
          };
        if (name === "resource_comments")
          return { abortSignal: async () => ({ data: [], error: null }) };
        if (name === "course_creator_drafts")
          return {
            abortSignal: async () => ({
              data: stored ? [stored] : [],
              error: null,
            }),
          };
        if (name === "course_creator_draft_action") {
          stored = {
            id: args.p_draft_id,
            revision: 1,
            title: template.title,
            updated_at: "2030-01-01T00:00:00Z",
            state: "editing",
            course_run_id: null,
            next_action: null,
            payload: args.p_payload,
          };
          return Promise.resolve({ data: stored, error: null });
        }
        return sharedRpc(name, args);
      },
    );
    const sourceTemplate = { ...template, owner_organisation_id: companyId };
    const access = {
      permissions: ["courses.manage", "jobs.manage"],
      roles: ["admin"],
      organisations: [organisation],
      templates: [sourceTemplate],
    };
    const client = renderCourses({ ...access, path });
    const source = path.includes("template=")
      ? within(await screen.findByRole("dialog"))
      : screen;
    await userEvent.click(
      source.getByRole("button", {
        name: "Aus Vorlage erstellen",
      }),
    );
    const dialog = within(
      await screen.findByRole("dialog", {
        name: "Kurs- und Auftragsassistent starten",
      }),
    );
    expect(await dialog.findByLabelText("Kursvorlage")).toHaveValue(templateId);
    expect(dialog.getByLabelText("Organisation")).toHaveValue(companyId);
    expect(
      dialog.getByText(/Speichere Zeiten und Kursdaten als Entwurf/),
    ).toBeVisible();
    expect(
      dialog.queryByText(/Themen, Tools und Programmiersprachen/),
    ).toBeNull();
    await courseStep(dialog, "Prüfen und speichern");
    expect(
      dialog.getByRole("button", { name: "Entwurf speichern" }),
    ).toBeVisible();
    expect(state.rpc).not.toHaveBeenCalledWith(
      "course_creator_draft_action",
      expect.anything(),
    );
    await courseStep(dialog, "Durchführung");
    fireEvent.change(dialog.getByLabelText("Ort / Zugangslink"), {
      target: { value: "https://example.invalid/course" },
    });
    await dialog.findByText("Entwurf auf dem Server gespeichert.");
    expect(state.rpc).toHaveBeenCalledWith(
      "course_creator_draft_action",
      expect.objectContaining({
        p_action: "save",
        p_payload: expect.objectContaining({
          run: expect.objectContaining({
            template_id: templateId,
            organisation_id: companyId,
          }),
        }),
      }),
    );
    expect(state.rpc).not.toHaveBeenCalledWith(
      "save_course_run",
      expect.anything(),
    );
    const savedPath = new URL(
      screen.getByTestId("course-route").textContent!,
      "https://portal.example.invalid",
    );
    expect(savedPath.searchParams.get("creatorTemplate")).toBe(templateId);
    const creator = savedPath.searchParams.get("creator");
    cleanup();
    client.clear();

    renderCourses({ ...access, path: `/courses?creator=${creator}` });
    const resumed = within(
      await screen.findByRole("dialog", {
        name: "Kurs- und Auftragsassistent starten",
      }),
    );
    expect(await resumed.findByLabelText("Kursvorlage")).toHaveValue(
      templateId,
    );
    expect(resumed.getByLabelText("Organisation")).toHaveValue(companyId);
  },
);

it("reveals imported enquiry text for review when opening its course draft", async () => {
  const sourceText = "Fictional requirements from the original enquiry";
  const draft = {
    id: runId,
    state: "editing",
    from_enquiry: true,
    revision: 1,
    title: "Fictional course from enquiry",
    updated_at: "2030-01-01T00:00:00Z",
    next_action: null,
    course_run_id: null,
    payload: {
      run: {
        template_id: "",
        organisation_id: companyId,
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        venue: "",
        archived: false,
        sessions: [{ starts_at: "", ends_at: "" }],
      },
      content: {
        title: "Fictional course from enquiry",
        description: sourceText,
        syllabus: "",
        prerequisites: "",
        topic_ids: [],
        archived: false,
      },
    },
  };
  const sharedRpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args: Record<string, unknown>) =>
    name === "course_creator_drafts"
      ? { abortSignal: async () => ({ data: [draft], error: null }) }
      : sharedRpc(name, args),
  );
  renderCourses({
    organisations: [organisation],
    path: `/courses?creator=${runId}`,
  });
  const dialog = await screen.findByRole("dialog", {
    name: "Kurs- und Auftragsassistent starten",
  });
  const description = await within(dialog).findByRole("textbox", {
    name: "Beschreibung",
  });
  expect(description).toHaveValue(sourceText);
});

it("rejects a creator template source which is no longer active", async () => {
  const sharedRpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args: Record<string, unknown>) =>
    name === "course_creator_drafts"
      ? { abortSignal: async () => ({ data: [], error: null }) }
      : sharedRpc(name, args),
  );
  renderCourses({
    templates: [{ ...template, archived_at: "2030-01-01T00:00:00Z" }],
    path: `/courses?creator=${runId}&startCreator=1&creatorTemplate=${templateId}`,
  });
  const dialog = within(
    await screen.findByRole("dialog", {
      name: "Kurs- und Auftragsassistent starten",
    }),
  );
  expect(await dialog.findByRole("alert")).toBeVisible();
  expect(dialog.queryByLabelText("Kursvorlage")).not.toBeInTheDocument();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "course_creator_draft_action",
    expect.anything(),
  );
});

it("blocks planning for only the company awaiting framework approval", async () => {
  const pending = { ...organisation, has_framework_contract: false };
  const active = {
    ...organisation,
    id: runId,
    name: "Second company",
    has_framework_contract: true,
  };
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [pending, active],
    templates: [{ ...template, owner_organisation_id: runId }],
  });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Kurs anlegen" }));
  const source = within(
    await screen.findByRole("dialog", { name: "Kurs anlegen" }),
  );
  await user.selectOptions(source.getByLabelText("Organisation"), companyId);
  expect(await source.findByText(/gültigen Rahmenvertrag/)).toBeVisible();
  expect(
    source.getByRole("button", { name: /Unternehmensverträge/ }),
  ).toBeEnabled();
  expect(
    source.queryByRole("button", { name: "Kursentwurf öffnen" }),
  ).toBeNull();
  await user.selectOptions(source.getByLabelText("Organisation"), runId);
  expect(
    await source.findByRole("button", { name: "Kursentwurf öffnen" }),
  ).toBeEnabled();
  expect(source.queryByText(/gültigen Rahmenvertrag/)).toBeNull();
});

it("starts from the company's course list and scopes template choices to the selected membership", async () => {
  const otherCompany = {
    ...organisation,
    id: runId,
    name: "Second fictional company",
  };
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation, otherCompany],
    templates: [
      { ...template, owner_organisation_id: companyId },
      {
        ...template,
        id: jobId,
        owner_organisation_id: runId,
        title: "Other template",
      },
      {
        ...template,
        id: claimId,
        owner_organisation_id: companyId,
        title: "Archived template",
        archived_at: "2030-01-01",
      },
    ],
  });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Kurs anlegen" }));
  const source = within(
    await screen.findByRole("dialog", { name: "Kurs anlegen" }),
  );
  expect(
    source.queryByRole("button", { name: "Kursentwurf öffnen" }),
  ).toBeNull();
  await user.selectOptions(source.getByLabelText("Organisation"), companyId);
  expect(
    await source.findByRole("option", { name: template.title }),
  ).toBeVisible();
  expect(source.queryByRole("option", { name: "Other template" })).toBeNull();
  expect(
    source.queryByRole("option", { name: "Archived template" }),
  ).toBeNull();
  await user.click(source.getByRole("button", { name: "Kursentwurf öffnen" }));
  const draft = within(
    await screen.findByRole("dialog", { name: "Neuen Kursentwurf starten" }),
  );
  expect(await draft.findByLabelText("Kursvorlage")).toHaveValue(templateId);
  expect(draft.getByLabelText("Organisation")).toHaveValue(companyId);
  expect(screen.getByTestId("course-route")).toHaveTextContent(
    `company=${companyId}`,
  );
  expect(
    draft.queryByRole("button", { name: "Speichern und zum Auftrag" }),
  ).toBeNull();
});

it("takes a company with no source from its first saved template into the matching course draft", async () => {
  const prior = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      if (name === "save_course_template") {
        const value = args.p_payload as {
          title: string;
          owner_organisation_id: string;
        };
        state.tables.course_templates = [{ ...template, ...value }];
        return Promise.resolve({ data: templateId, error: null });
      }
      return prior(name, args);
    },
  );
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [],
  });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Kurs anlegen" }));
  const source = within(
    await screen.findByRole("dialog", { name: "Kurs anlegen" }),
  );
  await user.click(source.getByRole("button", { name: "Vorlage anlegen" }));
  const editor = within(
    await screen.findByRole("dialog", { name: "Vorlage anlegen" }),
  );
  fireEvent.change(await editor.findByLabelText("Titel", { exact: true }), {
    target: { value: "First fictional course" },
  });
  await user.click(
    editor.getByRole("button", { name: "Vorlage speichern und Kurs planen" }),
  );
  const draft = within(
    await screen.findByRole("dialog", { name: "Neuen Kursentwurf starten" }),
  );
  expect(await draft.findByLabelText("Kursvorlage")).toHaveValue(templateId);
  expect(draft.getByLabelText("Organisation")).toHaveValue(companyId);
  expect(state.rpc).toHaveBeenCalledWith("save_course_template", {
    p_id: null,
    p_payload: expect.objectContaining({
      archived: false,
      owner_organisation_id: companyId,
      title: "First fictional course",
    }),
  });
});

it("keeps a closed company starter closed when its outstanding template save completes", async () => {
  let complete!: () => void;
  const prior = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      if (name === "save_course_template")
        return new Promise((resolve) => {
          complete = () => resolve({ data: templateId, error: null });
        });
      return prior(name, args);
    },
  );
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [],
  });
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Kurs anlegen" }));
  await user.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "Vorlage anlegen",
    }),
  );
  const editor = within(
    await screen.findByRole("dialog", { name: "Vorlage anlegen" }),
  );
  fireEvent.change(await editor.findByLabelText("Titel", { exact: true }), {
    target: { value: "Delayed template" },
  });
  await user.click(
    editor.getByRole("button", { name: "Vorlage speichern und Kurs planen" }),
  );
  await waitFor(() => expect(complete).toBeTypeOf("function"));
  await user.click(editor.getByRole("button", { name: "Schließen" }));
  const source = within(
    await screen.findByRole("dialog", { name: "Kurs anlegen" }),
  );
  await user.click(source.getByRole("button", { name: "Schließen" }));
  await act(async () => {
    complete();
  });
  expect(screen.queryByRole("dialog")).toBeNull();
  expect(screen.getByTestId("course-route")).toHaveTextContent(/^\/courses$/);
});

it.each([
  [true, true, true],
  [true, false, false],
  [false, true, false],
])(
  "requires both installation (%s) and course (%s) LMS access for collaboration",
  async (internalLms, premium, available) => {
    state.internalLms = internalLms;
    const prior = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation(
      (name: string, args: Record<string, unknown>) =>
        name === "course_workspace_entitlement"
          ? Promise.resolve({ data: { lms_enabled: premium }, error: null })
          : prior(name, args),
    );
    renderCourses({
      permissions: [],
      roles: ["client"],
      organisations: [organisation],
      runs: [{ ...run, organisation_id: companyId }],
      path: `/courses?run=${runId}`,
    });
    const detail = within(
      await screen.findByRole("dialog", { name: template.title }),
    );
    await userEvent.click(
      detail.getByText("Weitere Aktionen", { selector: "summary" }),
    );
    const data = within(
      detail.getByRole("group", { name: "Kursdaten (JSON)" }),
    );
    expect(
      await data.findByRole("button", {
        name: "Kursansicht als JSON herunterladen",
      }),
    ).toBeVisible();
    if (available) {
      expect(
        detail.getByRole("link", { name: "Kursmaterial hochladen" }),
      ).toHaveAttribute("href", `/courses/${runId}/workspace#course-materials`);
      expect(
        detail.getByRole("link", { name: "Kursmaterial und Zusammenarbeit" }),
      ).toHaveAttribute("href", `/courses/${runId}/workspace`);
    } else {
      expect(
        detail.queryByRole("link", { name: "Kursmaterial hochladen" }),
      ).toBeNull();
      expect(
        detail.queryByRole("link", { name: "Kursmaterial und Zusammenarbeit" }),
      ).toBeNull();
      expect(detail.queryByText("Standard-LMS")).toBeNull();
    }
  },
);

it("resumes an unpublished company draft started from an authorised company template", async () => {
  let receipt: Record<string, unknown> | undefined;
  const prior = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      if (name === "course_creator_drafts")
        return {
          abortSignal: async () => ({
            data: receipt ? [receipt] : [],
            error: null,
          }),
        };
      if (name === "course_creator_draft_action") {
        if (args.p_action === "save") {
          receipt = {
            id: args.p_draft_id,
            title: template.title,
            revision: Number(receipt?.revision ?? 0) + 1,
            updated_at: "2030-03-08T10:00:00.000Z",
            state: "editing",
            course_run_id: null,
            next_action: null,
            payload: args.p_payload,
          };
        } else {
          receipt = {
            ...receipt,
            revision: Number(receipt?.revision) + 1,
            state: "created",
            course_run_id: runId,
            next_action: "course",
            payload: null,
          };
        }
        return Promise.resolve({ data: receipt, error: null });
      }
      return prior(name, args);
    },
  );
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [
      { ...template, owner_organisation_id: companyId, exam_required: true },
    ],
  });
  await userEvent.click(
    await screen.findByRole("button", { name: "Vorlagen" }),
  );
  expect(screen.getByTestId("course-route")).toHaveTextContent(
    "/courses?tab=templates",
  );
  await userEvent.click(
    screen.getByRole("button", { name: "Aus Vorlage erstellen" }),
  );
  let dialog = await screen.findByRole("dialog", {
    name: "Neuen Kursentwurf starten",
  });
  expect(await within(dialog).findByLabelText("Kursvorlage")).toHaveValue(
    templateId,
  );
  expect(within(dialog).getByLabelText("Organisation")).toHaveValue(companyId);
  const exam = within(dialog).getByLabelText("Klausur erforderlich");
  expect(exam).toHaveDisplayValue("Wie in der Vorlage (Ja)");
  await userEvent.selectOptions(exam, "false");
  expect(
    within(dialog).queryByRole("button", { name: "Im Kurskatalog anzeigen" }),
  ).toBeNull();
  expect(
    within(dialog).queryByRole("button", { name: "Speichern und zum Auftrag" }),
  ).toBeNull();
  interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00");
  expect(
    await within(dialog).findByText(
      "Entwurf auf dem Server gespeichert.",
      {},
      { timeout: 5000 },
    ),
  ).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(dialog).not.toBeInTheDocument(), {
    timeout: 5000,
  });
  await userEvent.click(
    screen.getByRole("button", { name: "Planung und Import" }),
  );
  await userEvent.click(await screen.findByText("Gespeicherte Kursentwürfe"));
  await userEvent.click(
    await screen.findByRole(
      "button",
      { name: "Weiterbearbeiten" },
      { timeout: 5000 },
    ),
  );
  dialog = await screen.findByRole("dialog", {
    name: "Neuen Kursentwurf starten",
  });
  expect(await within(dialog).findByLabelText("Beginn 1")).toHaveValue(
    "2030-04-01T09:00",
  );
  expect(within(dialog).getByLabelText("Klausur erforderlich")).toHaveValue(
    "false",
  );
  await courseStep(within(dialog), "Prüfen und speichern");
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Entwurf speichern" }),
  );
  expect(
    await screen.findByText("Durchführung als Entwurf gespeichert."),
  ).toBeVisible();
  await waitFor(() =>
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      `/courses?run=${runId}&company=${companyId}`,
    ),
  );
  expect(state.rpc).toHaveBeenCalledWith("course_creator_draft_action", {
    p_action: "create_course",
    p_draft_id: expect.any(String),
    p_expected_revision: expect.any(Number),
    p_payload: {
      run: expect.objectContaining({
        template_id: templateId,
        exam_required: false,
        organisation_id: companyId,
        sessions: [
          {
            starts_at: "2030-04-01T07:00:00.000Z",
            ends_at: "2030-04-01T08:00:00.000Z",
          },
        ],
      }),
      content: null,
      next_action: "course",
    },
  });
  expect(
    state.rpc.mock.calls.some(([name]) => name === "save_course_run"),
  ).toBe(false);
});

it("opens the company library directly and saves new and existing company templates", async () => {
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [
      { ...template, owner_organisation_id: companyId, exam_required: true },
    ],
    path: "/courses?tab=templates",
  });
  await userEvent.click(
    await screen.findByRole("button", { name: "Vorlage anlegen" }),
  );
  let dialog = screen.getByRole("dialog", { name: "Vorlage anlegen" });
  const owner = await within(dialog).findByLabelText("Unternehmen der Vorlage");
  expect(owner).toHaveValue(companyId);
  expect(within(owner).getAllByRole("option")).toHaveLength(1);
  await userEvent.click(within(dialog).getByLabelText("Klausur erforderlich"));
  fireEvent.change(within(dialog).getByLabelText("Titel", { exact: true }), {
    target: { value: "Linux practice day" },
  });
  await userEvent.selectOptions(
    within(dialog).getByLabelText("Abrechnung"),
    "per_hour",
  );
  await userEvent.type(
    within(dialog).getByLabelText("Geplanter Satz"),
    "1250,45",
  );
  await userEvent.selectOptions(
    within(dialog).getByLabelText("Währung"),
    "AUD",
  );
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Speichern" }),
  );
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
  expect(state.rpc).toHaveBeenCalledWith("save_course_template", {
    p_id: null,
    p_payload: expect.objectContaining({
      owner_organisation_id: companyId,
      title: "Linux practice day",
      exam_required: true,
      planning_budget: {
        amount: 1250.45,
        currency: "AUD",
        rate_unit: "per_hour",
      },
    }),
  });

  await userEvent.click(screen.getByRole("button", { name: "Bearbeiten" }));
  dialog = screen.getByRole("dialog", { name: "Bearbeiten" });
  expect(
    await within(dialog).findByLabelText("Unternehmen der Vorlage"),
  ).toBeDisabled();
  const exam = within(dialog).getByRole("checkbox", {
    name: "Klausur erforderlich",
  });
  expect(exam).toBeChecked();
  await userEvent.click(exam);
  const title = within(dialog).getByLabelText("Titel", { exact: true });
  await userEvent.clear(title);
  fireEvent.change(title, { target: { value: "Revised Linux practice day" } });
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Speichern" }),
  );
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
  expect(state.rpc).toHaveBeenCalledWith("save_course_template", {
    p_id: templateId,
    p_payload: expect.objectContaining({
      owner_organisation_id: companyId,
      title: "Revised Linux practice day",
      exam_required: false,
    }),
  });
});

it("uses one selected company for the library and refuses a deep link to another membership", async () => {
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [
      organisation,
      { ...organisation, id: runId, name: "Fictional second company" },
    ],
    templates: [
      {
        ...template,
        owner_organisation_id: companyId,
        title: "First company template",
      },
      {
        ...template,
        id: runId,
        owner_organisation_id: runId,
        title: "Second company template",
      },
    ],
    path: `/courses?tab=templates&company=${companyId}&template=${runId}`,
  });
  expect(
    await screen.findByRole("heading", { name: "First company template" }),
  ).toBeVisible();
  expect(screen.queryByText("Second company template")).not.toBeInTheDocument();
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  await userEvent.selectOptions(screen.getByLabelText("Organisation"), runId);
  expect(
    await screen.findByRole("heading", { name: "Second company template" }),
  ).toBeVisible();
  expect(screen.queryByText("First company template")).not.toBeInTheDocument();
  await userEvent.click(
    screen.getByRole("button", { name: "Aus Vorlage erstellen" }),
  );
  const editor = within(
    await screen.findByRole("dialog", { name: "Neuen Kursentwurf starten" }),
  );
  expect(await editor.findByLabelText("Organisation")).toHaveValue(runId);
  expect(editor.getByLabelText("Kursvorlage")).toHaveValue(runId);
  expect(
    editor.queryByRole("option", { name: "First company template" }),
  ).not.toBeInTheDocument();
});

it("can save a course draft before choosing its company or listing audience", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    roles: ["admin"],
    organisations: [organisation],
    templates: [{ ...template, owner_organisation_id: null }],
    path: "/courses?tab=templates",
  });
  await userEvent.click(
    await screen.findByRole("button", { name: "Aus Vorlage erstellen" }),
  );
  const dialog = within(
    await screen.findByRole("dialog", {
      name: "Kurs- und Auftragsassistent starten",
    }),
  );
  await courseStep(dialog, "Prüfen und speichern");
  expect(
    dialog.getByRole("button", { name: "Entwurf speichern" }),
  ).toBeVisible();
  expect(
    dialog.queryByRole("button", { name: "Speichern und zum Auftrag" }),
  ).toBeNull();
});

it("opens the organisation field from the marketplace section and continues after saving", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    runs: [run],
  });
  const row = within(
    await screen.findByRole("article", { name: new RegExp(template.title) }),
  );
  await userEvent.click(row.getByRole("link", { name: "Kurs ansehen" }));
  await userEvent.click(
    within(await screen.findByRole("dialog")).getByRole("button", {
      name: "Unternehmen für Ausschreibung zuordnen",
    }),
  );
  const form = within(screen.getByRole("dialog", { name: "Bearbeiten" }));
  const company = form.getByLabelText("Organisation");
  await waitFor(() => expect(company).toHaveFocus());
  const continueToOffer = form.getByRole("button", {
    name: "Speichern und zum Auftrag",
  });
  expect(continueToOffer).toBeDisabled();
  await userEvent.selectOptions(company, companyId);
  await userEvent.click(continueToOffer);
  await waitFor(() =>
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      `/courses?offer=${runId}`,
    ),
  );
  expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
    p_id: runId,
    p_payload: expect.objectContaining({ organisation_id: companyId }),
  });
  expect(state.rpc).not.toHaveBeenCalledWith(
    "create_course_run_job",
    expect.anything(),
  );
});

it("keeps the course offer dialog and entered fee visible until the server confirms the saved offer", async () => {
  const previous = state.rpc.getMockImplementation()!;
  let finishCommit!: () => void;
  const commit = new Promise<void>((resolve) => {
    finishCommit = resolve;
  });
  state.rpc.mockImplementation(
    async (name: string, args?: Record<string, unknown>) => {
      if (name === "course_run_job_defaults")
        return {
          data: {
            source_revision: "a".repeat(64),
            course_run_id: runId,
            template_id: templateId,
            building_block_id: null,
            building_block_source_id: null,
            title: template.title,
            description: template.description,
            syllabus: template.syllabus,
            prerequisites: template.prerequisites,
            organisation_id: companyId,
            customer_name: organisation.name,
            delivery_type: run.delivery_type,
            location: run.venue,
            time_zone: run.time_zone,
            topic_ids: [],
            sessions: run.course_sessions.map(({ id, starts_at, ends_at }) => ({
              source_course_session_id: id,
              starts_at,
              ends_at,
            })),
          },
          error: null,
        };
      if (name === "commission_access")
        return { data: { can_manage_gross: false }, error: null };
      if (name === "training_offer_creator_draft_action") {
        const confirmed = args?.p_action === "commit";
        if (confirmed) await commit;
        return {
          data: {
            id: args?.p_draft_id,
            revision: Number(args?.p_expected_revision) + 1,
            updated_at: "2030-01-01T00:00:00Z",
            title: template.title,
            state: confirmed ? "created" : "editing",
            job_id: confirmed ? jobId : null,
            payload: null,
          },
          error: null,
        };
      }
      return previous(name, args);
    },
  );
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    runs: [{ ...run, organisation_id: companyId }],
    coldDirectories: true,
    path: `/courses?offer=${runId}`,
  });
  const dialog = within(
    await screen.findByRole("dialog", {
      name: "Auftrag erstellen",
    }),
  );
  await userEvent.click(
    await dialog.findByRole("button", { name: "Weiter" }, { timeout: 5000 }),
  );
  const amount = await dialog.findByRole(
    "spinbutton",
    { name: "Gesamtvergütung" },
    { timeout: 5000 },
  );
  expect(state.from).not.toHaveBeenCalledWith("course_runs");
  expect(state.select).not.toHaveBeenCalledWith(
    "course_templates",
    "*,course_template_topics(topic_id)",
  );
  expect(state.select).not.toHaveBeenCalledWith("organisations", "*");
  const close = dialog.getByRole("button", { name: "Schließen" });
  expect(close).toBeEnabled();
  await userEvent.clear(amount);
  await userEvent.type(amount, "750");
  await userEvent.click(dialog.getByRole("button", { name: "Weiter" }));
  await userEvent.click(
    await dialog.findByRole(
      "button",
      { name: "Auftragsentwurf speichern" },
      { timeout: 5000 },
    ),
  );
  await waitFor(
    () =>
      expect(state.rpc).toHaveBeenCalledWith(
        "training_offer_creator_draft_action",
        expect.objectContaining({
          p_action: "commit",
          p_payload: expect.objectContaining({
            offer: expect.objectContaining({
              status: "draft",
              total_amount: 750,
            }),
          }),
        }),
      ),
    { timeout: 5000 },
  );
  await waitFor(() => expect(close).toBeDisabled(), { timeout: 5000 });
  await userEvent.keyboard("{Escape}");
  expect(dialog.getByText(/Dozierendenhonorar · 750,00/)).toBeVisible();
  expect(amount).toHaveValue(750);
  expect(screen.getByTestId("course-route")).toHaveTextContent(
    `/courses?offer=${runId}`,
  );

  await act(async () => {
    finishCommit();
    await commit;
  });
  expect(
    await dialog.findByRole("link", { name: "Zurück zum Kurs" }),
  ).toHaveAttribute("href", `/courses?run=${runId}`);
  await waitFor(() => expect(close).toBeEnabled(), { timeout: 5000 });
  await userEvent.click(close);
  await waitFor(() =>
    expect(
      screen.queryByRole("dialog", { name: "Auftrag erstellen" }),
    ).not.toBeInTheDocument(),
  );
  expect(screen.getByTestId("course-route")).toHaveTextContent(/^\/courses$/);
  expect(screen.queryByRole("dialog", { name: template.title })).toBeNull();
});

it.each([
  { roles: ["lecturer"], permissions: [] },
  { roles: ["management"], permissions: ["courses.manage", "jobs.manage"] },
])(
  "opens the authorised readiness snapshot directly from a course card for $roles",
  async ({ roles, permissions }) => {
    let revoked = false;
    const previous = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name: string, ...args: unknown[]) =>
      name === "course_card_readiness"
        ? {
            abortSignal: async () =>
              revoked
                ? { data: null, error: { code: "42501" } }
                : {
                    data: [
                      {
                        id: runId,
                        title: template.title,
                        percentage: 75,
                        completed_count: 3,
                        applicable_count: 4,
                      },
                    ],
                    error: null,
                  },
          }
        : previous(name, ...args),
    );
    const client = renderCourses({
      runs: [
        { ...run, jobs: [{ ...job, own_claim: [{ lecturer_id: actor }] }] },
      ],
      roles,
      permissions,
    });
    const link = await screen.findByRole("link", {
      name: `75% Kursbereitschaft 3 von 4 Schritten erledigt – ${template.title}`,
    });
    expect(link).toHaveAttribute("href", `/readiness/${runId}`);
    expect(within(link).getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "75",
    );
    expect(within(link).getByText("3 von 4 Schritten erledigt")).toBeVisible();
    expect(state.rpc).toHaveBeenCalledWith("course_card_readiness", {
      p_course_run_ids: [runId],
    });
    expect(state.rpc).not.toHaveBeenCalledWith(
      "course_readiness",
      expect.anything(),
    );
    revoked = true;
    await act(() =>
      client.invalidateQueries({
        queryKey: ["readiness", actor, "card-summary"],
      }),
    );
    await waitFor(() => expect(link).not.toBeInTheDocument());
  },
);
it("keeps an exact preparation link for an older own course omitted from the overview", async () => {
  renderCourses({
    runs: [{ ...run, jobs: [{ ...job, own_claim: [{ lecturer_id: actor }] }] }],
    roles: ["lecturer"],
    permissions: [],
  });
  const link = await screen.findByRole("link", { name: "Vorbereitung öffnen" });
  expect(link).toHaveAttribute("href", `/readiness/${runId}`);
  expect(within(link).queryByRole("progressbar")).toBeNull();
});

it.each(["action", "bookmark"])(
  "loads and focuses only the selected course preparation through the %s",
  async (entry) => {
    const readiness = {
      id: runId,
      title: template.title,
      organisation_name: null,
      time_zone: run.time_zone,
      delivery_type: run.delivery_type,
      venue: "",
      meeting_url: "",
      starts_at: run.course_sessions[0].starts_at,
      ends_at: run.course_sessions[0].ends_at,
      status: "attention_required",
      percentage: 0,
      applicable_count: 1,
      completed_count: 0,
      can_manage: false,
      can_acknowledge: false,
      settings: {
        version: 0,
        materials_required: false,
        customer_required: false,
        contact_required: false,
        agreement_required: false,
        instructions_required: false,
        instructions: "",
        instruction_version: 1,
        meeting_url: "",
        preparation_deadline: null,
        sessions_confirmed: false,
      },
      checks: [],
      tasks: [],
      lecturers: [],
      responsible_people: [],
      documents: [],
      jobs: [],
      as_of: "2026-03-20T08:00:00Z",
    };
    const otherRead = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name: string, ...args: unknown[]) =>
      name === "course_readiness"
        ? { abortSignal: async () => ({ data: [readiness], error: null }) }
        : otherRead(name, ...args),
    );
    const href = `/courses?run=${runId}&view=course#course-preparation`;
    renderCourses({
      runs: [
        { ...run, jobs: [{ ...job, own_claim: [{ lecturer_id: actor }] }] },
      ],
      roles: ["lecturer"],
      permissions: [],
      path: entry === "bookmark" ? href : `/courses?run=${runId}&view=course`,
    });
    const dialog = within(
      await screen.findByRole("dialog", { name: template.title }),
    );
    if (entry === "action") {
      const link = dialog.getByRole("link", { name: "Vorbereitung öffnen" });
      expect(link).toHaveAttribute("href", href);
      expect(state.rpc).not.toHaveBeenCalledWith(
        "course_readiness",
        expect.anything(),
      );
      expect(
        dialog.queryByRole("heading", { name: "Schritte vor dem Kursstart" }),
      ).toBeNull();
      await userEvent.click(link);
    }
    const title = await dialog.findByRole("heading", {
      name: "Schritte vor dem Kursstart",
    });
    expect(title).toHaveFocus();
    expect(
      state.rpc.mock.calls.filter(([name]) => name === "course_readiness"),
    ).toEqual([["course_readiness", { p_course_run_id: runId }]]);
  },
);

it("starts a linked assignment directly from the course card", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    runs: [{ ...run, organisation_id: companyId }],
  });
  const row = screen.getByRole("article", { name: new RegExp(template.title) });
  expect(row.querySelector(".course-card-more")).not.toHaveAttribute("open");
  await userEvent.click(
    within(row).getByRole("link", { name: "Kurs ansehen" }),
  );
  const order = await screen.findByRole("dialog", { name: template.title });
  const create = within(order).getByRole("link", { name: "Auftrag erstellen" });
  expect(create).toBeVisible();
  expect(create).toHaveAttribute("href", `/courses?offer=${runId}`);
  await userEvent.click(create);
  expect(
    screen.getByRole("dialog", { name: "Auftrag erstellen" }),
  ).toHaveAttribute("data-wide", "true");
});

it("offers scheduling instead of creating an assignment when the course has no dates", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    runs: [{ ...run, organisation_id: companyId, course_sessions: [] }],
  });
  const row = within(
    screen.getByRole("article", { name: new RegExp(template.title) }),
  );
  expect(row.getByText("Keine Termine geplant")).toBeVisible();
  await userEvent.click(row.getByRole("link", { name: "Kurs ansehen" }));
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    order.getByRole("button", { name: "Unterrichtstermine eintragen" }),
  ).toBeVisible();
  expect(order.queryByRole("link", { name: "Auftrag erstellen" })).toBeNull();
});

it("opens a saved offer draft for editing and publication review", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [{ ...run, jobs: [{ ...job, status: "draft" }] }],
  });
  expect(await screen.findByText("Vorlage", { exact: true })).toBeVisible();
  await userEvent.click(screen.getByRole("link", { name: "Kurs ansehen" }));
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    order.getByRole("link", { name: "Ausschreibung und Verlauf" }),
  ).toHaveAttribute("href", `/jobs/${job.id}`);
  expect(screen.queryByRole("link", { name: "Auftrag ansehen" })).toBeNull();
  expect(
    screen.queryByRole("link", {
      name: "Auftrag erstellen",
    }),
  ).not.toBeInTheDocument();
  expect(
    order.getByRole("button", { name: "Veröffentlichung prüfen" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("link", { name: /Ausschreibung öffnen/ }),
  ).not.toBeInTheDocument();
});

it("opens the canonical assignment for a confirmed course from the course list", async () => {
  renderCourses({
    roles: ["management"],
    permissions: ["courses.manage", "jobs.manage"],
    runs: [{ ...run, jobs: [{ ...job, status: "filled" }] }],
  });
  await userEvent.click(screen.getByRole("link", { name: "Kurs ansehen" }));
  await waitFor(() =>
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      `/jobs/${jobId}`,
    ),
  );
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("keeps linked assignment JSON under that assignment's secondary actions", async () => {
  const user = userEvent.setup();
  renderCourses({
    roles: ["admin"],
    permissions: ["courses.manage", "jobs.manage"],
    runs: [{ ...run, jobs: [{ ...job, status: "draft" }] }],
    path: `/courses?run=${runId}`,
  });
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  const lifecycle = order.getByRole("link", {
    name: "Ausschreibung und Verlauf",
  });
  const assignment = within(lifecycle.closest("section")!);
  expect(lifecycle).toHaveAttribute("href", `/jobs/${job.id}`);
  expect(
    assignment.queryByText("Auftragsdaten (JSON)", { selector: "summary" }),
  ).toBeNull();
  await user.click(
    await assignment.findByText("Weitere Aktionen", { selector: "summary" }),
  );
  const data = within(
    assignment.getByRole("group", { name: "Auftragsdaten (JSON)" }),
  );
  expect(
    await data.findByRole("button", { name: "Planung per JSON" }),
  ).toBeVisible();
  await user.click(
    data.getByRole("button", { name: "Auftrag als Importdatei exportieren" }),
  );
  const transfer = within(
    await screen.findByRole("dialog", {
      name: "Auftrag als Importdatei exportieren",
    }),
  );
  expect(
    transfer.getByText(`Erstelle ein übertragbares Paket für ${job.title}.`),
  ).toBeVisible();
});

it("opens the linked template and teaching dates directly from the course", async () => {
  const user = userEvent.setup();
  renderCourses({ runs: [run], path: `/courses?run=${runId}` });
  let order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  await user.click(
    order.getByRole("button", { name: "Kursvorlage bearbeiten" }),
  );
  const templateDialog = await screen.findByRole("dialog", {
    name: "Bearbeiten",
  });
  expect(templateDialog).toHaveAttribute("data-wide");
  const templateForm = within(templateDialog);
  expect(
    await templateForm.findByRole("textbox", { name: "Titel" }),
  ).toHaveValue(template.title);
  await user.keyboard("{Escape}");
  order = within(await screen.findByRole("dialog", { name: template.title }));
  await user.click(
    order.getByRole("button", { name: "Unterrichtstermine bearbeiten" }),
  );
  const runDialog = await screen.findByRole("dialog", { name: "Bearbeiten" });
  expect(runDialog).toHaveAttribute("data-wide");
  const runForm = within(runDialog);
  expect(await runForm.findByLabelText("Beginn 1")).toHaveValue(
    "2030-04-01T09:00",
  );
});

it("corrects a linked confirmed order through its direct revision form without loading all candidates", async () => {
  const respond = state.rpc.getMockImplementation()!;
  const receipt = {
    job_id: jobId,
    version: 5,
    assignment_id: claimId,
    amendment_id: "c2200000-0000-4000-8000-000000000002",
  };
  state.rpc.mockImplementation((name: string) => {
    if (name === "get_my_permissions")
      return Promise.resolve({
        data: ["courses.manage", "jobs.manage"],
        error: null,
      });
    if (name === "apply_job_direct_edit")
      return { setHeader: async () => ({ data: receipt, error: null }) };
    if (name !== "job_direct_edit_snapshot") return respond(name);
    return {
      setHeader: async () => ({
        data: {
          ...receipt,
          version: 4,
          can_edit_compensation: true,
          can_edit_gross: false,
          compensation_cap: { amount: 600, total_amount: 600, currency: "EUR" },
          fields: {
            title: job.title,
            time_zone: run.time_zone,
            currency: "EUR",
            rate_unit: "fixed_total",
            amount: 400,
            total_amount: 400,
            sessions: run.course_sessions.map(({ starts_at, ends_at }) => ({
              starts_at,
              ends_at,
            })),
          },
        },
        error: null,
      }),
    };
  });
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    roles: ["management"],
    runs: [{ ...run, jobs: [{ ...job, status: "filled" }] }],
    path: `/courses?run=${runId}&view=course`,
  });
  // The actual save refreshes permissions. The same fictional role must remain authorized.
  state.tables.user_roles = [{ role: "management" }];
  const user = userEvent.setup();
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  const correction = await order.findByRole("button", {
    name: "Termine oder Honorar korrigieren",
  });
  const courseEditorAction = order.getByRole("button", {
    name: "Kursdaten bearbeiten",
  });
  expect(correction.compareDocumentPosition(courseEditorAction)).toBe(
    Node.DOCUMENT_POSITION_FOLLOWING,
  );
  await user.click(courseEditorAction);
  let editing = within(
    await screen.findByRole("dialog", { name: "Kursdaten bearbeiten" }),
  );
  await user.click(
    await editing.findByRole("button", {
      name: "Termine oder Honorar korrigieren",
    }),
  );
  editing = within(
    await screen.findByRole("dialog", {
      name: "Termine oder Honorar korrigieren",
    }),
  );
  const date = await editing.findByLabelText("Beginn 1");
  expect(editing.getByText(/600,00\s*€/)).toBeVisible();
  expect(editing.queryByLabelText("Unternehmenspreis gesamt")).toBeNull();
  expect(date).toBeEnabled();
  expect(date).toHaveValue("2030-04-01T09:00");
  fireEvent.change(editing.getByLabelText("Honorar gesamt"), {
    target: { value: "450" },
  });
  fireEvent.change(date, { target: { value: "2030-04-01T09:30" } });
  expect(date).toHaveValue("2030-04-01T09:30");
  fireEvent.change(editing.getByLabelText("Grund für den Verlauf"), {
    target: { value: "Correct the agreed start" },
  });
  await user.click(
    editing.getByRole("button", { name: "Änderungen übernehmen" }),
  );
  await waitFor(() => {
    expect(state.rpc).toHaveBeenCalledWith(
      "apply_job_direct_edit",
      expect.objectContaining({
        p_job_id: jobId,
        p_expected_version: 4,
        p_reason: "Correct the agreed start",
        p_payload: {
          total_amount: 450,
          sessions: [
            {
              starts_at: "2030-04-01T07:30:00.000Z",
              ends_at: run.course_sessions[0].ends_at,
            },
          ],
        },
      }),
    );
  });
  expect(state.rpc).not.toHaveBeenCalledWith("changeable_assignments");
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_assignment_change",
    expect.anything(),
  );
});

it("routes editable draft prices and confirmed corrections to each individual job", async () => {
  const confirmedJob = "c2100000-0000-4000-8000-000000000002";
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string) =>
    name === "commission_access"
      ? Promise.resolve({
          data: { can_manage_own_course_pricing: true },
          error: null,
        })
      : respond(name),
  );
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    roles: ["management"],
    lifecycle: { ...protectedLifecycle, can_edit: true },
    runs: [
      {
        ...run,
        jobs: [
          { ...job, status: "draft" },
          {
            id: confirmedJob,
            title: "Fictional confirmed order",
            status: "filled",
          },
        ],
      },
    ],
    path: `/courses?run=${runId}`,
  });
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    await order.findByRole("link", { name: "Honorar im Auftrag bearbeiten" }),
  ).toHaveAttribute("href", `/jobs/${jobId}#job-pricing`);
  expect(
    order.getByRole("link", { name: "Termine oder Honorar korrigieren" }),
  ).toHaveAttribute("href", `/changes?job=${confirmedJob}&new=1`);
  expect(
    order
      .getAllByRole("link", { name: "Besetzung im Auftrag verwalten" })
      .map((link) => link.getAttribute("href")),
  ).toEqual([
    `/jobs/${jobId}#job-allocation`,
    `/jobs/${confirmedJob}#job-allocation`,
  ]);
  expect(
    order.queryByRole("button", { name: "Unterrichtstermine bearbeiten" }),
  ).not.toBeInTheDocument();
});

it.each([true, false])(
  "reads company assignment links without embedded jobs (eligible for a change: %s)",
  async (canRequestChange) => {
    const original = state.rpc.getMockImplementation()!;
    state.rpc.mockImplementation((name: string, ...args: unknown[]) =>
      name === "company_course_assignments"
        ? {
            abortSignal: async () => ({
              data: [
                {
                  id: job.id,
                  title: job.title,
                  can_request_change: canRequestChange,
                },
              ],
              error: null,
            }),
          }
        : original(name, ...args),
    );
    renderCourses({
      permissions: [],
      roles: ["client"],
      organisations: [organisation],
      runs: [
        {
          ...run,
          published: true,
          organisation_id: companyId,
          jobs: [],
        },
      ],
      path: `/courses?run=${runId}&view=course`,
    });
    const order = within(
      await screen.findByRole("dialog", { name: template.title }),
    );
    expect(
      await order.findByRole("link", { name: "Auftrag ansehen" }),
    ).toHaveAttribute("href", `/jobs/${job.id}`);
    expect(state.rpc).toHaveBeenCalledWith("company_course_assignments", {
      p_course_run_id: runId,
    });
    expect(
      order.queryByRole("button", { name: "Termine oder Honorar korrigieren" }),
    ).not.toBeInTheDocument();
    expect(
      order.queryByRole("button", { name: "Kursvorlage bearbeiten" }),
    ).not.toBeInTheDocument();
    const more = order.getByText("Weitere Aktionen", { selector: "summary" });
    expect(
      order.getAllByText("Weitere Aktionen", { selector: "summary" }),
    ).toHaveLength(1);
    await userEvent.click(more);
    const data = within(order.getByRole("group", { name: "Kursdaten (JSON)" }));
    expect(
      data.getByRole("button", { name: "Kurs für Import exportieren" }),
    ).toBeVisible();
    expect(data.queryByRole("button", { name: "Planung per JSON" })).toBeNull();
    const action = order.queryByRole("link", {
      name: `Änderung für ${job.title} beantragen`,
    });
    expect(action).not.toBeInTheDocument();
  },
);

it("keeps company amendments scoped when a company contact teaches another company's course", async () => {
  const outsideCompany = "c2300000-0000-4000-8000-000000000002";
  renderCourses({
    permissions: [],
    roles: ["client", "lecturer"],
    organisations: [organisation],
    runs: [
      {
        ...run,
        published: true,
        organisation_id: outsideCompany,
        jobs: [{ ...job, status: "filled" }],
      },
    ],
    path: `/courses?run=${runId}&view=course`,
  });
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(order.getByRole("region", { name: "Kursbeschreibung" })).toBeVisible();
  expect(
    order.queryByRole("link", { name: /Änderung.*beantragen/ }),
  ).toBeNull();
  expect(order.queryByRole("link", { name: "Auftrag ansehen" })).toBeNull();
  expect(
    order.queryByRole("button", {
      name: "Kurs für Import exportieren",
      hidden: true,
    }),
  ).toBeNull();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "company_course_assignments",
    expect.anything(),
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "company_course_draft_access",
    expect.anything(),
  );
});

it.each([
  { ...job, status: "filled", capacity: 2, shouldOfferCoordination: true },
  {
    ...job,
    status: "filled",
    job_claims: [{ status: "confirmed", lecturer_id: actor, profiles: null }],
    shouldOfferCoordination: false,
  },
  {
    ...job,
    status: "archived",
    job_claims: [{ status: "confirmed", profiles: null }],
    shouldOfferCoordination: false,
  },
])(
  "routes only supported staff amendments: $status $capacity $shouldOfferCoordination",
  async ({ shouldOfferCoordination, ...assignment }) => {
    renderCourses({
      permissions: ["courses.manage", "jobs.manage"],
      roles: ["management"],
      runs: [{ ...run, jobs: [assignment] }],
      path: `/courses?run=${runId}&view=course`,
    });
    const order = within(
      await screen.findByRole("dialog", { name: template.title }),
    );
    const label = "Termine oder Honorar korrigieren";
    expect(order.queryByRole("button", { name: label })).toBeNull();
    if (shouldOfferCoordination) {
      expect(order.getByRole("link", { name: label })).toHaveAttribute(
        "href",
        `/changes?job=${assignment.id}&new=1`,
      );
    } else {
      expect(order.queryByRole("link", { name: label })).toBeNull();
    }
  },
);

it("links an imported course to its source review and keeps native course dates", async () => {
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string) => {
    if (name !== "training_block_review") return respond(name);
    return {
      abortSignal: async () => ({
        error: null,
        data: {
          job_id: jobId,
          version: 2,
          status: "draft",
          title: job.title,
          code: "FIC-42",
          department: "wirtschaft",
          description: "Draft source text for staff",
          provisional: true,
          document_status: "unavailable",
          sessions: run.course_sessions,
          scheduled_minutes: 60,
          currency: "EUR",
          contact: "Luminovia Management",
          response: "none",
          eligibility: "unavailable",
          management: true,
          source_notes: {
            description_provenance: { nominal_duration_label: "Fünf Kurstage" },
          },
        },
      }),
    };
  });
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [{ ...run, jobs: [{ ...job, status: "draft" }] }],
  });
  await userEvent.click(screen.getByRole("link", { name: "Kurs ansehen" }));
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    await order.findByRole("heading", { name: "Lehrblockdaten" }),
  ).toBeVisible();
  expect(order.getByText("FIC-42")).toBeVisible();
  expect(order.getByText(/Fünf Kurstage/)).toBeVisible();
  expect(
    order.getByText("60 Minuten geplante Unterrichtszeitfenster"),
  ).toBeVisible();
  expect(order.getByText("Draft source text for staff")).toBeVisible();
  expect(
    order.getByRole("link", { name: "Lehrblock zur Freigabe prüfen" }),
  ).toHaveAttribute("href", `/jobs/${job.id}`);
  expect(
    order.queryByRole("button", { name: "Veröffentlichung prüfen" }),
  ).not.toBeInTheDocument();
  expect(
    order.queryByRole("link", { name: "Honorar im Auftrag bearbeiten" }),
  ).not.toBeInTheDocument();
  expect(
    order.getByRole("link", { name: "Besetzung im Auftrag verwalten" }),
  ).toHaveAttribute("href", `/jobs/${jobId}#job-allocation`);
});

it("publishes a staffed draft from its row and shows the filled assignment", async () => {
  const staffed = {
    ...job,
    status: "draft",
    job_claims: [{ status: "confirmed", profiles: null }],
  };
  const currentRun = { ...run, jobs: [staffed] };
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string) => {
    if (name === "course_offer_publication_preview")
      return {
        abortSignal: async () => ({
          data: {
            version: protectedLifecycle.version,
            audience: "marketplace",
            billable: true,
            eligible: false,
            ready: true,
            fully_staffed: true,
          },
          error: null,
        }),
      };
    if (name === "manage_job_offer") {
      state.tables.course_runs = [
        { ...currentRun, jobs: [{ ...staffed, status: "filled" }] },
      ];
      return Promise.resolve({ data: jobId, error: null });
    }
    return respond(name);
  });
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [currentRun],
  });
  expect(screen.getByRole("list", { name: "Vorlagen" })).toBeVisible();
  const row = within(
    screen.getByRole("article", { name: new RegExp(template.title) }),
  );
  await userEvent.click(
    row.getByRole("button", { name: "Veröffentlichung prüfen" }),
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "manage_job_offer",
    expect.anything(),
  );
  const review = within(
    await screen.findByRole("dialog", { name: "Ausschreibung prüfen" }),
  );
  expect(
    await review.findByText(
      "Zugewiesene Dozierende und berechtigte Kurskonten",
    ),
  ).toBeVisible();
  expect(review.getByRole("heading", { name: job.title })).toBeVisible();
  await userEvent.click(
    review.getByRole("button", { name: "Besetzten Auftrag veröffentlichen" }),
  );
  expect(state.rpc).toHaveBeenCalledWith(
    "manage_job_offer",
    expect.objectContaining({ p_job_id: job.id, p_action: "published" }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("dialog", { name: "Ausschreibung prüfen" }),
    ).toBeNull(),
  );
  expect(
    screen.getByText(`Auftrag veröffentlicht · ${job.title}`),
  ).toBeVisible();
  const published = within(
    await screen.findByRole("list", {
      name: "Kommende Kurse",
    }),
  );
  expect(published.getByText("Besetzt", { exact: true })).toBeVisible();
  expect(
    published.queryByRole("button", { name: "Veröffentlichung prüfen" }),
  ).toBeNull();
  await openCourseOperations(
    published.getByRole("link", { name: "Kurs ansehen" }),
  );
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(order.getByText("Veröffentlicht", { exact: true })).toBeVisible();
  expect(order.getByText("Bestätigt", { exact: true })).toBeVisible();
});

it.each([true, false])(
  "offers draft staffing only when the server allows it (%s)",
  async (canAssign) => {
    const draft = { ...job, status: "draft", capacity: 1 };
    const client = renderCourses({
      permissions: ["courses.manage", "jobs.manage"],
      runs: [{ ...run, jobs: [draft] }],
      lifecycle: {
        ...protectedLifecycle,
        can_assign_unpublished: canAssign,
        confirmed_count: 0,
      },
    });
    client.setQueryData(["jobs", "detail", actor, job.id], draft);
    await userEvent.click(screen.getByRole("link", { name: "Kurs ansehen" }));
    const order = within(
      await screen.findByRole("dialog", { name: template.title }),
    );
    const assign = { name: "Dozent:in zuweisen" };
    if (canAssign) {
      expect(order.getByRole("button", assign)).toBeEnabled();
    } else {
      expect(order.queryByRole("button", assign)).not.toBeInTheDocument();
    }
  },
);

it("distinguishes a published course from a missing marketplace offer", async () => {
  renderCourses({ runs: [{ ...run, published: true }] });
  expect(
    within(screen.getByRole("article")).getByText("Veröffentlicht", {
      exact: true,
    }),
  ).toBeVisible();
  expect(screen.queryByText("In der Stellenbörse")).not.toBeInTheDocument();
  expect(screen.queryByText(/Kurskatalog/)).not.toBeInTheDocument();
});

it.each([
  ["draft", "Ausschreibung prüfen", "published", "Vorlage"],
  ["published", "Veröffentlichung zurücknehmen", "draft", "Offen"],
] as const)(
  "changes a saved %s offer directly from a clean course editor",
  async (status, label, action, badge) => {
    renderCourses({
      permissions: ["courses.manage", "jobs.manage"],
      runs: [{ ...run, jobs: [{ ...job, status }] }],
      lifecycle: { ...protectedLifecycle, confirmed_count: 0 },
    });
    const row = await screen.findByRole("article", {
      name: new RegExp(template.title),
    });
    expect(within(row).getByText(badge, { exact: true })).toBeVisible();
    const editor = await openRunEditor();
    const dialog = within(editor);
    const change = dialog.getByRole("button", { name: label });
    const venue = dialog.getByLabelText("Ort / Zugangslink");
    const originalVenue = (venue as HTMLInputElement).value;
    fireEvent.change(venue, { target: { value: "Unsaved change" } });
    expect(change).toBeDisabled();
    fireEvent.change(venue, { target: { value: originalVenue } });
    await userEvent.click(change);
    if (action === "published") {
      const review = await screen.findByRole("dialog", {
        name: "Ausschreibung prüfen",
      });
      await userEvent.click(
        await within(review).findByRole("button", {
          name: "In der Stellenbörse veröffentlichen",
        }),
      );
    }
    await waitFor(() => expect(editor).not.toBeInTheDocument());
    expect(state.rpc).toHaveBeenCalledWith("manage_job_offer", {
      p_job_id: job.id,
      p_action: action,
      p_expected_version: protectedLifecycle.version,
      p_request_id: expect.any(String),
      p_payload: {},
    });
  },
);

it("keeps a partially filled listing under the protected job workflow", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [{ ...run, jobs: [job] }],
    lifecycle: { ...protectedLifecycle, confirmed_count: 1 },
  });
  const dialog = within(await openRunEditor());
  expect(
    dialog.queryByRole("button", { name: "Veröffentlichung zurücknehmen" }),
  ).not.toBeInTheDocument();
});

it("does not present an expired published offer as open in the marketplace", async () => {
  renderCourses({
    runs: [
      {
        ...run,
        published: true,
        jobs: [{ ...job, claim_deadline: "2001-01-01T00:00:00Z" }],
      },
    ],
  });
  expect(
    await screen.findByText("Ausschreibung geschlossen", { exact: true }),
  ).toBeVisible();
  expect(screen.getByText("Übernahmefrist abgelaufen")).toBeVisible();
  expect(
    screen.queryByRole("link", { name: /Ausschreibung öffnen/ }),
  ).not.toBeInTheDocument();
});

it("updates the offer and course phase when an open catalogue crosses time boundaries", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    const initial = Date.now();
    const from = new Date(initial + 3_000).toISOString();
    const until = new Date(initial + 4_000).toISOString();
    renderCourses({
      permissions: ["courses.manage", "jobs.manage"],
      runs: [
        {
          ...run,
          published: true,
          course_sessions: [
            { ...run.course_sessions[0], starts_at: from, ends_at: until },
          ],
          jobs: [
            {
              ...job,
              claim_deadline: new Date(initial + 2_000).toISOString(),
              first_session: [{ starts_at: from }],
            },
          ],
        },
      ],
    });
    await act(() => vi.advanceTimersByTimeAsync(100));
    expect(
      screen.getByText("In der Stellenbörse", { exact: true }),
    ).toBeVisible();
    const runsReads = state.from.mock.calls.filter(
      ([table]) => table === "course_runs",
    ).length;
    await act(() => vi.advanceTimersByTimeAsync(1_900));
    expect(screen.getByText("Übernahmefrist abgelaufen")).toBeVisible();
    const phase = screen.getByRole("combobox", {
      name: "Kurse nach Zeitraum filtern",
      hidden: true,
    });
    fireEvent.change(phase, { target: { value: "upcoming" } });
    expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(screen.queryByRole("heading", { name: template.title })).toBeNull();
    fireEvent.change(phase, { target: { value: "current" } });
    expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
    await act(() => vi.advanceTimersByTimeAsync(1_000));
    expect(screen.queryByRole("heading", { name: template.title })).toBeNull();
    fireEvent.change(phase, { target: { value: "completed" } });
    expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
    expect(
      state.from.mock.calls.filter(([table]) => table === "course_runs"),
    ).toHaveLength(runsReads);
  } finally {
    vi.useRealTimers();
  }
});

it("saves the schedule as a draft before opening its assignment", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    templates: [{ ...template, owner_organisation_id: companyId }],
  });
  const dialog = await newRun();
  interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00");
  await courseStep(within(dialog), "Prüfen und speichern");
  await userEvent.click(
    within(dialog).getByRole("button", {
      name: "Entwurf speichern",
    }),
  );
  await waitFor(() =>
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      `/courses?run=${runId}`,
    ),
  );
  expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
    p_id: null,
    p_payload: expect.objectContaining({
      template_id: templateId,
      organisation_id: companyId,
      published: false,
    }),
  });
});

it("saves only reusable fields from the shared form without requiring dates", async () => {
  const topics = [
    {
      id: "c4000000-0000-4000-8000-000000000001",
      kind: "topic",
      label_de: "Netzwerke",
      label_en: "Networks",
    },
    {
      id: "c4000000-0000-4000-8000-000000000002",
      kind: "tool",
      label_de: "Wireshark",
      label_en: "Wireshark",
    },
    {
      id: "c4000000-0000-4000-8000-000000000003",
      kind: "language",
      label_de: "Python",
      label_en: "Python",
    },
  ];
  renderCourses({ templates: [], topics });
  const dialog = await newRun(false);
  await userEvent.selectOptions(
    within(dialog).getByLabelText("Klausur erforderlich"),
    "true",
  );
  expect(
    within(dialog).queryByRole("checkbox", { name: "Netzwerke" }),
  ).toBeNull();
  await userEvent.click(
    within(dialog).getByText(/Themen, Tools und Programmiersprachen/),
  );
  const search = await within(dialog).findByRole("searchbox");
  for (const [name, topic] of [
    ["Themen", topics[0]],
    ["Tools", topics[1]],
    ["Programmiersprachen", topics[2]],
  ] as const) {
    await userEvent.clear(search);
    fireEvent.change(search, { target: { value: topic.label_en } });
    const group = within(dialog).getByRole("group", { name });
    await userEvent.click(
      within(group).getByRole("checkbox", { name: topic.label_de }),
    );
  }
  expect(within(dialog).getByText(/3 ausgewählt/)).toBeVisible();
  expect(
    within(dialog).queryByRole("checkbox", { name: "Netzwerke" }),
  ).toBeNull();
  fireEvent.change(within(dialog).getByLabelText("Titel", { exact: true }), {
    target: { value: "Fictional spreadsheet" },
  });
  await courseStep(within(dialog), "Durchführung");
  fireEvent.change(within(dialog).getByLabelText("Ort / Zugangslink"), {
    target: { value: "Private classroom" },
  });
  await courseStep(within(dialog), "Kursdaten");
  await userEvent.click(
    within(dialog).getByRole("button", { name: "Als Vorlage speichern" }),
  );
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
  expect(courseCalls()).toEqual([
    [
      "save_course_template",
      {
        p_id: null,
        p_payload: {
          title: "Fictional spreadsheet",
          exam_required: true,
          description: "",
          syllabus: "",
          prerequisites: "",
          topic_ids: topics.map((topic) => topic.id),
          archived: false,
        },
      },
    ],
  ]);
});

// Review is directly reachable from the step buttons. Correcting a field must
// preserve the entered schedule and make no save request while it is invalid.
it.each(["Titel", "Beschreibung"])(
  "returns from review to the invalid course content field %s",
  async (label) => {
    renderCourses({ templates: [] });
    const editor = await newRun(false);
    const dialog = within(editor);
    if (label === "Beschreibung") {
      expect(
        dialog.getByLabelText("Beschreibung", { exact: true }),
      ).toBeVisible();
      expect(dialog.getByLabelText("Lehrplan", { exact: true })).toBeVisible();
      expect(
        dialog.getByLabelText("Voraussetzungen", { exact: true }),
      ).toBeVisible();
      fireEvent.change(dialog.getByLabelText("Titel", { exact: true }), {
        target: { value: "Fictional training" },
      });
      fireEvent.change(dialog.getByLabelText(label, { exact: true }), {
        target: { value: "x".repeat(12001) },
      });
    }
    await courseStep(dialog, "Termine");
    interval(editor, "2030-04-01T09:00", "2030-04-01T10:00");
    await courseStep(dialog, "Prüfen und speichern");

    await userEvent.click(
      dialog.getByRole("button", { name: "Entwurf speichern" }),
    );

    const invalid = dialog.getByRole("textbox", { name: label });
    await waitFor(() => expect(invalid).toHaveFocus());
    expect(invalid).toHaveAttribute("aria-invalid", "true");
    expect(invalid).toHaveAccessibleDescription();
    expect(courseCalls()).toHaveLength(0);
    await courseStep(dialog, "Termine");
    expect(dialog.getByLabelText("Beginn 1")).toHaveValue("2030-04-01T09:00");
    expect(dialog.getByLabelText("Ende 1")).toHaveValue("2030-04-01T10:00");
  },
);

it("saves a new run as a draft and retries a failed run without duplicating the template", async () => {
  renderCourses({ templates: [] });
  state.rpc
    .mockResolvedValueOnce({ data: templateId, error: null })
    .mockResolvedValueOnce({
      data: null,
      error: new Error("temporary run failure"),
    })
    .mockResolvedValueOnce({ data: runId, error: null });
  const dialog = await newRun(false);
  fireEvent.change(within(dialog).getByLabelText("Titel", { exact: true }), {
    target: { value: "Fictional training" },
  });
  interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00");
  await courseStep(within(dialog), "Prüfen und speichern");
  const saveDraft = within(dialog).getByRole("button", {
    name: "Entwurf speichern",
  });
  await userEvent.click(saveDraft);
  await within(dialog).findByText(
    /Die Kursinhalte wurden als Vorlage gespeichert/,
  );
  await userEvent.click(saveDraft);
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
  expect(courseCalls().map(([name]) => name)).toEqual([
    "save_course_template",
    "save_course_run",
    "save_course_run",
  ]);
  expect(courseCalls()[2][1]).toMatchObject({
    p_id: null,
    p_payload: { template_id: templateId, published: false },
  });
});

it("adds editable session rows by hand and preserves the local time over DST", async () => {
  renderCourses();
  const user = userEvent.setup();
  const dialog = await newRun();
  const form = within(dialog);
  await user.click(form.getByRole("button", { name: "Weiter" }));
  await user.click(form.getByRole("button", { name: "Weiter" }));
  interval(dialog, "2030-03-17T09:00", "2030-03-17T10:00");
  await user.click(form.getByRole("button", { name: "Termin ergänzen" }));
  interval(dialog, "2030-03-24T09:00", "2030-03-24T10:00", 2);
  expect(form.queryByText("Letzten Termin wiederholen")).toBeNull();
  expect(form.queryByText("Mehrere Termine bearbeiten")).toBeNull();
  expect(form.queryByText("Termine planen")).toBeNull();
  await user.click(form.getByRole("button", { name: "Termin ergänzen" }));
  expect(form.getByLabelText("Beginn 3")).toHaveFocus();
  interval(dialog, "2030-03-31T09:00", "2030-03-31T10:00", 3);
  expect(form.getByLabelText("Beginn 1")).toHaveValue("2030-03-17T09:00");
  expect(form.getByLabelText("Beginn 2")).toHaveValue("2030-03-24T09:00");
  expect(form.getByLabelText("Beginn 3")).toHaveValue("2030-03-31T09:00");
  expect(form.getByLabelText("Beginn 3")).toHaveFocus();
  expect(courseCalls()).toHaveLength(0);
  fireEvent.change(form.getByLabelText("Ende 3"), {
    target: { value: "2030-03-31T10:15" },
  });
  await user.click(form.getByRole("button", { name: "Weiter" }));
  await user.click(form.getByText("Geplante Termine ansehen"));
  expect(form.getByText(/31\.03\.2030.*10:15/)).toBeVisible();
  await user.click(form.getByRole("button", { name: "Entwurf speichern" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: null,
      p_payload: expect.objectContaining({
        sessions: [
          {
            starts_at: "2030-03-17T08:00:00.000Z",
            ends_at: "2030-03-17T09:00:00.000Z",
          },
          {
            starts_at: "2030-03-24T08:00:00.000Z",
            ends_at: "2030-03-24T09:00:00.000Z",
          },
          {
            starts_at: "2030-03-31T07:00:00.000Z",
            ends_at: "2030-03-31T08:15:00.000Z",
          },
        ],
      }),
    }),
  );
});

it.each(["run", "editRun"])(
  "opens a cold direct %s before the catalogue or template pages return",
  async (route) => {
    let finishCatalogue!: (result: { data: CourseRun[]; error: null }) => void;
    const pendingCatalogue = new Promise<{ data: CourseRun[]; error: null }>(
      (resolve) => {
        finishCatalogue = resolve;
      },
    );
    let finishTemplates!: (result: { data: Template[]; error: null }) => void;
    const pendingTemplates = new Promise<{ data: Template[]; error: null }>(
      (resolve) => {
        finishTemplates = resolve;
      },
    );
    let finishExact!: (result: { data: CourseRun[]; error: null }) => void;
    const pendingExact = new Promise<{ data: CourseRun[]; error: null }>(
      (resolve) => {
        finishExact = resolve;
      },
    );
    const catalogue = vi.fn(() => pendingCatalogue);
    const templateDirectory = vi.fn(() => pendingTemplates);
    const exact = vi.fn(() => pendingExact);
    state.metadata.course_runs = catalogue;
    state.metadata.course_templates = templateDirectory;
    state.metadata.course_run_exact = exact;
    const client = renderCourses({
      path: `/courses?${route}=${runId}`,
      runs: [run],
      coldDirectories: true,
    });
    const editor = route === "editRun";
    try {
      await waitFor(() => expect(exact).toHaveBeenCalledTimes(1));
      expect(catalogue).not.toHaveBeenCalled();
      expect(templateDirectory).not.toHaveBeenCalled();
      expect(state.from).not.toHaveBeenCalledWith("organisations");
      await act(async () =>
        finishExact({
          data: [
            { ...run, course_templates: template, organisations: organisation },
          ],
          error: null,
        }),
      );
      const dialog = within(
        await screen.findByRole("dialog", {
          name: editor ? "Bearbeiten" : template.title,
        }),
      );
      expect(client.getQueryState(runsQuery(actor).queryKey)?.status).toBe(
        "pending",
      );
      expect(
        client.getQueryState(["operations", "templates", actor])?.status,
      ).toBe("pending");
      if (editor) {
        expect(catalogue).toHaveBeenCalled();
        expect(await dialog.findByLabelText("Kursvorlage")).toHaveDisplayValue(
          template.title,
        );
      } else {
        expect(catalogue).not.toHaveBeenCalled();
        expect(templateDirectory).not.toHaveBeenCalled();
        expect(state.from).not.toHaveBeenCalledWith("organisations");
        expect(
          dialog.getByRole("region", { name: "Kursbeschreibung" }),
        ).toBeVisible();
        await userEvent.click(
          dialog.getByRole("button", { name: "Bearbeiten" }),
        );
        const courseEditor = within(
          await screen.findByRole("dialog", { name: "Bearbeiten" }),
        );
        expect(
          await courseEditor.findByLabelText("Kursvorlage"),
        ).toHaveDisplayValue(template.title);
        expect(catalogue).toHaveBeenCalled();
      }
    } finally {
      await act(async () => {
        finishExact({
          data: [{ ...run, course_templates: template }],
          error: null,
        });
        finishCatalogue({ data: [run], error: null });
        finishTemplates({ data: [template], error: null });
      });
    }
  },
);

it("opens a wide template preview with readable sections without fetching deletion links", async () => {
  const description =
    "Fiktive Beschreibung mit längeren Übungsabschnitten. ".repeat(12) +
    "Ende der Beschreibung.";
  renderCourses({
    path: `/courses?tab=templates&template=${templateId}`,
    templates: [{ ...template, description }],
    runs: [run, { ...run, id: "foreign-run", template_id: "another-template" }],
  });
  const element = await screen.findByRole("dialog", { name: template.title });
  const dialog = within(element);
  expect(element).toHaveAttribute("data-wide", "true");
  expect(
    dialog.getByRole("button", { name: "Aus Vorlage erstellen" }),
  ).toBeVisible();
  expect(dialog.getByText(template.syllabus)).toBeVisible();
  expect(dialog.getByText(description)).toBeVisible();
  expect(state.select).not.toHaveBeenCalledWith(
    "course_runs",
    "id,time_zone,course_sessions(starts_at)",
  );
  expect(state.select).not.toHaveBeenCalledWith(
    "course_runs",
    expect.stringContaining("course_sessions(id,starts_at,ends_at)"),
  );
});

it.each([
  { role: "admin", path: `/courses?run=${runId}` },
  { role: "management", path: `/courses?tab=templates&template=${templateId}` },
])(
  "groups staff data and secondary actions in one keyboard-accessible detail disclosure ($role)",
  async ({ role, path }) => {
    const user = userEvent.setup();
    state.accountRequest.mockResolvedValue({
      can_admin: true,
      kinds: ["course_run", "course_template"],
    });
    renderCourses({ path, roles: [role], runs: [run] });
    const dialog = within(
      await screen.findByRole("dialog", { name: template.title }),
    );
    const more = dialog.getByText("Weitere Aktionen", { selector: "summary" });
    expect(
      dialog.getAllByText("Weitere Aktionen", { selector: "summary" }),
    ).toHaveLength(1);
    expect(
      dialog.queryByText("Kursdaten (JSON)", { selector: "summary" }),
    ).toBeNull();
    await user.click(more);
    const data = within(
      dialog.getByRole("group", { name: "Kursdaten (JSON)" }),
    );
    const exportButton = await data.findByRole("button", {
      name: "JSON exportieren",
    });
    expect(exportButton).toBeVisible();
    expect(
      data.getByRole("button", { name: "Planung per JSON" }),
    ).toBeVisible();
    expect(
      await dialog.findByRole("button", {
        name: `${role === "management" ? "Vorlage löschen" : "Kurs löschen"}: ${template.title}`,
      }),
    ).toBeVisible();
    expect(data.queryByRole("button", { name: /löschen/i })).toBeNull();
    exportButton.focus();
    await user.keyboard("{Escape}");
    expect(more).toHaveFocus();
    expect(exportButton).not.toBeVisible();
    expect(dialog.getByRole("button", { name: "Schließen" })).toBeVisible();
  },
);

it("opens a direct course edit from templates even with an empty catalogue cache", async () => {
  renderCourses({
    path: `/courses?tab=templates&editRun=${runId}`,
    runs: [run],
    coldDirectories: true,
  });

  expect(
    await screen.findByRole("dialog", { name: "Bearbeiten" }),
  ).toBeVisible();
});

it.each(["run", "editRun"])(
  "explains an unavailable %s link and keeps the current tab when dismissed",
  async (key) => {
    const missing = "c2000000-0000-4000-8000-000000000099";
    renderCourses({
      path: `/courses?tab=templates&${key}=${missing}`,
      runs: [run],
      coldDirectories: true,
    });

    expect(
      await screen.findByText("Dieser Kurslink ist nicht verfügbar."),
    ).toBeVisible();
    await userEvent.click(
      screen.getByRole("button", { name: "Kurslink schließen" }),
    );
    expect(
      screen.queryByText("Dieser Kurslink ist nicht verfügbar."),
    ).toBeNull();
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      "/courses?tab=templates",
    );
  },
);

describe("course form failure and confirmation boundaries", () => {
  it.each([
    ["nonexistent Berlin time", "2030-03-31T02:30", "2030-03-31T04:00"],
    ["ambiguous Berlin time", "2030-10-27T02:30", "2030-10-27T04:00"],
    ["reversed interval", "2030-04-01T11:00", "2030-04-01T10:00"],
    ["zero-length interval", "2030-04-01T11:00", "2030-04-01T11:00"],
  ])(
    "refuses %s before sending any course mutation",
    async (_name, start, end) => {
      renderCourses();
      const dialog = await newRun();
      interval(dialog, start, end);
      await courseStep(within(dialog), "Prüfen und speichern");
      await userEvent.click(runSaveButton(dialog));
      const schedule = within(dialog).getByRole("group", { name: "Termine" });
      expect(await within(schedule).findByRole("alert")).toHaveTextContent(
        "Beginn und Ende müssen eindeutig sein.",
      );
      await waitFor(() => expect(schedule).toHaveFocus());
      expect(schedule).toHaveAccessibleDescription(
        expect.stringContaining("Beginn und Ende müssen eindeutig sein."),
      );
      expect(
        within(dialog).getByLabelText("Beginn 1", { exact: true }),
      ).toHaveValue(start);
      expect(
        within(dialog).getByLabelText("Ende 1", { exact: true }),
      ).toHaveValue(end);
      expect(
        screen.queryByText("Gespeichert.", { exact: true }),
      ).not.toBeInTheDocument();
      expect(courseCalls()).toHaveLength(0);
    },
  );

  it("validates every session before submitting an all-or-nothing run", async () => {
    renderCourses();
    const dialog = await newRun();
    await userEvent.selectOptions(
      within(dialog).getByLabelText("Unterrichtssprache"),
      "en",
    );
    await courseStep(within(dialog), "Termine");
    interval(dialog, "2030-03-30T09:00", "2030-03-30T10:00");
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Termin ergänzen" }),
    );
    interval(dialog, "2030-03-31T02:30", "2030-03-31T04:00", 2);
    await courseStep(within(dialog), "Prüfen und speichern");
    await userEvent.click(runSaveButton(dialog));
    await within(dialog).findByRole("alert");
    expect(courseCalls()).toHaveLength(0);
    expect(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
    ).toHaveValue("2030-03-30T09:00");
    interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00", 2);
    await courseStep(within(dialog), "Prüfen und speichern");
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(courseCalls()).toHaveLength(1);
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: null,
      p_payload: {
        template_id: templateId,
        organisation_id: "",
        time_zone: "Europe/Berlin",
        delivery_type: "online",
        teaching_language: "en",
        venue: "",
        published: false,
        archived: false,
        sessions: [
          {
            starts_at: "2030-03-30T08:00:00.000Z",
            ends_at: "2030-03-30T09:00:00.000Z",
          },
          {
            starts_at: "2030-04-01T07:00:00.000Z",
            ends_at: "2030-04-01T08:00:00.000Z",
          },
        ],
      },
    });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("preserves already entered instants when the draft zone is changed", async () => {
    renderCourses();
    const editor = await newRun();
    const dialog = within(editor);
    await courseStep(dialog, "Termine");
    interval(editor, "2030-04-01T09:00", "2030-04-01T10:00");
    await userEvent.selectOptions(dialog.getByLabelText("Zeitzone"), "UTC");
    expect(dialog.getByLabelText("Beginn 1")).toHaveValue("2030-04-01T07:00");
    expect(dialog.getByLabelText("Ende 1")).toHaveValue("2030-04-01T08:00");
    await courseStep(dialog, "Prüfen und speichern");
    await userEvent.click(
      dialog.getByRole("button", { name: "Entwurf speichern" }),
    );
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: null,
      p_payload: expect.objectContaining({
        time_zone: "UTC",
        sessions: [
          {
            starts_at: "2030-04-01T07:00:00.000Z",
            ends_at: "2030-04-01T08:00:00.000Z",
          },
        ],
      }),
    });
  });

  it("marks the missing session endpoint without falsely confirming a saved course", async () => {
    renderCourses();
    const dialog = await newRun();
    fireEvent.change(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
      { target: { value: "2030-04-01T09:00" } },
    );
    await courseStep(within(dialog), "Prüfen und speichern");
    await userEvent.click(runSaveButton(dialog));
    await waitFor(() =>
      expect(
        within(dialog).getByLabelText("Ende 1", { exact: true }),
      ).toHaveAttribute("aria-invalid", "true"),
    );
    expect(
      screen.queryByText("Gespeichert.", { exact: true }),
    ).not.toBeInTheDocument();
    expect(courseCalls()).toHaveLength(0);
  });

  it.each([
    [
      "course_locked",
      "Der verknüpfte Auftrag hat sich geändert oder schützt diese Angaben.",
    ],
    [
      "courses.manage permission required",
      "Die Änderung konnte nicht gespeichert werden.",
    ],
    [
      "Invalid or overlapping sessions",
      "Die Änderung konnte nicht gespeichert werden.",
    ],
  ])(
    "retains edits and the exact existing run when the server refuses %s",
    async (message, notice) => {
      state.rpc.mockResolvedValue({
        data: null,
        error: {
          message,
          code:
            message === "courses.manage permission required"
              ? "42501"
              : "22023",
        },
      });
      renderCourses({ runs: [run] });
      const dialog = await openRunEditor();
      fireEvent.change(within(dialog).getByLabelText("Ort / Zugangslink"), {
        target: { value: "Edited fictional classroom" },
      });
      await userEvent.click(runSaveButton(dialog));
      expect(await within(dialog).findByRole("alert")).toHaveTextContent(
        notice,
      );
      expect(within(dialog).getByLabelText("Ort / Zugangslink")).toHaveValue(
        "Edited fictional classroom",
      );
      expect(
        within(dialog).getByLabelText("Beginn 1", { exact: true }),
      ).toHaveValue("2030-04-01T09:00");
      expect(
        screen.queryByText("Gespeichert.", { exact: true }),
      ).not.toBeInTheDocument();
      expect(state.from).not.toHaveBeenCalled();
      const rejected = structuredClone(
        courseCalls().find(([name]) => name === "save_course_run"),
      );
      state.rpc.mockImplementation((name: string) => {
        if (name === "job_lifecycle")
          return {
            abortSignal: async () => ({
              data: protectedLifecycle,
              error: null,
            }),
          };
        if (
          name === "company_course_assignments" ||
          name === "changeable_assignments"
        )
          return { abortSignal: async () => ({ data: [], error: null }) };
        return Promise.resolve({ data: runId, error: null });
      });
      await userEvent.click(runSaveButton(dialog));
      await screen.findByText("Gespeichert.", { exact: true });
      expect(
        courseCalls().filter(([name]) => name === "save_course_run"),
      ).toEqual([rejected, rejected]);
      expect(rejected).toEqual([
        "save_course_run",
        expect.objectContaining({ p_id: runId }),
      ]);
    },
  );

  it("waits for online confirmation, disables repeat submission and preserves an uncertain network failure for retry", async () => {
    let reject: (error: Error) => void = () => {
      throw new Error("uninitialised");
    };
    state.rpc.mockReturnValue(
      new Promise((_resolve, fail) => {
        reject = fail;
      }),
    );
    renderCourses();
    const dialog = await newRun();
    interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00");
    await courseStep(within(dialog), "Prüfen und speichern");
    const save = runSaveButton(dialog);
    await userEvent.click(save);
    await waitFor(() => expect(save).toBeDisabled());
    expect(dialog).toBeInTheDocument();
    expect(
      screen.queryByText("Gespeichert.", { exact: true }),
    ).not.toBeInTheDocument();
    await userEvent.click(save);
    expect(courseCalls()).toHaveLength(1);
    await act(async () => reject(new Error("Fictional disconnected response")));
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Die Änderung konnte nicht gespeichert werden.",
    );
    expect(save).toBeEnabled();
    expect(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
    ).toHaveValue("2030-04-01T09:00");
  });

  it("disables offline writes and retains the partially completed course draft", async () => {
    renderCourses();
    const dialog = await newRun();
    interval(dialog, "2030-04-01T09:00", "2030-04-01T10:00");
    act(() => {
      state.online = false;
      window.dispatchEvent(new Event("offline"));
    });
    await courseStep(within(dialog), "Prüfen und speichern");
    const save = runSaveButton(dialog);
    expect(save).toBeDisabled();
    await userEvent.click(save);
    expect(courseCalls()).toHaveLength(0);
    act(() => {
      state.online = true;
      window.dispatchEvent(new Event("online"));
    });
    expect(save).toBeEnabled();
    expect(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
    ).toHaveValue("2030-04-01T09:00");
  });

  it("shows published course information without management actions to an ordinary lecturer", () => {
    renderCourses({
      permissions: [],
      organisations: [organisation],
      runs: [{ ...run, organisation_id: companyId, published: true }],
    });
    expect(screen.getByText(template.title, { exact: true })).toBeVisible();
    for (const name of [
      "Kurs anlegen",
      "Durchführung anlegen",
      "Vorlage anlegen",
      "Bearbeiten",
      "Veröffentlichung zurücknehmen",
      "Sicher kopieren",
    ])
      expect(screen.queryByRole("button", { name })).not.toBeInTheDocument();
    expect(
      screen.queryByRole("link", {
        name: "Auftrag erstellen",
      }),
    ).not.toBeInTheDocument();
    expect(courseCalls()).toHaveLength(0);
  });

  it("refuses an empty template title and retains a server-rejected authored template", async () => {
    renderCourses();
    const dialog = await newRun(false);
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Als Vorlage speichern" }),
    );
    await waitFor(() =>
      expect(
        within(dialog).getByLabelText("Titel", { exact: true }),
      ).toHaveAttribute("aria-invalid", "true"),
    );
    expect(courseCalls()).toHaveLength(0);
    fireEvent.change(within(dialog).getByLabelText("Titel", { exact: true }), {
      target: { value: "  Authored course draft  " },
    });
    fireEvent.change(
      within(dialog).getByLabelText("Lehrplan", { exact: true }),
      { target: { value: "Keep authored commands and examples." } },
    );
    state.rpc.mockResolvedValue({
      data: null,
      error: { message: "courses.manage permission required", code: "42501" },
    });
    await userEvent.click(
      within(dialog).getByRole("button", {
        name: "Als Vorlage speichern",
      }),
    );
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(
      "Die Änderung konnte nicht gespeichert werden.",
    );
    expect(
      within(dialog).getByLabelText("Lehrplan", { exact: true }),
    ).toHaveValue("Keep authored commands and examples.");
    expect(state.rpc).toHaveBeenCalledWith("save_course_template", {
      p_id: null,
      p_payload: {
        title: "Authored course draft",
        description: "",
        syllabus: "Keep authored commands and examples.",
        prerequisites: "",
        topic_ids: [],
        archived: false,
      },
    });
    expect(
      screen.queryByText("Gespeichert.", { exact: true }),
    ).not.toBeInTheDocument();
  });

  it("shows an active order on an unpublished run and saves the run venue without changing its source sessions", async () => {
    renderCourses({ runs: [{ ...run, jobs: [job] }] });
    expect(
      await screen.findByRole("link", {
        name: "Kurs ansehen",
      }),
    ).toBeVisible();
    expect(
      screen.queryByText("Entwurf", { exact: true }),
    ).not.toBeInTheDocument();
    const dialog = within(await openRunEditor());
    expect(
      dialog.getByRole("link", { name: "Auftrag öffnen: " + job.title }),
    ).toHaveAttribute("href", "/jobs/" + job.id);
    expect(dialog.queryByLabelText("Beginn 1")).not.toBeInTheDocument();
    expect(dialog.queryByRole("combobox")).not.toBeInTheDocument();
    fireEvent.change(dialog.getByLabelText("Ort / Zugangslink"), {
      target: { value: "Updated course venue" },
    });
    await userEvent.click(dialog.getByRole("button", { name: "Speichern" }));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: run.id,
      p_payload: expect.objectContaining({
        venue: "Updated course venue",
        template_id: run.template_id,
        published: false,
        sessions: [
          expect.objectContaining({
            starts_at: run.course_sessions[0].starts_at,
          }),
        ],
      }),
    });
  });

  it("offers the authorized amendment for a confirmed assignment and keeps its schedule out of direct edit controls", async () => {
    const candidate: ChangeCandidate = {
      claim_id: claimId,
      title: job.title,
      lecturer_name: "Fictional lecturer",
      time_zone: run.time_zone,
      can_price: false,
      commissioned: false,
      schedule_editable: true,
      current: {
        claim_id: claimId,
        job_id: job.id,
        course_run_id: run.id,
        lecturer_id: "c2400000-0000-4000-8000-000000000001",
        title: job.title,
        time_zone: run.time_zone,
        delivery_type: run.delivery_type,
        location: run.venue,
        scope: "",
        amount: null,
        total_amount: null,
        currency: null,
        rate_unit: null,
        terms: null,
        cancel: false,
        sessions: run.course_sessions,
      },
    };
    renderCourses({
      runs: [{ ...run, jobs: [{ ...job, status: "filled" }] }],
      changeCandidates: [candidate],
    });
    const dialog = within(await openRunEditor());
    expect(
      dialog.getByRole("link", { name: "Terminänderung vorschlagen" }),
    ).toHaveAttribute("href", `/changes?claim=${claimId}&new=1`);
    expect(dialog.getByLabelText("Ort / Zugangslink")).toBeEnabled();
    expect(dialog.queryByLabelText("Beginn 1")).not.toBeInTheDocument();
    expect(dialog.queryByLabelText("Wiederholung")).not.toBeInTheDocument();
  });

  it("submits permitted linked course changes together with the reviewed offer version", async () => {
    const nextTemplateId = "c1000000-0000-4000-8000-000000000002";
    renderCourses({
      runs: [{ ...run, jobs: [{ ...job, status: "draft" }] }],
      templates: [
        template,
        { ...template, id: nextTemplateId, title: "Replacement template" },
      ],
      organisations: [organisation],
      lifecycle: {
        ...protectedLifecycle,
        can_edit: true,
        can_edit_course_details: true,
        can_edit_schedule: true,
        can_reassign_company: true,
      },
    });
    const editor = await openRunEditor();
    const dialog = within(editor);
    await userEvent.selectOptions(
      dialog.getByLabelText("Kursvorlage"),
      nextTemplateId,
    );
    await userEvent.selectOptions(
      dialog.getByLabelText("Organisation"),
      companyId,
    );
    await userEvent.selectOptions(
      dialog.getByLabelText("Durchführung"),
      "onsite",
    );
    await userEvent.selectOptions(dialog.getByLabelText("Zeitzone"), "UTC");
    expect(dialog.getByLabelText("Beginn 1")).toHaveValue("2030-04-01T07:00");
    interval(editor, "2030-04-01T08:00", "2030-04-01T09:00");
    await userEvent.click(dialog.getByRole("button", { name: "Speichern" }));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: run.id,
      p_payload: expect.objectContaining({
        template_id: nextTemplateId,
        organisation_id: companyId,
        delivery_type: "onsite",
        time_zone: "UTC",
        sessions: [
          {
            starts_at: "2030-04-01T08:00:00.000Z",
            ends_at: "2030-04-01T09:00:00.000Z",
          },
        ],
        expected_job_version: protectedLifecycle.version,
        job_request_id: expect.stringMatching(/^[a-f0-9-]{36}$/i),
      }),
    });
  });

  it("preserves exact pre-existing session instants when only the venue is edited", async () => {
    const preciseRun = {
      ...run,
      course_sessions: [
        {
          ...run.course_sessions[0],
          starts_at: "2030-04-01T07:00:37.123Z",
          ends_at: "2030-04-01T08:00:42.456Z",
        },
      ],
    };
    renderCourses({ runs: [preciseRun] });
    const dialog = await openRunEditor();
    fireEvent.change(within(dialog).getByLabelText("Ort / Zugangslink"), {
      target: { value: "Another fictional venue" },
    });
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: runId,
      p_payload: expect.objectContaining({
        venue: "Another fictional venue",
        sessions: [
          {
            starts_at: preciseRun.course_sessions[0].starts_at,
            ends_at: preciseRun.course_sessions[0].ends_at,
          },
        ],
      }),
    });
  });

  it.each([
    [
      "Beginn 1",
      "2030-04-01T09:15",
      "2030-04-01T07:15:00.000Z",
      "2030-04-01T08:00:42.456Z",
    ],
    [
      "Ende 1",
      "2030-04-01T10:15",
      "2030-04-01T07:00:37.123Z",
      "2030-04-01T08:15:00.000Z",
    ],
  ])(
    "changes only the explicitly edited %s endpoint and preserves its precise counterpart",
    async (label, input, start, end) => {
      const dialog = await editSingleSession(
        "2030-04-01T07:00:37.123Z",
        "2030-04-01T08:00:42.456Z",
      );
      fireEvent.change(within(dialog).getByLabelText(label, { exact: true }), {
        target: { value: input },
      });
      expect(state.rpc).not.toHaveBeenCalledWith(
        "save_course_run",
        expect.anything(),
      );
      await userEvent.click(runSaveButton(dialog));
      await screen.findByText("Gespeichert.", { exact: true });
      expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
        p_id: runId,
        p_payload: expect.objectContaining({
          sessions: [{ starts_at: start, ends_at: end }],
        }),
      });
    },
  );

  it("retains the second row's exact instants when an earlier session is removed", async () => {
    const retained = {
      id: "c3000000-0000-4000-8000-000000000002",
      starts_at: "2030-04-02T07:30:23.123456Z",
      ends_at: "2030-04-02T08:30:45.654321Z",
    };
    renderCourses({
      runs: [{ ...run, course_sessions: [run.course_sessions[0], retained] }],
    });
    const dialog = await openRunEditor();
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Entfernen 1" }),
    );
    expect(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
    ).toHaveValue("2030-04-02T09:30");
    expect(
      within(dialog).queryByLabelText("Beginn 2", { exact: true }),
    ).not.toBeInTheDocument();
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: runId,
      p_payload: expect.objectContaining({
        sessions: [
          { starts_at: retained.starts_at, ends_at: retained.ends_at },
        ],
      }),
    });
  });

  it("normalizes an appended row independently of a retained precise original", async () => {
    const original = {
      ...run.course_sessions[0],
      starts_at: "2030-04-01T07:00:37.123456Z",
      ends_at: "2030-04-01T08:00:42.654321Z",
    };
    renderCourses({ runs: [{ ...run, course_sessions: [original] }] });
    const dialog = await openRunEditor();
    await userEvent.click(
      within(dialog).getByRole("button", { name: "Termin ergänzen" }),
    );
    interval(dialog, "2030-04-02T09:00", "2030-04-02T10:00", 2);
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: runId,
      p_payload: expect.objectContaining({
        sessions: [
          { starts_at: original.starts_at, ends_at: original.ends_at },
          {
            starts_at: "2030-04-02T07:00:00.000Z",
            ends_at: "2030-04-02T08:00:00.000Z",
          },
        ],
      }),
    });
  });

  it("keeps known concrete instants across a DST fold even when both displayed minutes are equal", async () => {
    const original = {
      id: run.course_sessions[0].id,
      starts_at: "2030-10-27T00:30:37.123456Z",
      ends_at: "2030-10-27T01:30:42.654321Z",
    };
    renderCourses({ runs: [{ ...run, course_sessions: [original] }] });
    const dialog = await openRunEditor();
    expect(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
    ).toHaveValue("2030-10-27T02:30");
    expect(
      within(dialog).getByLabelText("Ende 1", { exact: true }),
    ).toHaveValue("2030-10-27T02:30");
    fireEvent.change(within(dialog).getByLabelText("Ort / Zugangslink"), {
      target: { value: "A fictional amended venue" },
    });
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: runId,
      p_payload: expect.objectContaining({
        sessions: [
          { starts_at: original.starts_at, ends_at: original.ends_at },
        ],
      }),
    });
  });

  it("keeps the exact first repeated hour when the display zone changes across an autumn clock change", async () => {
    const dialog = await editSingleSession(
      "2030-10-27T00:30:37.123Z",
      "2030-10-27T02:30:42.456Z",
    );
    fireEvent.change(within(dialog).getByLabelText("Zeitzone"), {
      target: { value: "Europe/Paris" },
    });
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: run.id,
      p_payload: expect.objectContaining({
        time_zone: "Europe/Paris",
        sessions: [
          {
            starts_at: "2030-10-27T00:30:37.123Z",
            ends_at: "2030-10-27T02:30:42.456Z",
          },
        ],
      }),
    });
  });

  it("compares edited and preserved endpoints as instants when the original uses a different ISO offset", async () => {
    const dialog = await editSingleSession(
      "2030-04-01T09:00:37.123+02:00",
      "2030-04-01T08:00:42.456+00:00",
    );
    fireEvent.change(within(dialog).getByLabelText("Ende 1", { exact: true }), {
      target: { value: "2030-04-01T10:15" },
    });
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: runId,
      p_payload: expect.objectContaining({
        sessions: [
          {
            starts_at: "2030-04-01T09:00:37.123+02:00",
            ends_at: "2030-04-01T08:15:00.000Z",
          },
        ],
      }),
    });
  });

  it("accepts an edited start exactly one PostgreSQL microsecond before its retained end", async () => {
    const dialog = await editSingleSession(
      "2030-04-01T06:59:30.123456Z",
      "2030-04-01T07:00:00.000001Z",
    );
    fireEvent.change(
      within(dialog).getByLabelText("Beginn 1", { exact: true }),
      { target: { value: "2030-04-01T09:00" } },
    );
    await userEvent.click(runSaveButton(dialog));
    await screen.findByText("Gespeichert.", { exact: true });
    expect(state.rpc).toHaveBeenCalledWith("save_course_run", {
      p_id: runId,
      p_payload: expect.objectContaining({
        sessions: [
          {
            starts_at: "2030-04-01T07:00:00.000Z",
            ends_at: "2030-04-01T07:00:00.000001Z",
          },
        ],
      }),
    });
  });

  it.each([
    [
      "zero",
      "2030-04-01T06:59:30.123456Z",
      "2030-04-01T07:00:00.000000Z",
      "Beginn 1",
    ],
    [
      "negative by one microsecond",
      "2030-04-01T07:00:00.000001Z",
      "2030-04-01T07:01:30.123456Z",
      "Ende 1",
    ],
  ])(
    "rejects an edited interval that is %s even when JavaScript milliseconds tie",
    async (_label, start, end, field) => {
      const dialog = await editSingleSession(start, end);
      fireEvent.change(within(dialog).getByLabelText(field, { exact: true }), {
        target: { value: "2030-04-01T09:00" },
      });
      await userEvent.click(runSaveButton(dialog));
      const schedule = within(dialog).getByRole("group", { name: "Termine" });
      expect(await within(schedule).findByRole("alert")).toHaveTextContent(
        "Beginn und Ende müssen eindeutig sein.",
      );
      expect(schedule).toHaveFocus();
      expect(schedule).toHaveAccessibleDescription(
        expect.stringContaining("Beginn und Ende müssen eindeutig sein."),
      );
      expect(state.rpc).not.toHaveBeenCalledWith(
        "save_course_run",
        expect.anything(),
      );
      expect(
        screen.queryByText("Gespeichert.", { exact: true }),
      ).not.toBeInTheDocument();
    },
  );
});

it("keeps creation-time ties and fractional precision through every course page", async () => {
  const fixtures = Array.from({ length: 1001 }, (_, index) => ({
    ...run,
    id: `c2000000-0000-4000-8000-${String(index).padStart(12, "0")}`,
    created_at:
      index < 251
        ? "2030-04-01T07:00:00.123455+00:00"
        : "2030-04-01T07:00:00.123454+00:00",
  }));
  state.tables.course_runs = fixtures;
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  const result = await client.fetchQuery(runsQuery(actor));
  expect(result).toEqual(fixtures);
  expect(state.from).toHaveBeenCalledTimes(5);
});

it("waits for permissions before requesting the selected course projection", async () => {
  let finishPermissions!: (result: { data: string[]; error: null }) => void;
  const response = new Promise<{ data: string[]; error: null }>((resolve) => {
    finishPermissions = resolve;
  });
  state.rpc.mockImplementationOnce(() => response);
  const client = renderCourses({ coldStart: true, runs: [run] });

  expect(state.rpc).toHaveBeenCalledWith("get_my_permissions");
  expect(state.from).not.toHaveBeenCalledWith("course_runs");
  expect(state.from).not.toHaveBeenCalledWith("building_blocks");

  await act(async () => {
    finishPermissions({
      data: ["courses.manage", "jobs.manage"],
      error: null,
    });
  });
  expect(
    await screen.findByRole("link", { name: "Kurs ansehen" }),
  ).toBeVisible();
  expect(
    state.from.mock.calls.filter(([table]) => table === "course_runs"),
  ).toHaveLength(1);
  expect(client.getQueryData(runsQuery(actor, false).queryKey)).toBeUndefined();
  expect(client.getQueryData(runsQuery(actor, true).queryKey)).toEqual([run]);
  expect(state.from).not.toHaveBeenCalledWith("building_blocks");
});

it("loads the active course tab without fetching the other catalogue", async () => {
  state.rpc.mockResolvedValueOnce({ data: ["courses.manage"], error: null });
  renderCourses({
    path: "/courses?tab=templates",
    coldStart: true,
    runs: [run],
  });

  expect(
    await screen.findByRole("heading", { name: template.title }),
  ).toBeVisible();
  expect(state.from).toHaveBeenCalledWith("building_blocks");
  expect(state.from).not.toHaveBeenCalledWith("course_runs");

  await userEvent.click(screen.getByRole("button", { name: /^Aufträge$/ }));
  expect(
    await screen.findByRole("link", { name: "Kurs ansehen" }),
  ).toBeVisible();
  expect(state.from).toHaveBeenCalledWith("course_runs");
});

it("opens a company template without fetching course pages, taxonomy or the organisation directory", async () => {
  const source = { ...template, owner_organisation_id: companyId };
  const client = renderCourses({
    path: `/courses?tab=templates&company=${companyId}&template=${source.id}`,
    coldDirectories: true,
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [source],
    runs: [{ ...run, organisation_id: companyId }],
  });

  const details = await screen.findByRole("dialog", { name: source.title });
  const dialog = within(details);
  const more = dialog.getByText("Weitere Aktionen", { selector: "summary" });
  await userEvent.click(more);
  const data = within(dialog.getByRole("group", { name: "Kursdaten (JSON)" }));
  expect(
    data.getByRole("button", { name: "Kursvorlage als JSON herunterladen" }),
  ).toBeVisible();
  expect(data.queryByRole("button", { name: "Planung per JSON" })).toBeNull();
  await userEvent.click(more);
  expect(dialog.getByText(source.syllabus)).toBeVisible();
  expect(state.from.mock.calls.map(([table]) => table)).toEqual([
    "course_templates",
  ]);
  expect(
    client.getQueryData(["operations", "templates", actor]),
  ).toBeUndefined();
  expect(
    client.getQueryData(["operations", "templates", actor, companyId]),
  ).toEqual([source]);

  await userEvent.keyboard("{Escape}");
  await userEvent.click(screen.getByRole("button", { name: /^Aufträge$/ }));
  expect(
    await screen.findByRole("link", { name: "Kurs ansehen" }),
  ).toBeVisible();
  expect(state.from).not.toHaveBeenCalledWith("topics");
  expect(state.from).not.toHaveBeenCalledWith("organisations");
  expect(state.from).toHaveBeenCalledWith("course_runs");
});

it("hydrates a platform template bookmark through an authorised course", async () => {
  const exactRun = vi.fn(async () => ({
    data: [
      {
        ...run,
        organisation_id: companyId,
        course_templates: template,
        organisations: organisation,
      },
    ],
    error: null,
  }));
  state.metadata.course_run_exact = exactRun;
  renderCourses({
    path: `/courses?template=${templateId}`,
    roles: ["client"],
    permissions: [],
    organisations: [organisation],
    runs: [{ ...run, organisation_id: companyId }],
  });
  const dialog = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  await userEvent.click(dialog.getByText("Lehrplan", { exact: true }));
  expect(dialog.getByText(template.syllabus)).toBeVisible();
  expect(exactRun).toHaveBeenCalledTimes(1);
});

it("keeps visible runs across company memberships without scanning unrelated metadata", async () => {
  const secondCompany = {
    ...organisation,
    id: "c4000000-0000-4000-8000-000000000002",
    name: "Fictional second company",
  };
  const otherTemplate = {
    ...template,
    id: "c1000000-0000-4000-8000-000000000002",
    title: "Second membership course",
    owner_organisation_id: secondCompany.id,
  };
  const hiddenTemplate = {
    ...template,
    id: "c1000000-0000-4000-8000-000000000003",
    title: "Denied template from another company",
  };
  const client = renderCourses({
    permissions: [],
    roles: ["client"],
    coldDirectories: true,
    // An explicitly selected company limits the library, never the run list.
    path: `/courses?company=${companyId}`,
    organisations: [organisation, secondCompany],
    templates: [
      template,
      otherTemplate,
      hiddenTemplate,
      {
        ...template,
        id: "c1000000-0000-4000-8000-000000000004",
        owner_organisation_id: companyId,
        title: "Reusable series template",
      },
    ],
    runs: [
      { ...run, organisation_id: companyId },
      {
        ...run,
        id: "c2000000-0000-4000-8000-000000000002",
        organisation_id: secondCompany.id,
        template_id: otherTemplate.id,
      },
      {
        ...run,
        id: "c2000000-0000-4000-8000-000000000003",
        organisation_id: secondCompany.id,
        template_id: hiddenTemplate.id,
        course_templates: null,
        organisations: null,
      },
    ],
  });

  const user = userEvent.setup();
  expect(
    await screen.findByRole("heading", { name: template.title }),
  ).toBeVisible();
  const second = screen
    .getByRole("heading", { name: otherTemplate.title })
    .closest("article")!;
  expect(within(second).getByText(/Fictional second company/)).toBeVisible();
  const hidden = screen
    .getByRole("heading", { name: "Kurse und Aufträge", level: 3 })
    .closest("article")!;
  expect(within(hidden).getByText(/Fictional second company/)).toBeVisible();
  expect(screen.queryByText(hiddenTemplate.title)).toBeNull();
  const compactProjection = state.select.mock.calls.find(
    ([table, projection]) =>
      table === "course_runs" &&
      projection.includes("course_template_summary:course_templates"),
  )?.[1];
  expect(compactProjection).toContain("title,description");
  expect(compactProjection).not.toContain("syllabus");
  expect(compactProjection).not.toContain("prerequisites");
  await user.click(within(hidden).getByRole("link", { name: "Kurs ansehen" }));
  expect(
    await screen.findByRole("dialog", { name: "Kurse und Aufträge" }),
  ).toBeVisible();
  expect(state.from).not.toHaveBeenCalledWith("course_templates");
  expect(
    client.getQueryData(["operations", "templates", actor]),
  ).toBeUndefined();
  expect(state.from).not.toHaveBeenCalledWith("organisations");
  expect(state.select).toHaveBeenCalledWith(
    "course_runs",
    expect.stringContaining(
      "course_template_topics(topic_id)),organisations(name,archived_at)",
    ),
  );
  await user.keyboard("{Escape}");
  await user.click(screen.getByRole("button", { name: "Planung und Import" }));
  expect(
    await screen.findByRole("button", { name: "Kursserie planen" }),
  ).toBeVisible();
  expect(
    state.from.mock.calls.filter(([table]) => table === "course_templates"),
  ).toHaveLength(1);
  expect(
    client.getQueryData(["operations", "templates", actor]),
  ).toBeUndefined();
});

it.each(["lecturer", "participant"])(
  "retains independent course metadata for a company account with a %s role",
  async (role) => {
    renderCourses({
      roles: ["client", role],
      permissions: [],
      coldDirectories: true,
      runs: [{ ...run, organisation_id: null }],
      templates: [template],
    });

    expect(
      await screen.findByRole("heading", { name: template.title }),
    ).toBeVisible();
    expect(state.from).toHaveBeenCalledWith("course_templates");
    expect(state.from).toHaveBeenCalledWith("organisations");
    expect(
      state.select.mock.calls.find(([table]) => table === "course_runs")?.[1],
    ).not.toContain("course_templates(");
  },
);

it("keeps planning and imports beside the catalogue and its empty draft library hidden", async () => {
  const client = renderCourses({ roles: ["management"] });
  const user = userEvent.setup();
  const name = "Kursentwürfe mit einem Termin importieren";
  expect(screen.getByRole("button", { name: "Kurs anlegen" })).toBeVisible();
  const toggle = screen.getByRole("button", {
    name: "Planung und Import",
    expanded: false,
  });
  expect(screen.queryByRole("button", { name: "JSON importieren" })).toBeNull();
  await user.click(toggle);
  expect(toggle).toHaveAttribute("aria-expanded", "true");
  const tools = screen.getByRole("region", { name: "Planung und Import" });
  await user.click(
    await within(tools).findByRole("button", { name: "JSON importieren" }),
  );
  const jsonDialog = screen.getByRole("dialog", { name: "JSON importieren" });
  expect(
    within(jsonDialog).getByLabelText("JSON- oder ZIP-Dateien auswählen"),
  ).toHaveAttribute("accept", expect.stringContaining(".zip"));
  await user.keyboard("{Escape}");
  expect(screen.queryByRole("dialog", { name: "JSON importieren" })).toBeNull();
  await waitFor(() =>
    expect(client.getQueryData(["course-creator-drafts", actor, ""])).toEqual(
      [],
    ),
  );
  expect(screen.queryByText("Kurs- und Auftragsentwürfe")).toBeNull();
  expect(
    within(tools).getByRole("button", {
      name: "Kurs- und Auftragsassistent starten",
    }),
  ).toBeVisible();
  const importButton = within(tools).getByRole("button", { name });
  expect(importButton).toBeVisible();
  importButton.focus();
  await user.keyboard("{Enter}");
  expect(await screen.findByRole("dialog", { name })).toBeVisible();
});

/** Use the real spreadsheet parser and provide JS DOM's missing File.arrayBuffer. */
function uploadCourseSpreadsheet(
  dialog: HTMLElement,
  name: string,
  value: string | Blob,
) {
  const file = new File([value], name);
  Object.defineProperty(file, "arrayBuffer", {
    value: () =>
      new Promise<ArrayBuffer>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(reader.result as ArrayBuffer);
        reader.onerror = () => reject(reader.error);
        reader.readAsArrayBuffer(file);
      }),
  });
  fireEvent.change(
    within(dialog).getByLabelText("CSV-, XLSX- oder JSON-Datei"),
    {
      target: { files: [file] },
    },
  );
}

it("imports a company CSV draft after selecting its company and correcting a template outside that scope", async () => {
  const otherCompany = {
    ...organisation,
    id: "c4000000-0000-4000-8000-000000000002",
    name: "Other company",
  };
  const otherTemplate = {
    ...template,
    id: "c1000000-0000-4000-8000-000000000002",
    title: "Other company template",
    owner_organisation_id: otherCompany.id,
  };
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation, otherCompany],
    templates: [
      { ...template, owner_organisation_id: companyId },
      otherTemplate,
    ],
  });
  const user = userEvent.setup();
  const name = "Kursentwürfe mit einem Termin importieren";
  await user.click(screen.getByRole("button", { name: "Planung und Import" }));
  expect(screen.queryByRole("button", { name })).toBeNull();
  await user.selectOptions(
    screen.getByLabelText("Unternehmen für die Kursplanung"),
    companyId,
  );
  await user.click(await screen.findByRole("button", { name }));
  const dialog = screen.getByRole("dialog", { name });
  expect(dialog).toHaveAccessibleDescription(/Fictional company/);
  const headers =
    "template_title,time_zone,delivery_type,venue,starts_at,ends_at";
  uploadCourseSpreadsheet(
    dialog,
    "draft.csv",
    `${headers}\n${otherTemplate.title},Europe/Berlin,online,,2030-04-01T09:00,2030-04-01T10:00`,
  );
  const confirm = await within(dialog).findByRole("button", {
    name: "1 Einträge anlegen",
  });
  expect(confirm).toBeDisabled();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "import_table_row",
    expect.anything(),
  );
  fireEvent.change(within(dialog).getByLabelText("template_title"), {
    target: { value: template.title },
  });
  await user.click(confirm);
  await within(dialog).findByText("1 Einträge angelegt.");
  expect(state.rpc).toHaveBeenCalledWith("import_table_row", {
    p_row_key: expect.any(String),
    p_kind: "course-draft",
    p_scope: null,
    p_payload: {
      template_id: template.id,
      organisation_id: companyId,
      time_zone: "Europe/Berlin",
      delivery_type: "online",
      venue: "",
      published: false,
      archived: false,
      sessions: [
        {
          starts_at: "2030-04-01T07:00:00.000Z",
          ends_at: "2030-04-01T08:00:00.000Z",
        },
      ],
    },
  });
});

it("previews an XLSX template and imports it with the viewer's selected company as owner", async () => {
  renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [],
    path: "/courses?tab=templates",
  });
  const user = userEvent.setup();
  const name = "Kursvorlagen importieren";
  await user.click(screen.getByRole("button", { name: "Planung und Import" }));
  await user.click(await screen.findByRole("button", { name }));
  const dialog = screen.getByRole("dialog", { name });
  const workbook = await spreadsheetXlsxTemplate(
    ["title", "description", "syllabus", "prerequisites"],
    [
      [
        "Fictional spreadsheet template",
        "Course description",
        "Course plan",
        "",
      ],
    ],
  );
  uploadCourseSpreadsheet(dialog, "template.xlsx", workbook);
  const confirm = await within(dialog).findByRole("button", {
    name: "1 Einträge anlegen",
  });
  expect(state.rpc).not.toHaveBeenCalledWith(
    "import_table_row",
    expect.anything(),
  );
  await user.click(confirm);
  await within(dialog).findByText("1 Einträge angelegt.");
  expect(state.rpc).toHaveBeenCalledWith("import_table_row", {
    p_row_key: expect.any(String),
    p_kind: "course-template",
    p_scope: null,
    p_payload: {
      title: "Fictional spreadsheet template",
      description: "Course description",
      syllabus: "Course plan",
      prerequisites: "",
      topic_ids: [],
      owner_organisation_id: companyId,
      archived: false,
    },
  });
});

it("clears a zero-result course search and the active company and status filters together", async () => {
  renderCourses({
    runs: [run, { ...run, id: "company-run", organisation_id: companyId }],
    organisations: [organisation],
    path: `/courses?company=${companyId}`,
  });
  const user = userEvent.setup();
  const filters = screen.getByText("Filter", { selector: "summary" });
  expect(filters).toHaveTextContent("1");
  await user.click(filters);
  await user.selectOptions(screen.getByLabelText("Planungsstatus"), "planning");
  const search = screen.getByRole("searchbox", { name: "Suchen" });
  fireEvent.change(search, { target: { value: "a nonexistent course" } });
  expect(
    screen.getByText(
      "Keine Kurse oder Vorlagen entsprechen der aktuellen Auswahl.",
    ),
  ).toBeVisible();
  const clear = screen.getByRole("button", {
    name: "Suche und Filter zurücksetzen",
  });
  clear.focus();
  await user.keyboard("{Enter}");
  expect(search).toHaveValue("");
  expect(search).toHaveFocus();
  expect(screen.getByLabelText("Planungsstatus")).toHaveValue("all");
  expect(screen.getByTestId("course-route")).toHaveTextContent(/^\/courses$/);
  expect(screen.getAllByRole("article")).toHaveLength(2);
});

it("gives templates with the same title separate accents and retains them during search", async () => {
  const title = "Fictional cloud workshop";
  renderCourses({
    templates: [
      { ...template, title, description: "Foundation" },
      { ...template, id: "another-template", title, description: "Extension" },
    ],
    path: "/courses?tab=templates",
  });
  const accents = () =>
    screen
      .getAllByRole("article")
      .map((card) => card.style.getPropertyValue("--course-hue"));
  expect(await screen.findAllByRole("heading", { name: title })).toHaveLength(
    2,
  );
  const initial = accents();
  expect(initial.every(Boolean)).toBe(true);
  expect(new Set(initial).size).toBe(2);
  const extension = screen
    .getByText("Extension")
    .closest("article")!
    .style.getPropertyValue("--course-hue");
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "Extension" },
  });
  expect(accents()).toEqual([extension]);
});

it("keeps the company library scope when clearing an English template search", async () => {
  await i18n.changeLanguage("en");
  renderCourses({
    permissions: [],
    roles: ["client"],
    templates: [{ ...template, owner_organisation_id: companyId }],
    organisations: [organisation],
    path: `/courses?tab=templates&company=${companyId}`,
  });
  const user = userEvent.setup();
  const search = screen.getByRole("searchbox", { name: "Search" });
  fireEvent.change(search, { target: { value: "a nonexistent template" } });
  expect(
    screen.getByText("No courses or templates match the current selection."),
  ).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Clear search and filters" }),
  );
  expect(search).toHaveFocus();
  expect(screen.getByTestId("course-route")).toHaveTextContent(
    `/courses?tab=templates&company=${companyId}`,
  );
  expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
});

it.each([
  ["de", "Europe/Berlin", "01.04.30", "09:00", "1 Termin"],
  ["en", "Australia/Brisbane", "4/1/30", "5:00", "1 session"],
])(
  "shows the first session in %s and the course zone %s on the card",
  async (language, zone, date, time, count) => {
    await i18n.changeLanguage(language);
    renderCourses({ runs: [{ ...run, time_zone: zone }] });
    const card = screen.getByRole("article");
    const start = card.querySelector("time");
    expect(start).toHaveAttribute("datetime", "2030-04-01T07:00:00.000Z");
    expect(start).toHaveTextContent(date);
    expect(start).toHaveTextContent(time);
    expect(card).toHaveTextContent(`${count} · ${zone}`);
  },
);

// Limit accessible-name computation to the matching control on long course lists.
function catalogueButton(name: string) {
  const button = screen.getByText(name, { selector: "button" });
  expect(button).toHaveRole("button");
  expect(button).toHaveAccessibleName(name);
  expect(button).toBeVisible();
  return button;
}

it("appends batches and still searches the entire course catalogue", async () => {
  const templates = Array.from({ length: 1001 }, (_, index) => ({
    ...template,
    id: `template-${index}`,
    title: `Catalogue course ${index + 1}`,
  }));
  const runs = templates.map(({ id }, index) => ({
    ...run,
    id: `run-${index}`,
    template_id: id,
  }));
  const sessionParses = vi.spyOn(Date, "parse");
  const parsedSessionStarts = () =>
    sessionParses.mock.calls.filter(
      ([value]) => value === run.course_sessions[0].starts_at,
    ).length;
  renderCourses({ runs, templates });

  expect(screen.getAllByRole("link", { name: "Kurs ansehen" })).toHaveLength(
    24,
  );
  expect(screen.getByText("24 von 1001 Einträgen angezeigt")).toBeVisible();
  expect(parsedSessionStarts()).toBe(1001);
  expect(
    screen.queryByRole("heading", { name: "Catalogue course 25" }),
  ).not.toBeInTheDocument();
  await userEvent.click(catalogueButton("Weitere Kurse laden"));
  expect(
    screen.getByRole("heading", { name: "Catalogue course 25" }),
  ).toBeVisible();
  expect(screen.getByText("48 von 1001 Einträgen angezeigt")).toBeVisible();
  expect(
    screen.getByRole("heading", { name: "Catalogue course 1" }),
  ).toBeVisible();

  fireEvent.change(screen.getByRole("searchbox", { name: "Suchen" }), {
    target: { value: "Catalogue course 1001" },
  });
  expect(
    screen.getByRole("heading", { name: "Catalogue course 1001" }),
  ).toBeVisible();
  expect(screen.getAllByRole("link", { name: "Kurs ansehen" })).toHaveLength(1);

  fireEvent.change(screen.getByRole("searchbox", { name: "Suchen" }), {
    target: { value: "" },
  });
  expect(screen.getByText("24 von 1001 Einträgen angezeigt")).toBeVisible();
  expect(parsedSessionStarts()).toBe(1001);
  await userEvent.click(screen.getByRole("button", { name: "Vorlagen" }));
  expect(screen.getAllByRole("button", { name: "Ansehen" })).toHaveLength(24);
  expect(screen.getByText("24 von 1001 Einträgen angezeigt")).toBeVisible();
  expect(parsedSessionStarts()).toBe(1001);
});

it("keeps drafts ahead of published courses and makes dated drafts separately filterable", async () => {
  const past = {
    ...template,
    id: "past-template",
    title: "Past fictional draft",
  };
  const live = {
    ...template,
    id: "live-template",
    title: "Published fictional course",
  };
  state.accountRequest.mockResolvedValue({
    can_admin: true,
    kinds: ["course_run"],
  });
  renderCourses({
    templates: [past, live, template],
    runs: [
      {
        ...run,
        id: "past-draft",
        template_id: past.id,
        course_sessions: [
          {
            id: "past-session",
            starts_at: "2001-01-02T08:00:00Z",
            ends_at: "2001-01-02T09:00:00Z",
          },
        ],
      },
      { ...run, id: "live-run", template_id: live.id, published: true },
      run,
    ],
  });
  const headings = () =>
    screen
      .getAllByRole("article")
      .map(
        (entry) => within(entry).getByRole("heading", { level: 3 }).textContent,
      );
  expect(headings()).toEqual([template.title, past.title, live.title]);
  await userEvent.click(screen.getByText("Filter", { selector: "summary" }));
  expect(screen.getByRole("option", { name: "Vorlagen (2)" })).toBeVisible();
  await userEvent.selectOptions(
    screen.getByLabelText("Planungsstatus"),
    "planning",
  );
  expect(headings()).toEqual([template.title, past.title]);
  const card = screen.getAllByRole("article")[0];
  expect(card.querySelector(".course-card-more")).not.toHaveAttribute("open");
  await userEvent.click(
    within(card).getByText("Weitere Aktionen", { selector: "summary" }),
  );
  const remove = within(card).getByRole("button", {
    name: `Kurs löschen: ${template.title}`,
  });
  const archive = within(card).getByRole("button", {
    name: "Archivieren",
  });
  expect(
    archive.compareDocumentPosition(remove) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  archive.focus();
  await userEvent.keyboard("{Escape}");
  expect(card.querySelector(".course-card-more")).not.toHaveAttribute("open");
  expect(
    within(card).getByText("Weitere Aktionen", { selector: "summary" }),
  ).toHaveFocus();
});

it("still opens a course detail from a bookmark outside the first page", async () => {
  const runs = Array.from({ length: 25 }, (_, index) => ({
    ...run,
    id: `run-${index}`,
  }));
  renderCourses({ runs, path: "/courses?run=run-24" });
  expect(
    await screen.findByRole("dialog", { name: template.title }),
  ).toBeVisible();
});

it("shows confirmed lecturers and filters course runs by current staffing", async () => {
  const openTemplate = {
    ...template,
    id: "open-template",
    title: "Open classroom",
  };
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    templates: [template, openTemplate],
    organisations: [organisation],
    runs: [
      {
        ...run,
        published: true,
        organisation_id: companyId,
        jobs: [
          {
            ...job,
            status: "filled",
            capacity: 1,
            job_claims: [
              {
                status: "confirmed",
                lecturer_id: "current-lecturer",
                profiles: { display_name: "Fictional lecturer" },
              },
              {
                status: "cancelled",
                lecturer_id: "former-lecturer",
                profiles: { display_name: "Former lecturer" },
              },
            ],
          },
        ],
      },
      { ...run, id: "open-run", template_id: openTemplate.id },
    ],
  });

  const staffedCourse = screen.getByRole("article", {
    name: new RegExp(template.title),
  });
  expect(
    within(staffedCourse).getByText("Besetzt", { exact: true }),
  ).toBeVisible();
  expect(
    within(staffedCourse).getByRole("link", { name: "Fictional lecturer" }),
  ).toHaveAttribute("href", "/people/current-lecturer");
  const actions = within(staffedCourse);
  const openOrder = actions.getByRole("link", { name: "Kurs ansehen" });
  expect(openOrder).toBeVisible();
  expect(actions.queryByRole("link", { name: "Auftrag ansehen" })).toBeNull();
  const disclosure = staffedCourse.querySelector("details");
  expect(disclosure).not.toHaveAttribute("open");
  await userEvent.click(
    actions.getByText("Weitere Aktionen", { selector: "summary" }),
  );
  expect(disclosure).toHaveAttribute("open");
  expect(
    actions.getByRole("button", { name: "Sicher kopieren" }),
  ).toBeVisible();
  await openCourseOperations(openOrder);
  const order = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    order.getByText("Bestätigte Lehrkräfte: Fictional lecturer"),
  ).toBeVisible();
  expect(
    order.getByRole("link", { name: "Ausschreibung und Verlauf" }),
  ).toHaveAttribute("href", `/jobs/${jobId}`);
  await userEvent.click(order.getByRole("button", { name: "Schließen" }));
  expect(screen.queryByText(/Former lecturer/)).not.toBeInTheDocument();
  expect(
    screen.getByRole("heading", { name: openTemplate.title }),
  ).toBeVisible();

  await userEvent.click(screen.getByText("Filter", { selector: "summary" }));
  const lecturerFilter = screen.getByRole("combobox", { name: "Dozent:in" });
  await userEvent.selectOptions(lecturerFilter, "current-lecturer");
  expect(
    screen.queryByRole("heading", { name: openTemplate.title }),
  ).not.toBeInTheDocument();
  await userEvent.selectOptions(lecturerFilter, "");
  expect(
    screen.getByRole("heading", { name: openTemplate.title }),
  ).toBeVisible();

  await userEvent.selectOptions(
    screen.getByRole("combobox", { name: "Auftragsstatus" }),
    "assigned",
  );
  expect(
    screen.queryByRole("heading", { name: openTemplate.title }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "fictional lecturer" },
  });
  expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
});

it("opens company-scoped planning and keeps drafts with no published offer visible to staff", async () => {
  const liveTemplate = {
    ...template,
    id: "published-template",
    title: "Published course",
  };
  const otherTemplate = {
    ...template,
    id: "another-template",
    title: "Other company draft",
  };
  const otherCompany = {
    ...organisation,
    id: "another-company",
    name: "Other company",
  };
  renderCourses({
    path: `/courses?company=${companyId}`,
    organisations: [organisation, otherCompany],
    templates: [template, liveTemplate, otherTemplate],
    runs: [
      { ...run, organisation_id: companyId },
      {
        ...run,
        id: "published-run",
        template_id: liveTemplate.id,
        organisation_id: companyId,
        jobs: [job],
      },
      {
        ...run,
        id: "another-run",
        template_id: otherTemplate.id,
        organisation_id: otherCompany.id,
      },
    ],
  });
  await userEvent.click(screen.getByText("Filter", { selector: "summary" }));
  const status = screen.getByRole("combobox", { name: "Planungsstatus" });
  expect(screen.getByRole("combobox", { name: "Unternehmen" })).toHaveValue(
    companyId,
  );
  expect(
    screen.getByRole("heading", { name: liveTemplate.title }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: otherTemplate.title }),
  ).not.toBeInTheDocument();
  await userEvent.selectOptions(status, "planning");
  expect(screen.getByRole("heading", { name: template.title })).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: liveTemplate.title }),
  ).not.toBeInTheDocument();
  await userEvent.click(screen.getByRole("link", { name: "Kurs ansehen" }));
  expect(screen.getByTestId("course-route")).toHaveTextContent(
    `company=${companyId}`,
  );
});

it("groups by linked offer and never shows a published assignment for a bare run", async () => {
  const titles = [
    "Unstaffed run",
    "Draft offer run",
    "Open offer run",
    "Filled offer run",
    "Closed offer run",
    "Archived run",
  ];
  const fixtures = titles.map((title, index) => ({
    ...template,
    id: `table-template-${index}`,
    title,
  }));
  const offers: CourseRun["jobs"][] = [
    [],
    [{ ...job, status: "draft" }],
    [{ ...job, id: "open-offer" }],
    [{ ...job, id: "filled-offer", status: "filled" }],
    [{ ...job, id: "closed-offer", claim_deadline: "2001-01-01T00:00:00Z" }],
    [],
  ];
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    templates: fixtures,
    runs: fixtures.map(({ id }, index) => ({
      ...run,
      id: `table-run-${index}`,
      template_id: id,
      organisation_id: companyId,
      // The course can be published independently of a teaching offer.
      published: index === 0,
      creation_origin:
        index === 1 ? "company" : index === 0 ? "staff" : "unknown",
      archived_at: index === 5 ? "2026-11-22T09:00:00Z" : null,
      jobs: offers[index],
    })),
  });

  const group = (name = "Kommende Kurse") =>
    within(screen.getByRole("list", { name }));
  const row = (index: number) =>
    within(screen.getByRole("article", { name: new RegExp(titles[index]) }));
  expect(group().getByRole("heading", { name: titles[0] })).toBeVisible();
  expect(
    group("Vorlagen").getByRole("heading", { name: titles[1] }),
  ).toBeVisible();
  for (const index of [2, 3, 4]) {
    expect(
      group().getByRole("heading", {
        name: titles[index],
      }),
    ).toBeVisible();
  }
  expect(
    screen.queryByRole("list", { name: "Archivierte Durchführungen" }),
  ).toBeNull();
  expect(
    row(0).getByText("Keine Ausschreibung angelegt", { exact: true }),
  ).toBeVisible();
  expect(row(0).getByText(organisation.name, { exact: true })).toBeVisible();
  expect(row(0).getByText("Von Admin oder Management erstellt")).toBeVisible();
  expect(row(1).getByText("Vom Unternehmen erstellt")).toBeVisible();
  expect(row(0).queryByText("Veröffentlicht", { exact: true })).toBeNull();
  expect(row(0).queryByRole("link", { name: "Auftrag ansehen" })).toBeNull();
  expect(row(0).getByRole("link", { name: "Kurs ansehen" })).toBeVisible();
  expect(
    row(0).getByRole("link", { name: "Auftrag erstellen" }),
  ).toHaveAttribute("href", `/courses?offer=table-run-0`);
  expect(row(1).getByRole("link", { name: "Kurs ansehen" })).toBeVisible();
  expect(
    row(1).getByRole("button", { name: "Veröffentlichung prüfen" }),
  ).toBeVisible();

  const user = userEvent.setup();
  expect(
    screen.getByRole("combobox", { name: "Auftragsstatus" }),
  ).not.toBeVisible();
  await user.click(screen.getByText("Filter", { selector: "summary" }));
  const filter = screen.getByRole("combobox", { name: "Auftragsstatus" });
  await user.selectOptions(filter, "filledOffer");
  expect(row(3).getByText("Besetzt", { exact: true })).toBeVisible();
  expect(
    screen.getByRole("article", { name: new RegExp(titles[3]) }),
  ).toHaveAttribute("data-course-tone", "mint");
  expect(screen.queryByRole("heading", { name: titles[2] })).toBeNull();
  await user.selectOptions(filter, "openOffer");
  expect(row(2).getByText("Offen", { exact: true })).toBeVisible();
  expect(screen.queryByRole("heading", { name: titles[3] })).toBeNull();
  await user.selectOptions(filter, "unpublished");
  expect(row(0).getByRole("heading", { name: titles[0] })).toBeVisible();
  expect(row(1).getByRole("heading", { name: titles[1] })).toBeVisible();
  expect(screen.queryByRole("heading", { name: titles[2] })).toBeNull();
  await user.selectOptions(filter, "archivedRun");
  expect(row(5).getByText("Archiviert", { exact: true })).toBeVisible();
  expect(row(5).getByText("Herkunft unbekannt")).toBeVisible();
  expect(
    group("Archivierte Durchführungen").getByRole("heading", {
      name: titles[5],
    }),
  ).toBeVisible();
  expect(screen.queryByRole("list", { name: "Vorlagen" })).toBeNull();
});

it("paginates long offer groups without hiding the other groups", async () => {
  const publishedTemplates = Array.from({ length: 25 }, (_, index) => ({
    ...template,
    id: `paged-template-${index}`,
    title: `Open offer ${index + 1}`,
  }));
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    templates: [...publishedTemplates, template],
    runs: [
      ...publishedTemplates.map(({ id }, index) => ({
        ...run,
        id: `paged-run-${index}`,
        template_id: id,
        published: true,
        jobs: [{ ...job, id: `paged-offer-${index}` }],
      })),
      {
        ...run,
        published: true,
        course_sessions: [
          {
            id: "past",
            starts_at: "2020-01-02T07:00:00Z",
            ends_at: "2020-01-02T09:00:00Z",
          },
        ],
      },
    ],
  });
  const completed = () =>
    within(
      screen.getByRole("list", { name: "Abgeschlossene Kurse" }),
    ).getByRole("heading", { name: template.title });
  expect(completed()).toBeVisible();

  const published = within(
    screen.getByRole("list", { name: "Kommende Kurse" }),
  );
  const initialCount = published.getAllByRole("heading").length;
  expect(initialCount).toBeGreaterThan(0);
  expect(initialCount).toBeLessThan(publishedTemplates.length);
  await userEvent.click(catalogueButton("Weitere Kurse laden"));
  expect(published.getAllByRole("heading").length).toBeGreaterThan(
    initialCount,
  );
  expect(completed()).toBeVisible();
});

it("previews a keyboard-selected course batch before submitting the reviewed states", async () => {
  const otherTemplate = {
    ...template,
    id: "second-template",
    title: "Second course",
  };
  const other = {
    ...run,
    id: "c2000000-0000-4000-8000-000000000002",
    template_id: otherTemplate.id,
    organisation_id: companyId,
    published: true,
    jobs: [job],
    course_sessions: [],
  };
  const bulkCalls = () =>
    state.rpc.mock.calls.filter(([name]) => name === "archive_course_runs");
  state.rpc.mockImplementation(async (name) =>
    name === "archive_course_runs"
      ? { data: 2, error: null }
      : { data: [], error: null },
  );
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    templates: [template, otherTemplate],
    runs: [run, other],
  });
  const user = userEvent.setup();
  for (const title of [template.title, otherTemplate.title]) {
    const checkbox = screen.getByRole("checkbox", {
      name: new RegExp(title),
    });
    checkbox.focus();
    await user.keyboard(" ");
    expect(checkbox).toBeChecked();
  }
  const review = screen.getByRole("button", { name: "Archivierung prüfen" });
  review.focus();
  await user.keyboard("{Enter}");
  const preview = within(
    await screen.findByRole("dialog", { name: "Archivierung prüfen" }),
  );
  expect(preview.getByRole("list")).toHaveTextContent(template.title);
  expect(preview.getByRole("list")).toHaveTextContent(organisation.name);
  expect(bulkCalls()).toHaveLength(0);
  preview.getByRole("button", { name: "Änderung bestätigen" }).focus();
  await user.keyboard("{Enter}");
  await waitFor(() => expect(bulkCalls()).toHaveLength(1));
  expect(bulkCalls()[0][1]).toEqual({
    p_archive: true,
    p_items: expect.arrayContaining(
      [run, other].map(({ id, published, archived_at, organisation_id }) => ({
        id,
        published,
        archived_at,
        organisation_id,
      })),
    ),
  });
});

it("selects all valid filter matches and replaces hidden prior selections", async () => {
  const user = userEvent.setup();
  const otherTemplates = Array.from({ length: 30 }, (_, index) => ({
    ...template,
    id: `selection-template-${index}`,
    title: `Fictional workshop ${index + 1}`,
  }));
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    templates: [template, ...otherTemplates],
    runs: [
      run,
      ...otherTemplates.map(({ id }, index) => ({
        ...run,
        id: `selection-run-${index}`,
        template_id: id,
        published: index < 2,
        jobs: index < 2 ? [{ ...job, id: `selection-job-${index}` }] : [],
      })),
    ],
  });
  await user.click(
    screen.getByRole("checkbox", { name: new RegExp(template.title) }),
  );
  fireEvent.change(screen.getByRole("searchbox", { name: "Suchen" }), {
    target: { value: "Fictional workshop" },
  });
  const matching = await screen.findByRole("button", {
    name: "Alle 30 Treffer auswählen",
  });
  expect(
    screen.queryByRole("button", { name: /angezeigten Kurse auswählen/ }),
  ).toBeNull();
  matching.focus();
  await user.keyboard("{Enter}");
  expect(screen.getByText("30 Kurse ausgewählt")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Archivierung prüfen" }));
  const preview = within(
    await screen.findByRole("dialog", { name: "Archivierung prüfen" }),
  );
  expect(preview.getAllByRole("listitem")).toHaveLength(30);
  expect(preview.getByRole("list")).not.toHaveTextContent(template.title);
  expect(
    state.rpc.mock.calls.some(([name]) => name === "archive_course_runs"),
  ).toBe(false);
});

function bulkCourseRuns() {
  return Array.from({ length: 51 }, (_, index) => ({
    ...run,
    id: `c5000000-0000-4000-8000-${String(index).padStart(12, "0")}`,
  }));
}

it("previews only the first 50 deletions and preserves all 51 selections on cancel", async () => {
  const user = userEvent.setup();
  const runs = bulkCourseRuns();
  const expectedIds = runs.map(({ id }) => id);
  const deletionPreviews = vi.fn<(id: string) => void>();
  state.accountRequest.mockImplementation(
    async (path: string, _method: string, request: { id: string }) => {
      if (path === "deletions/access")
        return { can_admin: true, kinds: ["course_run"] };
      if (path === "deletions/preview") {
        deletionPreviews(request.id);
        return {
          plan_id: `fixture-${request.id}`,
          kind: "course_run",
          id: request.id,
          label: template.title,
          counts: { "public.course_runs": 1 },
          blockers: [],
          can_confirm: true,
          expires_at: "2099-01-01T00:00:00Z",
        };
      }
      throw new Error("The test only opens the deletion review");
    },
  );
  renderCourses({ runs });
  await user.click(catalogueButton("Alle 51 Treffer auswählen"));
  expect(screen.getByText("51 Kurse ausgewählt")).toBeVisible();
  await user.click(
    await screen.findByRole("button", {
      name: "Erste 50 Kurse zum Löschen prüfen",
    }),
  );
  await user.click(
    await screen.findByRole("button", { name: "Löschprüfung öffnen (50)" }),
  );
  const deletion = within(
    await screen.findByRole("dialog", { name: "Ausgewählte Kurse löschen" }),
  );
  await waitFor(() =>
    expect(deletionPreviews.mock.calls.flat().sort()).toEqual(
      expectedIds.slice(0, 50),
    ),
  );
  await user.click(deletion.getByRole("button", { name: "Schließen" }));

  expect(
    state.rpc.mock.calls.some(([name]) => name === "archive_course_runs"),
  ).toBe(false);
  expect(screen.getByText("51 Kurse ausgewählt")).toBeVisible();
  expect(catalogueButton("Alle 51 Treffer auswählen")).toBeDisabled();
  expect(
    catalogueButton("Erste 49 Kurse zum Archivieren prüfen"),
  ).toBeEnabled();
});

it("selects all 51 courses across pages and reviews only the next archive batch", async () => {
  const user = userEvent.setup();
  const runs = bulkCourseRuns();
  const expectedIds = runs.map(({ id }) => id);
  const archiveCalls = vi.fn<(archiveIds: string[]) => void>();
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, ...args: unknown[]) => {
    if (name !== "archive_course_runs") return respond(name, ...args);
    const request = args[0] as { p_items: { id: string }[] };
    archiveCalls(request.p_items.map(({ id }) => id));
    return Promise.resolve({ data: request.p_items.length, error: null });
  });
  renderCourses({ runs });
  await user.click(catalogueButton("Alle 51 Treffer auswählen"));
  expect(screen.getByText("51 Kurse ausgewählt")).toBeVisible();
  for (let page = 0; page < 2; page++)
    await user.click(catalogueButton("Weitere Kurse laden"));
  expect(catalogueButton("Alle 51 Treffer auswählen")).toBeDisabled();
  expect(screen.getAllByRole("checkbox", { checked: true })).toHaveLength(51);
  await user.click(catalogueButton("Auswahl aufheben"));
  expect(screen.getAllByRole("checkbox", { checked: false })).toHaveLength(51);
  await user.click(catalogueButton("Alle 51 Treffer auswählen"));
  expect(screen.getAllByRole("checkbox", { checked: true })).toHaveLength(51);

  const firstReview = "Erste 49 Kurse zum Archivieren prüfen";
  await user.click(catalogueButton(firstReview));
  const first = within(
    await screen.findByRole("dialog", { name: firstReview }),
  );
  expect(first.getAllByRole("listitem")).toHaveLength(49);
  expect(archiveCalls).not.toHaveBeenCalled();
  await user.click(first.getByRole("button", { name: "Änderung bestätigen" }));
  expect(await screen.findByText("2 Kurse ausgewählt")).toBeVisible();
  expect(archiveCalls.mock.calls[0]).toEqual([expectedIds.slice(0, 49)]);
  expect(screen.getAllByRole("checkbox", { checked: true })).toHaveLength(2);

  await user.click(catalogueButton("Archivierung prüfen"));
  const last = within(
    await screen.findByRole("dialog", { name: "Archivierung prüfen" }),
  );
  expect(last.getAllByRole("listitem")).toHaveLength(2);
  await user.click(last.getByRole("button", { name: "Änderung bestätigen" }));
  await waitFor(() =>
    expect(archiveCalls.mock.calls[1]).toEqual([expectedIds.slice(49)]),
  );
  await waitFor(() =>
    expect(screen.queryByText("2 Kurse ausgewählt")).toBeNull(),
  );
});

it("requests staff history for the selected company run even when LMS is disabled", async () => {
  state.rpc.mockImplementation((name) =>
    name === "course_workspace_entitlement"
      ? { data: { lms_enabled: false }, error: null }
      : { abortSignal: async () => ({ data: [], error: null }) },
  );
  renderCourses({
    path: `/courses?run=${run.id}&view=course`,
    organisations: [organisation],
    runs: [{ ...run, organisation_id: companyId }],
  });
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("course_timeline", {
      p_run_id: run.id,
    }),
  );
});

it("shows the course dates and staff milestones chronologically in German and English", async () => {
  state.rpc.mockImplementation((name) => {
    if (name === "course_workspace_entitlement")
      return { data: { lms_enabled: false }, error: null };
    return {
      abortSignal: async () => ({
        data:
          name === "course_timeline"
            ? [
                {
                  id: "c2000000-0000-4000-8000-000000000009",
                  kind: "class",
                  at: "2030-04-02T08:00:00.000Z",
                },
                {
                  id: "c2000000-0000-4000-8000-000000000010",
                  kind: "series_pattern",
                  at: "2030-04-02T09:00:00.000Z",
                },
              ]
            : [],
        error: null,
      }),
    };
  });
  renderCourses({
    path: `/courses?run=${run.id}`,
    runs: [{ ...run, created_at: "2030-03-30T07:00:00.000Z" }],
  });
  const timeline = screen.getByRole("region", { name: "Kurszeitleiste" });
  await within(timeline).findByText("Klasse zugeordnet oder geändert");
  const [created, session, assigned, seriesPattern] =
    within(timeline).getAllByRole("listitem");
  expect(created).toHaveTextContent("Kurs angelegt");
  expect(session.querySelector("time")).toHaveAttribute(
    "datetime",
    run.course_sessions[0].ends_at,
  );
  expect(assigned).toHaveTextContent("Klasse zugeordnet oder geändert");
  expect(seriesPattern).toHaveTextContent("Serienmuster geändert");
  await act(() => i18n.changeLanguage("en"));
  expect(
    within(screen.getByRole("region", { name: "Course timeline" })).getByText(
      "Class assignment changed",
    ),
  ).toBeVisible();
  expect(screen.getByText("Series pattern changed")).toBeVisible();
});

it("acknowledges a reviewed archive while its run directory refreshes", async () => {
  const otherTemplate = {
    ...template,
    id: "archive-audit-template",
    title: "Synthetic other course",
  };
  const other = {
    ...run,
    id: "c2000000-0000-4000-8000-000000000002",
    template_id: otherTemplate.id,
  };
  const respond = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, ...args: unknown[]) =>
    name === "archive_course_runs"
      ? Promise.resolve({ data: 2, error: null })
      : respond(name, ...args),
  );
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation],
    templates: [template, otherTemplate],
    runs: [run, other],
  });
  let resolveDirectory!: (data: { data: unknown[]; error: null }) => void;
  const blocker = new Promise<{ data: unknown[]; error: null }>((resolve) => {
    resolveDirectory = resolve;
  });
  const loadRuns = vi.fn(() => blocker);
  const loadTemplates = vi.fn(async () => ({
    data: [template, otherTemplate],
    error: null,
  }));
  state.metadata.course_runs = loadRuns;
  state.metadata.course_templates = loadTemplates;
  try {
    const user = userEvent.setup();
    for (const title of [template.title, otherTemplate.title])
      await user.click(
        screen.getByRole("checkbox", { name: new RegExp(title) }),
      );
    await user.click(
      screen.getByRole("button", { name: "Archivierung prüfen" }),
    );
    const preview = within(
      await screen.findByRole("dialog", { name: "Archivierung prüfen" }),
    );
    await user.click(
      preview.getByRole("button", { name: "Änderung bestätigen" }),
    );
    await waitFor(() => expect(loadRuns).toHaveBeenCalledTimes(1));
    expect(state.rpc).toHaveBeenCalledWith(
      "archive_course_runs",
      expect.objectContaining({ p_archive: true }),
    );
    expect(await screen.findByText("Archivstatus gespeichert.")).toBeVisible();
    expect(loadTemplates).not.toHaveBeenCalled();
  } finally {
    resolveDirectory({ data: [run, other], error: null });
  }
});

it("withdraws draft editing when the current company membership disappears", async () => {
  const prior = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, ...args: unknown[]) => {
    if (name === "company_course_draft_access")
      return Promise.resolve({ data: true, error: null });
    return prior(name, ...args);
  });
  const client = renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    templates: [{ ...template, owner_organisation_id: companyId }],
    runs: [{ ...run, organisation_id: companyId, creation_origin: "company" }],
    path: `/courses?run=${runId}`,
  });
  const details = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    await details.findByRole("button", { name: "Bearbeiten" }),
  ).toBeVisible();
  expect(details.getByText("Kursvorlage bearbeiten")).toBeVisible();
  await act(async () => {
    client.setQueryData(["client-organisations", actor], []);
  });
  await waitFor(() => {
    expect(
      details.queryByText("Kursvorlage bearbeiten"),
    ).not.toBeInTheDocument();
  });
  expect(
    details.queryByRole("button", { name: "Bearbeiten" }),
  ).not.toBeInTheDocument();
  expect(
    state.rpc.mock.calls.filter(
      ([name]) => name === "company_course_draft_access",
    ),
  ).toHaveLength(1);
});
it("waits for current company LMS access before showing collaboration", async () => {
  const prior = state.rpc.getMockImplementation()!;
  let resolveEntitlement!: (data: {
    data: { lms_enabled: boolean };
    error: null;
  }) => void;
  const gate = new Promise<{ data: { lms_enabled: boolean }; error: null }>(
    (resolve) => {
      resolveEntitlement = resolve;
    },
  );
  state.rpc.mockImplementation((name: string, ...args: unknown[]) =>
    name === "course_workspace_entitlement" ? gate : prior(name, ...args),
  );
  const client = renderCourses({
    permissions: [],
    roles: ["client"],
    organisations: [organisation],
    runs: [{ ...run, organisation_id: companyId }],
  });
  client.setQueryData(["course-workspace-entitlement", actor, runId], {
    lms_enabled: true,
  });
  await userEvent.click(screen.getByRole("link", { name: "Kurs ansehen" }));
  const detail = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  try {
    expect(
      detail.queryByRole("link", { name: "Kursmaterial und Zusammenarbeit" }),
    ).not.toBeInTheDocument();
    expect(state.rpc).toHaveBeenCalledWith("course_workspace_entitlement", {
      p_run_id: runId,
    });
  } finally {
    await act(async () =>
      resolveEntitlement({ data: { lms_enabled: false }, error: null }),
    );
  }
  await waitFor(() => {
    expect(
      detail.queryByRole("link", { name: "Kursmaterial und Zusammenarbeit" }),
    ).not.toBeInTheDocument();
  });
});
it("reports a failed calendar draft immediately when its new template is retained", async () => {
  const prior = state.rpc.getMockImplementation()!;
  let resolveDirectory!: (data: { data: unknown[]; error: null }) => void;
  const blocker = new Promise<{ data: unknown[]; error: null }>((resolve) => {
    resolveDirectory = resolve;
  });
  const loadTemplates = vi.fn(() => blocker);
  state.rpc.mockImplementation((name: string, ...args: unknown[]) => {
    if (name === "save_course_template")
      return Promise.resolve({ data: templateId, error: null });
    if (name === "save_course_run")
      return Promise.resolve({
        data: null,
        error: new Error("Synthetic run conflict"),
      });
    return prior(name, ...args);
  });
  renderCourses({ path: calendarPlanPath });
  state.metadata.course_templates = loadTemplates;
  const dialog = within(await screen.findByRole("dialog"));
  await courseStep(dialog, "Kursdaten");
  fireEvent.change(dialog.getByLabelText("Titel", { exact: true }), {
    target: { value: "Synthetic calendar course" },
  });
  await courseStep(dialog, "Prüfen und speichern");
  const submit = dialog.getByRole("button", { name: "Entwurf speichern" });
  await userEvent.click(submit);
  try {
    await waitFor(() => expect(loadTemplates).toHaveBeenCalledTimes(1));
    expect(state.rpc).toHaveBeenCalledWith(
      "save_course_run",
      expect.objectContaining({ p_id: null }),
    );
    expect(
      await screen.findByText(/Die Kursinhalte wurden als Vorlage gespeichert/),
    ).toBeVisible();
    expect(submit).toBeEnabled();
  } finally {
    resolveDirectory({ data: [template], error: null });
  }
});
it("assigns an internal lecturer without requesting unrelated offer pricing", async () => {
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [{ ...run, jobs: [{ ...job, company_internal: true }] }],
    lifecycle: { ...protectedLifecycle, confirmed_count: 0 },
  });
  await openCourseOperations();
  const detail = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    await detail.findByRole("button", { name: "Dozent:in zuweisen" }),
  ).toBeEnabled();
  expect(state.rpc).not.toHaveBeenCalledWith("job_detail", { p_job_id: jobId });
});

it("retains foreign teaching details without asking for the company's series", async () => {
  // Load the lazy module before mounting to make the absence of a request observable.
  await import("./course-series-revision");
  renderCourses({
    permissions: [],
    roles: ["client", "lecturer"],
    organisations: [organisation],
    runs: [{ ...run, organisation_id: "c2300000-0000-4000-8000-000000000002" }],
    path: `/courses?run=${runId}`,
  });
  const detail = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(
    detail.getByRole("region", { name: "Kursbeschreibung" }),
  ).toBeVisible();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "course_series_for_run",
    { p_course_id: runId },
    { get: true },
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "company_course_draft_access",
    expect.anything(),
  );
});
it("closes a deep-linked editor after exact access is denied", async () => {
  const client = renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [run],
    path: `/courses?editRun=${runId}`,
  });
  const denied = Object.assign(new Error("Native synthetic access denied"), {
    code: "42501",
  });
  state.metadata.course_runs = vi.fn(async () => ({
    data: null,
    error: denied,
  }));
  const exact = vi.fn(async () => ({ data: null, error: denied }));
  state.metadata.course_run_exact = exact;
  const before = await screen.findByRole("dialog", { name: "Bearbeiten" });
  expect(before).toBeVisible();
  await act(async () => {
    await client.invalidateQueries({ queryKey: ["operations", "runs"] });
  });
  await waitFor(() => expect(exact).toHaveBeenCalled());
  expect(
    await screen.findByText("Dieser Kurslink ist nicht verfügbar."),
  ).toBeVisible();
  expect(
    screen.queryByRole("dialog", { name: "Bearbeiten" }),
  ).not.toBeInTheDocument();
});
it("loads 131 native runs in three bounded pages and opens only the selected detail", async () => {
  vi.stubEnv("PORTAL_STORAGE_ONLY", "1");
  const entries = Array.from({ length: 131 }, (_, i) => ({
    ...run,
    id: run.id.slice(0, -6) + String(i + 1).padStart(6, "0"),
    created_at: "2030-03-30T07:00:00Z",
  }));
  const reads: string[] = [];
  state.nativeRead.mockImplementation(async (route, args) => {
    if (route !== "course_library") return [];
    reads.push(args.run ?? args.before_id ?? args.p_lookup);
    expect(args.metadata).toBe(true);
    const start = entries.findIndex((entry) => entry.id === args.before_id) + 1;
    return embeddedRuns(
      args.run
        ? entries.filter((entry) => entry.id === args.run)
        : entries.slice(start, start + 50),
      [template],
      [],
      Boolean(args.run),
    );
  });
  renderCourses({ coldDirectories: true });
  const card = (
    await screen.findAllByRole("link", { name: "Kurs ansehen" })
  )[0];
  const selected = new URL(
    card.getAttribute("href")!,
    "https://example.test",
  ).searchParams.get("run");
  expect(reads).toEqual(["runs", entries[49].id, entries[99].id]);
  await userEvent.click(card);
  const detail = within(await screen.findByRole("dialog"));
  expect(await detail.findByText(template.syllabus!)).toBeInTheDocument();
  expect(reads).toEqual(["runs", entries[49].id, entries[99].id, selected]);
});

it("loads native run summaries without paging the template library until series planning", async () => {
  vi.stubEnv("PORTAL_STORAGE_ONLY", "1");
  const reads: string[] = [];
  state.nativeRead.mockImplementation(async (route, args) => {
    if (route !== "course_library") return [];
    reads.push(args.p_lookup);
    if (args.p_lookup === "templates") return [template];
    expect(args.metadata).toBe(true);
    return embeddedRuns(
      [{ ...run, created_at: "2030-03-30T07:00:00Z" }],
      [template],
      [],
      Boolean(args.run),
    );
  });
  renderCourses({ coldDirectories: true });
  expect(await screen.findByText(template.title)).toBeVisible();
  expect(reads).toEqual(["runs"]);
  await userEvent.click(
    screen.getByRole("button", { name: "Kursserie planen" }),
  );
  const dialog = within(
    await screen.findByRole("dialog", { name: "Kursserie planen" }),
  );
  expect(await dialog.findByLabelText("Kursvorlage")).toBeVisible();
  expect(reads).toEqual(["runs", "templates"]);
});

it("opens the series planner directly with the template and its company selected", async () => {
  state.internalLms = false;
  renderCourses({
    path: "/courses?tab=templates",
    templates: [{ ...template, owner_organisation_id: companyId }],
    organisations: [organisation],
  });
  const plan = await screen.findByRole("button", { name: "Kursserie planen" });
  expect(plan.closest("details")).toBeNull();
  expect(
    screen.queryByRole("button", {
      name: `Vorlage löschen: ${template.title}`,
    }),
  ).toBeNull();
  await userEvent.click(plan);
  const dialog = within(
    await screen.findByRole("dialog", { name: "Kursserie planen" }),
  );
  expect(await dialog.findByLabelText("Kursvorlage")).toHaveValue(templateId);
  expect(dialog.getByLabelText("Unternehmen")).toHaveValue(companyId);
});

it.each(["card", "detail"])(
  "loads template links only for the current deletion blocker from the %s",
  async (source) => {
    const prior = state.accountRequest.getMockImplementation()!;
    let resolveLinks!: (data: { data: unknown[]; error: null }) => void;
    const peer = new Promise<{ data: unknown[]; error: null }>((resolve) => {
      resolveLinks = resolve;
    });
    state.metadata.template_linked_runs = vi.fn(() => peer);
    state.accountRequest.mockImplementation(
      async (path: string, ...args: unknown[]) => {
        if (path === "deletions/access")
          return { can_admin: true, kinds: ["course_template"] };
        if (path === "deletions/preview")
          return {
            plan_id: "synthetic-template-plan",
            kind: "course_template",
            id: templateId,
            label: template.title,
            counts: { "public.course_runs": 1 },
            blockers: [
              { code: "linked_resource", kind: "public.course_runs", count: 1 },
            ],
            can_confirm: false,
            expires_at: "2099-01-01T00:00:00Z",
          };
        return prior(path, ...args);
      },
    );
    renderCourses({
      path:
        source === "card"
          ? "/courses?tab=templates"
          : `/courses?tab=templates&template=${templateId}`,
      runs: [run],
      ownsDeleteDialog: true,
    });
    const projection = [
      "course_runs",
      "id,time_zone,course_sessions(starts_at)",
    ];
    expect(state.select).not.toHaveBeenCalledWith(...projection);
    const scope =
      source === "card"
        ? screen
        : within(await screen.findByRole("dialog", { name: template.title }));
    if (source === "detail")
      await userEvent.click(
        scope.getByText("Weitere Aktionen", { selector: "summary" }),
      );
    const remove = await scope.findByRole("button", {
      name: `Vorlage löschen: ${template.title}`,
    });
    if (source === "card") expect(remove.closest("details")).toBeNull();
    await userEvent.click(remove);
    const deletion = within(
      await screen.findByRole("dialog", { name: /endgültig löschen/i }),
    );
    expect(
      await deletion.findByRole("heading", { name: template.title }),
    ).toBeVisible();
    expect(
      deletion.queryByRole("heading", {
        name: "Durchführungen mit dieser Vorlage",
      }),
    ).not.toBeInTheDocument();
    await act(async () => resolveLinks({ data: [run], error: null }));
    expect(
      await deletion.findByRole("heading", {
        name: "Durchführungen mit dieser Vorlage",
      }),
    ).toBeVisible();
    expect(deletion.getByRole("link")).toHaveAttribute(
      "href",
      `/courses?run=${runId}&view=course`,
    );
    expect(state.select).toHaveBeenCalledWith(...projection);
    await userEvent.click(deletion.getByRole("link"));
    expect(screen.getByTestId("course-route")).toHaveTextContent(
      `/courses?run=${runId}&view=course`,
    );
  },
);

it("reads only the selected company's full filter matches before bulk selection", async () => {
  const otherCompany = {
    ...organisation,
    id: "c2300000-0000-4000-8000-000000000002",
    name: "Other synthetic company",
  };
  const runs = Array.from({ length: 300 }, (_, index) => ({
    ...run,
    id: `c2000000-0000-4000-8000-${String(index + 1).padStart(12, "0")}`,
    created_at: "2026-03-01T10:00:00Z",
    organisation_id: index >= 249 ? companyId : otherCompany.id,
    published: true,
  }));
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation, otherCompany],
    runs,
    path: `/courses?company=${companyId}`,
    coldDirectories: true,
  });
  const allMatches = await screen.findByRole("button", {
    name: "Alle 51 Treffer auswählen",
  });
  expect(
    state.select.mock.calls.filter(([table]) => table === "course_runs"),
  ).toHaveLength(1);
  await userEvent.click(allMatches);
  expect(screen.getByText("51 Kurse ausgewählt")).toBeVisible();
  expect(allMatches).toBeDisabled();
});

it("resolves an exact run link independently of the company list filter", async () => {
  const otherCompany = {
    ...organisation,
    id: "c2300000-0000-4000-8000-000000000002",
    name: "Other synthetic company",
  };
  renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    organisations: [organisation, otherCompany],
    runs: [{ ...run, organisation_id: otherCompany.id }],
    path: `/courses?company=${companyId}&run=${runId}`,
    coldDirectories: true,
  });
  const detail = within(
    await screen.findByRole("dialog", { name: template.title }),
  );
  expect(detail.getByText(otherCompany.name)).toBeVisible();
  expect(
    state.select.mock.calls.filter(([table]) => table === "course_runs"),
  ).toHaveLength(1);
});

it("discards the previous lecturer selection when course management is withdrawn", async () => {
  const lecturer = "synthetic-lecturer";
  const client = renderCourses({
    permissions: ["courses.manage", "jobs.manage"],
    runs: [
      {
        ...run,
        jobs: [
          {
            ...job,
            status: "filled",
            job_claims: [
              {
                status: "confirmed",
                lecturer_id: lecturer,
                profiles: { display_name: "Synthetic assigned lecturer" },
              },
            ],
          },
        ],
      },
    ],
  });
  const user = userEvent.setup();
  await user.click(screen.getByText("Filter", { selector: "summary" }));
  const lecturerPicker = { name: "Dozent:in" };
  const filter = screen.getByRole("combobox", lecturerPicker);
  await user.selectOptions(filter, lecturer);
  expect(filter).toHaveValue(lecturer);
  await act(async () => {
    client.setQueryData(["permissions", actor], ["jobs.manage"]);
  });
  await waitFor(() => {
    expect(
      screen.queryByRole("combobox", lecturerPicker),
    ).not.toBeInTheDocument();
  });
  await act(async () => {
    client.setQueryData(
      ["permissions", actor],
      ["courses.manage", "jobs.manage"],
    );
  });
  expect(await screen.findByRole("combobox", lecturerPicker)).toHaveValue("");
});

it.each([
  { role: "client", label: "company" },
  { role: "lecturer", label: "lecturer" },
])(
  "renders the offer table, filters, lecturer links and read-only actions for $label",
  async ({ role }) => {
    const draftTemplate = {
      ...template,
      id: "wp5-draft-template",
      title: "Unpublished template course",
    };
    const filledTemplate = {
      ...template,
      id: "wp5-filled-template",
      title: "Staffed published course",
    };
    const lecturerId = "c2400000-0000-4000-8000-000000000099";
    const lecturerName = "Dr. Ada Lecturer";
    renderCourses({
      roles: [role],
      permissions: [],
      organisations: [organisation],
      templates: [draftTemplate, filledTemplate],
      runs: [
        {
          ...run,
          id: "wp5-draft-run",
          template_id: draftTemplate.id,
          organisation_id: companyId,
          published: false,
          jobs: [{ ...job, id: "wp5-draft-job", status: "draft" }],
        },
        {
          ...run,
          id: "wp5-filled-run",
          template_id: filledTemplate.id,
          organisation_id: companyId,
          published: true,
          jobs: [
            {
              ...job,
              id: "wp5-filled-job",
              status: "filled",
              capacity: 1,
              job_claims: [
                {
                  status: "confirmed",
                  lecturer_id: lecturerId,
                  profiles: { display_name: lecturerName },
                },
              ],
            },
          ],
        },
      ],
    });

    const templatesGroup = within(
      await screen.findByRole("list", { name: "Vorlagen" }),
    );
    expect(
      templatesGroup.getByRole("heading", { name: draftTemplate.title }),
    ).toBeVisible();
    expect(templatesGroup.getByText("Vorlage", { exact: true })).toBeVisible();

    const upcomingGroup = within(
      screen.getByRole("list", { name: "Kommende Kurse" }),
    );
    const staffedCard = within(
      upcomingGroup
        .getByRole("heading", { name: filledTemplate.title })
        .closest("article")!,
    );
    expect(staffedCard.getByText("Besetzt", { exact: true })).toBeVisible();
    expect(
      staffedCard.getByRole("link", { name: lecturerName }),
    ).toHaveAttribute("href", `/people/${lecturerId}`);
    expect(
      staffedCard.getByRole("link", { name: "Kurs ansehen" }),
    ).toBeVisible();

    // Manager-only edit/publish/delete/bulk-archive actions must stay hidden.
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(
      screen.queryByRole("button", { name: "Veröffentlichung prüfen" }),
    ).toBeNull();
    expect(
      screen.queryByRole("link", { name: "Auftrag erstellen" }),
    ).toBeNull();
    expect(
      screen.queryByText("Weitere Aktionen", { selector: "summary" }),
    ).toBeNull();

    const user = userEvent.setup();
    const filterSummary = screen.getByText("Filter", { selector: "summary" });
    await user.click(filterSummary);

    const offerFilter = screen.getByRole("combobox", {
      name: "Auftragsstatus",
    });
    expect(
      within(offerFilter).getByRole("option", { name: "Vorlagen" }),
    ).toHaveValue("unpublished");
    await user.selectOptions(offerFilter, "filledOffer");
    expect(filterSummary.closest("summary")).toHaveTextContent("1");
    expect(
      screen.queryByRole("heading", { name: draftTemplate.title }),
    ).toBeNull();
    expect(
      screen.getByRole("heading", { name: filledTemplate.title }),
    ).toBeVisible();

    const lecturerFilter = screen.getByRole("combobox", { name: "Dozent:in" });
    await user.selectOptions(lecturerFilter, lecturerId);
    expect(filterSummary.closest("summary")).toHaveTextContent("2");
    expect(
      screen.getByRole("heading", { name: filledTemplate.title }),
    ).toBeVisible();

    await user.selectOptions(offerFilter, "all");
    await user.selectOptions(lecturerFilter, "");
    fireEvent.change(screen.getByRole("searchbox", { name: "Suchen" }), {
      target: { value: "ada lecturer" },
    });
    expect(
      screen.queryByRole("heading", { name: draftTemplate.title }),
    ).toBeNull();
    expect(
      screen.getByRole("heading", { name: filledTemplate.title }),
    ).toBeVisible();
  },
);
