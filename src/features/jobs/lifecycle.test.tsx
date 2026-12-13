/**
 * Regressions for versioned administration, confirmed cancellation and stable request IDs.
 * Controlled SDK responses do not replace real transaction/permission checks.
 */
import { afterEach, expect, it, vi } from "vitest";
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
import { MemoryRouter, useLocation } from "react-router-dom";
import i18n from "../../lib/i18n";
import { JobLifecyclePanel } from "./lifecycle";
import type { JobLifecycle } from "./lifecycle-api";
import type { Job } from "../../lib/types";

const state = vi.hoisted(() => ({ rpc: vi.fn(), online: true }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "actor" } } }),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw new Error("offline");
  },
}));
const clients: QueryClient[] = [];
afterEach(async () => {
  cleanup();
  clients.splice(0).forEach((c) => c.clear());
  vi.clearAllMocks();
  state.online = true;
  await i18n.changeLanguage("de");
});
const job: Job = {
  id: "job",
  title: "Fictional lifecycle offer",
  description: "Fictional description",
  customer_name: "Fictional academy",
  delivery_type: "online",
  location: "",
  time_zone: "Europe/Berlin",
  status: "published",
  amount: 100,
  total_amount: 200,
  currency: "EUR",
  rate_unit: "per_day",
  terms: "Exact original terms",
  terms_version: 1,
  requires_contract: false,
  claim_deadline: null,
  job_sessions: [
    {
      id: "session",
      job_id: "job",
      starts_at: "2039-01-01T08:00:00Z",
      ends_at: "2039-01-01T09:00:00Z",
    },
  ],
  job_requirements: [],
};
const empty: JobLifecycle = {
  version: 1,
  can_manage: true,
  can_edit: true,
  can_duplicate: true,
  claims: [],
};
const assigned: JobLifecycle = {
  version: 2,
  can_manage: true,
  can_edit: false,
  can_duplicate: false,
  claims: [
    {
      id: "claim",
      lecturer_id: "other-lecturer",
      lecturer_name: "Fictional lecturer",
      status: "confirmed",
      can_cancel: true,
      created_at: "2026-01-01T12:00Z",
      sessions: [
        {
          starts_at: "2039-01-01T08:00Z",
          ends_at: "2039-01-01T09:00Z",
          released_at: null,
        },
      ],
      events: [
        { type: "confirmed", created_at: "2026-01-01T12:00Z", reason: null },
      ],
    },
  ],
};

/** Configure the reviewed lifecycle state and targeted SDK mutation responses. */
function mock(
  meta: JobLifecycle,
  write: (
    name: string,
    args: Record<string, unknown>,
  ) => { data?: unknown; error?: unknown } = () => ({ data: "job" }),
  subject: Job = job,
) {
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      const response =
        name === "job_lifecycle"
          ? { data: structuredClone(meta), error: null }
          : name === "job_publication_plan"
            ? {
                data: {
                  version: meta.version,
                  time_zone: subject.time_zone,
                  can_schedule: subject.status === "draft",
                  state: null,
                  audience: null,
                  opens_at: null,
                  selection_ends_at: null,
                  invitees: [],
                },
              }
            : name === "job_matching_requirements"
              ? {
                  data: {
                    version: meta.version,
                    can_edit: subject.status === "draft",
                    qualification_topics: [],
                    document_evidence_required: false,
                    teaching_languages: [],
                  },
                }
              : write(name, args);
      const promise = Promise.resolve({ error: null, ...response });
      return Object.assign(promise, { abortSignal: () => promise });
    },
  );
}

