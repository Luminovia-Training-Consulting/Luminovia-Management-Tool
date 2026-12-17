/** Component regressions exercise persisted before/after presentation, explicit
 * consent and truthful failure/offline states. RPC mocks are deliberately not
 * claimed as native database, Auth or browser acceptance. */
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
  QueryClient,
  QueryClientProvider,
  QueryObserver,
} from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { AssignmentAmendments, ChangeRequestsPage } from "./changes";
import type {
  AssignmentChange,
  AssignmentSnapshot,
  ChangeCandidate,
} from "./api";
const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  online: true,
  lmsAvailable: true,
  roles: ["lecturer"],
}));
vi.mock("../learning/platform-lms-access", () => ({
  useInternalLmsAvailability: () => state.lmsAvailable,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc: state.rpc, from: state.from }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "ed000000-0000-4000-8000-000000000002" } },
  }),
}));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw new Error("offline");
  },
}));
const id = "ed000000-0000-4000-8000-000000000010",
  claim = "ed000000-0000-4000-8000-000000000011",
  teacher = "ed000000-0000-4000-8000-000000000002",
  job = "ed000000-0000-4000-8000-000000000012";
const source = (): AssignmentSnapshot => ({
  claim_id: claim,
  job_id: job,
  course_run_id: null,
  lecturer_id: teacher,
  title: "Fictional versioned course",
  time_zone: "Europe/Berlin",
  delivery_type: "online",
  location: "https://meeting.example.invalid/old",
  scope: "Fictional literal <script>scope</script>",
  amount: 100,
  total_amount: 200,
  currency: "EUR",
  rate_unit: "per_day",
  terms: "Fictional original terms",
  cancel: false,
  sessions: [
    { starts_at: "2045-01-01T08:00:00Z", ends_at: "2045-01-01T09:00:00Z" },
  ],
});
const request = (): AssignmentChange => ({
  id,
  claim_id: claim,
  requester_id: teacher,
  lecturer_id: teacher,
  reason: "Fictional changed requirements",
  status: "draft",
  version: 1,
  original: source(),
  proposed: {
    ...source(),
    location: "https://meeting.example.invalid/new",
    amount: 150,
    total_amount: 300,
  },
  can_price: true,
  can_edit: true,
  can_submit: true,
  can_respond: false,
  can_apply: false,
  can_withdraw: true,
  manager_approved: false,
  lecturer_approved: false,
  created_at: "2026-11-16T01:00:00Z",
  updated_at: "2026-11-16T01:00:00Z",
  applied_at: null,
  events: [
    {
      action: "saved",
      actor_name: "Fictional lecturer",
      note: "",
      created_at: "2026-11-16T01:00:00Z",
    },
  ],
});
let data: AssignmentChange[], candidates: ChangeCandidate[];
let withdrawalRows: unknown[], caseEvents: unknown[];
const clients: QueryClient[] = [];
function response(value: unknown, error: unknown = null) {
  return Object.assign(Promise.resolve({ data: value, error }), {
    abortSignal() {
      return this;
    },
  });
}
/** Build the card payload independently of the mocked full detail response. */
function casePage(
  changes: AssignmentChange[],
  nextCursor: { at: string; id: string } | null = null,
) {
  return {
    items: changes.map((item) => ({
      ...item,
      lecturer_name: item.lecturer_name ?? null,
      shared_schedule_only: item.shared_schedule_only ?? false,
      shared_schedule: item.shared_schedule ?? null,
      awaiting_coordination: item.awaiting_coordination ?? false,
    })),
    next_cursor: nextCursor,
  };
}
function mount(path = `/changes/${id}`) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  clients.push(client);
  const tree = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route
            path="/jobs/fixture"
            element={<AssignmentAmendments actor={teacher} claimId={claim} />}
          />
          <Route path="/changes" element={<ChangeRequestsPage />} />
          <Route path="/changes/:id" element={<ChangeRequestsPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(tree());
  return { ...view, client, update: () => view.rerender(tree()) };
}
beforeEach(async () => {
  data = [request()];
  candidates = [
    {
      claim_id: claim,
      title: source().title,
      lecturer_name: "Fictional teacher",
      time_zone: "Europe/Berlin",
      can_price: true,
      commissioned: false,
      current: source(),
    },
  ];
  state.online = true;
  state.roles = ["lecturer"];
  state.lmsAvailable = true;
  withdrawalRows = [];
  caseEvents = [];
  state.from.mockReset().mockImplementation((table: string) => {
    const value =
      table === "user_roles"
        ? state.roles.map((role) => ({ role }))
        : table === "claim_events"
          ? caseEvents
          : table === "profiles"
            ? { time_zone: "Europe/Berlin" }
            : [];
    const result = Object.assign(response(value), {
      select: () => result,
      eq: () => result,
      in: () => result,
      order: () => result,
      range: () => result,
      maybeSingle: () => result,
      limit: () => result,
      gt: () => result,
      is: () => result,
    });
    return result;
  });
  state.rpc.mockReset();
  state.rpc.mockImplementation((name, args) => {
    if (name === "session_directory") {
      if (args?.p_lookup === "roles") return response(state.roles);
      if (args?.p_lookup === "profile")
        return response({
          id: teacher,
          display_name: "Fictional teacher",
          active: true,
          bio_de: "",
          bio_en: "",
          phone: "",
          time_zone: "Europe/Berlin",
          locale: "de",
          luminovia_user_id: null,
        });
      return response([]);
    }
    if (name === "assignment_case_rows") {
      return response(args && "p_page" in args ? caseEvents : []);
    }
    if (name === "my_job_allocation") {
      return response(null);
    }
    if (name === "assignment_change_cases_page") {
      return response(
        casePage(
          data.filter(
            ({ status }) =>
              ["rejected", "withdrawn", "applied"].includes(status) ===
              Boolean(args?.p_history),
          ),
        ),
      );
    }
    if (name === "changeable_assignments_for_link") {
      const { p_job_id, p_claim_id } = args as {
        p_job_id: string | null;
        p_claim_id: string | null;
      };
      return response(
        structuredClone(
          candidates.filter(
            ({ claim_id, current }) =>
              (!p_job_id || p_job_id === current.job_id) &&
              (!p_claim_id || p_claim_id === claim_id),
          ),
        ),
      );
    }
    return response(
      name === "assignment_changes"
        ? structuredClone(data)
        : name === "changeable_assignments"
          ? structuredClone(candidates)
          : name === "assignment_withdrawal_cases"
            ? {
                items: withdrawalRows.filter(
                  (row) =>
                    ((row as { status: string }).status !== "pending") ===
                    Boolean(args?.p_history),
                ),
                next_cursor: null,
              }
            : name === "assignment_withdrawals"
              ? { items: withdrawalRows }
              : name === "get_my_permissions"
                ? ["jobs.manage"]
                : id,
    );
  });
  await i18n.changeLanguage("de");
});
afterEach(() => {
  cleanup();
  clients.forEach((client) => client.clear());
  clients.length = 0;
  vi.restoreAllMocks();
});
it("keeps assignment changes usable while removing the paused class log entry", async () => {
  state.lmsAvailable = false;
  const view = mount("/changes");
  expect(
    await screen.findByRole("button", { name: "Offene Vorgänge" }),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: "Klassenbuch" })).toBeNull();

  state.lmsAvailable = true;
  view.update();
  expect(screen.getByRole("link", { name: "Klassenbuch" })).toHaveAttribute(
    "href",
    "/delivery",
  );
});

