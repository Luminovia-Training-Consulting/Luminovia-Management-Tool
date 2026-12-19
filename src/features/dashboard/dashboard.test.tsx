/**
 * Regressions for bounded personal previews, denied access, actor changes and shared query
 * observers. Controlled UI data do not replace native permission checks.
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
import { MemoryRouter } from "react-router-dom";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { userRolesQuery } from "../../lib/queries";
import { Dashboard } from "./dashboard";
import { DashboardWidgets } from "./widgets";
import {
  dashboardPreferencesKey,
  defaultDashboardPreferences,
} from "./personal-api";
import { notificationPreviewQuery } from "../notifications/api";
import { DateTime } from "luxon";
import { type ReactNode } from "react";

const fake = vi.hoisted(() => ({
  actor: "dashboard-a",
  roles: ["lecturer"],
  tables: {} as Record<string, unknown>,
  rpcData: {} as Record<string, unknown>,
  rpcDelays: {} as Record<string, Promise<void>>,
  errors: {} as Record<string, unknown>,
  calls: [] as { method: string; table: string; args: unknown[] }[],
  rpc: vi.fn(),
  from: vi.fn(),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: fake.actor } } }),
}));
vi.mock("../../lib/supabase", () => ({ db: () => fake }));
vi.mock("../commercial/financial-summary-cards", () => ({
  FinancialSummaryCards: ({ paidThisMonth }: { paidThisMonth?: ReactNode }) =>
    paidThisMonth ?? null,
}));

const clients: QueryClient[] = [];

/** Create an instant relative to test time so preview filtering is not tied to a fixed date. */
function ahead(days: number) {
  return new Date(Date.now() + days * 86400000).toISOString();
}

/** Create a fictional offer with explicit variants for dashboard filtering/previews. */
function job(id: string, extra: Record<string, unknown> = {}) {
  return {
    id: crypto.randomUUID(),
    description: "Fictional source",
    customer_name: "Fictional customer",
    delivery_type: "online",
    location: "",
    time_zone: "Europe/Berlin",
    amount: 100,
    total_amount: 100,
    currency: "EUR",
    rate_unit: "fixed_total",
    terms: "Fictional terms",
    terms_version: 1,
    requires_contract: false,
    capacity: 1,
    capacity_basis: "single_position",
    created_at: ahead(-1),
    confirmed_count: 0,
    open_positions: 1,
    title: `Fictional ${id}`,
    status: "published",
    claim_deadline: null,
    job_sessions: [],
    job_requirements: [],
    ...extra,
  };
}

beforeEach(async () => {
  vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  await i18n.changeLanguage("de");
  fake.actor = "dashboard-a";
  fake.roles = ["lecturer"];
  fake.calls = [];
  fake.errors = {};
  fake.rpcDelays = {};
  fake.tables = {
    profiles: {
      id: fake.actor,
      display_name: "Fictional Ada",
      time_zone: "Australia/Brisbane",
    },
    jobs: [],
    job_claims: [],
    contracts: [
      {
        id: "pending",
        title: "Personal receipt pending",
        expires_at: ahead(4),
      },
    ],
    personal_events: [
      {
        id: "own-event",
        user_id: fake.actor,
        title: "My private preparation",
        starts_at: ahead(2),
        ends_at: ahead(2.1),
        time_zone: "Europe/Berlin",
      },
    ],
    documents: [
      {
        id: "file-a",
        original_name: "Fictional handout.txt",
        kind: "material",
        created_at: ahead(-1),
      },
    ],
    course_runs: [],
  };
  fake.rpcData = {
    dashboard_preferences: defaultDashboardPreferences,
    teaching_day: {
      day: "2026-11-24",
      time_zone: "Europe/Berlin",
      sessions: [],
    },
    job_dashboard: {
      open_count: 0,
      assignment_count: 0,
      next_session_count: 0,
      matching: false,
      suggestions: [],
      next_assignments: [],
      management: null,
      as_of: ahead(0),
    },
    get_my_permissions: [],
    dashboard_next_course_preparation: null,
    analytics_report: {
      time_zone: "Australia/Brisbane",
      can_model_pipeline: false,
      months: [
        {
          month: DateTime.now()
            .setZone("Australia/Brisbane")
            .startOf("month")
            .toISODate(),
          history: true,
          forecast: true,
          past_assignments: 1,
          future_assignments: 1,
          past_minutes: 60,
          future_minutes: 60,
          open_positions: null,
          currencies: Object.fromEntries(
            ["EUR", "AUD"].map((currency) => [
              currency,
              {
                past_net: 60,
                future_net: 120,
                past_gross: null,
                future_gross: null,
                missing_gross: null,
                lecturer_cash: currency === "EUR" ? 30 : 0,
                customer_cash: null,
              },
            ]),
          ),
        },
      ],
    },
    notification_inbox: {
      items: [
        {
          id: "6f1be4c1-9910-4f22-a3e0-d92b60bc8ee4",
          kind: "chat_message",
          title: "Fictional course update",
          href: "/chats?room=room-a",
          created_at: ahead(-1),
          read_at: null,
        },
      ],
      unread_count: 2,
      as_of: ahead(0),
    },
    chat_rooms_with_manual_unread: [
      { id: "room-a", title: "Fictional room", unread_count: 3 },
    ],
  };
  fake.rpc.mockReset().mockImplementation((name: string, args?: unknown) => {
    fake.calls.push({ method: "rpc", table: name, args: [args] });
    const lookup = (args as { p_lookup?: string } | undefined)?.p_lookup;
    const data = () => {
      if (name === "session_directory" && lookup === "roles") return fake.roles;
      if (name === "session_directory" && lookup === "profile")
        return fake.tables.profiles;
      if (name === "my_assignment_fees") return fake.tables.job_claims;
      return name === "job_offers" ? fake.tables.jobs : fake.rpcData[name];
    };
    const courseLibraryMissing =
      name === "course_library" && fake.rpcData.course_library === undefined
        ? {
            code: "PGRST202",
            message:
              "Searched for the function public.course_library without matches",
          }
        : null;
    const builder = {
      abortSignal: () => builder,
      then: (resolve: (result: unknown) => unknown) =>
        Promise.resolve(fake.rpcDelays[name]).then(() =>
          resolve({
            data: data(),
            error:
              fake.errors[name] ??
              courseLibraryMissing ??
              (name === "job_offers" ? fake.errors.jobs : null),
          }),
        ),
    };
    return builder;
  });
  fake.from.mockReset().mockImplementation((table: string) => {
    fake.calls.push({ method: "from", table, args: [] });
    const builder: Record<string, unknown> = {};
    for (const method of [
      "select",
      "eq",
      "in",
      "is",
      "gt",
      "lt",
      "lte",
      "not",
      "or",
      "order",
      "limit",
      "range",
      "abortSignal",
      "maybeSingle",
    ])
      builder[method] = (...args: unknown[]) => {
        fake.calls.push({ method, table, args });
        return builder;
      };
    builder.then = (resolve: (result: unknown) => unknown) =>
      Promise.resolve({
        data: fake.tables[table],
        error: fake.errors[table] ?? null,
      }).then(resolve);
    return builder;
  });
});
afterEach(() => {
  cleanup();
  for (const client of clients.splice(0)) client.clear();
  vi.useRealTimers();
  vi.unstubAllEnvs();
});