/** Expose the actual router location after a confirmed lifecycle action. */
function CurrentLocation() {
  const location = useLocation();
  return <output aria-label="route">{location.pathname}</output>;
}

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(
  meta = empty,
  write?: Parameters<typeof mock>[1],
  subject = job,
  editButtonTarget?: HTMLElement,
) {
  mock(meta, write, subject);
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  clients.push(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={["/jobs/job"]}>
        <JobLifecyclePanel job={subject} editButtonTarget={editButtonTarget} />
        <CurrentLocation />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("closes an awarded job editor and keeps assignment-specific changes out of the workflow", async () => {
  const target = document.createElement("div");
  document.body.append(target);
  try {
    setup({ ...assigned, can_edit_metadata: true }, undefined, job, target);
    const opener = await within(target).findByRole("button");
    const user = userEvent.setup();
    await user.click(opener);
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText(/Termine sind bereits/)).toBeVisible();
    expect(
      within(dialog).queryByRole("link", { name: /Honorar.*ändern/ }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    expect(dialog).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
    expect(state.rpc).not.toHaveBeenCalledWith(
      "changeable_assignments",
      expect.anything(),
    );
  } finally {
    target.remove();
  }
});

it("keeps legacy assignments readable without advertising slots, duplicate prices or individual dates", async () => {
  setup({
    ...assigned,
    capacity: 3,
    max_net_budget: 219.03,
    gross_budget: 319,
    partial_replaceable_claim_ids: ["claim"],
  });
  const panel = await screen.findByRole("region", {
    name: "Zuweisung und Auftragsverlauf",
  });
  const view = within(panel);
  expect(
    view.getByRole("heading", { name: "Besetzungsverlauf" }),
  ).toBeVisible();
  expect(view.getByText("Bestätigt")).toBeVisible();
  expect(
    view.queryByText(/Maximal|zur Übernahme offen|Termin anzeigen/),
  ).not.toBeInTheDocument();
  expect(
    view.queryByRole("button", { name: /Einzelne Termine vertreten/ }),
  ).not.toBeInTheDocument();
});
it("keeps assignment actions visible and removes unused publication options from staffing", async () => {
  await i18n.changeLanguage("en");
  setup({
    ...assigned,
    can_duplicate: true,
    replaceable_claim_ids: ["claim"],
  });
  const panel = await screen.findByRole("region", {
    name: "Assignment and offer history",
  });
  const view = within(panel);
  for (const name of [
    "Replace lecturer",
    "Cancel assignment",
    "Duplicate as draft",
  ]) {
    const action = await view.findByRole("button", { name });
    expect(action).toBeVisible();
    expect(action.closest("details")).toBeNull();
  }

  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("job_matching_requirements", {
      p_job_id: job.id,
    }),
  );
  expect(view.queryByText("Teaching guidance")).not.toBeInTheDocument();
  expect(
    view.queryByRole("heading", { name: "Staffing" }),
  ).not.toBeInTheDocument();
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("job_publication_plan", {
      p_job_id: job.id,
    }),
  );
  expect(view.queryByText("Publication options")).not.toBeInTheDocument();
});
it("keeps optional publication planning beside the draft's offer actions", async () => {
  await i18n.changeLanguage("en");
  setup(empty, undefined, { ...job, status: "draft" });
  const options = await screen.findByText("Publication options", {
    selector: "summary",
  });
  expect(options).toBeVisible();
  expect(
    within(options.closest("section")!).getByRole("heading", {
      name: "Offer actions",
    }),
  ).toBeVisible();
});
it("confirms a reopened draft publication explicitly with the reviewed version", async () => {
  await i18n.changeLanguage("en");
  setup({ ...empty, version: 7 }, undefined, { ...job, status: "draft" });
  const user = userEvent.setup();
  const review = await screen.findByRole("button", {
    name: "Review publication",
  });
  await user.click(review);
  const dialog = screen.getByRole("dialog", { name: "Review publication" });
  expect(within(dialog).getByText(job.title)).toBeVisible();
  expect(
    state.rpc.mock.calls.some(([name]) => name === "manage_job_offer"),
  ).toBe(false);

  await user.keyboard("{Escape}");
  expect(dialog).not.toBeInTheDocument();
  expect(review).toHaveFocus();
  expect(
    state.rpc.mock.calls.some(([name]) => name === "manage_job_offer"),
  ).toBe(false);

  await user.click(review);
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", { name: "Publish" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_job_id: job.id,
        p_action: "published",
        p_expected_version: 7,
      }),
    ),
  );
});