it("keeps existing cases readable when candidate discovery fails on demand", async () => {
  const normal = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, args) =>
    name === "changeable_assignments"
      ? response(null, {
          code: "57014",
          message: "canceling statement due to statement timeout",
        })
      : normal(name, args),
  );
  mount("/changes");
  const existing = await screen.findByRole("link", { name: source().title });
  expect(existing).toBeVisible();
  expect(
    state.rpc.mock.calls.some(([name]) => name === "changeable_assignments"),
  ).toBe(false);
  await userEvent.click(
    screen.getByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  const form = await screen.findByRole("dialog", {
    name: "Änderungsantrag erstellen",
  });
  await waitFor(() =>
    expect(
      state.rpc.mock.calls.some(([name]) => name === "changeable_assignments"),
    ).toBe(true),
  );
  expect(form).toBeInTheDocument();
  await userEvent.keyboard("{Escape}");
  expect(existing).toBeVisible();
});

it("requests company candidates on demand and keeps the existing cases visible after a failed lookup", async () => {
  state.roles = ["client"];
  candidates = [
    {
      ...candidates[0],
      customer_view: true,
      company_change_editable: true,
      company_source_version: 3,
    },
  ];
  const normal = state.rpc.getMockImplementation()!;
  let lookupCount = 0;
  state.rpc.mockImplementation((name, args) => {
    if (name === "get_my_permissions") return response([]);
    if (name === "changeable_assignments" && ++lookupCount === 1)
      return response(null, { code: "57014" });
    return normal(name, args);
  });

  mount("/changes");
  const existing = await screen.findByRole("link", { name: source().title });
  const start = await screen.findByRole("button", {
    name: "Änderung für Auftrag beantragen",
  });
  expect(existing).toBeVisible();
  expect(lookupCount).toBe(0);

  await userEvent.click(start);
  await waitFor(() => expect(start).toHaveAttribute("aria-busy", "false"));
  expect(lookupCount).toBe(1);
  expect(existing).toBeVisible();
  expect(screen.queryByRole("dialog")).toBeNull();

  await userEvent.click(start);
  const dialog = within(
    await screen.findByRole("dialog", { name: start.textContent! }),
  );
  expect(dialog.getByText(candidates[0].title)).toBeVisible();
  expect(lookupCount).toBe(2);

  await userEvent.keyboard("{Escape}");
  expect(
    await screen.findByRole("button", {
      name: "Änderung für Auftrag beantragen",
    }),
  ).toHaveFocus();
  await userEvent.click(screen.getByRole("button", { name: "Verlauf" }));
  expect(lookupCount).toBe(2);
  expect(screen.queryByRole("dialog")).toBeNull();
});

it("opens a course schedule proposal for the exact allowed claim and can dismiss it", async () => {
  const path = `/changes?claim=${claim}&new=1`;
  mount(path);
  const dialog = await screen.findByRole("dialog");
  await waitFor(() =>
    expect(dialog.querySelector("#change-assignment")).toHaveValue(claim),
  );
  expect(state.rpc).toHaveBeenCalledWith("changeable_assignments_for_link", {
    p_job_id: null,
    p_claim_id: claim,
  });
  await userEvent.keyboard("{Escape}");
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_assignment_change",
    expect.anything(),
  );
});

it("opens the exact correction while the amendments overview is still loading", async () => {
  const normal = state.rpc.getMockImplementation()!;
  const pending = new Promise(() => {});
  state.rpc.mockImplementation((name, args) =>
    name === "assignment_change_cases_page"
      ? Object.assign(pending, { abortSignal: () => pending })
      : normal(name, args),
  );
  candidates[0].can_direct_schedule_correct = true;
  mount(`/changes?job=${job}&new=1`);
  const dialog = within(await screen.findByRole("dialog"));
  expect(await dialog.findByLabelText("Begründung")).toBeVisible();
  expect(state.rpc).toHaveBeenCalledWith("changeable_assignments_for_link", {
    p_job_id: job,
    p_claim_id: null,
  });
  expect(
    state.rpc.mock.calls.some(([name]) => name === "changeable_assignments"),
  ).toBe(false);
});

it("keeps the active desk visible while its requests load", async () => {
  const normal = state.rpc.getMockImplementation()!;
  const pending = new Promise(() => {});
  state.rpc.mockImplementation((name, args) =>
    name === "assignment_change_cases_page"
      ? Object.assign(pending, { abortSignal: () => pending })
      : normal(name, args),
  );
  mount("/changes");
  expect(
    screen.getByRole("heading", { name: "Änderungsanträge" }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Offene Vorgänge" })).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Änderungsantrag erstellen" }),
  ).toBeNull();
});