/** Observe the shell's actual inbox and role keys to detect extra dashboard requests. */
function SharedShellObserver() {
  useQuery(notificationPreviewQuery(fake.actor));
  useQuery(userRolesQuery(fake.actor));
  return null;
}

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(onlyWidgets = false, sharedObserver = false) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: 15000 } },
  });
  clients.push(client);
  const view = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter>
        {sharedObserver && <SharedShellObserver />}
        {onlyWidgets ? (
          <DashboardWidgets
            actor={fake.actor}
            teaching={fake.roles.includes("lecturer")}
            jobCounts={
              (
                fake.rpcData.job_dashboard as {
                  management: {
                    drafts: number;
                    expired: number;
                    upcoming: number;
                  } | null;
                }
              ).management ?? undefined
            }
          />
        ) : (
          <Dashboard />
        )}
      </MemoryRouter>
    </QueryClientProvider>
  );
  const result = render(view());
  return { ...result, client, update: () => result.rerender(view()) };
}

const rpcCalls = (name: string) =>
  fake.calls.filter((call) => call.method === "rpc" && call.table === name);

const roleReads = () =>
  rpcCalls("session_directory").filter(
    ({ args }) => (args[0] as { p_lookup: string }).p_lookup === "roles",
  );

describe("role-aware dashboard previews", () => {
  it("shows the lecturer the unread removal reason on the dashboard", async () => {
    fake.rpcData.notification_inbox = {
      items: [
        {
          id: "6f1be4c1-9910-4f22-a3e0-d92b60bc8ee4",
          kind: "claim_cancelled",
          title: "Fictional removed assignment",
          assignment_removed: true,
          removal_reason: "Fictional scheduling conflict",
          href: null,
          created_at: ahead(-1),
          read_at: null,
        },
      ],
      unread_count: 1,
      as_of: ahead(0),
    };
    setup();
    const notice = (
      await screen.findByText("Fictional scheduling conflict")
    ).closest("[role=alert]");
    expect(notice).toHaveTextContent("Fictional removed assignment");
    expect(notice).toHaveTextContent("Fictional scheduling conflict");
  });

  it("waits for the saved layout before loading widgets and keeps hidden reads out after a failed refresh", async () => {
    let release!: () => void;
    fake.rpcDelays.dashboard_preferences = new Promise<void>((resolve) => {
      release = resolve;
    });
    fake.rpcData.dashboard_preferences = {
      ...defaultDashboardPreferences,
      hidden_widgets: ["contracts", "files"],
    };
    const { client } = setup();
    expect(
      await screen.findByRole("heading", { name: "Einnahmen diesen Monat" }),
    ).toBeVisible();
    expect(rpcCalls("dashboard_preferences")).toHaveLength(1);
    const hiddenReads = () =>
      fake.calls.filter(
        ({ method, table }) =>
          method === "from" && ["contracts", "documents"].includes(table),
      );
    expect(hiddenReads()).toEqual([]);
    await act(async () => release());
    expect(
      await screen.findByText("Mein Unterrichtstag", { selector: "summary" }),
    ).toBeVisible();
    expect(hiddenReads()).toEqual([]);
    fake.errors.dashboard_preferences = {
      code: "",
      message: "temporary read failure",
    };
    await act(async () => {
      await client.invalidateQueries({
        queryKey: dashboardPreferencesKey(fake.actor),
      });
    });
    expect(
      await screen.findByText("Mein Unterrichtstag", { selector: "summary" }),
    ).toBeVisible();
    expect(hiddenReads()).toEqual([]);
  });

  it("removes a cached assignment notice when its inbox refresh is denied", async () => {
    fake.rpcData.notification_inbox = {
      items: [
        {
          id: "6f1be4c1-9910-4f22-a3e0-d92b60bc8ee4",
          kind: "claim_cancelled",
          title: "Fictional revoked notification",
          assignment_removed: true,
          removal_reason: "Fictional private removal reason",
          href: null,
          read_at: null,
          created_at: ahead(0),
        },
      ],
      unread_count: 1,
      as_of: ahead(0),
    };
    const { client } = setup();
    expect(
      await screen.findByText("Fictional private removal reason"),
    ).toBeVisible();
    fake.errors.notification_inbox = { code: "42501", message: "denied" };
    await act(async () => {
      await client.invalidateQueries({
        queryKey: notificationPreviewQuery(fake.actor).queryKey,
      });
    });
    await waitFor(() =>
      expect(
        screen.queryByText("Fictional private removal reason"),
      ).not.toBeInTheDocument(),
    );
  });

  it("provides a named page-level heading", async () => {
    setup();
    expect(await screen.findByRole("heading", { level: 1 })).toHaveTextContent(
      "Fictional",
    );
  });
  it("starts and shows independent previews while the job summary is still pending", async () => {
    let release!: () => void;
    fake.rpcDelays.job_dashboard = new Promise<void>((resolve) => {
      release = resolve;
    });
    (fake.rpcData.job_dashboard as { suggestions: unknown[] }).suggestions = [
      job("delayed offer"),
    ];
    setup();
    expect(
      await screen.findByText("Mein Unterrichtstag", { selector: "summary" }),
    ).toBeVisible();
    expect(
      await screen.findByRole("heading", { name: "Einnahmen diesen Monat" }),
    ).toBeVisible();
    expect(rpcCalls("job_dashboard")).toHaveLength(1);
    const offers = screen.getByRole("region", { name: i18n.t("openJobs") });
    expect(within(offers).getByRole("status")).toBeVisible();
    expect(
      within(offers).queryByText(i18n.t("dashboard:noOpenJobs")),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText("Fictional delayed offer"),
    ).not.toBeInTheDocument();
    await act(async () => release());
    expect(await screen.findByText("Fictional delayed offer")).toBeVisible();
  });
  it("shows a short empty jobs message with a link to browse the catalogue", async () => {
    setup();
    const offers = within(
      await screen.findByRole("region", { name: i18n.t("openJobs") }),
    );
    expect(
      await offers.findByText(i18n.t("dashboard:noOpenJobs")),
    ).toBeVisible();
    expect(
      offers.getByRole("link", { name: i18n.t("dashboard:browseJobs") }),
    ).toHaveAttribute("href", "/jobs");
  });
  it("a denied job refresh hides the retained offers and retries just the jobs widget", async () => {
    (fake.rpcData.job_dashboard as { suggestions: unknown[] }).suggestions = [
      job("previously authorized offer"),
    ];
    const { client } = setup();
    expect(
      await screen.findByText("Fictional previously authorized offer"),
    ).toBeVisible();
    fake.errors.job_dashboard = { code: "42501", message: "revoked" };
    await act(async () => {
      await client.invalidateQueries({
        queryKey: ["jobs", "dashboard", fake.actor],
      });
    });
    const offers = screen.getByRole("region", { name: i18n.t("openJobs") });
    expect(await within(offers).findByRole("alert")).toBeVisible();
    expect(
      screen.queryByText("Fictional previously authorized offer"),
    ).not.toBeInTheDocument();
    expect(
      screen.getByText("Mein Unterrichtstag", { selector: "summary" }),
    ).toBeVisible();
    expect(
      screen.getByRole("heading", { name: "Einnahmen diesen Monat" }),
    ).toBeVisible();

    delete fake.errors.job_dashboard;
    fireEvent.click(
      within(offers).getByRole("button", { name: i18n.t("retry") }),
    );
    expect(
      await screen.findByText("Fictional previously authorized offer"),
    ).toBeVisible();
    expect(rpcCalls("job_dashboard")).toHaveLength(3);
    expect(roleReads()).toHaveLength(1);
  });
  it("accepts a restricted suggestion without inventing a zero-price compensation", async () => {
    (fake.rpcData.job_dashboard as { suggestions: unknown[] }).suggestions = [
      job("restricted quote", { amount: null, total_amount: null }),
    ];
    setup();
    expect(await screen.findByText("Fictional restricted quote")).toBeVisible();
    expect(screen.getByText("Honorar geschützt")).toBeVisible();
    expect(screen.queryByText(/^0,00/)).not.toBeInTheDocument();
    expect(rpcCalls("job_dashboard")).toHaveLength(1);
  });
  it("keeps one confirmed-assignment list and omits the retired personal previews", async () => {
    setup();
    expect(
      await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
    ).toBeVisible();
    for (const text of [
      "Mein Kalender im Blick",
      "Fictional handout.txt",
      "Personal receipt pending",
      "Fictional course update",
      "My private preparation",
    ])
      expect(screen.queryByText(text)).not.toBeInTheDocument();
    expect(
      fake.calls.filter(
        ({ method, table }) =>
          method === "from" &&
          [
            "personal_events",
            "contracts",
            "documents",
            "lecturer_topics",
          ].includes(table),
      ),
    ).toEqual([]);
    expect(rpcCalls("chat_rooms_with_manual_unread")).toHaveLength(0);
  });

  it("combines the next assignment with its own actionable preparation step", async () => {
    const jobId = crypto.randomUUID();
    const courseId = crypto.randomUUID();
    const assignment = {
      id: crypto.randomUUID(),
      starts_at: ahead(1),
      ends_at: ahead(1.1),
      job: { id: jobId, title: "Fictional confirmed class" },
    };
    (
      fake.rpcData.job_dashboard as { next_assignments: unknown[] }
    ).next_assignments = [
      assignment,
      {
        ...assignment,
        id: crypto.randomUUID(),
        starts_at: ahead(2),
        ends_at: ahead(2.1),
      },
    ];
    fake.rpcData.dashboard_next_course_preparation = {
      id: courseId,
      step: { code: "delivery", responsible: "company" },
    };
    setup();
    const next = await screen.findByRole("region", {
      name: "Meine nächsten Einsätze",
    });
    expect(
      within(next).getAllByRole("link", { name: "Fictional confirmed class" }),
    ).toHaveLength(1);
    expect(
      await within(next).findByRole("heading", {
        name: "Vorbereitung für den nächsten Auftrag",
      }),
    ).toBeVisible();
    expect(within(next).getByText(/Meeting-Link.*Unternehmen/)).toBeVisible();
    expect(
      within(next).getByRole("link", { name: "Vorbereitung öffnen" }),
    ).toHaveAttribute("href", `/readiness/${courseId}`);
    expect(fake.rpc).toHaveBeenCalledWith("dashboard_next_course_preparation", {
      p_job_id: jobId,
    });
    expect(rpcCalls("dashboard_next_course_preparation")).toHaveLength(1);
    expect(rpcCalls("course_readiness")).toHaveLength(0);
  });

  it("expires the last confirmed session on an open dashboard without refetching", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    (
      fake.rpcData.job_dashboard as { next_assignments: unknown[] }
    ).next_assignments = [
      {
        id: crypto.randomUUID(),
        starts_at: ahead(-0.5),
        ends_at: new Date(Date.now() + 2000).toISOString(),
        job: { id: crypto.randomUUID(), title: "Finishing confirmed class" },
      },
    ];
    setup();
    await act(async () => vi.advanceTimersByTimeAsync(100));
    expect(screen.getByText("Finishing confirmed class")).toBeVisible();
    await act(async () => vi.advanceTimersByTimeAsync(1900));
    expect(screen.queryByText("Finishing confirmed class")).toBeNull();
    expect(
      screen.getByText("Du hast noch keine bestätigten Einsätze."),
    ).toBeVisible();
    expect(rpcCalls("job_dashboard")).toHaveLength(1);
  });

  it("refreshes the bounded preview when a session leaves more upcoming dates to show", async () => {
    vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
    const summary = fake.rpcData.job_dashboard as {
      next_session_count: number;
      next_assignments: unknown[];
    };
    summary.next_session_count = 2;
    summary.next_assignments = [
      {
        id: crypto.randomUUID(),
        starts_at: ahead(-0.5),
        ends_at: new Date(Date.now() + 2000).toISOString(),
        job: { id: crypto.randomUUID(), title: "Finishing confirmed class" },
      },
    ];
    setup();
    await act(async () => vi.advanceTimersByTimeAsync(100));
    expect(screen.getByText("Finishing confirmed class")).toBeVisible();
    summary.next_session_count = 1;
    summary.next_assignments = [
      {
        id: crypto.randomUUID(),
        starts_at: ahead(1),
        ends_at: ahead(1.1),
        job: { id: crypto.randomUUID(), title: "Next confirmed class" },
      },
    ];
    await act(async () => vi.advanceTimersByTimeAsync(1950));
    expect(screen.queryByText("Finishing confirmed class")).toBeNull();
    expect(screen.getByText("Next confirmed class")).toBeVisible();
    expect(rpcCalls("job_dashboard")).toHaveLength(2);
  });

  it.each([0, 490])(
    "shows an explicit internal fee of %i without fetching a second amount",
    async (total_amount) => {
      (
        fake.rpcData.job_dashboard as { next_assignments: unknown[] }
      ).next_assignments = [
        {
          id: crypto.randomUUID(),
          starts_at: ahead(1),
          ends_at: ahead(1.1),
          accepted_fee: { total_amount, currency: "EUR" },
          job: {
            id: crypto.randomUUID(),
            title: "Internal teaching with fee",
            company_internal: true,
          },
        },
      ];
      setup();
      const next = within(
        await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
      );
      expect(await next.findByText("Auftragshonorar")).toBeVisible();
      expect(next.getByText(new RegExp(`^${total_amount},00`))).toBeVisible();
      expect(next.queryByText("Keine Abrechnung im Portal")).toBeNull();
      expect(
        fake.calls.filter(({ table }) =>
          ["job_claims", "my_assignment_fees"].includes(table),
        ),
      ).toHaveLength(0);
    },
  );

  it("describes company-internal billing without requesting or inventing a fee", async () => {
    (
      fake.rpcData.job_dashboard as { next_assignments: unknown[] }
    ).next_assignments = [
      {
        id: crypto.randomUUID(),
        starts_at: ahead(1),
        ends_at: ahead(1.1),
        job: {
          id: crypto.randomUUID(),
          title: "Fictional internal teaching",
          company_internal: true,
        },
      },
    ];
    setup();
    const next = within(
      await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
    );
    expect(await next.findByText("Keine Abrechnung im Portal")).toBeVisible();
    expect(next.queryByText("Auftragshonorar")).toBeNull();
    expect(
      fake.calls.filter(({ table }) =>
        ["job_claims", "my_assignment_fees"].includes(table),
      ),
    ).toHaveLength(0);
  });

  it("shows received amounts in the own profile month without including forecast amounts", async () => {
    setup();
    const paid = (
      await screen.findByRole("heading", { name: "Einnahmen diesen Monat" })
    ).parentElement!;
    expect(await within(paid).findByText(/30,00/)).toBeVisible();
    expect(within(paid).queryByText(/120,00/)).not.toBeInTheDocument();
    const forecast = await screen.findByRole("link", {
      name: /^Monatsausblick/,
    });
    expect(forecast).toHaveAttribute("href", "/finance");
    expect(forecast).toHaveTextContent("Honorar für neu beginnende Aufträge");
    expect(within(forecast).getByText(/2\s*Std\./)).toBeVisible();
    expect(within(forecast).getAllByText(/120,00/)).toHaveLength(2);
    expect(within(forecast).getByText(/AU\$|AUD/)).toBeVisible();
    expect(within(forecast).queryByText(/30,00/)).toBeNull();
    expect(within(forecast.parentElement!).getAllByRole("link")).toHaveLength(
      4,
    );
    const month = DateTime.now().setZone("Australia/Brisbane").startOf("month");
    expect(rpcCalls("analytics_report")).toHaveLength(1);
    expect(rpcCalls("analytics_report")[0].args[0]).toEqual({
      p_scope: "personal",
      p_organisation_id: null,
      p_from: month.toISODate(),
      p_until: month.plus({ months: 1 }).toISODate(),
    });
  });
  it.each([
    { amount: 123.45, display: "123,45 CHF" },
    { amount: 0, display: "0,00 CHF" },
    { amount: null, display: "Nicht verfügbar" },
  ])(
    "shows the accepted whole-assignment fee as $display",
    async ({ amount, display }) => {
      const jobId = crypto.randomUUID();
      const assignment = {
        id: crypto.randomUUID(),
        starts_at: ahead(1),
        ends_at: ahead(1.1),
        job: { id: jobId, title: "Confirmed assignment with a fee" },
      };
      (
        fake.rpcData.job_dashboard as { next_assignments: unknown[] }
      ).next_assignments = [assignment];
      fake.tables.job_claims = [
        { job_id: jobId, total_amount: amount, currency: "CHF" },
      ];
      setup();
      const next = within(
        await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
      );
      expect(await next.findByText(display)).toBeVisible();
      expect(next.getByText("Auftragshonorar")).toBeVisible();
      expect(rpcCalls("my_assignment_fees").map(({ args }) => args[0])).toEqual(
        [{ p_actor: fake.actor, p_job_ids: [jobId] }],
      );
      expect(fake.calls.some(({ table }) => table === "job_claims")).toBe(
        false,
      );
    },
  );
  it("does not bypass a denied fee request with a direct claim read", async () => {
    const id = crypto.randomUUID();
    (
      fake.rpcData.job_dashboard as { next_assignments: unknown[] }
    ).next_assignments = [
      {
        id: crypto.randomUUID(),
        starts_at: ahead(1),
        ends_at: ahead(1.1),
        job: { id, title: "Restricted assignment" },
      },
    ];
    fake.errors.my_assignment_fees = { code: "42501", message: "Denied" };
    setup();
    const next = within(
      await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
    );
    expect(await next.findByText("Nicht verfügbar")).toBeVisible();
    expect(rpcCalls("my_assignment_fees")).toHaveLength(1);
    expect(fake.calls.some(({ table }) => table === "job_claims")).toBe(false);
  });

  it("uses one minimal fee query for multiple billable jobs and skips internal jobs", async () => {
    const jobs = [
      { id: crypto.randomUUID(), title: "Fictional first class" },
      {
        id: crypto.randomUUID(),
        title: "Fictional internal class",
        company_internal: true,
      },
      { id: crypto.randomUUID(), title: "Fictional final class" },
    ];
    (
      fake.rpcData.job_dashboard as { next_assignments: unknown[] }
    ).next_assignments = jobs.map((job, index) => ({
      id: crypto.randomUUID(),
      starts_at: ahead(index + 1),
      ends_at: ahead(index + 1.1),
      job,
    }));
    fake.tables.job_claims = [
      { job_id: jobs[0].id, total_amount: 290, currency: "EUR" },
      { job_id: jobs[2].id, total_amount: 321, currency: "CHF" },
    ];
    setup();
    const next = within(
      await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
    );
    expect(await next.findByText(/290,00/)).toBeVisible();
    expect(next.getByText(/321,00.*CHF/)).toBeVisible();
    expect(next.getByText("Keine Abrechnung im Portal")).toBeVisible();
    expect(rpcCalls("my_assignment_fees").map(({ args }) => args[0])).toEqual([
      { p_actor: fake.actor, p_job_ids: [jobs[0].id, jobs[2].id].sort() },
    ]);
    expect(fake.calls.some(({ table }) => table === "job_claims")).toBe(false);
  });
  it("uses the current projected own fee and skips the raw claim request", async () => {
    const jobs = [
      { id: crypto.randomUUID(), title: "Fictional corrected class" },
      { id: crypto.randomUUID(), title: "Fictional unavailable fee" },
    ];
    (
      fake.rpcData.job_dashboard as { next_assignments: unknown[] }
    ).next_assignments = jobs.map((job, index) => ({
      id: crypto.randomUUID(),
      starts_at: ahead(index + 1),
      ends_at: ahead(index + 1.1),
      job,
      accepted_fee:
        index === 0 ? { total_amount: 187.25, currency: "EUR" } : null,
    }));
    fake.tables.job_claims = [
      { job_id: jobs[0].id, total_amount: 120, currency: "EUR" },
    ];
    setup();
    const next = within(
      await screen.findByRole("region", { name: "Meine nächsten Einsätze" }),
    );
    expect(await next.findByText(/187,25/)).toBeVisible();
    expect(next.getByText("Nicht verfügbar")).toBeVisible();
    expect(next.queryByText(/120,00/)).toBeNull();
    expect(
      fake.calls.filter(({ table }) =>
        ["job_claims", "my_assignment_fees"].includes(table),
      ),
    ).toHaveLength(0);
  });
  it("displays four quick links with a direct personal finance shortcut for a lecturer", async () => {
    setup();
    const quickLinks = within(
      await screen.findByRole("navigation", { name: "Direkt weiter" }),
    );
    expect(quickLinks.getAllByRole("link")).toHaveLength(4);
    expect(
      quickLinks.getByRole("link", { name: "Meine Finanzen" }),
    ).toHaveAttribute("href", "/finance");
  });
  it.each(["client", "participant"])(
    "does not request lecturer jobs, claims, expertise or contracts for a pure %s",
    async (role) => {
      fake.roles = [role];
      fake.tables.documents = [];
      setup();
      expect(await screen.findByRole("heading", { level: 1 })).toBeVisible();
      const quickLinks = within(
        screen.getByRole("navigation", { name: "Direkt weiter" }),
      );
      expect(quickLinks.getAllByRole("link")).toHaveLength(4);
      expect(
        quickLinks.getByRole("link", { name: "Kalender öffnen" }),
      ).toHaveAttribute("href", "/calendar");
      expect(
        quickLinks.queryByRole("link", { name: "Meine Finanzen" }),
      ).not.toBeInTheDocument();
      expect(rpcCalls("analytics_report")).toHaveLength(0);
      expect(
        fake.calls.some(
          (call) =>
            call.method === "from" &&
            ["jobs", "job_claims", "lecturer_topics", "contracts"].includes(
              call.table,
            ),
        ),
      ).toBe(false);
      expect(rpcCalls("contract_records")).toHaveLength(0);
      expect(rpcCalls("job_offers")).toHaveLength(0);
      expect(
        screen.queryByRole("region", {
          name: "Meine offenen Vertragsbestätigungen",
        }),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("region", { name: "Verwaltung: nächste Schritte" }),
      ).not.toBeInTheDocument();
      expect(rpcCalls("my_assignment_fees")).toHaveLength(0);
      expect(rpcCalls("dashboard_next_course_preparation")).toHaveLength(0);
      expect(
        screen
          .getAllByRole("link")
          .some((link) => link.getAttribute("href") === "/client"),
      ).toBe(false);
    },
  );
  it("only management capability reveals authorized server aggregate follow-ups", async () => {
    fake.rpcData.get_my_permissions = ["jobs.manage"];
    (fake.rpcData.job_dashboard as { management: unknown }).management = {
      drafts: 1,
      expired: 1,
      upcoming: 1,
    };
    setup(true);
    const followups = await screen.findByRole("region", {
      name: "Verwaltung: nächste Schritte",
    });
    expect(
      within(followups).getByText("1 Auftragsentwurf prüfen"),
    ).toBeVisible();
    expect(
      within(followups).getByText(
        "1 offener Lehrauftrag mit Terminen in den nächsten 14 Tagen",
      ),
    ).toBeVisible();
    expect(
      within(followups).getByText("1 offener Auftrag mit abgelaufener Frist"),
    ).toBeVisible();
    expect(
      within(followups).getByRole("link", { name: "Aufträge verwalten" }),
    ).toHaveAttribute("href", "/courses");
    expect(rpcCalls("contract_records")).toHaveLength(0);
  });
  it("renders authoritative matching suggestions without loading the full catalogue", async () => {
    fake.rpcData.job_dashboard = {
      open_count: 1057,
      assignment_count: 0,
      next_session_count: 0,
      matching: true,
      suggestions: [job("matched")],
      next_assignments: [],
      management: null,
      as_of: ahead(0),
    };
    setup();
    expect(await screen.findByText("Fictional matched")).toBeVisible();
    expect(rpcCalls("job_dashboard")).toHaveLength(1);
    expect(
      fake.calls.filter(
        (call) => call.method === "from" && call.table === "jobs",
      ),
    ).toHaveLength(0);
    expect(screen.getByText("1057", { exact: true })).toBeVisible();
    expect(screen.queryByText("Fictional unmatched")).not.toBeInTheDocument();
    expect(screen.queryByText("Fictional expired")).not.toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "Passend zu deiner Expertise" }),
    ).toBeVisible();
  });
  it.each([false, true])(
    "keeps inbox and role polling owned by the shell (present: %s)",
    async (sharedObserver) => {
      vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
      setup(false, sharedObserver);
      await screen.findByRole("heading", { level: 1 });
      expect(roleReads()).toHaveLength(1);
      expect(rpcCalls("notification_inbox")).toHaveLength(1);
      await act(async () => vi.advanceTimersByTimeAsync(31000));
      expect(roleReads()).toHaveLength(sharedObserver ? 2 : 1);
      expect(rpcCalls("notification_inbox")).toHaveLength(
        sharedObserver ? 2 : 1,
      );
      expect(rpcCalls("chat_rooms_with_manual_unread")).toHaveLength(0);
    },
  );
  it("opens the teaching day by default and preserves it across closing and reopening", async () => {
    setup();
    const summary = await screen.findByText("Mein Unterrichtstag", {
      selector: "summary",
    });
    expect(summary.parentElement).toHaveAttribute("open");
    const teachingDay = await screen.findByRole("region", {
      name: "Mein Unterrichtstag",
    });
    expect(
      await within(teachingDay).findByText("2026-11-24 · Europe/Berlin"),
    ).toBeVisible();
    expect(rpcCalls("teaching_day")).toHaveLength(1);

    fireEvent.click(summary);
    expect(teachingDay).not.toBeVisible();
    fireEvent.click(summary);
    expect(teachingDay).toBeVisible();
    expect(rpcCalls("teaching_day")).toHaveLength(1);
  });
  it("translates the next assignments without requesting private calendar metadata", async () => {
    setup();
    await screen.findByRole("region", { name: "Meine nächsten Einsätze" });
    await act(async () => i18n.changeLanguage("en"));
    expect(
      screen.getByRole("region", { name: "My next assignments" }),
    ).toBeVisible();
    expect(fake.calls.some(({ table }) => table === "personal_events")).toBe(
      false,
    );
  });
  it("renders the unified management layout for a company account with company KPIs, widgets, upcoming runs, and open offers", async () => {
    fake.roles = ["client"];
    fake.tables.documents = [];
    const offerJobId = crypto.randomUUID();
    const offerJobId2 = crypto.randomUUID();
    const runJobId = crypto.randomUUID();
    const draftJobId = crypto.randomUUID();
    const expiredJobId = crypto.randomUUID();
    const baseRun = {
      template_id: crypto.randomUUID(),
      organisation_id: crypto.randomUUID(),
      time_zone: "Europe/Berlin",
      delivery_type: "online" as const,
      venue: "",
      archived_at: null,
      created_at: ahead(-2),
    };
    fake.tables.course_runs = [
      {
        ...baseRun,
        id: crypto.randomUUID(),
        published: true,
        course_sessions: [
          { id: crypto.randomUUID(), starts_at: ahead(5), ends_at: ahead(5.1) },
        ],
        jobs: [
          {
            id: offerJobId,
            title: "Fictional company-offer",
            status: "published",
            company_internal: false,
            claim_deadline: ahead(10),
            first_session: [{ starts_at: ahead(5) }],
            capacity: 2,
          },
        ],
      },
      {
        ...baseRun,
        id: crypto.randomUUID(),
        published: true,
        course_sessions: [
          { id: crypto.randomUUID(), starts_at: ahead(6), ends_at: ahead(6.1) },
        ],
        jobs: [
          {
            id: offerJobId2,
            title: "Fictional company-offer-2",
            status: "published",
            company_internal: false,
            claim_deadline: ahead(10),
            first_session: [{ starts_at: ahead(6) }],
            capacity: 1,
          },
        ],
      },
      {
        ...baseRun,
        id: crypto.randomUUID(),
        published: true,
        course_sessions: [
          { id: crypto.randomUUID(), starts_at: ahead(3), ends_at: ahead(3.1) },
          { id: crypto.randomUUID(), starts_at: ahead(4), ends_at: ahead(4.1) },
        ],
        jobs: [
          {
            id: runJobId,
            title: "Company Security Run",
            status: "filled",
            company_internal: false,
            first_session: [{ starts_at: ahead(3) }],
          },
          {
            id: expiredJobId,
            title: "Expired Company Offer",
            status: "published",
            company_internal: false,
            claim_deadline: ahead(-1),
            first_session: [{ starts_at: ahead(3) }],
          },
        ],
      },
      {
        ...baseRun,
        id: crypto.randomUUID(),
        published: false,
        course_sessions: [],
        jobs: [
          {
            id: draftJobId,
            title: "Draft Company Request",
            status: "draft",
            company_internal: false,
          },
        ],
      },
    ];
    setup();
    expect(await screen.findByRole("heading", { level: 1 })).toBeVisible();

    const openMetric = await screen.findByRole("link", {
      name: /Offene Kursaufträge/,
    });
    expect(openMetric).toHaveAttribute("href", "/courses");
    expect(within(openMetric).getByText("2")).toBeVisible();
    const activeMetric = screen.getByRole("link", { name: /Aktive Kurse/ });
    expect(activeMetric).toHaveAttribute("href", "/courses");
    expect(within(activeMetric).getByText("3")).toBeVisible();
    const nextMetric = screen.getByRole("link", {
      name: /Deine nächsten Termine/,
    });
    expect(nextMetric).toHaveAttribute("href", "/calendar");
    expect(within(nextMetric).getByText("4")).toBeVisible();

    const quickLinks = within(
      screen.getByRole("navigation", { name: "Direkt weiter" }),
    );
    expect(quickLinks.getAllByRole("link")).toHaveLength(4);
    expect(
      quickLinks.getByRole("link", { name: "Meine Kursaufträge" }),
    ).toHaveAttribute("href", "/courses");
    expect(
      quickLinks.getByRole("link", { name: "Kalender öffnen" }),
    ).toHaveAttribute("href", "/calendar");

    const followups = within(
      await screen.findByRole("region", {
        name: "Kursaufträge: nächste Schritte",
      }),
    );
    expect(
      followups.getByText("1 offene Kursanfrage oder einen Entwurf prüfen"),
    ).toBeVisible();
    expect(
      followups.getByText(
        "2 offene Kurse mit Terminen in den nächsten 14 Tagen",
      ),
    ).toBeVisible();
    expect(
      followups.getByText("1 offenen Kurs nach Startdatum prüfen"),
    ).toBeVisible();
    expect(
      followups.getByRole("link", { name: "Kurse verwalten" }),
    ).toHaveAttribute("href", "/courses");
    expect(
      followups.getByRole("link", { name: "Dozent:innen bewerten" }),
    ).toHaveAttribute("href", "/my-reviews");

    const upcomingRuns = within(
      screen.getByRole("region", { name: "Nächste Kurstermine" }),
    );
    expect(
      upcomingRuns.getByRole("link", { name: "Company Security Run" }),
    ).toHaveAttribute("href", "/courses");
    expect(
      upcomingRuns.getByRole("link", { name: "Kalender öffnen" }),
    ).toHaveAttribute("href", "/calendar");

    const openOffers = within(
      screen.getByRole("region", { name: "Offene Kurse & Angebote" }),
    );
    expect(
      openOffers.getByRole("link", { name: "Fictional company-offer" }),
    ).toHaveAttribute("href", "/courses");
    expect(
      openOffers.getByRole("link", { name: "Fictional company-offer-2" }),
    ).toHaveAttribute("href", "/courses");
    expect(
      openOffers.getByRole("link", { name: "Dozent:innen bewerten" }),
    ).toHaveAttribute("href", "/my-reviews");

    expect(rpcCalls("job_dashboard")).toHaveLength(0);
    expect(rpcCalls("my_assignment_fees")).toHaveLength(0);
    expect(rpcCalls("dashboard_next_course_preparation")).toHaveLength(0);
    expect(
      screen
        .getAllByRole("link")
        .some((link) => link.getAttribute("href") === "/client"),
    ).toBe(false);
  });
  it("shows empty states and retries cleanly for a company account without calling job_dashboard", async () => {
    fake.roles = ["client"];
    fake.tables.documents = [];
    fake.tables.course_runs = [];
    setup();

    const openMetric = await screen.findByRole("link", {
      name: /Offene Kursaufträge/,
    });
    expect(within(openMetric).getByText("0")).toBeVisible();
    expect(
      screen.getByRole("region", { name: "Nächste Kurstermine" }),
    ).toHaveTextContent("Derzeit stehen keine bevorstehenden Kurstermine an.");
    expect(
      screen.getByRole("region", { name: "Offene Kurse & Angebote" }),
    ).toHaveTextContent("Derzeit sind keine offenen Kursangebote vorhanden.");
    expect(rpcCalls("job_dashboard")).toHaveLength(0);

    cleanup();
    fake.errors.course_runs = { code: "50000", message: "boom" };
    setup();
    const openOffers = await screen.findByRole("region", {
      name: "Offene Kurse & Angebote",
    });
    const retry = await within(openOffers).findByRole("button", {
      name: "Erneut versuchen",
    });
    fake.errors.course_runs = null;
    fireEvent.click(retry);
    expect(
      await within(openOffers).findByText(
        "Derzeit sind keine offenen Kursangebote vorhanden.",
      ),
    ).toBeVisible();
    expect(rpcCalls("job_dashboard")).toHaveLength(0);
  });
  it("routes management with a company account to /client/finance instead of /client", async () => {
    fake.roles = ["management", "client"];
    fake.rpcData.get_my_permissions = ["jobs.manage"];
    setup();
    const quickLinks = within(
      await screen.findByRole("navigation", { name: "Direkt weiter" }),
    );
    expect(quickLinks.getAllByRole("link")).toHaveLength(4);
    expect(
      quickLinks.getByRole("link", { name: "Unternehmensfinanzen" }),
    ).toHaveAttribute("href", "/client/finance");
    expect(
      screen
        .getAllByRole("link")
        .some((link) => link.getAttribute("href") === "/client"),
    ).toBe(false);
  });
});