it("requires reviewing the latest draft after another edit changes its version", async () => {
  await i18n.changeLanguage("en");
  const client = setup(empty, undefined, { ...job, status: "draft" });
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Review publication" }),
  );
  act(() =>
    client.setQueryData(["job-lifecycle", "actor", job.id], {
      ...empty,
      version: 2,
    }),
  );
  const dialog = screen.getByRole("dialog", { name: "Review publication" });
  await waitFor(() =>
    expect(
      within(dialog).getByRole("button", { name: "Publish" }),
    ).toBeDisabled(),
  );
  expect(within(dialog).getByText(/This offer changed/)).toBeVisible();
  expect(
    state.rpc.mock.calls.some(([name]) => name === "manage_job_offer"),
  ).toBe(false);
});

it.each([
  {
    status: "published",
    occupied: false,
    draftAssignment: false,
    canAssign: true,
  },
  {
    status: "published",
    occupied: true,
    draftAssignment: false,
    canAssign: false,
  },
  {
    status: "draft",
    occupied: false,
    draftAssignment: false,
    canAssign: false,
  },
  { status: "draft", occupied: false, draftAssignment: true, canAssign: true },
] as const)(
  "offers whole-job allocation only for vacant eligible jobs ($status, occupied $occupied, draft allocation $draftAssignment)",
  async ({ status, occupied, draftAssignment, canAssign }) => {
    await i18n.changeLanguage("en");
    setup(
      {
        ...(occupied ? assigned : empty),
        capacity: 2,
        can_assign_unpublished: draftAssignment,
      },
      undefined,
      { ...job, status },
    );
    const panel = await screen.findByRole("region", {
      name: "Assignment and offer history",
    });
    const assign = within(panel).queryByRole("button", {
      name: "Assign lecturer",
    });
    if (canAssign) expect(assign).toBeEnabled();
    else expect(assign).not.toBeInTheDocument();
  },
);
it("requires an explicit reason and server confirmation before releasing another lecturer’s assignment", async () => {
  const meta = structuredClone(assigned);
  const client = setup(meta, (name) => {
    expect(name).toBe("cancel_job_assignment");
    meta.claims[0].status = "cancelled";
    meta.claims[0].can_cancel = false;
    meta.claims[0].sessions[0].released_at = "2026-12-01T12:00Z";
    return { data: "claim" };
  });
  let finishRefresh!: () => void;
  const pendingRefresh = new Promise<void>((resolve) => {
    finishRefresh = resolve;
  });
  const invalidate = client.invalidateQueries.bind(client);
  vi.spyOn(client, "invalidateQueries").mockImplementationOnce(
    async (...args) => {
      await pendingRefresh;
      await invalidate(...args);
    },
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Zuweisung stornieren" }),
  );
  const confirm = screen.getByRole("button", {
    name: "Stornierung bestätigen",
  });
  expect(confirm).toBeDisabled();
  expect(
    state.rpc.mock.calls.filter(([name]) => name === "cancel_job_assignment"),
  ).toHaveLength(0);
  await user.type(
    screen.getByLabelText("Begründung (5–1000 Zeichen)"),
    "Fictional schedule change",
  );
  await user.click(confirm);
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  finishRefresh();
  expect(await screen.findByText("Storniert", { exact: true })).toBeVisible();
  expect(state.rpc).toHaveBeenCalledWith(
    "cancel_job_assignment",
    expect.objectContaining({
      p_claim_id: "claim",
      p_reason: "Fictional schedule change",
      p_request_id: expect.any(String),
    }),
  );
});
it("a failed cancellation retains current assignment and retries the same idempotency key", async () => {
  let calls = 0;
  setup(structuredClone(assigned), () => ({
    data: "claim",
    error: ++calls === 1 ? { message: "Private internal detail" } : null,
  }));
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Zuweisung stornieren" }),
  );
  await user.type(
    screen.getByLabelText("Begründung (5–1000 Zeichen)"),
    "Fictional retry reason",
  );
  await user.click(
    screen.getByRole("button", { name: "Stornierung bestätigen" }),
  );
  await screen.findAllByText(/Die Änderung wurde abgelehnt/);
  expect(screen.getByRole("dialog")).toBeVisible();
  expect(screen.getByText("Bestätigt", { exact: true })).toBeVisible();
  expect(screen.queryByText("Private internal detail")).not.toBeInTheDocument();
  await user.click(
    screen.getByRole("button", { name: "Stornierung bestätigen" }),
  );
  await waitFor(() => expect(calls).toBe(2));
  const requests = state.rpc.mock.calls.filter(
    ([name]) => name === "cancel_job_assignment",
  );
  expect(requests[0][1].p_request_id).toBe(requests[1][1].p_request_id);
});
it("captures the reviewed edit version across background refresh and language changes", async () => {
  const meta = structuredClone(empty);
  const client = setup(meta, () => ({
    error: { message: "changed", code: "40001" },
  }));
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Unangenommenen Auftrag bearbeiten",
    }),
  );
  await user.clear(screen.getByLabelText("Auftragstitel"));
  await user.type(screen.getByLabelText("Auftragstitel"), "Reviewed draft");
  meta.version = 2;
  await client.invalidateQueries();
  await i18n.changeLanguage("en");
  expect(screen.getByLabelText("Offer title")).toHaveValue("Reviewed draft");
  await user.click(screen.getByRole("button", { name: "Save offer" }));
  await screen.findByText(/This offer changed while you were editing/);
  expect(state.rpc).toHaveBeenCalledWith(
    "manage_job_offer",
    expect.objectContaining({
      p_expected_version: 1,
      p_action: "edit",
      p_payload: expect.objectContaining({ title: "Reviewed draft" }),
    }),
  );
});
it("uses the selected active company only when the server allows reassignment", async () => {
  const client = setup(
    {
      ...empty,
      organisation_id: "original-company",
      can_reassign_company: true,
    },
    (name) => ({
      data:
        name === "job_dispatch_options"
          ? { classes: [], contact: null }
          : "job",
    }),
  );
  client.setQueryData(
    ["operations", "organisations", "actor"],
    [
      { id: "original-company", name: "Fictional original operator" },
      { id: "new-company", name: "Fictional new operator" },
      {
        id: "archived-company",
        name: "Fictional archived operator",
        archived_at: "2026-01-01",
      },
    ],
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Unangenommenen Auftrag bearbeiten",
    }),
  );
  const company = await screen.findByRole("combobox", {
    name: "Unternehmen für diesen Auftrag",
  });
  expect(company).toHaveValue("original-company");
  expect(
    within(company).queryByText("Fictional archived operator"),
  ).not.toBeInTheDocument();
  await user.selectOptions(company, "new-company");
  const save = screen.getByRole("button", { name: "Auftrag speichern" });
  await waitFor(() => expect(save).toBeEnabled());
  await user.click(save);
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_expected_version: 1,
        p_action: "edit",
        p_payload: expect.objectContaining({ organisation_id: "new-company" }),
      }),
    ),
  );
});
it("keeps an unchanged ambiguous Berlin deadline exact when editing other offer fields", async () => {
  const deadline = "2026-10-25T00:30:00Z";
  setup(empty, undefined, { ...job, claim_deadline: deadline });
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Unangenommenen Auftrag bearbeiten",
    }),
  );
  expect(screen.getByLabelText(/Übernahmefrist/)).toHaveValue(
    "2026-10-25T02:30",
  );
  const save = screen.getByRole("button", { name: "Auftrag speichern" });
  expect(save).toBeEnabled();
  await user.clear(screen.getByLabelText("Auftragstitel"));
  await user.type(screen.getByLabelText("Auftragstitel"), "Updated title");
  await user.click(save);
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_action: "edit",
        p_payload: expect.objectContaining({
          title: "Updated title",
          claim_deadline: deadline,
        }),
      }),
    ),
  );
});
it("preserves an unchanged ambiguous deadline when explicitly reopening a cancelled offer", async () => {
  const deadline = "2026-10-25T00:30:00Z";
  const cancelledState = structuredClone(empty);
  cancelledState.claims = [
    {
      id: "old-claim",
      lecturer_id: "other-lecturer",
      lecturer_name: "Fictional lecturer",
      status: "cancelled",
      can_cancel: false,
      created_at: "2026-01-01T12:00Z",
      sessions: [
        {
          starts_at: "2039-01-01T08:00Z",
          ends_at: "2039-01-01T09:00Z",
          released_at: "2026-01-02T12:00Z",
        },
      ],
      events: [
        {
          type: "cancelled",
          created_at: "2026-01-02T12:00Z",
          reason: "Fictional",
        },
      ],
    },
  ];
  setup(cancelledState, undefined, {
    ...job,
    status: "draft",
    claim_deadline: deadline,
  });
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Auftrag wieder öffnen" }),
  );
  expect(screen.getByLabelText(/Übernahmefrist/)).toHaveValue(
    "2026-10-25T02:30",
  );
  await user.type(
    screen.getByLabelText("Begründung (5–1000 Zeichen)"),
    "Reopen the fictional offer",
  );
  const confirm = within(screen.getByRole("dialog")).getByRole("button", {
    name: "Auftrag wieder öffnen",
  });
  expect(confirm).toBeEnabled();
  await user.click(confirm);
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_action: "reopen",
        p_payload: expect.objectContaining({ claim_deadline: deadline }),
      }),
    ),
  );
});
it("an unpublished duplicate retries safely and navigates only after the successful server reply", async () => {
  let calls = 0;
  setup(structuredClone(empty), () =>
    ++calls === 1
      ? { error: { message: "Network response lost" } }
      : { data: "new-copy" },
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Als Entwurf kopieren" }),
  );
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Als Entwurf kopieren",
    }),
  );
  await screen.findAllByText(/Die Änderung wurde abgelehnt/);
  expect(screen.getByLabelText("route")).toHaveTextContent("/jobs/job");
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Als Entwurf kopieren",
    }),
  );
  await waitFor(() =>
    expect(screen.getByLabelText("route")).toHaveTextContent("/jobs/new-copy"),
  );
  const requests = state.rpc.mock.calls.filter(
    ([name]) => name === "manage_job_offer",
  );
  expect(requests[0][1].p_request_id).toBe(requests[1][1].p_request_id);
});
it("offline controls cannot mutate the stored job", async () => {
  state.online = false;
  setup();
  expect(
    await screen.findByRole("button", {
      name: "Unangenommenen Auftrag bearbeiten",
    }),
  ).toBeDisabled();
  expect(screen.getByRole("button", { name: "Archivieren" })).toBeDisabled();
  expect(state.rpc.mock.calls.every(([name]) => name === "job_lifecycle")).toBe(
    true,
  );
});
it("published outsiders receive no peer assignment history or lifecycle management controls", async () => {
  setup({ ...empty, can_manage: false, can_edit: false, can_duplicate: false });
  await waitFor(() => expect(state.rpc).toHaveBeenCalled());
  await waitFor(() =>
    expect(
      screen.queryByText("Zuweisung und Auftragsverlauf"),
    ).not.toBeInTheDocument(),
  );
  expect(
    screen.queryByRole("button", { name: "Zuweisung stornieren" }),
  ).not.toBeInTheDocument();
});