it("loads the open queue and completed history separately", async () => {
  mount("/changes");
  await screen.findByRole("link", { name: source().title });
  expect(state.rpc).toHaveBeenCalledWith("assignment_change_cases_page", {
    p_history: false,
  });
  expect(state.rpc).not.toHaveBeenCalledWith("assignment_change_cases_page", {
    p_history: true,
  });
  await userEvent.click(screen.getByRole("button", { name: "Verlauf" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("assignment_change_cases_page", {
      p_history: true,
    }),
  );
});

it("follows a compact cursor page and reads its full request only when opened", async () => {
  const normal = state.rpc.getMockImplementation()!;
  const olderId = "ed000000-0000-4000-8000-000000000022";
  const olderRequest = {
    ...request(),
    id: olderId,
    original: { ...source(), title: "Fictional older request" },
  };
  const cursor = { at: request().created_at, id };
  state.rpc.mockImplementation((name, args) => {
    if (name === "assignment_change_cases_page")
      return response(
        args?.p_after_id === id
          ? casePage([olderRequest])
          : casePage([request()], cursor),
      );
    if (name === "assignment_changes" && args?.p_id === olderId)
      return response([olderRequest]);
    return normal(name, args);
  });
  const user = userEvent.setup();
  mount("/changes");
  await user.click(
    await screen.findByRole("button", { name: "Ältere Änderungsanträge" }),
  );
  expect(state.rpc).toHaveBeenCalledWith("assignment_change_cases_page", {
    p_history: false,
    p_after_at: cursor.at,
    p_after_id: cursor.id,
  });
  expect(screen.queryByRole("link", { name: source().title })).toBeNull();
  expect(state.rpc).not.toHaveBeenCalledWith(
    "assignment_changes",
    expect.anything(),
  );
  expect(
    screen.getByRole("button", { name: "Neuere Änderungsanträge" }),
  ).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Neuere Änderungsanträge" }),
  );
  expect(
    await screen.findByRole("link", { name: source().title }),
  ).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Ältere Änderungsanträge" }),
  );
  await user.click(
    await screen.findByRole("link", { name: olderRequest.original.title }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("assignment_changes", {
      p_id: olderId,
    }),
  );
});

it("edits an existing draft from its own snapshot without discovering assignments", async () => {
  mount();
  await userEvent.click(
    await screen.findByRole("button", { name: "Entwurf bearbeiten" }),
  );
  const editor = within(
    screen.getByRole("dialog", { name: "Entwurf bearbeiten" }),
  );
  expect(editor.getByLabelText("Leistungsumfang")).toHaveValue(source().scope);
  expect(editor.getByLabelText("Begründung")).toHaveValue(request().reason);
  expect(
    state.rpc.mock.calls.some(([name]) => name === "changeable_assignments"),
  ).toBe(false);
});

it("opens a scoped staff correction from the course and clears its context on dismissal", async () => {
  candidates[0].can_direct_schedule_correct = true;
  candidates[0].can_direct_fee_correct = true;
  const firstClaim = crypto.randomUUID();
  candidates.unshift({
    ...candidates[0],
    claim_id: firstClaim,
    current: { ...source(), claim_id: firstClaim, job_id: crypto.randomUUID() },
  });
  mount(`/changes?job=${job}&new=1`);
  const editor = within(
    await screen.findByRole("dialog", { name: "Auftrag korrigieren" }),
  );
  expect(editor.getByLabelText("Bestätigter Auftrag")).toHaveValue(claim);
  expect(editor.getByLabelText("Art der Änderung")).toHaveValue("schedule");
  expect(
    editor.getByRole("option", { name: "Vergütung direkt korrigieren" }),
  ).toBeVisible();
  expect(
    editor.getByRole("button", { name: "Korrektur prüfen" }),
  ).toBeVisible();
  await userEvent.keyboard("{Escape}");
  await userEvent.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  const general = within(
    await screen.findByRole("dialog", { name: "Änderungsantrag erstellen" }),
  );
  expect(general.getByLabelText("Bestätigter Auftrag")).toHaveValue(firstClaim);
  expect(general.getByLabelText("Art der Änderung")).toHaveValue("general");
});

it("opens the draft directly from the job's amendment action", async () => {
  mount("/jobs/fixture");
  await userEvent.click(
    await screen.findByRole("link", { name: "Änderungsantrag erstellen" }),
  );
  const dialog = await screen.findByRole("dialog", {
    name: "Änderungsantrag erstellen",
  });
  expect(
    within(dialog).getByRole("combobox", { name: "Bestätigter Auftrag" }),
  ).toHaveValue(claim);
  expect(state.rpc).not.toHaveBeenCalledWith(
    "save_assignment_change",
    expect.anything(),
  );
});

it("keeps an in-flight draft open and allows dismissal after a rejected write", async () => {
  let fail!: (value: { data: null; error: { code: string } }) => void;
  const pending = new Promise<{ data: null; error: { code: string } }>(
    (resolve) => {
      fail = resolve;
    },
  );
  const original = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, payload) =>
    name === "save_assignment_change" ? pending : original(name, payload),
  );
  mount(`/changes?claim=${claim}&new=1`);
  const user = userEvent.setup();
  const dialog = await screen.findByRole("dialog");
  const reason = await within(dialog).findByRole("textbox", {
    name: "Begründung",
  });
  await user.type(reason, "Fictional pending draft");
  await user.click(
    within(dialog).getByRole("button", { name: "Entwurf online speichern" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.anything(),
    ),
  );
  await user.keyboard("{Escape}");
  expect(dialog).toBeVisible();
  expect(
    within(dialog).getByRole("button", { name: "Abbrechen" }),
  ).toBeDisabled();
  await act(async () => fail({ data: null, error: { code: "40001" } }));
  expect(await within(dialog).findByRole("alert")).toBeVisible();
  expect(reason).toHaveValue("Fictional pending draft");
  await user.click(within(dialog).getByRole("button", { name: "Abbrechen" }));
  expect(dialog).not.toBeInTheDocument();
});

it("keeps a deep-linked draft and its text when the connection drops", async () => {
  const { update } = mount(`/changes?claim=${claim}&new=1`);
  const dialog = await screen.findByRole("dialog");
  const reason = await within(dialog).findByRole("textbox", {
    name: "Begründung",
  });
  await userEvent.type(reason, "Fictional offline draft");
  state.online = false;
  update();
  expect(dialog).toBeVisible();
  expect(reason).toHaveValue("Fictional offline draft");
  expect(
    within(dialog).getByRole("button", { name: "Entwurf online speichern" }),
  ).toBeDisabled();
});

