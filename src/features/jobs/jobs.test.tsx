/**
 * Regressions for actual claim state, current-terms consent and safe retry identities. SDK/DOM
 * fixtures do not prove atomic server allocation.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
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
import i18n from "../../lib/i18n";
import { portalInternalEdition } from "../../lib/installation-brand";
import { JobDetail } from "./jobs";
import { JobDiscovery } from "./discovery";
import {
  filtersFromParams,
  jobDetailQuery,
  jobDiscoveryQuery,
} from "./discovery-api";
import { lifecycleQuery, type LifecycleClaim } from "./lifecycle-api";
import { ownJobClaimQuery } from "../../lib/queries";
import { calendarAssignmentsQuery } from "../calendar/calendar-window-api";
import { jobSessionWindow } from "./assignment-conflicts";
import type { Claim, Job } from "../../lib/types";

vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "lecturer-a" } } }),
}));
const { rpc, from, allocationRead, calendarRead } = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  allocationRead: vi.fn(),
  calendarRead: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    from,
    rpc(name: string, args: unknown) {
      if (
        name === "my_job_allocation" &&
        allocationRead.getMockImplementation()
      ) {
        const request = allocationRead(args);
        return Object.assign(request, { abortSignal: () => request });
      }
      if (
        name === "personal_calendar_window" &&
        calendarRead.getMockImplementation()
      )
        return {
          abortSignal: (signal: AbortSignal) => calendarRead(args, signal),
        };
      return rpc(name, args);
    },
  }),
}));
const emptyCalendar = { data: { items: [], has_more: false }, error: null };
const failedDetailClients: QueryClient[] = [];
afterEach(async () => {
  cleanup();
  failedDetailClients.splice(0).forEach((client) => client.clear());
  vi.unstubAllEnvs();
  vi.clearAllMocks();
  rpc.mockReset();
  from.mockReset();
  allocationRead.mockReset();
  calendarRead.mockReset();
  await i18n.changeLanguage("de");
});
const job: Job & {
  created_at: string;
  confirmed_count: number;
  open_positions: number;
  capacity: number;
  capacity_basis: "single_position";
} = {
  created_at: "2026-01-01T00:00:00Z",
  confirmed_count: 0,
  open_positions: 1,
  capacity: 1,
  capacity_basis: "single_position",
  id: "job-a",
  title: "Python Block",
  description: "Example",
  customer_name: "Example Academy",
  delivery_type: "online",
  location: "Online",
  time_zone: "Europe/Berlin",
  status: "published",
  amount: 400,
  total_amount: 2000,
  currency: "EUR",
  rate_unit: "per_day",
  terms: "Version one",
  terms_version: 1,
  requires_contract: false,
  claim_deadline: null,
  job_sessions: [
    {
      id: "session1",
      job_id: "job-a",
      starts_at: "2027-01-01T08:00:00Z",
      ends_at: "2027-01-01T14:00:00Z",
    },
    {
      id: "session2",
      job_id: "job-a",
      starts_at: "2027-01-10T08:00:00Z",
      ends_at: "2027-01-10T14:00:00Z",
    },
  ],
  job_requirements: [],
};

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(
  route = "/jobs/job-a",
  list = false,
  overrides: Partial<
    Job & { dispatch_only: boolean; confirmed_count: number }
  > = {},
  roles = ["lecturer"],
  permissions: string[] = [],
  prepare?: (client: QueryClient) => void,
) {
  const offer = { ...job, ...overrides };
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(["jobs", "detail", "lecturer-a", "job-a"], offer);
  client.setQueryData(
    ["training-blocks", "review", "lecturer-a", job.id],
    null,
  );
  client.setQueryData(["permissions", "lecturer-a"], permissions);
  client.setQueryData(["job-lifecycle", "lecturer-a", "job-a"], {
    version: 1,
    can_manage: false,
    can_edit: false,
    can_duplicate: false,
    claims: [],
  });
  client.setQueryData(["user-roles", "lecturer-a"], roles);
  client.setQueryData(["saved-job-views", "lecturer-a"], []);
  client.setQueryData(["job-substitutions", "lecturer-a", "inbox"], []);
  if (list) {
    const parsed = filtersFromParams(
      new URL(route, "https://example.invalid").searchParams,
    );
    if (!parsed.success) throw new Error("Invalid fixture filters");
    const card = {
      ...offer,
      first_starts_at: offer.job_sessions[0]?.starts_at ?? null,
      session_count: offer.job_sessions.length,
    };
    client.setQueryData(
      jobDiscoveryQuery("lecturer-a", parsed.data, "lecturer").queryKey,
      {
        pages: [
          {
            items: parsed.data.from ? [] : [card],
            has_more: false,
            next_cursor: null,
            as_of: new Date().toISOString(),
            filters: parsed.data,
          },
        ],
        pageParams: [null],
      },
    );
  }
  client.setQueryData(["topics"], []);
  client.setQueryData(ownJobClaimQuery("lecturer-a", job.id).queryKey, null);
  client.setQueryData(["profile", "lecturer-a"], {
    time_zone: "Europe/Berlin",
  });
  const offered = jobSessionWindow(offer.job_sessions);
  if (offered)
    client.setQueryData(
      calendarAssignmentsQuery("lecturer-a", offered.window).queryKey,
      [],
    );
  prepare?.(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[route]}>
        <Routes>
          <Route path="/jobs" element={<JobDiscovery />} />
          <Route path="/jobs/:id" element={<JobDetail />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("returns from an offer to the same committed marketplace filters", async () => {
  const route = "/jobs?q=Python&currency=EUR&delivery=online";
  const client = setup(route, true);
  const user = userEvent.setup();
  await user.click(screen.getByRole("link", { name: job.title }));
  const back = await screen.findByRole("link", { name: /zurück/i });
  expect(back).toHaveAttribute("href", route);
  await user.click(back);
  expect(
    await screen.findByRole("searchbox", { name: "Suchtext" }),
  ).toHaveValue("Python");
  expect(screen.getByRole("link", { name: job.title })).toBeVisible();
  client.clear();
});

it("keeps both exact session times together without repeating the calendar date", () => {
  const client = setup();
  const schedule = within(screen.getByRole("region", { name: "Termine" }));
  const firstDate = schedule.getAllByRole("listitem")[0];
  expect(firstDate).toHaveTextContent("01.01.2027, 09:00–15:00 Uhr");
  expect(firstDate.textContent?.match(/01\.01\.2027/g)).toHaveLength(1);
  expect(screen.getAllByText(/Europe\/Berlin/)).toHaveLength(1);
  expect(document.querySelector(".job-detail-disclosures")).toBeNull();
  client.clear();
});

it("checks the calendar during the exact eligibility reads while keeping the claim gated", async () => {
  let releaseAllocation = () => {};
  let releaseImport = () => {};
  let releaseCalendar = () => {};
  const allocation = new Promise((resolve) => {
    releaseAllocation = () => resolve({ data: null, error: null });
  });
  const imported = new Promise((resolve) => {
    releaseImport = () => resolve({ data: null, error: null });
  });
  const calendar = new Promise((resolve) => {
    releaseCalendar = () => resolve(emptyCalendar);
  });
  allocationRead.mockReturnValue(allocation);
  calendarRead.mockReturnValue(calendar);
  rpc.mockImplementation((name: string) => ({
    abortSignal: () =>
      name === "training_block_review"
        ? imported
        : Promise.resolve({ data: [], error: null }),
  }));
  const client = setup("/jobs/job-a", false, {}, ["lecturer"], [], (cache) => {
    const window = jobSessionWindow(job.job_sessions)!.window;
    for (const queryKey of [
      ownJobClaimQuery("lecturer-a", job.id).queryKey,
      calendarAssignmentsQuery("lecturer-a", window).queryKey,
      ["training-blocks", "review", "lecturer-a", job.id],
    ])
      cache.removeQueries({ queryKey, exact: true });
  });
  // Unlike the old waterfall, all reads have started before any can finish.
  await waitFor(() => expect(calendarRead).toHaveBeenCalledOnce());
  expect(allocationRead).toHaveBeenCalledOnce();
  if (portalInternalEdition)
    expect(rpc).toHaveBeenCalledWith("training_block_review", {
      p_job_id: job.id,
    });
  await act(async () => releaseImport());
  const claim = await screen.findByRole("button", {
    name: "Auftrag übernehmen",
  });
  await userEvent.click(
    screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
  );
  const progress = screen.getByText(
    /Zuordnung und dein Kalender werden geprüft/,
  );
  expect(progress).toBeVisible();
  expect(claim).toBeDisabled();
  await act(async () => releaseCalendar());
  expect(progress).toBeVisible();
  expect(claim).toBeDisabled();
  await act(async () => releaseAllocation());
  await waitFor(() => expect(claim).toBeEnabled());
  expect(progress).not.toBeInTheDocument();
  expect(rpc).not.toHaveBeenCalledWith("claim_job", expect.anything());
  client.clear();
});

it("starts offer discussion reads on opening and keeps the draft after closing", async () => {
  rpc.mockImplementation((name: string) => ({
    abortSignal: async () => ({
      data:
        name === "comment_context"
          ? { can_post: true, can_moderate: false }
          : [],
      error: null,
    }),
  }));
  const client = setup();
  const user = userEvent.setup();
  const summary = screen.getByRole("button", { name: "Lesen und mitreden" });
  const scope = { p_kind: "job", p_id: job.id };
  expect(rpc).not.toHaveBeenCalledWith("comment_context", scope);
  expect(rpc).toHaveBeenCalledWith("resource_comments", {
    ...scope,
    p_summary: true,
  });
  expect(rpc).not.toHaveBeenCalledWith(
    "resource_comments",
    expect.objectContaining({ ...scope, p_limit: 40 }),
  );
  await user.click(summary);
  const draft = await screen.findByRole("textbox", { name: "Dein Kommentar" });
  await user.type(draft, "Fiktive Rückfrage");
  expect(rpc).toHaveBeenCalledWith("comment_context", scope);
  expect(rpc).toHaveBeenCalledWith(
    "resource_comments",
    expect.objectContaining({ ...scope, p_limit: 40 }),
  );
  await user.click(summary);
  expect(draft).not.toBeVisible();
  await user.click(summary);
  expect(draft).toBeVisible();
  expect(draft).toHaveValue("Fiktive Rückfrage");
  client.clear();
});

it.each([1, 2])(
  "shows a separate delivery period only when it summarizes multiple dates (%i)",
  async (count) => {
    await i18n.changeLanguage("en");
    const client = setup("/jobs/job-a", false, {
      job_sessions: job.job_sessions.slice(0, count),
    });
    const period = screen.queryByRole("heading", { name: "Delivery period" });
    if (count === 1) expect(period).not.toBeInTheDocument();
    else expect(period).toBeVisible();
    expect(screen.getByRole("heading", { name: "Sessions" })).toBeVisible();
    client.clear();
  },
);

// The detail page uses both direct awaits and abortable RPC queries.
function mockDetailReads(responses: Record<string, unknown>) {
  rpc.mockImplementation((name: string) => {
    const data = Object.hasOwn(responses, name) ? responses[name] : [];
    const result = Promise.resolve({ data, error: null });
    return Object.assign(result, { abortSignal: () => result });
  });
}

it("opens description and keeps a filled course schedule with its allocation", async () => {
  const courseId = "ee000000-0000-4000-8000-000000000010";
  const claimId = "ee000000-0000-4000-8000-000000000011";
  mockDetailReads({
    job_related_navigation: { course_id: courseId, rooms: [] },
    installation_capabilities: { edition: "internal", lms_available: true },
    comment_context: { can_post: true, can_moderate: true },
    commission_access: {
      can_manage_gross: false,
      can_manage_own_course_pricing: false,
    },
  });
  const client = setup("/jobs/job-a", false, { status: "filled" }, ["admin"]);
  act(() => {
    client.setQueryData(["job-lifecycle", "lecturer-a", job.id], {
      can_manage: true,
      can_edit: false,
      can_edit_metadata: true,
      version: 2,
      claims: [
        {
          id: claimId,
          status: "confirmed",
          lecturer_name: "Example Lecturer",
          created_at: job.created_at,
          sessions: [],
          events: [],
        },
      ],
    });
    client.setQueryData(
      ["changeable-assignments", "lecturer-a"],
      [
        {
          claim_id: claimId,
          lecturer_name: "Example Lecturer",
          schedule_editable: true,
          shared_schedule_only: true,
          current: {
            ...job,
            job_id: job.id,
            course_run_id: courseId,
            sessions: job.job_sessions,
          },
        },
      ],
    );
  });
  const edit = await screen.findByRole("button", {
    name: "Auftrag bearbeiten",
  });
  expect(edit).toHaveClass("button-secondary");
  const toolbar = within(edit.closest(".job-detail-toolbar")! as HTMLElement);
  expect(
    await toolbar.findByRole("link", { name: "Kursarbeitsraum öffnen" }),
  ).toBeVisible();
  expect(toolbar.getByText("Vergeben")).toBeVisible();
  expect(toolbar.getByText("Unternehmen: Example Academy")).toBeVisible();
  expect(toolbar.getByText("Dozierende: Example Lecturer")).toBeVisible();
  await userEvent.click(edit);
  const dialog = within(
    await screen.findByRole("dialog", { name: "Auftrag bearbeiten" }),
  );
  expect(
    dialog.getByRole("textbox", { name: "Auftragsbeschreibung" }),
  ).toHaveValue("Example");
  expect(
    dialog.getByText(
      "Beschreibe hier auch die Lernziele und Inhalte des Auftrags.",
    ),
  ).toBeVisible();
  expect(dialog.queryByLabelText("Beginn 1")).not.toBeInTheDocument();
  expect(
    dialog.getByText(/Termine sind bereits mit einem Kursplan/),
  ).toBeVisible();
  await userEvent.click(
    dialog.getByRole("link", { name: "Klasse und Dozentenzuweisung" }),
  );
  await waitFor(() =>
    expect(document.getElementById("job-allocation")).toHaveFocus(),
  );
});

describe("job detail labels from the actor-scoped lifecycle", () => {
  it("preserves an internal fee draft across the page and the single order editor", async () => {
    mockDetailReads({
      commission_access: {
        can_manage_gross: true,
        can_manage_own_course_pricing: false,
        can_manage_client_memberships: false,
      },
      internal_course_price: { amount: 600, currency: "EUR" },
      job_related_navigation: { course_id: null, rooms: [] },
      training_block_review: null,
    });
    const client = setup(
      "/jobs/job-a",
      false,
      { status: "filled", company_internal: true },
      ["admin"],
      ["jobs.manage"],
    );
    act(() => {
      client.setQueryData(lifecycleKey, {
        version: 2,
        can_manage: true,
        can_edit: false,
        can_edit_metadata: true,
        can_duplicate: false,
        claims: [currentClaim],
      });
    });
    const rate = await screen.findByLabelText("Honorarsatz");
    await userEvent.clear(rate);
    await userEvent.type(rate, "225");
    await userEvent.click(
      await screen.findByRole("button", { name: "Auftrag bearbeiten" }),
    );
    const editor = within(
      await screen.findByRole("dialog", { name: "Auftrag bearbeiten" }),
    );
    await userEvent.click(
      await editor.findByRole("button", {
        name: "Preis und Honorar bearbeiten",
      }),
    );
    expect(await editor.findByLabelText("Honorarsatz")).toHaveValue(225);
    expect(document.querySelectorAll("#internal-fee-rate")).toHaveLength(1);
  });

  it.each(["admin", "management"])(
    "opens corrections scoped to the confirmed job for %s",
    async (role) => {
      // Exercise the real deferred dialog without depending on cold module
      // transformation time inside the DOM query's timeout.
      await import("../json-planning/record-tool");
      const responses: Record<string, unknown> = {
        commission_access: {
          can_manage_gross: false,
          can_manage_own_course_pricing: false,
        },
        job_related_navigation: { course_id: null, rooms: [] },
        training_block_review: null,
      };
      mockDetailReads(responses);
      const client = setup(
        "/jobs/job-a",
        false,
        { status: "filled" },
        [role],
        ["jobs.manage"],
      );
      const toolbar = within(
        document.querySelector<HTMLElement>(".job-detail-toolbar")!,
      );
      const name = "Termine und Honorar korrigieren";
      expect(toolbar.queryByRole("button", { name })).not.toBeInTheDocument();
      act(() => {
        client.setQueryData(lifecycleKey, {
          version: 2,
          can_manage: true,
          can_edit: false,
          can_duplicate: false,
          claims: [{ ...currentClaim, lecturer_id: "lecturer-b" }],
        });
      });
      await userEvent.click(
        await toolbar.findByRole("button", { name: "Auftrag bearbeiten" }),
      );
      expect(toolbar.queryByRole("button", { name })).toBeNull();
      const editor = await screen.findByRole("dialog", {
        name: "Auftrag bearbeiten",
      });
      await userEvent.click(
        await within(editor).findByRole("button", { name }),
      );
      expect(await screen.findByRole("dialog", { name })).toBeVisible();
    },
  );

  it("keeps direct corrections out of the customer job detail", async () => {
    setup(
      "/jobs/job-a",
      false,
      { status: "filled" },
      ["client"],
      ["jobs.manage"],
    );
    await screen.findByRole("heading", { name: job.title });
    expect(
      screen.queryByRole("button", { name: "Termine und Honorar korrigieren" }),
    ).not.toBeInTheDocument();
  });

  const lifecycleKey = lifecycleQuery("lecturer-a", job.id).queryKey;
  const currentClaim: LifecycleClaim = {
    id: "current-claim",
    lecturer_id: "lecturer-a",
    lecturer_name: "Alex Example",
    status: "confirmed",
    created_at: job.created_at,
    can_cancel: false,
    sessions: [],
    events: [],
  };
  const formerClaim: LifecycleClaim = {
    ...currentClaim,
    id: "former-claim",
    lecturer_id: "lecturer-former",
    lecturer_name: "Former Lecturer",
    status: "cancelled",
  };

  it.each([
    ["the current lecturer", 1, "lecturer-a"],
    ["a legacy multi-position job", 2, "lecturer-b"],
  ] as const)(
    "omits direct corrections for %s",
    async (_label, capacity, lecturerId) => {
      const client = setup(
        "/jobs/job-a",
        false,
        { status: "filled", capacity },
        ["admin"],
        ["jobs.manage"],
      );
      act(() => {
        client.setQueryData(lifecycleKey, {
          version: 2,
          can_manage: true,
          can_edit: false,
          can_edit_metadata: true,
          can_duplicate: false,
          claims: [{ ...currentClaim, lecturer_id: lecturerId }],
        });
      });
      expect(
        await screen.findByRole("button", { name: "Auftrag bearbeiten" }),
      ).toBeVisible();
      expect(
        screen.queryByRole("button", {
          name: "Termine und Honorar korrigieren",
        }),
      ).not.toBeInTheDocument();
    },
  );

  it("shows only confirmed lecturers for a partially staffed offer, then removes the label when no claim remains confirmed", async () => {
    await i18n.changeLanguage("en");
    const client = setup(
      "/jobs/job-a",
      false,
      { capacity: 3, capacity_basis: "per_position", confirmed_count: 2 },
      ["management"],
    );
    const state = {
      version: 2,
      can_manage: true,
      can_edit: false,
      can_duplicate: false,
      claims: [
        currentClaim,
        {
          ...currentClaim,
          id: "another-claim",
          lecturer_id: "lecturer-b",
          lecturer_name: "Sam Example",
        },
        formerClaim,
      ],
    };
    act(() => client.setQueryData(lifecycleKey, state));
    const toolbar = within(document.querySelector(".job-detail-toolbar")!);
    expect(toolbar.getByText("Company: Example Academy")).toBeVisible();
    expect(
      await toolbar.findByText("Lecturers: Alex Example and Sam Example"),
    ).toBeVisible();
    expect(toolbar.queryByText(/Former Lecturer/)).not.toBeInTheDocument();

    act(() =>
      client.setQueryData(lifecycleKey, { ...state, claims: [formerClaim] }),
    );
    await waitFor(() =>
      expect(toolbar.queryByText(/Lecturers?:/)).not.toBeInTheDocument(),
    );
    expect(toolbar.queryByText(/Former Lecturer/)).not.toBeInTheDocument();
  });

  it("does not render retained lecturer names after lifecycle access is denied", async () => {
    const client = setup("/jobs/job-a", false, {
      status: "filled",
      confirmed_count: 1,
    });
    act(() => {
      client.setQueryData(lifecycleKey, {
        version: 2,
        can_manage: false,
        can_edit: false,
        can_duplicate: false,
        claims: [currentClaim],
      });
    });
    const toolbar = within(document.querySelector(".job-detail-toolbar")!);
    expect(await toolbar.findByText("Dozierende: Alex Example")).toBeVisible();

    rpc.mockReturnValue({
      abortSignal: async () => ({ data: null, error: { code: "42501" } }),
    });
    await act(async () => client.invalidateQueries({ queryKey: lifecycleKey }));
    await waitFor(() =>
      expect(toolbar.queryByText(/Alex Example/)).not.toBeInTheDocument(),
    );
    expect(toolbar.getByText("Unternehmen: Example Academy")).toBeVisible();
  });
});

describe("safe marketplace interactions", () => {
  it.each([false, true])(
    "shows own calendar directly and offers billing only for billable job (internal=%s)",
    async (companyInternal) => {
      rpc.mockImplementation((name: string) => ({
        abortSignal: async () => ({
          data:
            name === "job_related_navigation"
              ? { course_id: null, rooms: [] }
              : name === "assignment_change_cases_page"
                ? { items: [], next_cursor: null }
                : [],
          error: null,
        }),
      }));
      const client = setup("/jobs/job-a", false, {
        status: "filled",
        company_internal: companyInternal,
      });
      const claim: Claim = {
        id: "my-accepted-claim",
        job_id: job.id,
        lecturer_id: "lecturer-a",
        status: "confirmed",
        amount: 400,
        currency: "EUR",
        rate_unit: "fixed_total",
        total_amount: 2_000,
        terms: job.terms,
        terms_version: 1,
        created_at: job.created_at,
        assignment_sessions: job.job_sessions.map((session) => ({
          ...session,
          claim_id: "my-accepted-claim",
        })),
      };
      act(() =>
        client.setQueryData(
          ownJobClaimQuery("lecturer-a", job.id).queryKey,
          claim,
        ),
      );
      expect(
        await screen.findByRole("link", { name: "Zum Kalender" }),
      ).toHaveAttribute("href", "/calendar?assignment=job-a");
      const billing = screen.queryByRole("link", { name: "Abrechnung öffnen" });
      if (companyInternal) expect(billing).not.toBeInTheDocument();
      else
        expect(billing).toHaveAttribute(
          "href",
          "/finance?claim=my-accepted-claim",
        );
      expect(
        screen.getByRole("button", {
          name: "Für einen Unterrichtstag krankmelden",
        }),
      ).toBeVisible();
      expect(
        await screen.findByRole("heading", { name: "Änderungsanträge" }),
      ).toBeVisible();
      expect(rpc).toHaveBeenCalledWith("assignment_change_cases_page", {
        p_history: null,
        p_claim_id: claim.id,
      });
    },
  );

  it.runIf(portalInternalEdition)(
    "opens the importable export from the same menu as JSON planning",
    async () => {
      setup(
        "/jobs/job-a",
        false,
        {},
        ["admin"],
        ["jobs.manage", "courses.manage"],
      );
      const user = userEvent.setup();
      const trigger = await screen.findByText("Export und Planung");
      await user.click(trigger);
      const menu = within(trigger.closest("details")!);
      const planning = await menu.findByRole("button", {
        name: "Planung per JSON",
      });
      expect(planning).toBeVisible();
      expect(planning).toHaveAttribute("aria-haspopup", "dialog");
      const portable = await menu.findByRole("button", {
        name: "Auftrag als Importdatei exportieren",
      });
      expect(portable).toHaveAttribute("aria-haspopup", "dialog");
      await user.click(portable);
      expect(
        await screen.findByRole("dialog", {
          name: "Auftrag als Importdatei exportieren",
        }),
      ).toBeVisible();
      await user.keyboard("{Escape}");
      await waitFor(() => expect(portable).toHaveFocus());
      expect(trigger.closest("details")!.open).toBe(true);
    },
  );

  it("groups assignment exports in the toolbar and dismisses them by keyboard or outside click", async () => {
    setup();
    const user = userEvent.setup();
    const trigger = await screen.findByText("Export und Planung");
    expect(trigger.closest(".job-detail-toolbar")).not.toBeNull();
    const menu = trigger.closest("details")!;
    expect(menu.open).toBe(false);
    await user.click(trigger);
    const view = within(menu).getByRole("button", {
      name: "Auftragsansicht exportieren",
    });
    expect(view).toBeVisible();
    expect(view).toHaveAccessibleDescription(/Kein Importpaket/);
    expect(view).toHaveAttribute("aria-busy", "false");
    view.focus();
    await user.keyboard("{Escape}");
    expect(menu.open).toBe(false);
    expect(trigger).toHaveFocus();
    await user.click(trigger);
    await user.click(screen.getByRole("heading", { name: job.title }));
    expect(menu.open).toBe(false);
  });

  it.each(["filled", "archived"] as const)(
    "keeps the offer readable without prompting to claim when it is %s",
    async (status) => {
      setup("/jobs/job-a", false, { status });
      expect(
        await screen.findByRole("heading", { name: job.title }),
      ).toBeVisible();
      expect(screen.getByText(job.terms)).toBeVisible();
      expect(
        screen.queryByRole("checkbox", { name: "Konditionen akzeptieren" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Auftrag übernehmen" }),
      ).not.toBeInTheDocument();
    },
  );

  it.each(["management", "client", "participant", "admin", "owner"])(
    "withholds personal teaching actions from %s, even with a retained claim",
    async (role) => {
      const client = setup("/jobs/job-a", false, {}, [role]);
      expect(
        await screen.findByRole("heading", { name: "Python Block" }),
      ).toBeVisible();
      expect(
        screen.queryByRole("button", { name: "Auftrag übernehmen" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("checkbox", { name: "Konditionen akzeptieren" }),
      ).not.toBeInTheDocument();
      const retained: Claim = {
        id: "retained-claim",
        job_id: job.id,
        lecturer_id: "lecturer-a",
        status: "confirmed",
        amount: 400,
        currency: "EUR",
        rate_unit: "fixed_total",
        total_amount: 2_000,
        terms: "Version one",
        terms_version: 1,
        created_at: job.created_at,
        assignment_sessions: [],
      };
      await act(async () =>
        client.setQueryData(
          ownJobClaimQuery("lecturer-a", job.id).queryKey,
          retained,
        ),
      );
      expect(
        screen.queryByRole("link", { name: "Abrechnung öffnen" }),
      ).not.toBeInTheDocument();
    },
  );

  it("lets an administrator claim with their own free calendar and no teaching role", async () => {
    const user = userEvent.setup();
    const client = setup("/jobs/job-a", false, {}, ["admin"], ["jobs.manage"]);
    const assignmentsKey = calendarAssignmentsQuery(
      "lecturer-a",
      jobSessionWindow(job.job_sessions)!.window,
    ).queryKey;
    await act(async () =>
      client.setQueryData(assignmentsKey, [
        {
          id: "assigned-session",
          starts_at: job.job_sessions[0].starts_at,
          ends_at: job.job_sessions[0].ends_at,
          job_claims: { job_id: "other-job" },
        },
      ]),
    );
    expect(
      await screen.findByText(
        "Mindestens ein Termin überschneidet sich mit deinem Kalender.",
      ),
    ).toBeVisible();
    const accept = screen.getByRole("button", { name: "Auftrag übernehmen" });
    await user.click(
      screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    expect(accept).toBeDisabled();
    await act(async () => client.setQueryData(assignmentsKey, []));
    await waitFor(() => expect(accept).toBeEnabled());
    expect(
      screen.queryByRole("link", { name: "Abrechnung öffnen" }),
    ).not.toBeInTheDocument();
  });

  it("lets company lecturers accept an internal assignment without displaying a rate", async () => {
    const user = userEvent.setup();
    setup("/jobs/job-a", false, {
      company_internal: true,
      amount: null,
      total_amount: null,
    });
    expect(
      screen.getByText(/Interner Einsatz für eigene Dozierende/),
    ).toBeVisible();
    expect(screen.queryByText("Honorar geschützt")).not.toBeInTheDocument();
    const accept = screen.getByRole("button", { name: "Auftrag übernehmen" });
    expect(accept).toBeDisabled();
    await user.click(
      screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    expect(accept).toBeEnabled();
  });

  it("gives a mixed management and lecturer account teaching actions while its teaching role remains assigned", async () => {
    const client = setup("/jobs/job-a", false, {}, ["management", "lecturer"]);
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeEnabled();
    await act(async () =>
      client.setQueryData(["user-roles", "lecturer-a"], ["management"]),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Auftrag übernehmen" }),
      ).not.toBeInTheDocument(),
    );
    await act(async () =>
      client.setQueryData(
        ["user-roles", "lecturer-a"],
        ["management", "lecturer"],
      ),
    );
    expect(
      await screen.findByRole("checkbox", { name: "Konditionen akzeptieren" }),
    ).not.toBeChecked();
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeDisabled();
  });

  it("disables a conflicting offer from confirmed assignment instants before consent", async () => {
    const user = userEvent.setup();
    const client = setup();
    const assignmentsKey = calendarAssignmentsQuery(
      "lecturer-a",
      jobSessionWindow(job.job_sessions)!.window,
    ).queryKey;
    const assigned = {
      id: "assigned-session",
      starts_at: job.job_sessions[0].starts_at,
      ends_at: job.job_sessions[0].ends_at,
      job_claims: { job_id: "other-job" },
    };
    await act(async () => client.setQueryData(assignmentsKey, [assigned]));
    expect(
      await screen.findByText(
        "Mindestens ein Termin überschneidet sich mit deinem Kalender.",
      ),
    ).toBeVisible();
    await user.click(
      screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeDisabled();
    expect(rpc.mock.calls.some(([name]) => name === "claim_job")).toBe(false);
    // On release the active projection drops the conflicting interval. A slot
    // sharing the offered end, and a slot within the gap, remain compatible.
    await act(async () =>
      client.setQueryData(assignmentsKey, [
        { ...assigned, job_claims: { job_id: job.id } },
        {
          ...assigned,
          id: "touching-session",
          starts_at: job.job_sessions[0].ends_at,
          ends_at: "2027-01-01T16:00:00Z",
        },
        {
          ...assigned,
          id: "gap-session",
          starts_at: "2027-01-05T08:00:00Z",
          ends_at: "2027-01-05T14:00:00Z",
        },
      ]),
    );
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: "Auftrag übernehmen" }),
      ).toBeEnabled(),
    );
  });

  it("offers a retry when the availability request fails and keeps claim disabled until it recovers", async () => {
    const user = userEvent.setup();
    const client = setup();
    const key = calendarAssignmentsQuery(
      "lecturer-a",
      jobSessionWindow(job.job_sessions)!.window,
    ).queryKey;
    calendarRead
      .mockResolvedValue(emptyCalendar)
      .mockResolvedValueOnce({ data: null, error: new Error("offline") });
    await user.click(
      screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    await act(async () =>
      client.refetchQueries({ queryKey: key, exact: true }),
    );
    const claim = screen.getByRole("button", { name: "Auftrag übernehmen" });
    expect(
      await screen.findByText(
        "Die Verfügbarkeit für diesen Auftrag konnte nicht geprüft werden.",
      ),
    ).toBeVisible();
    expect(claim).toBeDisabled();
    await user.click(
      screen.getByRole("button", { name: "Verfügbarkeit erneut prüfen" }),
    );
    await waitFor(() => expect(claim).toBeEnabled());
    expect(rpc.mock.calls.some(([name]) => name === "claim_job")).toBe(false);
  });

  it("keeps an offer with unreadable legacy dates visible and blocks claiming", async () => {
    setup("/jobs/job-a", false, {
      job_sessions: [{ ...job.job_sessions[0], ends_at: "infinity" }],
    });
    expect(screen.getByRole("heading", { name: job.title })).toBeVisible();
    expect(
      screen.getByText(
        "Die Verfügbarkeit für diesen Auftrag konnte nicht geprüft werden.",
      ),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeDisabled();
    expect(from).not.toHaveBeenCalledWith("assignment_sessions");
  });

  it("retains the protected quote state in a paged discovery card", () => {
    setup("/jobs", true, { amount: null, total_amount: null });
    expect(screen.getByText("Honorar geschützt")).toBeVisible();
    expect(screen.queryByText("0,00 €")).not.toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Python Block" })).toBeVisible();
  });
  it("shows restricted compensation without turning an unavailable amount into a zero-price offer", async () => {
    const client = setup();
    await act(async () =>
      client.setQueryData(["jobs", "detail", "lecturer-a", "job-a"], {
        ...job,
        amount: null,
        total_amount: null,
      }),
    );
    expect(await screen.findByText("Honorar geschützt")).toBeVisible();
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeDisabled();
    expect(screen.queryByText(/0,00/)).not.toBeInTheDocument();
    expect(rpc.mock.calls.some(([name]) => name === "claim_job")).toBe(false);
  });
  it("explains when the server cannot determine a fee at the time of claiming", async () => {
    rpc.mockImplementation((name) =>
      name === "claim_job"
        ? Promise.resolve({
            data: { status: "quote_unavailable" },
            error: null,
          })
        : {
            abortSignal: async () => ({
              data: name === "job_detail" ? job : [],
              error: null,
            }),
          },
    );
    const user = userEvent.setup();
    const client = setup();
    vi.spyOn(client, "invalidateQueries").mockResolvedValue();
    const terms = within(
      screen.getByRole("complementary", { name: "Konditionen" }),
    );
    await user.click(
      terms.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    const accept = terms.getByRole("button", { name: "Auftrag übernehmen" });
    await waitFor(() => expect(accept).toBeEnabled());
    await user.click(accept);
    expect(rpc).toHaveBeenCalledWith(
      "claim_job",
      expect.objectContaining({
        p_job_id: job.id,
        p_terms_version: job.terms_version,
      }),
    );
    expect(await terms.findByRole("alert")).toHaveTextContent(
      i18n.t("claim_quote_unavailable"),
    );
    client.clear();
  });
  it("keeps the offer and its dates visible when teaching prerequisites are missing", async () => {
    const offer = { ...job, requires_contract: true };
    rpc.mockImplementation((name) =>
      name === "claim_job"
        ? Promise.resolve({
            data: { status: "prerequisite_missing" },
            error: null,
          })
        : {
            abortSignal: async () => ({
              data: name === "job_detail" ? offer : [],
              error: null,
            }),
          },
    );
    const client = setup(undefined, false, offer);
    vi.spyOn(client, "invalidateQueries").mockResolvedValue();
    const user = userEvent.setup();
    const terms = within(
      screen.getByRole("complementary", { name: "Konditionen" }),
    );
    await user.click(
      terms.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    const accept = terms.getByRole("button", { name: "Auftrag übernehmen" });
    await waitFor(() => expect(accept).toBeEnabled());
    await user.click(accept);
    expect(await terms.findByRole("alert")).toHaveTextContent(
      i18n.t("claim_prerequisite_missing"),
    );
    expect(screen.getByRole("heading", { name: offer.title })).toBeVisible();
    expect(screen.getByRole("region", { name: "Termine" })).toBeVisible();
    expect(terms.getByText(offer.terms)).toBeVisible();
    client.clear();
  });
  it("reports a declined claim while an unrelated projection are refreshing", async () => {
    let release!: () => void;
    const pending = new Promise<string[]>((resolve) => {
      release = () => resolve([]);
    });
    allocationRead.mockResolvedValue({ data: null, error: null });
    rpc.mockImplementation((name: string) =>
      name === "claim_job"
        ? Promise.resolve({ data: { status: "conflict" }, error: null })
        : {
            abortSignal: async () => ({
              data: name === "job_detail" ? job : [],
              error: null,
            }),
          },
    );
    const client = setup();
    const cacheKey = ["operations", "synthetic-course-list"];
    client.setQueryData(cacheKey, []);
    // This fixture isolates an unrelated active query from the exact detail fixtures.
    const invalidate = client.invalidateQueries.bind(client);
    vi.spyOn(client, "invalidateQueries").mockImplementation(() =>
      invalidate({ queryKey: cacheKey }),
    );
    const observer = new QueryObserver(client, {
      queryKey: cacheKey,
      queryFn: () => pending,
    });
    const unsubscribe = observer.subscribe(() => {});
    const user = userEvent.setup();
    const terms = within(
      screen.getByRole("complementary", { name: "Konditionen" }),
    );
    try {
      await user.click(
        terms.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
      );
      await user.click(
        terms.getByRole("button", { name: "Auftrag übernehmen" }),
      );
      await waitFor(() =>
        expect(observer.getCurrentResult().isFetching).toBe(true),
      );
      expect(await terms.findByText(i18n.t("claim_conflict"))).toBeVisible();
      expect(observer.getCurrentResult().isFetching).toBe(true);
    } finally {
      await act(async () => release());
      unsubscribe();
      client.clear();
    }
  });
  it("waits for the exact accepted assignment without waiting for an unrelated view", async () => {
    const offerId = "fa610000-0000-4000-8000-000000000001";
    const sessions = job.job_sessions.map((slot, index) => ({
      ...slot,
      id: `fa610000-0000-4000-8000-00000000000${index + 2}`,
      job_id: offerId,
    }));
    const published = { ...job, id: offerId, job_sessions: sessions };
    const acceptedClaim: Claim = {
      id: "fa610000-0000-4000-8000-000000000004",
      job_id: offerId,
      lecturer_id: "lecturer-a",
      status: "confirmed",
      amount: 2700,
      total_amount: 2700,
      currency: "EUR",
      rate_unit: "fixed_total",
      terms: "Fictional accepted agreement",
      terms_version: 1,
      created_at: job.created_at,
      assignment_sessions: sessions.map((slot) => ({
        ...slot,
        claim_id: "fa610000-0000-4000-8000-000000000004",
        released_at: null,
      })),
    };
    let resolveAllocation!: (value: { data: Claim; error: null }) => void;
    let resolveUnrelated!: (value: string[]) => void;
    const allocation = new Promise<{ data: Claim; error: null }>((resolve) => {
      resolveAllocation = resolve;
    });
    const unrelated = new Promise<string[]>((resolve) => {
      resolveUnrelated = resolve;
    });
    const lifecycleData = {
      version: 1,
      can_manage: false,
      can_edit: false,
      can_duplicate: false,
      claims: [],
    };
    const claimed = {
      ...published,
      status: "filled",
      confirmed_count: 1,
      open_positions: 0,
    };
    rpc.mockImplementation((name: string) => {
      if (name === "claim_job")
        return Promise.resolve({
          data: { status: "confirmed", claim_id: acceptedClaim.id },
          error: null,
        });
      const responses: Record<string, unknown> = {
        job_detail: claimed,
        job_lifecycle: lifecycleData,
        job_related_navigation: { course_id: null, rooms: [] },
        assignment_withdrawals: { can_review: false, claims: [], items: [] },
        comment_context: { can_post: false, can_moderate: false },
        resource_comments: [],
      };
      return {
        abortSignal: async () => ({
          data: responses[name] ?? null,
          error: null,
        }),
      };
    });
    allocationRead.mockReturnValue(allocation);
    calendarRead.mockResolvedValue(emptyCalendar);
    const client = setup(
      `/jobs/${offerId}`,
      false,
      {},
      ["lecturer"],
      [],
      (cache) => {
        cache.setQueryData(
          jobDetailQuery("lecturer-a", offerId).queryKey,
          published,
        );
        cache.setQueryData(
          ownJobClaimQuery("lecturer-a", offerId).queryKey,
          null,
        );
        cache.setQueryData(
          lifecycleQuery("lecturer-a", offerId).queryKey,
          lifecycleData,
        );
        cache.setQueryData(
          ["training-blocks", "review", "lecturer-a", offerId],
          null,
        );
      },
    );
    const otherKey = ["operations", "synthetic-other-course"];
    client.setQueryData(otherKey, []);
    const observer = new QueryObserver(client, {
      queryKey: otherKey,
      queryFn: () => unrelated,
    });
    const unsubscribe = observer.subscribe(() => {});
    const user = userEvent.setup();
    try {
      await user.click(
        screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
      );
      await user.click(
        screen.getByRole("button", { name: "Auftrag übernehmen" }),
      );
      await waitFor(() => expect(allocationRead).toHaveBeenCalledOnce());
      expect(screen.queryByText(i18n.t("confirmed"))).toBeNull();
      expect(screen.queryByText(acceptedClaim.terms)).toBeNull();

      await act(async () =>
        resolveAllocation({ data: acceptedClaim, error: null }),
      );
      expect(await screen.findByText(i18n.t("confirmed"))).toBeVisible();
      expect(screen.getByText(acceptedClaim.terms)).toBeVisible();
      expect(observer.getCurrentResult().isFetching).toBe(true);
    } finally {
      resolveAllocation({ data: acceptedClaim, error: null });
      resolveUnrelated([]);
      unsubscribe();
      client.clear();
    }
  });

  it("requires new consent when an offer version changes during a refetch", async () => {
    const user = userEvent.setup();
    const client = setup();
    await user.click(
      screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
    );
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeEnabled();
    await act(async () => {
      client.setQueryData(["jobs", "detail", "lecturer-a", "job-a"], {
        ...job,
        terms_version: 2,
        terms: "Updated terms",
      });
    });
    await waitFor(() => expect(screen.getByRole("checkbox")).not.toBeChecked());
    expect(
      screen.getByRole("button", { name: "Auftrag übernehmen" }),
    ).toBeDisabled();
    expect(
      rpc.mock.calls.filter(([name]) => name === "claim_job"),
    ).toHaveLength(0);
  });
  it.each([
    { amount: 301 },
    { total_amount: 1505 },
    { currency: "AUD" as const },
    { rate_unit: "per_hour" as const },
    { terms: "Revised assignment terms" },
  ])(
    "requires new consent when the displayed quote changes without a version change: %j",
    async (quote) => {
      const user = userEvent.setup();
      const client = setup();
      await user.click(
        screen.getByRole("checkbox", { name: "Konditionen akzeptieren" }),
      );
      expect(
        screen.getByRole("button", { name: "Auftrag übernehmen" }),
      ).toBeEnabled();
      await act(async () => {
        client.setQueryData(["jobs", "detail", "lecturer-a", "job-a"], {
          ...job,
          ...quote,
        });
      });
      await waitFor(() =>
        expect(screen.getByRole("checkbox")).not.toBeChecked(),
      );
      expect(
        screen.getByRole("button", { name: "Auftrag übernehmen" }),
      ).toBeDisabled();
      expect(
        rpc.mock.calls.filter(([name]) => name === "claim_job"),
      ).toHaveLength(0);
    },
  );
  it("renders the authorized empty session-range response without a catalogue preload", () => {
    setup("/jobs?from=2027-01-05&to=2027-01-06", true);
    expect(
      screen.getByText("Hier ist Raum für neue Möglichkeiten."),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("link", { name: /Python Block/ }),
    ).not.toBeInTheDocument();
  });
  it("renders the authorized combined text, currency and delivery result", () => {
    setup("/jobs?q=python&currency=EUR&delivery=online", true);
    expect(
      screen.getByRole("link", { name: "Python Block" }),
    ).toBeInTheDocument();
  });
});

// Access denial must hide previously authorized detail without trying a
// secondary offer projection. Transport and token failures still allow retry.
const filledJobId = "302ef67e-03ec-44fb-ad3a-f2397e7b81fd";

async function setupFailedDetail(error: unknown, cached = false) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, retryOnMount: false, staleTime: Infinity },
    },
  });
  failedDetailClients.push(client);
  rpc.mockImplementation(() => {
    const result = { data: null, error };
    const request = {
      abortSignal: () => request,
      then: (resolve: (value: unknown) => unknown) =>
        Promise.resolve(result).then(resolve),
    };
    return request;
  });
  client.setQueryData(["permissions", "lecturer-a"], []);
  client.setQueryData(["user-roles", "lecturer-a"], ["lecturer"]);
  client.setQueryData(["topics"], []);
  client.setQueryData(ownJobClaimQuery("lecturer-a", job.id).queryKey, null);
  client.setQueryData(["profile", "lecturer-a"], {
    time_zone: "Europe/Berlin",
  });
  const options = jobDetailQuery("lecturer-a", filledJobId);
  if (cached)
    client.setQueryData(options.queryKey, {
      ...job,
      id: filledJobId,
      title: "PRIVATE retained detail title",
      description: "PRIVATE retained detail description",
      terms: "PRIVATE retained agreed terms",
    });
  await expect(client.fetchQuery({ ...options, staleTime: 0 })).rejects.toBe(
    error,
  );
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[`/jobs/${filledJobId}`]}>
        <Routes>
          <Route path="/jobs/:id" element={<JobDetail />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

describe("denied or unavailable job details", () => {
  it.each([false, true])(
    "shows one generic notice after access denial without a waitlist or prior private detail: cached=%s",
    async (cached) => {
      await setupFailedDetail(
        { code: "42501", message: "Job access denied" },
        cached,
      );
      expect(
        screen.getByText("Dieser Auftrag ist derzeit nicht verfügbar."),
      ).toBeVisible();
      expect(
        screen.queryByText(/PRIVATE retained|Warteliste/),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Auftrag übernehmen" }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Erneut versuchen" }),
      ).not.toBeInTheDocument();
      expect(new Set(rpc.mock.calls.map(([name]) => name))).toEqual(
        new Set(["job_detail"]),
      );
    },
  );

  it.each([
    ["transport failure", new TypeError("Failed to fetch")],
    ["server failure", { code: "XX000", message: "Fictional server failure" }],
    [
      "expired authentication",
      { code: "PGRST301", message: "Fictional expired token" },
    ],
  ])(
    "retains retry ErrorState for %s without mounting a waitlist or stale detail",
    async (_label, error) => {
      await setupFailedDetail(error, true);
      const retry = screen.getByRole("button", { name: "Erneut versuchen" });
      expect(retry).toBeVisible();
      expect(screen.queryByText(/PRIVATE retained/)).not.toBeInTheDocument();
      expect(new Set(rpc.mock.calls.map(([name]) => name))).toEqual(
        new Set(["job_detail"]),
      );
      const reads = rpc.mock.calls.filter(
        ([name]) => name === "job_detail",
      ).length;
      await userEvent.click(retry);
      await waitFor(() =>
        expect(
          rpc.mock.calls.filter(([name]) => name === "job_detail"),
        ).toHaveLength(reads + 1),
      );
    },
  );
});

it("uses the scoped company detail without querying private material or rendering lecturer terms", async () => {
  setup(
    "/jobs/job-a",
    false,
    {
      dispatch_only: true,
      description: "Fictional company job summary",
      status: "filled",
      confirmed_count: 1,
    },
    ["client"],
  );
  expect(
    await screen.findByText("Fictional company job summary"),
  ).toBeVisible();
  const toolbar = within(document.querySelector(".job-detail-toolbar")!);
  expect(toolbar.getByText("Unternehmen: Example Academy")).toBeVisible();
  expect(toolbar.getByText("Vergeben")).toBeVisible();
  expect(toolbar.queryByText(/Dozierende:/)).not.toBeInTheDocument();
  expect(screen.queryByText("Version one")).not.toBeInTheDocument();
  expect(screen.getByRole("link", { name: /zurück/i })).toHaveAttribute(
    "href",
    "/courses",
  );
  expect(rpc).not.toHaveBeenCalledWith(
    "job_related_navigation",
    expect.anything(),
  );
  expect(rpc).not.toHaveBeenCalledWith("job_briefing", expect.anything());
  expect(rpc).not.toHaveBeenCalledWith(
    "job_building_block_reference",
    expect.anything(),
  );
});

it("scopes native assignment and calendar reads to the actor and offer window", async () => {
  allocationRead.mockResolvedValue({ data: null, error: null });
  calendarRead.mockResolvedValue(emptyCalendar);
  const client = new QueryClient();
  failedDetailClients.push(client);
  const offered = jobSessionWindow(job.job_sessions)!;
  await Promise.all([
    client.fetchQuery(ownJobClaimQuery("lecturer-a", job.id)),
    client.fetchQuery(calendarAssignmentsQuery("lecturer-a", offered.window)),
  ]);
  expect(allocationRead).toHaveBeenCalledWith({
    p_actor: "lecturer-a",
    p_job_id: job.id,
  });
  expect(calendarRead).toHaveBeenCalledWith(
    {
      p_actor: "lecturer-a",
      p_kind: "assignments",
      p_from: offered.window.from,
      p_to: offered.window.to,
      p_after_at: undefined,
      p_after_id: undefined,
    },
    expect.any(AbortSignal),
  );
  expect(from).not.toHaveBeenCalled();
});

it("limits compatibility reads to one own claim and active assignment intervals when native routes are missing", async () => {
  vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  rpc.mockImplementation((name: string) => {
    const request = Promise.resolve({
      data: null,
      error: { code: "PGRST202", message: name },
    });
    return Object.assign(request, { abortSignal: () => request });
  });
  const exact = {
    select: vi.fn(() => exact),
    is: vi.fn(() => exact),
    eq: vi.fn(() => exact),
    abortSignal: vi.fn(() => exact),
    maybeSingle: async () => ({ data: null, error: null }),
  };
  const window = {
    select: vi.fn(() => window),
    eq: vi.fn(() => window),
    lt: vi.fn(() => window),
    gt: vi.fn(() => window),
    is: vi.fn(() => window),
    order: vi.fn(() => window),
    range: vi.fn(() => window),
    abortSignal: vi.fn(async () => ({ data: [], error: null })),
  };
  from.mockImplementation((table) => (table === "job_claims" ? exact : window));
  const client = new QueryClient();
  failedDetailClients.push(client);
  const offered = jobSessionWindow(job.job_sessions)!;
  await Promise.all([
    client.fetchQuery(ownJobClaimQuery("lecturer-a", job.id)),
    client.fetchQuery(calendarAssignmentsQuery("lecturer-a", offered.window)),
  ]);
  expect(from.mock.calls).toEqual([["job_claims"], ["assignment_sessions"]]);
  expect(exact.eq.mock.calls).toEqual([
    ["lecturer_id", "lecturer-a"],
    ["job_id", job.id],
    ["status", "confirmed"],
  ]);
  expect(window.eq).toHaveBeenCalledWith("lecturer_id", "lecturer-a");
  expect(window.eq).toHaveBeenCalledWith("job_claims.status", "confirmed");
  expect(window.is).toHaveBeenCalledWith("released_at", null);
  expect(window.lt).toHaveBeenCalledWith(
    "starts_at",
    "2027-01-10T14:00:00.000Z",
  );
  expect(window.gt).toHaveBeenCalledWith("ends_at", "2027-01-01T08:00:00.000Z");
  expect(window.range).toHaveBeenCalledWith(0, 249);
});

it("shows the assigned lecturer their recorded internal fee without reading customer pricing", async () => {
  const internalClaim: Claim = {
    id: "internal-claim",
    job_id: job.id,
    lecturer_id: "lecturer-a",
    status: "confirmed",
    amount: 0,
    currency: "EUR",
    rate_unit: "fixed_total",
    total_amount: 0,
    terms: "Fictional internal terms",
    terms_version: 1,
    created_at: job.created_at,
    assignment_sessions: [],
  };
  const client = setup(
    "/jobs/job-a",
    false,
    { company_internal: true, status: "filled", confirmed_count: 1 },
    ["lecturer"],
    [],
    (queryClient) =>
      queryClient.setQueryData(
        ownJobClaimQuery("lecturer-a", job.id).queryKey,
        internalClaim,
      ),
  );
  expect(
    await within(screen.getByRole("complementary")).findByText(/^0,00\s*€$/),
  ).toBeVisible();
  expect(rpc).not.toHaveBeenCalledWith(
    "internal_course_price",
    expect.anything(),
  );
  client.clear();
});

it("shows the accepted total once with any agreed line items beside it", async () => {
  const client = setup();
  const retained: Claim = {
    id: "retained-claim",
    job_id: job.id,
    lecturer_id: "lecturer-a",
    status: "confirmed",
    amount: 2715.44,
    currency: "EUR",
    rate_unit: "fixed_total",
    total_amount: 2715.44,
    terms: "Accepted fictional terms",
    terms_version: 1,
    created_at: job.created_at,
    assignment_sessions: [],
  };
  await act(async () => {
    client.setQueryData(
      ["training-assignment-compensation", "lecturer-a", retained.id],
      {
        currency: retained.currency,
        base_amount: 2480.44,
        total_amount: retained.total_amount,
        components: [
          { kind: "material", label: "Fiktiver Zuschlag", amount: 235 },
        ],
      },
    );
    client.setQueryData(
      ownJobClaimQuery("lecturer-a", job.id).queryKey,
      retained,
    );
  });
  const sidebar = within(screen.getByRole("complementary"));
  const acceptedTotal = /2\.715,44\s*€/;
  expect(await sidebar.findByText(acceptedTotal)).toBeVisible();
  expect(await sidebar.findByText("Fiktiver Zuschlag")).not.toBeVisible();
  await userEvent.click(await sidebar.findByText("Vergütungsbausteine"));
  expect(sidebar.getByText("Fiktiver Zuschlag")).toBeVisible();
  expect(screen.getAllByText(acceptedTotal)).toHaveLength(1);
});

it("shows current assigned times without displaying released offer dates as personal sessions", async () => {
  await i18n.changeLanguage("de");
  const client = setup();
  const retained: Claim = {
    id: "retained-claim",
    job_id: job.id,
    lecturer_id: "lecturer-a",
    status: "confirmed",
    amount: 400,
    currency: "EUR",
    rate_unit: "per_day",
    total_amount: 400,
    terms: "Version one",
    terms_version: 1,
    created_at: job.created_at,
    assignment_sessions: job.job_sessions.map((session, index) => ({
      ...session,
      claim_id: "retained-claim",
      released_at: index === 0 ? "2026-12-01T00:00:00Z" : null,
    })),
  };
  await act(async () =>
    client.setQueryData(
      ownJobClaimQuery("lecturer-a", job.id).queryKey,
      retained,
    ),
  );
  expect(
    await screen.findByRole("heading", { name: "Meine zugewiesenen Termine" }),
  ).toBeVisible();
  expect(document.querySelector(".session-list")).toHaveTextContent(
    "10.01.2027",
  );
  expect(document.querySelector(".session-list")).not.toHaveTextContent(
    "01.01.2027",
  );
});

it("keeps offer dates and terms out of an unverified allocation and recovers the exact assignment on retry", async () => {
  const user = userEvent.setup();
  const confirmed: Claim = {
    id: "confirmed-claim",
    job_id: job.id,
    lecturer_id: "lecturer-a",
    status: "confirmed",
    amount: 2715.44,
    currency: "EUR",
    rate_unit: "fixed_total",
    total_amount: 2715.44,
    terms: "Accepted fictional terms",
    terms_version: 1,
    created_at: job.created_at,
    assignment_sessions: [
      {
        ...job.job_sessions[1],
        claim_id: "confirmed-claim",
        released_at: null,
      },
    ],
  };
  let endRead: (value: { data: null; error: Error }) => void = () => {};
  const stalled = new Promise((resolve) => {
    endRead = resolve;
  });
  allocationRead
    .mockResolvedValue({ data: confirmed, error: null })
    .mockReturnValueOnce(stalled);
  const client = setup("/jobs/job-a", false, {
    status: "filled",
    confirmed_count: 1,
    terms: "Current marketplace terms",
  });
  const key = ownJobClaimQuery("lecturer-a", job.id).queryKey;
  await act(async () => {
    void client.refetchQueries({ queryKey: key, exact: true });
  });

  const pending = await screen.findByRole("group", {
    name: "Meine Auftragsdaten",
  });
  const section = within(pending);
  expect(section.getByRole("status")).toHaveTextContent("Wird geladen");
  expect(
    screen.queryByText("Current marketplace terms"),
  ).not.toBeInTheDocument();
  expect(document.querySelector(".session-list")).not.toBeInTheDocument();

  await act(async () => endRead({ data: null, error: new Error("timeout") }));
  const error = await section.findByRole("alert");
  expect(
    screen.queryByText("Current marketplace terms"),
  ).not.toBeInTheDocument();
  expect(screen.queryByRole("complementary")).not.toBeInTheDocument();
  expect(document.querySelector(".session-list")).not.toBeInTheDocument();

  await user.click(
    within(error).getByRole("button", { name: "Erneut versuchen" }),
  );
  expect(allocationRead).toHaveBeenCalledTimes(2);
  expect(await screen.findByText("Accepted fictional terms")).toBeVisible();
  expect(screen.getByText(/2\.715,44\s*€/)).toBeVisible();
  expect(document.querySelector(".session-list")).toHaveTextContent(
    "10.01.2027",
  );
  expect(document.querySelector(".session-list")).not.toHaveTextContent(
    "01.01.2027",
  );
  expect(screen.getByRole("link", { name: "Zum Kalender" })).toHaveAttribute(
    "href",
    `/calendar?assignment=${job.id}`,
  );
  expect(
    screen.getByRole("link", { name: "Abrechnung öffnen" }),
  ).toHaveAttribute("href", `/finance?claim=${confirmed.id}`);
  client.clear();
});