it("routes own withdrawals through the dedicated workflow instead of advertising direct administrative cancellation", async () => {
  const meta = structuredClone(assigned);
  meta.claims[0].lecturer_id = "actor";
  setup(meta);
  await screen.findByText("Fictional lecturer");
  expect(
    screen.queryByRole("button", { name: "Zuweisung stornieren" }),
  ).not.toBeInTheDocument();
});

it("submits exact per-day times and the edited required labels through the versioned offer mutation", async () => {
  const client = setup({ ...empty, can_edit_schedule: true });
  client.setQueryData(
    ["topics"],
    [{ id: "topic", label_de: "Netzwerke", label_en: "Networking" }],
  );
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: /Edit unaccepted offer/i }),
  );
  expect(screen.queryByLabelText("Last day")).not.toBeInTheDocument();
  await user.click(screen.getByRole("button", { name: "Add session" }));
  fireEvent.change(screen.getByLabelText("Start 2"), {
    target: { value: "2039-01-02T10:30" },
  });
  fireEvent.change(screen.getByLabelText("End 2"), {
    target: { value: "2039-01-02T15:00" },
  });
  await user.click(screen.getByRole("button", { name: "Add session" }));
  fireEvent.change(screen.getByLabelText("Start 3"), {
    target: { value: "2039-01-03T09:00" },
  });
  fireEvent.change(screen.getByLabelText("End 3"), {
    target: { value: "2039-01-03T15:00" },
  });
  const topic = screen.getByLabelText("Networking");
  expect(topic.closest("details")).not.toHaveAttribute("open");
  await user.click(screen.getByText("Assignment topics (0)"));
  await user.click(topic);
  await user.click(screen.getByText("Assignment topics (1)"));
  expect(topic.closest("details")).not.toHaveAttribute("open");
  await user.click(screen.getByRole("button", { name: "Save offer" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_expected_version: 1,
        p_payload: expect.objectContaining({
          sessions: [
            {
              starts_at: "2039-01-01T08:00:00Z",
              ends_at: "2039-01-01T09:00:00Z",
            },
            {
              starts_at: "2039-01-02T09:30:00.000Z",
              ends_at: "2039-01-02T14:00:00.000Z",
            },
            {
              starts_at: "2039-01-03T08:00:00.000Z",
              ends_at: "2039-01-03T14:00:00.000Z",
            },
          ],
          topic_ids: ["topic"],
        }),
      }),
    ),
  );
});