it("does not open a course schedule proposal for an unavailable claim", async () => {
  mount("/changes?claim=ed000000-0000-4000-8000-000000000099&new=1");
  await screen.findByRole("button", { name: "Änderungsantrag erstellen" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent(
    /ursprünglich ausgewählte Auftrag/,
  );
});

it("compares original/proposed persisted versions without executing authored markup", async () => {
  const { container } = mount();
  await screen.findByRole("heading", { name: "Versionsvergleich" });
  expect(container.querySelector("script")).toBeNull();
  expect(screen.getAllByText(source().scope)).toHaveLength(2);
  expect(screen.getByText("https://meeting.example.invalid/old")).toBeVisible();
  expect(screen.getByText("https://meeting.example.invalid/new")).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Angenommene Änderung anwenden" }),
  ).not.toBeInTheDocument();
});
it("explicit consent binds the displayed request version and rejected responses show no success", async () => {
  data[0] = {
    ...data[0],
    status: "awaiting_response",
    can_edit: false,
    can_submit: false,
    can_respond: true,
  };
  mount();
  const user = userEvent.setup();
  const accept = await screen.findByRole("button", {
    name: "Dieser Änderung zustimmen",
  });
  expect(accept).toBeDisabled();
  await user.click(
    screen.getByLabelText(/Ich habe Original und vorgeschlagene Änderung/),
  );
  const normal = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, args) =>
    name === "assignment_change_action"
      ? response(null, { code: "40001", message: "stale" })
      : normal(name, args),
  );
  await user.click(accept);
  await screen.findByText(/Antrag oder Originalauftrag wurden geändert/);
  expect(state.rpc).toHaveBeenCalledWith("assignment_change_action", {
    p_id: id,
    p_action: "accept",
    p_expected_version: 1,
    p_note: "",
    p_request_id: expect.any(String),
  });
  expect(
    screen.queryByText("Der Server hat die Änderung bestätigt."),
  ).not.toBeInTheDocument();
});
it("reject/withdraw require a meaningful explanation and use online server actions", async () => {
  mount();
  await screen.findByRole("button", { name: "Antrag zurückziehen" });
  const withdraw = screen.getByRole("button", { name: "Antrag zurückziehen" });
  expect(withdraw).toBeDisabled();
  await userEvent.type(
    screen.getByLabelText("Begründung für Ablehnung oder Rücknahme"),
    "Fictional withdrawal reason",
  );
  await userEvent.click(withdraw);
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "assignment_change_action",
      expect.objectContaining({
        p_action: "withdraw",
        p_note: "Fictional withdrawal reason",
      }),
    ),
  );
});
it("creates a draft with named-zone instants and preserves its authored draft through DE/EN", async () => {
  candidates[0].customer_view = true;
  const { client } = mount("/changes");
  const workspaceKey = ["course-workspaces", teacher] as const;
  client.setQueryData(workspaceKey, { retained: true });
  const workspace = new QueryObserver(client, {
    queryKey: workspaceKey,
    queryFn: () => new Promise(() => {}),
    staleTime: Infinity,
  });
  const unsubscribe = workspace.subscribe(() => {});
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  await user.type(
    screen.getByLabelText("Begründung"),
    "Fictional rescheduling reason",
  );
  await user.clear(screen.getByLabelText("Leistungsumfang"));
  await user.type(
    screen.getByLabelText("Leistungsumfang"),
    "Fictional new scope",
  );
  await act(() => i18n.changeLanguage("en"));
  expect(screen.getByLabelText("Scope of work")).toHaveValue(
    "Fictional new scope",
  );
  fireEvent.change(screen.getByLabelText("Start 1"), {
    target: { value: "2045-01-01T09:15" },
  });
  await user.click(screen.getByRole("button", { name: "Save draft online" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_id: null,
        p_claim_id: claim,
        p_expected_version: 0,
        p_payload: expect.objectContaining({
          reason: "Fictional rescheduling reason",
          changes: expect.objectContaining({
            scope: "Fictional new scope",
            sessions: [
              {
                starts_at: "2045-01-01T08:15:00.000Z",
                ends_at: "2045-01-01T09:00:00Z",
              },
            ],
          }),
        }),
      }),
    ),
  );
  try {
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(client.getQueryState(workspaceKey)?.fetchStatus).toBe("fetching");
  } finally {
    unsubscribe();
  }
});
it("submits only the shared dates and explains the independent consent in both languages", async () => {
  const candidate = candidates[0];
  candidate.current.course_run_id = "ed000000-0000-4000-8000-000000000013";
  candidate.schedule_editable = true;
  candidate.shared_schedule_only = true;
  mount("/changes");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  expect(screen.getByText(/jede betroffene Lehrkraft/)).toBeVisible();
  expect(screen.queryByLabelText("Ort oder Meeting-Link")).toBeNull();
  expect(screen.queryByLabelText("Leistungsumfang")).toBeNull();
  expect(screen.queryByLabelText("Vergütung pro Einheit")).toBeNull();
  expect(
    screen.queryByLabelText("Vollständigen Auftrag stornieren"),
  ).toBeNull();
  await user.click(screen.getByRole("button", { name: "Termin hinzufügen" }));
  await user.type(
    screen.getByLabelText("Begründung"),
    "Fictional shared reason",
  );
  await act(() => i18n.changeLanguage("en"));
  expect(
    screen.getByText(/each affected lecturer a separate request/),
  ).toBeVisible();
  fireEvent.change(screen.getByLabelText("Start 1"), {
    target: { value: "2045-01-01T09:15" },
  });
  fireEvent.change(screen.getByLabelText("Start 2"), {
    target: { value: "2045-01-01T11:15" },
  });
  fireEvent.change(screen.getByLabelText("Finish 2"), {
    target: { value: "2045-01-01T12:00" },
  });
  await user.click(screen.getByRole("button", { name: "Save draft online" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_payload: {
          reason: "Fictional shared reason",
          changes: {
            sessions: [
              {
                starts_at: "2045-01-01T08:15:00.000Z",
                ends_at: "2045-01-01T09:00:00Z",
              },
              {
                starts_at: "2045-01-01T10:15:00.000Z",
                ends_at: "2045-01-01T11:00:00.000Z",
              },
            ],
          },
        },
      }),
    ),
  );
});
it("keeps the exact started session while editing the remaining shared schedule", async () => {
  const candidate = candidates[0];
  candidate.current.course_run_id = "ed000000-0000-4000-8000-000000000013";
  candidate.schedule_editable = true;
  candidate.shared_schedule_only = true;
  const historicalSession = {
    starts_at: "2001-01-01T08:00:15Z",
    ends_at: "2001-01-01T09:00:15Z",
  };
  candidate.current.sessions.unshift(historicalSession);
  await i18n.changeLanguage("en");
  mount("/changes");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Create change request" }),
  );
  expect(screen.getByText(/Sessions already started/)).toBeVisible();
  expect(screen.getByLabelText("Start 1")).toHaveAttribute("readonly");
  expect(screen.getByLabelText("Finish 1")).toHaveAttribute("readonly");
  expect(screen.getByLabelText("Start 2")).not.toHaveAttribute("readonly");
  const remove = screen.getAllByRole("button", { name: "Remove session" });
  expect(remove[0]).toBeDisabled();
  expect(remove[1]).toBeEnabled();
  fireEvent.change(screen.getByLabelText("Start 2"), {
    target: { value: "2045-01-01T09:15" },
  });
  await user.type(
    screen.getByLabelText("Reason"),
    "Fictional remaining course change",
  );
  await user.click(screen.getByRole("button", { name: "Save draft online" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_payload: {
          reason: "Fictional remaining course change",
          changes: {
            sessions: [
              historicalSession,
              {
                starts_at: "2045-01-01T08:15:00.000Z",
                ends_at: "2045-01-01T09:00:00Z",
              },
            ],
          },
        },
      }),
    ),
  );
});
it("allows an elapsed proposed time to be corrected when the confirmed session is still in the future", async () => {
  const current = data[0];
  current.shared_schedule_only = true;
  current.schedule_editable = true;
  current.original.course_run_id = "ed000000-0000-4000-8000-000000000013";
  current.proposed.course_run_id = current.original.course_run_id;
  current.proposed.sessions = [
    { starts_at: "2001-01-01T08:00:00Z", ends_at: "2001-01-01T09:00:00Z" },
  ];
  await i18n.changeLanguage("en");
  mount();
  const user = userEvent.setup();
  await user.click(await screen.findByRole("button", { name: "Edit draft" }));
  expect(
    screen.queryByText(/Sessions already started/),
  ).not.toBeInTheDocument();
  expect(screen.getByLabelText("Start 1")).not.toHaveAttribute("readonly");
  fireEvent.change(screen.getByLabelText("Start 1"), {
    target: { value: "2045-01-01T09:15" },
  });
  fireEvent.change(screen.getByLabelText("Finish 1"), {
    target: { value: "2045-01-01T10:15" },
  });
  await user.click(screen.getByRole("button", { name: "Save draft online" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_id: id,
        p_expected_version: 1,
        p_payload: {
          reason: current.reason,
          changes: {
            sessions: [
              {
                starts_at: "2045-01-01T08:15:00.000Z",
                ends_at: "2045-01-01T09:15:00.000Z",
              },
            ],
          },
        },
      }),
    ),
  );
});
it("displays group progress and waits for every required approval before offering application", async () => {
  data[0] = {
    ...data[0],
    status: "accepted",
    can_edit: false,
    can_submit: false,
    shared_schedule_only: true,
    shared_schedule: { required: 2, accepted: 1, state: "awaiting_consent" },
  };
  mount();
  expect(await screen.findByText(/1 von 2 Aufträgen bestätigt/)).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Angenommene Änderung anwenden" }),
  ).toBeNull();
  data[0] = {
    ...data[0],
    can_apply: true,
    shared_schedule: { required: 2, accepted: 2, state: "ready" },
  };
  await act(async () => {
    await i18n.changeLanguage("en");
    await clients
      .at(-1)!
      .invalidateQueries({ queryKey: ["assignment-changes"] });
  });
  expect(await screen.findByText(/2 of 2 assignments approved/)).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Apply accepted amendment" }),
  ).toBeVisible();
});
it.each([false, true])(
  "uses the selected assignment's exact instants after switching (refresh: %s)",
  async (refresh) => {
    candidates[0].customer_view = true;
    const secondClaim = "ed000000-0000-4000-8000-000000000013";
    const sessions = [
      {
        starts_at: "2044-12-31T23:00:11.123Z",
        ends_at: "2045-01-01T00:00:22.456Z",
      },
    ];
    candidates.push({
      ...candidates[0],
      claim_id: secondClaim,
      title: "Fictional Brisbane course",
      time_zone: "Australia/Brisbane",
      current: {
        ...source(),
        claim_id: secondClaim,
        time_zone: "Australia/Brisbane",
        sessions,
      },
    });
    mount("/changes");
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
    );

    // The selected course shows identical wall times but has different instants.
    expect(screen.getByLabelText("Beginn 1")).toHaveValue("2045-01-01T09:00");
    await user.selectOptions(
      screen.getByLabelText("Bestätigter Auftrag"),
      secondClaim,
    );
    expect(screen.getByLabelText("Beginn 1")).toHaveValue("2045-01-01T09:00");
    await user.type(
      screen.getByLabelText("Begründung"),
      "Fictional scope change",
    );

    if (refresh) {
      candidates[1].current = {
        ...candidates[1].current,
        ...source(),
        claim_id: secondClaim,
      };
      await act(() =>
        clients
          .at(-1)!
          .invalidateQueries({ queryKey: ["changeable-assignments"] }),
      );
      expect(screen.getByLabelText("Begründung")).toHaveValue(
        "Fictional scope change",
      );
      fireEvent.change(screen.getByLabelText("Beginn 1"), {
        target: { value: "2045-01-01T09:15" },
      });
    }

    await user.click(
      screen.getByRole("button", { name: "Entwurf online speichern" }),
    );
    await waitFor(() =>
      expect(state.rpc).toHaveBeenCalledWith(
        "save_assignment_change",
        expect.objectContaining({
          p_claim_id: secondClaim,
          p_payload: expect.objectContaining({
            changes: expect.objectContaining({
              sessions: [
                {
                  ...sessions[0],
                  starts_at: refresh
                    ? "2044-12-31T23:15:00.000Z"
                    : sessions[0].starts_at,
                },
              ],
            }),
          }),
        }),
      ),
    );
  },
);
it("retains precise times of the remaining row after removing an earlier session", async () => {
  const remaining = {
    starts_at: "2045-01-02T08:00:11.123Z",
    ends_at: "2045-01-02T09:00:22.456Z",
  };
  candidates[0].customer_view = true;
  candidates[0].current.sessions.push(remaining);
  mount("/changes");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  await user.click(
    screen.getAllByRole("button", { name: "Termin entfernen" })[0],
  );
  expect(screen.getByLabelText("Beginn 1")).toHaveValue("2045-01-02T09:00");
  await user.click(screen.getByRole("button", { name: "Termin hinzufügen" }));
  fireEvent.change(screen.getByLabelText("Beginn 2"), {
    target: { value: "2045-01-03T09:00" },
  });
  fireEvent.change(screen.getByLabelText("Ende 2"), {
    target: { value: "2045-01-03T10:00" },
  });
  await user.type(
    screen.getByLabelText("Begründung"),
    "Fictional session replacement",
  );
  await user.click(
    screen.getByRole("button", { name: "Entwurf online speichern" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_claim_id: claim,
        p_payload: expect.objectContaining({
          changes: expect.objectContaining({
            sessions: [
              remaining,
              {
                starts_at: "2045-01-03T08:00:00.000Z",
                ends_at: "2045-01-03T09:00:00.000Z",
              },
            ],
          }),
        }),
      }),
    ),
  );
});
it("requires an explicit available assignment after following an obsolete deep link", async () => {
  mount("/changes?claim=ed000000-0000-4000-8000-000000000099");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  expect(screen.getByLabelText("Bestätigter Auftrag")).toHaveValue("");
  expect(
    screen.getByRole("button", { name: "Entwurf online speichern" }),
  ).toBeDisabled();
  expect(
    screen.getByLabelText("Bestätigter Auftrag"),
  ).toHaveAccessibleDescription(
    /Der ursprünglich ausgewählte Auftrag ist für Änderungen nicht verfügbar/,
  );
  await act(() => i18n.changeLanguage("en"));
  await user.selectOptions(
    screen.getByLabelText("Confirmed assignment"),
    claim,
  );
  expect(
    screen.getByLabelText("Confirmed assignment"),
  ).not.toHaveAccessibleDescription();
  await user.type(
    screen.getByLabelText("Reason"),
    "Fictional valid assignment",
  );
  await user.click(screen.getByRole("button", { name: "Save draft online" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({ p_claim_id: claim }),
    ),
  );
  expect(
    state.rpc.mock.calls.filter(([name]) => name === "save_assignment_change"),
  ).toHaveLength(1);
});
it("retains the same request UUID when an unchanged draft submission has an uncertain response", async () => {
  mount("/changes");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  await user.type(
    screen.getByLabelText("Begründung"),
    "Fictional retry reason",
  );
  const normal = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, args) =>
    name === "save_assignment_change"
      ? response(null, { message: "network uncertain" })
      : normal(name, args),
  );
  await user.click(
    screen.getByRole("button", { name: "Entwurf online speichern" }),
  );
  await screen.findByText(/Die Änderung wurde nicht bestätigt/);
  await user.click(
    screen.getByRole("button", { name: "Entwurf online speichern" }),
  );
  await waitFor(() =>
    expect(
      state.rpc.mock.calls.filter(
        ([name]) => name === "save_assignment_change",
      ),
    ).toHaveLength(2),
  );
  const writes = state.rpc.mock.calls.filter(
    ([name]) => name === "save_assignment_change",
  );
  expect(writes[0][1].p_request_id).toBe(writes[1][1].p_request_id);
});
it("keeps dates, terms and fees fixed in a new individual proposal", async () => {
  candidates[0].commissioned = true;
  const user = userEvent.setup();
  mount("/changes");
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  expect(
    screen.queryByLabelText("Vergütung pro Einheit"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByLabelText("Auftragsbedingungen"),
  ).not.toBeInTheDocument();
  expect(screen.queryByLabelText("Beginn 1")).not.toBeInTheDocument();
  await user.type(
    screen.getByLabelText("Begründung"),
    "Fictional updated scope request",
  );
  await user.click(
    screen.getByRole("button", { name: "Entwurf online speichern" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          changes: {
            scope: source().scope,
            location: source().location,
            cancel: false,
          },
        }),
      }),
    ),
  );
});
it("customer proposals expose and submit only operational values without invented private terms", async () => {
  candidates[0] = {
    ...candidates[0],
    commissioned: true,
    can_price: false,
    customer_view: true,
    current: {
      ...source(),
      amount: null,
      total_amount: null,
      currency: null,
      rate_unit: null,
      terms: null,
    },
  };
  mount("/changes");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Änderungsantrag erstellen" }),
  );
  expect(
    screen.queryByLabelText("Auftragsbedingungen"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByLabelText("Vergütung pro Einheit"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("checkbox", {
      name: "Vollständigen Auftrag stornieren",
    }),
  ).not.toBeInTheDocument();
  await user.type(
    screen.getByLabelText("Begründung"),
    "Fictional company request reason",
  );
  await user.click(
    screen.getByRole("button", { name: "Entwurf online speichern" }),
  );
  await waitFor(() =>
    expect(
      state.rpc.mock.calls.some(([name]) => name === "save_assignment_change"),
    ).toBe(true),
  );
  const payload = state.rpc.mock.calls.find(
    ([name]) => name === "save_assignment_change",
  )![1].p_payload;
  expect(Object.keys(payload.changes).sort()).toEqual([
    "location",
    "scope",
    "sessions",
  ]);
});
it("customer comparison hides commercial rows and cannot self-approve or apply in English", async () => {
  data[0] = {
    ...request(),
    customer_view: true,
    requested_by_customer: true,
    can_price: false,
    original: {
      ...source(),
      amount: null,
      total_amount: null,
      currency: null,
      rate_unit: null,
      terms: null,
    },
    proposed: {
      ...source(),
      amount: null,
      total_amount: null,
      currency: null,
      rate_unit: null,
      terms: null,
    },
    can_respond: false,
    can_apply: false,
  };
  await i18n.changeLanguage("en");
  mount();
  await screen.findByRole("heading", { name: "Version comparison" });
  expect(
    screen.queryByRole("rowheader", { name: "Assignment terms" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("rowheader", { name: "Total compensation" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Accept this amendment" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Apply accepted amendment" }),
  ).not.toBeInTheDocument();
});
it("offline mutation controls are disabled and denied refresh clears the retained comparison", async () => {
  state.online = false;
  mount();
  await screen.findByRole("heading", { name: "Versionsvergleich" });
  expect(
    screen.getByRole("button", { name: "Zur Zustimmung einreichen" }),
  ).toBeDisabled();
  expect(screen.getByText(/Offline: Änderungen/)).toBeVisible();
  state.online = true;
  state.rpc.mockReturnValue(
    response(null, { code: "42501", message: "revoked" }),
  );
  await act(async () => {
    await clients[0].invalidateQueries({ queryKey: ["assignment-changes"] });
  });
  await waitFor(() =>
    expect(
      screen.queryByRole("heading", { name: "Versionsvergleich" }),
    ).not.toBeInTheDocument(),
  );
});

it("requires reviewed-version confirmation before coordinating a company request", async () => {
  await i18n.changeLanguage("en");
  data = [
    {
      ...request(),
      status: "submitted",
      version: 2,
      shared_schedule_only: true,
      requested_by_customer: true,
      awaiting_coordination: true,
      can_coordinate: true,
      can_apply: false,
      can_edit: false,
      can_respond: false,
      can_submit: false,
    },
  ];
  const user = userEvent.setup();
  mount();
  expect(
    await screen.findByText("Management is reviewing the proposed dates."),
  ).toBeVisible();
  const coordinate = screen.getByRole("button", { name: "Request consent" });
  expect(coordinate).toBeDisabled();
  expect(
    screen.queryByRole("button", { name: "Accept this amendment" }),
  ).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("checkbox", {
      name: /I have reviewed the company request/,
    }),
  );
  await user.click(coordinate);
  expect(state.rpc).toHaveBeenCalledWith("assignment_change_action", {
    p_id: id,
    p_action: "coordinate",
    p_expected_version: 2,
    p_note: "",
    p_request_id: expect.any(String),
  });
});

it("shows pending withdrawals, then separates completed amendments and the exact job-linked history", async () => {
  const pending = {
    id: crypto.randomUUID(),
    claim_id: claim,
    job_id: job,
    job_title: "Fictional withdrawal job",
    lecturer_name: "Fictional lecturer",
    status: "pending",
    created_at: "2026-11-17T01:00:00Z",
    resolved_at: null,
    can_review: true,
  };
  withdrawalRows = [
    pending,
    {
      ...pending,
      id: crypto.randomUUID(),
      status: "approved",
      can_review: false,
      job_title: "Fictional closed withdrawal",
    },
  ];
  const cancelledClaim = crypto.randomUUID();
  data.push({
    ...request(),
    id: crypto.randomUUID(),
    claim_id: cancelledClaim,
    status: "applied",
    original: { ...source(), title: "Fictional applied amendment" },
    proposed: { ...source(), cancel: true },
  });
  caseEvents = [
    {
      id: crypto.randomUUID(),
      claim_id: cancelledClaim,
      event_type: "cancelled",
      created_at: "2026-11-17T01:00:00Z",
      job_claims: {
        job_id: job,
        jobs: {
          title: "Fictional duplicate applied cancellation",
          time_zone: "Europe/Berlin",
        },
      },
    },
    {
      id: crypto.randomUUID(),
      claim_id: claim,
      event_type: "cancelled",
      created_at: "2026-11-17T01:00:00Z",
      job_claims: {
        job_id: job,
        jobs: {
          title: "Fictional duplicate cancellation",
          time_zone: "Europe/Berlin",
        },
      },
    },
    {
      id: crypto.randomUUID(),
      claim_id: claim,
      event_type: "emergency_day_released",
      created_at: "2026-11-17T01:00:00Z",
      job_claims: {
        job_id: job,
        jobs: { title: "Fictional teaching cover", time_zone: "Europe/Berlin" },
      },
    },
  ];
  mount("/changes");
  expect(
    await screen.findByRole("link", { name: "Rücktritt am Auftrag prüfen" }),
  ).toHaveAttribute("href", `/jobs/${job}`);
  expect(
    screen.queryByText("Fictional closed withdrawal"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByText("Fictional applied amendment"),
  ).not.toBeInTheDocument();
  expect(state.from).not.toHaveBeenCalledWith("claim_events");
  await userEvent.click(screen.getByRole("button", { name: "Verlauf" }));
  expect(
    await screen.findByRole("link", { name: "Fictional teaching cover" }),
  ).toHaveAttribute("href", `/jobs/${job}`);
  expect(
    screen.getByRole("link", { name: "Fictional closed withdrawal" }),
  ).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Fictional applied amendment" }),
  ).toBeVisible();
  expect(
    screen.queryByText("Fictional duplicate applied cancellation"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByText("Fictional duplicate cancellation"),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByText("Fictional withdrawal job"),
  ).not.toBeInTheDocument();
});

it("loads older withdrawal decisions in the selected history without fetching the pending queue again", async () => {
  const newest = {
    id: crypto.randomUUID(),
    claim_id: claim,
    job_id: job,
    job_title: "Fictional latest withdrawal decision",
    lecturer_name: "Fictional lecturer",
    status: "rejected",
    created_at: "2026-11-17T01:00:00Z",
    resolved_at: "2026-11-19T01:00:00Z",
    can_review: false,
  };
  const older = {
    ...newest,
    id: crypto.randomUUID(),
    job_title: "Fictional older withdrawal decision",
    resolved_at: "2026-11-18T01:00:00Z",
  };
  const normal = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name, args) => {
    if (name !== "assignment_withdrawal_cases" || !args?.p_history)
      return normal(name, args);
    return response(
      args.p_after_id
        ? { items: [older], next_cursor: null }
        : {
            items: [newest],
            next_cursor: { at: newest.resolved_at, id: newest.id },
          },
    );
  });
  mount("/changes");
  await screen.findByRole("heading", { name: "Rücktritte zur Prüfung" });
  await userEvent.click(screen.getByRole("button", { name: "Verlauf" }));
  expect(
    await screen.findByRole("link", { name: newest.job_title }),
  ).toBeVisible();
  expect(screen.queryByRole("link", { name: older.job_title })).toBeNull();
  await userEvent.click(
    screen.getByRole("button", { name: "Weitere Rücktritte laden" }),
  );
  expect(
    await screen.findByRole("link", { name: older.job_title }),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: newest.job_title })).toBeVisible();
  expect(
    state.rpc.mock.calls.filter(
      ([name]) => name === "assignment_withdrawal_cases",
    ),
  ).toEqual([
    ["assignment_withdrawal_cases", { p_history: false }],
    ["assignment_withdrawal_cases", { p_history: true }],
    [
      "assignment_withdrawal_cases",
      {
        p_history: true,
        p_after_at: newest.resolved_at,
        p_after_id: newest.id,
      },
    ],
  ]);
  expect(state.rpc).not.toHaveBeenCalledWith("assignment_withdrawals", {
    p_job_id: null,
  });
});