it("retains the exact Berlin fold start when a preceding row is removed and only the end changes", async () => {
  const originalStart = "2042-10-26T00:15:12.123456Z";
  setup({ ...empty, can_edit_schedule: true }, undefined, {
    ...job,
    job_sessions: [
      job.job_sessions[0],
      {
        id: "retained-session",
        job_id: job.id,
        starts_at: originalStart,
        ends_at: "2042-10-26T02:15:00Z",
      },
    ],
  });
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: /Edit unaccepted offer/i }),
  );
  await user.click(screen.getByRole("button", { name: "Remove 1" }));
  expect(screen.getByLabelText("Start 1")).toHaveValue("2042-10-26T02:15");
  fireEvent.change(screen.getByLabelText("End 1"), {
    target: { value: "2042-10-26T03:30" },
  });
  await user.click(screen.getByRole("button", { name: "Save offer" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          sessions: [
            { starts_at: originalStart, ends_at: "2042-10-26T02:30:00.000Z" },
          ],
        }),
      }),
    ),
  );
});

it("keeps the company visible in the editor when a source-bound offer cannot move", async () => {
  const client = setup({
    ...empty,
    organisation_id: "source-company",
    can_reassign_company: false,
  });
  client.setQueryData(
    ["operations", "organisations", "actor"],
    [{ id: "source-company", name: "Fictional current company" }],
  );

  await userEvent.click(
    await screen.findByRole("button", {
      name: "Unangenommenen Auftrag bearbeiten",
    }),
  );
  const field = screen.getByRole("textbox", {
    name: "Unternehmen für diesen Auftrag",
  });
  expect(field).toHaveValue("Fictional current company");
  expect(field).toHaveAttribute("readonly");
  expect(field).toHaveAccessibleDescription(/verknüpfte Kursaktivität/);
});