it("opens an explicit cancellation draft from the same request desk", async () => {
  mount("/changes");
  await userEvent.click(
    await screen.findByRole("button", { name: "Stornierung beantragen" }),
  );
  const dialog = screen.getByRole("dialog", { name: "Stornierung beantragen" });
  expect(
    within(dialog).getByRole("checkbox", {
      name: "Vollständigen Auftrag stornieren",
    }),
  ).toBeChecked();
  expect(
    state.rpc.mock.calls.some(([name]) => name === "save_assignment_change"),
  ).toBe(false);
});

const retiredSession = {
  session_id: "ed000000-0000-4000-8000-000000000022",
  starts_at: "2045-01-02T13:00:00Z",
  ends_at: "2045-01-02T14:00:00Z",
};
const sameDaySession = {
  session_id: "ed000000-0000-4000-8000-000000000023",
  starts_at: "2045-01-02T08:00:00Z",
  ends_at: "2045-01-02T09:00:00Z",
};

function retirementRequest(): AssignmentChange {
  const original = {
    ...source(),
    sessions: [sameDaySession, retiredSession],
  };
  return {
    ...request(),
    original,
    proposed: { ...original, sessions: [sameDaySession], total_amount: 137.25 },
    retire_session_id: retiredSession.session_id,
    retired_session: retiredSession,
  };
}

it("keeps a job link scoped and saves only the chosen exact session with the server's fee preview", async () => {
  const user = userEvent.setup();
  const initial = candidates[0];
  candidates = [
    {
      ...initial,
      current: retirementRequest().original,
      retirement_candidates: [
        { ...sameDaySession, proposed_total_amount: 145 },
        { ...retiredSession, proposed_total_amount: 137.25 },
      ],
    },
    {
      ...initial,
      current: { ...initial.current, job_id: crypto.randomUUID() },
      claim_id: crypto.randomUUID(),
      title: "Fictional unrelated assignment",
    },
    {
      ...initial,
      claim_id: crypto.randomUUID(),
      title: "Fictional second assignment",
      lecturer_name: "Another lecturer",
    },
  ];
  mount(`/changes?job=${job}&new=1`);
  const dialog = within(await screen.findByRole("dialog"));
  const assignment = await dialog.findByRole("combobox", {
    name: "Bestätigter Auftrag",
  });
  expect(within(assignment).getAllByRole("option")).toHaveLength(2);
  expect(
    dialog.queryByText(/Fictional unrelated assignment/),
  ).not.toBeInTheDocument();
  const mode = await dialog.findByRole("combobox", {
    name: "Art der Änderung",
  });
  await user.selectOptions(mode, "retire");
  expect(
    dialog.queryByLabelText("Vollständigen Auftrag stornieren"),
  ).not.toBeInTheDocument();
  const save = dialog.getByRole("button", { name: "Entwurf online speichern" });
  expect(save).toBeDisabled();
  const session = dialog.getByRole("combobox", {
    name: "Zu streichender Unterrichtstermin",
  });
  await user.selectOptions(session, retiredSession.session_id);
  expect(
    within(session).getByRole("option", { selected: true }),
  ).toHaveTextContent(/14:00.*15:00/);
  expect(dialog.getByText(/100,00\s*€ · Pro Tag/)).toBeVisible();
  expect(dialog.getByText(/200,00\s*€/)).toBeVisible();
  expect(dialog.getByText(/137,25\s*€/)).toBeVisible();
  await user.type(
    dialog.getByLabelText("Begründung"),
    "Fictional retirement request",
  );
  await user.click(save);
  await waitFor(() => {
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_claim_id: claim,
        p_payload: {
          reason: "Fictional retirement request",
          changes: { retire_session_id: retiredSession.session_id },
        },
      }),
    );
  });
});