it("switches the class and contact choices when staff select a different company", async () => {
  const oldClass = "9b72bb19-072c-4dec-bdd5-2a6cb6d77c77";
  const newClass = "45e0dc2e-1e4f-48dc-bea2-aaddfecfeb85";
  const client = setup(
    {
      ...empty,
      organisation_id: "original-company",
      can_reassign_company: true,
      can_edit_dispatch: true,
      class_id: oldClass,
    },
    (name, args) => {
      if (name !== "job_dispatch_options") return { data: "job" };
      const old = args.p_organisation_id === "original-company";
      return {
        data: {
          classes: [
            {
              id: old ? oldClass : newClass,
              name: old ? "Fictional first class" : "Fictional second class",
              meeting_url: old
                ? "https://academy.example.invalid/old-room"
                : "https://academy.example.invalid/room",
            },
          ],
          contact: {
            name: old ? "Fictional old contact" : "Fictional contact",
            email: null,
            phone: null,
          },
        },
      };
    },
  );
  client.setQueryData(
    ["operations", "organisations", "actor"],
    [
      { id: "original-company", name: "Fictional first operator" },
      { id: "new-company", name: "Fictional second operator" },
    ],
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Unternehmen wechseln",
    }),
  );
  expect(await screen.findByLabelText("Klasse für diesen Auftrag")).toHaveValue(
    oldClass,
  );
  await user.selectOptions(
    screen.getByLabelText("Unternehmen für diesen Auftrag"),
    "new-company",
  );
  const classes = await screen.findByLabelText("Klasse für diesen Auftrag");
  expect(classes).toHaveValue("");
  expect(
    within(classes).queryByRole("option", { name: "Fictional first class" }),
  ).not.toBeInTheDocument();
  expect(screen.queryByText(/Fictional old contact/)).not.toBeInTheDocument();
  expect(
    screen.queryByRole("link", { name: "Besprechungsraum öffnen" }),
  ).not.toBeInTheDocument();
  await user.selectOptions(classes, newClass);
  expect(
    screen.getByText(/Standardkontakt des Unternehmens: Fictional contact/),
  ).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Besprechungsraum öffnen" }),
  ).toHaveAttribute("href", "https://academy.example.invalid/room");
  await user.click(screen.getByRole("button", { name: "Auftrag speichern" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "manage_job_offer",
      expect.objectContaining({
        p_expected_version: 1,
        p_payload: expect.objectContaining({
          organisation_id: "new-company",
          class_id: newClass,
        }),
      }),
    ),
  );
});