it("keeps locked removals disabled and does not fall back from an unavailable job", async () => {
  candidates[0].retirement_candidates = [];
  const unavailable = mount(`/changes?job=${crypto.randomUUID()}&new=1`);
  expect(
    await screen.findByText(/ursprünglich ausgewählte Auftrag/),
  ).toBeVisible();
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "Änderungsantrag erstellen" }),
  ).toBeDisabled();
  unavailable.unmount();
  mount(`/changes?job=${job}&new=1`);
  const mode = await screen.findByRole("combobox", {
    name: "Art der Änderung",
  });
  expect(
    within(mode).getByRole("option", {
      name: "Einzelnen zukünftigen Termin streichen",
    }),
  ).toBeDisabled();
  expect(screen.getByText(/aktuell kein einzelner Termin/)).toBeVisible();
});

it("keeps exact shared retirement amounts visible to the lecturer and requires explicit consent", async () => {
  const user = userEvent.setup();
  data = [
    {
      ...retirementRequest(),
      shared_schedule_only: true,
      status: "awaiting_response",
      can_edit: false,
      can_submit: false,
      can_respond: true,
    },
  ];
  mount();
  expect(
    await screen.findByText("Zu streichender Unterrichtstermin"),
  ).toBeVisible();
  const comparison = within(
    screen.getByRole("region", { name: "Versionsvergleich" }),
  );
  expect(comparison.getByText(/200,00\s*€/)).toBeVisible();
  expect(comparison.getByText(/137,25\s*€/)).toBeVisible();
  expect(comparison.getAllByText("Pro Tag")).toHaveLength(2);
  expect(
    screen.queryByText("Direkte Verwaltungskorrektur"),
  ).not.toBeInTheDocument();
  const accept = screen.getByRole("button", {
    name: "Dieser Änderung zustimmen",
  });
  expect(accept).toBeDisabled();
  await user.click(
    screen.getByRole("checkbox", { name: /dieser Version geprüft/ }),
  );
  expect(accept).toBeEnabled();
});

it("applies a permitted management correction using the reviewed version and a separate reason", async () => {
  const user = userEvent.setup();
  data = [
    { ...retirementRequest(), version: 3, can_apply_direct_correction: true },
  ];
  mount();
  expect(
    await screen.findByRole("heading", {
      name: "Einzelnen zukünftigen Termin streichen",
    }),
  ).toBeVisible();
  const submit = screen.getByRole("button", {
    name: "Zur Zustimmung einreichen",
  });
  expect(submit).toBeDisabled();
  await user.click(
    screen.getByText("Direkte Verwaltungskorrektur", { exact: true }),
  );
  const apply = screen.getByRole("button", {
    name: "Korrektur direkt anwenden",
  });
  const reason = screen.getByLabelText("Begründung für die direkte Korrektur");
  expect(apply).toBeDisabled();
  await user.type(reason, "Fictional date correction");
  expect(apply).toBeDisabled();
  await user.click(
    screen.getByRole("checkbox", {
      name: /den bisherigen und den vorgeschlagenen Stand geprüft/,
    }),
  );
  await user.click(apply);
  expect(state.rpc).toHaveBeenCalledWith(
    "assignment_change_action",
    expect.objectContaining({
      p_id: id,
      p_action: "apply_direct_correction",
      p_expected_version: 3,
      p_note: "Fictional date correction",
    }),
  );
  expect(state.rpc).not.toHaveBeenCalledWith(
    "assignment_change_action",
    expect.objectContaining({ p_action: "accept" }),
  );
});

it.each([
  { unit: "fixed_total", rate: null, total: "180,50", expectedRate: 180.5 },
  { unit: "per_hour", rate: "75,50", total: "151,00", expectedRate: 75.5 },
] as const)(
  "keeps $unit and currency configured when saving a distinct fee correction",
  async ({ unit, rate, total, expectedRate }) => {
    const user = userEvent.setup();
    candidates[0] = {
      ...candidates[0],
      can_direct_fee_correct: true,
      current: { ...source(), rate_unit: unit },
    };
    mount(`/changes?claim=${claim}&new=1`);
    const mode = await screen.findByRole("combobox", {
      name: "Art der Änderung",
    });
    await user.selectOptions(mode, "fee");
    const dialog = within(screen.getByRole("dialog"));
    const rateInput = dialog.queryByLabelText("Vorgeschlagener Satz");
    if (rate === null) {
      expect(rateInput).not.toBeInTheDocument();
    } else {
      await user.clear(rateInput!);
      await user.type(rateInput!, rate);
    }
    const totalInput = dialog.getByLabelText("Vorgeschlagene Gesamtvergütung");
    await user.clear(totalInput);
    await user.type(totalInput, total);
    expect(dialog.getByText(/200,00\s*€/)).toBeVisible();
    await user.type(
      dialog.getByLabelText("Begründung"),
      "Fictional rate correction",
    );
    await user.click(dialog.getByRole("button", { name: "Korrektur prüfen" }));
    await waitFor(() => {
      expect(state.rpc).toHaveBeenCalledWith(
        "save_assignment_change",
        expect.objectContaining({
          p_payload: {
            reason: "Fictional rate correction",
            changes: {
              direct_fee_correction: true,
              amount: expectedRate,
              total_amount: Number(total.replace(",", ".")),
            },
          },
        }),
      );
    });
  },
);

it("keeps a fee-only draft out of ordinary lecturer approval and labels direct application in history", async () => {
  const fee = {
    ...request(),
    direct_fee_correction: true,
    can_apply_direct_correction: true,
  };
  data = [fee];
  const editor = mount();
  expect(await screen.findByText("Direkte Verwaltungskorrektur")).toBeVisible();
  expect(
    screen.getByLabelText("Begründung für die direkte Korrektur"),
  ).toHaveValue(fee.reason);
  expect(screen.queryByText("Zustimmung Dozent:in:")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Zur Zustimmung einreichen" }),
  ).not.toBeInTheDocument();
  editor.unmount();
  data = [
    {
      ...fee,
      can_apply_direct_correction: false,
      applied_as_correction: true,
      status: "applied",
    },
  ];
  mount();
  expect(
    await screen.findByText("Als Verwaltungskorrektur angewendet."),
  ).toBeVisible();
  expect(screen.queryByText("Zustimmung Dozent:in:")).not.toBeInTheDocument();
});

it("saves exact dates after switching from a cancellation proposal to a standalone correction", async () => {
  const user = userEvent.setup();
  candidates[0].can_direct_schedule_correct = true;
  mount(`/changes?claim=${claim}&new=1`);
  const mode = await screen.findByRole("combobox", {
    name: "Art der Änderung",
  });
  await user.click(screen.getByLabelText("Vollständigen Auftrag stornieren"));
  await user.selectOptions(mode, "schedule");
  const dialog = within(screen.getByRole("dialog"));
  expect(
    dialog.queryByRole("button", { name: "Termin hinzufügen" }),
  ).not.toBeInTheDocument();
  expect(
    dialog.queryByRole("button", { name: "Termin entfernen" }),
  ).not.toBeInTheDocument();
  expect(
    dialog.queryByLabelText("Vollständigen Auftrag stornieren"),
  ).not.toBeInTheDocument();
  fireEvent.change(dialog.getByLabelText("Beginn 1"), {
    target: { value: "2045-01-01T10:15" },
  });
  fireEvent.change(dialog.getByLabelText("Ende 1"), {
    target: { value: "2045-01-01T11:15" },
  });
  await user.type(
    dialog.getByLabelText("Begründung"),
    "Fictional start time correction",
  );
  await user.click(dialog.getByRole("button", { name: "Korrektur prüfen" }));
  await waitFor(() => {
    expect(state.rpc).toHaveBeenCalledWith(
      "save_assignment_change",
      expect.objectContaining({
        p_payload: {
          reason: "Fictional start time correction",
          changes: {
            direct_schedule_correction: true,
            sessions: [
              {
                starts_at: "2045-01-01T09:15:00.000Z",
                ends_at: "2045-01-01T10:15:00.000Z",
              },
            ],
          },
        },
      }),
    );
  });
});

it("shows the reviewed company changes and approved timeline without private lecturer terms", async () => {
  await i18n.changeLanguage("en");
  data = [
    {
      ...request(),
      status: "applied",
      review_mode: "management",
      customer_view: true,
      can_review: false,
      can_edit: false,
      can_submit: false,
      proposed: { ...source(), title: "Revised company course" },
      customer_price: {
        original: {
          amount: 140,
          total_amount: 140,
          currency: "EUR",
          rate_unit: "fixed_total",
        },
        proposed: {
          amount: 180,
          total_amount: 180,
          currency: "EUR",
          rate_unit: "fixed_total",
        },
      },
      events: [
        {
          action: "approved",
          actor_name: "Example reviewer",
          note: "Approved as requested.",
          created_at: "2026-11-16T01:00:00Z",
        },
      ],
    },
  ];
  mount();
  const table = await screen.findByRole("table");
  expect(
    within(table).getByRole("row", {
      name: /Assignment title.*Revised company course/,
    }),
  ).toBeVisible();
  expect(
    within(table).getByRole("row", { name: /Company assignment price/ }),
  ).toHaveTextContent("€140.00");
  expect(within(table).queryByText("Fictional original terms")).toBeNull();
  expect(screen.getByText("Approved and applied by management")).toBeVisible();
  expect(screen.getByText("Approved as requested.")).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Approve and apply" }),
  ).toBeNull();
});

it("opens only the company request for the linked job and rejects a conflicting claim link", async () => {
  const unrelatedJob = crypto.randomUUID();
  const unrelatedClaim = crypto.randomUUID();
  const companyCandidate = {
    ...candidates[0],
    customer_view: true,
    company_change_editable: true,
    company_source_version: 3,
  };
  candidates = [
    companyCandidate,
    {
      ...companyCandidate,
      claim_id: unrelatedClaim,
      title: "Another company assignment",
      current: { ...companyCandidate.current, job_id: unrelatedJob },
    },
  ];
  const linked = mount(`/changes?job=${job}&new=1`);
  const dialog = within(
    await screen.findByRole("dialog", {
      name: "Änderung für Auftrag beantragen",
    }),
  );
  expect(dialog.getByText(companyCandidate.title)).toBeVisible();
  expect(dialog.queryByText("Another company assignment")).toBeNull();
  expect(dialog.queryByText("Art der Änderung")).toBeNull();

  linked.unmount();
  mount(`/changes?job=${job}&claim=${unrelatedClaim}&new=1`);
  expect(
    await screen.findByText(/ursprünglich ausgewählte Auftrag/),
  ).toBeVisible();
  expect(screen.queryByRole("dialog")).toBeNull();
});