it("lets a company classify its own job without exposing the staff offer editor", async () => {
  const classId = "45e0dc2e-1e4f-48dc-bea2-aaddfecfeb85";
  setup(
    {
      ...empty,
      can_manage: false,
      can_edit: false,
      can_edit_dispatch: true,
      organisation_id: "own-company",
    },
    (name) =>
      name === "job_dispatch_options"
        ? {
            data: {
              classes: [
                {
                  id: classId,
                  name: "Fictional company class",
                  meeting_url: null,
                },
              ],
              contact: null,
            },
          }
        : { data: null },
  );
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Klasse bearbeiten" }),
  );
  expect(
    screen.queryByLabelText("Unternehmen für diesen Auftrag"),
  ).not.toBeInTheDocument();
  expect(screen.queryByLabelText("Auftragstitel")).not.toBeInTheDocument();
  await user.selectOptions(
    await screen.findByLabelText("Klasse für diesen Auftrag"),
    classId,
  );
  await user.click(screen.getByRole("button", { name: "Auftrag speichern" }));
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("save_job_dispatch", {
      p_job_id: "job",
      p_class_id: classId,
      p_expected_version: 1,
    }),
  );
  expect(
    screen.getByRole("button", { name: "Klasse bearbeiten" }),
  ).toBeVisible();
});

it("shows the saved company contact and reapplies class defaults to an awarded job", async () => {
  const classId = "45e0dc2e-1e4f-48dc-bea2-aaddfecfeb85";
  setup(
    {
      ...assigned,
      can_edit_dispatch: true,
      organisation_id: "own-company",
      class_id: classId,
      class_name: "Fictional assigned class",
      dispatch_contact: {
        name: "Fictional saved contact",
        email: "contact@example.invalid",
        phone: null,
      },
    },
    (name) =>
      name === "job_dispatch_options"
        ? {
            data: {
              classes: [
                {
                  id: classId,
                  name: "Fictional assigned class",
                  meeting_url: null,
                },
              ],
              contact: null,
            },
          }
        : { data: "job" },
  );
  const user = userEvent.setup();
  const dispatch = within(
    await screen.findByRole("region", { name: "Unternehmen und Klasse" }),
  );
  expect(
    dispatch.getByText("Unternehmenskontakt für diesen Auftrag"),
  ).toBeVisible();
  expect(dispatch.getByText("Fictional saved contact")).toBeVisible();
  expect(dispatch.getByText("contact@example.invalid")).toBeVisible();
  await user.click(screen.getByRole("button", { name: "Klasse bearbeiten" }));
  expect(await screen.findByLabelText("Klasse für diesen Auftrag")).toHaveValue(
    classId,
  );
  await user.click(
    screen.getByRole("button", {
      name: "Aktuellen Firmenkontakt und Besprechungsraum übernehmen",
    }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("save_job_dispatch", {
      p_job_id: "job",
      p_class_id: classId,
      p_expected_version: 2,
    }),
  );
});
