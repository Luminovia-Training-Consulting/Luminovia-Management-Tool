/** Retained finance forecast and operations authorization regressions. */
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
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import { formatUtcDate } from "../../lib/dates";
import { ControlCenterPage } from "./control-center";
import { financePeriodSchema, type ControlCenter } from "./finance-api";
import { ForecastExport } from "./forecast-export";
import TrainingControl from "./training-control";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  actor: "a597a651-389e-45f8-acba-92c006d6d261",
  responses: {} as Record<string, unknown>,
  errors: {} as Record<string, unknown>,
  download: vi.fn(),
}));
vi.mock("../../lib/csv", () => ({ downloadCsv: fake.download }));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    ...fake,
    auth: {
      getSession: async () => ({
        data: { session: { user: { id: fake.actor } } },
      }),
    },
  }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: fake.actor } } }),
}));
const teacher = "a597a651-389e-45f8-acba-92c006d6d261",
  job = "1722aa1e-16be-4ca3-8064-fe81e49752ae";
let client: QueryClient;
beforeEach(async () => {
  await i18n.changeLanguage("de");
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  fake.actor = teacher;
  fake.download.mockReset();
  fake.errors = {};
  fake.responses = {
    get_my_permissions: ["jobs.manage", "finance.manage"],
    control_center: {
      from: "2020-01-01",
      until: "2020-02-01",
      time_zone: "UTC",
      unstaffed: [
        {
          id: job,
          title: "Fictional unstaffed course",
          customer_name: "Fictional academy",
          starts_at: "2020-01-06T08:00:00Z",
          open_positions: 1,
        },
      ],
      missing_documents: [{ id: job, title: "Fictional material request" }],
      cancellations: [],
      overdue_tasks: [],
      requests: [],
      contracts_expiring: [],
      qualifications_expiring: [],
      preparation: [],
      quality: [{ run_id: job, responses: 2, average_rating: null }],
    },
    finance_forecast: {
      from: "2020-01-01",
      until: "2020-02-01",
      time_zone: "UTC",
      pipeline_probability: 0,
      gross_authorized: false,
      payment_basis: "lecturer_invoice_payment_records",
      months: [
        {
          month: "2020-01-01",
          currency: "EUR",
          accepted_lecturer_cost: 300,
          accepted_gross_known: null,
          accepted_margin_known: null,
          unknown_gross_claims: null,
          pipeline_lecturer_cost_known: 0,
          pipeline_gross_known: null,
          lecturer_invoice_payments: 0,
        },
      ],
    },
  };
  fake.rpc.mockReset().mockImplementation((name: string) => {
    const request = {
      abortSignal: () => request,
      then: (done: (value: unknown) => unknown) =>
        Promise.resolve(fake.responses[name]).then((data) =>
          done({ data, error: fake.errors[name] ?? null }),
        ),
    };
    return request;
  });
});
afterEach(() => {
  cleanup();
  client.clear();
  vi.unstubAllGlobals();
});

function mount(view: React.ReactNode) {
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>{view}</MemoryRouter>
    </QueryClientProvider>,
  );
}

it.each([true, false])(
  "refreshes the Control Center with finance access set to %s",
  async (canFinance) => {
    fake.responses.get_my_permissions = canFinance
      ? ["jobs.manage", "finance.manage"]
      : ["jobs.manage"];
    mount(<ControlCenterPage />);
    if (canFinance) await screen.findByRole("table");
    const refresh = await screen.findByRole("button", {
      name: "Aktualisieren",
    });
    expect(refresh).toBeEnabled();
    fake.rpc.mockClear();
    await userEvent.click(refresh);
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith(
        "control_center",
        expect.anything(),
      ),
    );
    const projections = fake.rpc.mock.calls.map(([name]) => name);
    expect(projections.includes("finance_forecast")).toBe(canFinance);
  },
);

it("loads the Control Center's confirmed figures only when its shared period is applied", async () => {
  const user = userEvent.setup();
  fake.responses.get_my_permissions = [
    "jobs.manage",
    "finance.manage",
    "courses.manage",
  ];
  fake.responses.course_start_planning = {
    can_manage: true,
    staff: [],
    items: [],
  };
  mount(<ControlCenterPage />);
  expect(await screen.findByText("Fictional unstaffed course")).toBeVisible();
  expect(
    screen.getByRole("heading", { level: 1, name: "Leitstand" }),
  ).toBeVisible();
  const starts = screen.getByRole("group", { name: "Offene Kursstarts" });
  expect(starts).toHaveTextContent(
    "Erste Unterrichtstermine in den vergangenen 24 Stunden und in den nächsten sieben Tagen.",
  );
  expect(
    screen.getByRole("link", { name: "Offene Kursstarts" }),
  ).toHaveAttribute("href", `#${starts.id}`);
  expect(
    within(
      screen.getByRole("region", { name: "Aufträge ohne Lehrdateien" }),
    ).getByRole("link", { name: "Fictional material request" }),
  ).toHaveAttribute("href", `/jobs/${job}#job-documents`);
  expect(
    screen.getByText("Bewertung wird erst ab drei Rückmeldungen angezeigt."),
  ).toBeVisible();
  const forecast = within(
    screen.getByRole("region", { name: "Finanzen bestätigter Aufträge" }),
  );
  const table = await forecast.findByRole("table");
  expect(
    table.compareDocumentPosition(starts) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  expect(
    within(table).getByRole("columnheader", {
      name: "Vereinbarte Dozentenkosten",
    }),
  ).toBeVisible();
  expect(
    within(table).queryByRole("columnheader", {
      name: "Bekannter Bruttoumsatz",
    }),
  ).toBeNull();
  expect(forecast.queryByRole("spinbutton")).toBeNull();
  expect(forecast.queryByText(/offene Dozentenkosten/)).toBeNull();

  await user.click(
    screen.getByText("Zeitraum ändern", { selector: "summary" }),
  );
  const from = screen.getByLabelText("Zeitraum von", { exact: true });
  const until = screen.getByLabelText("Zeitraum bis (ausschließlich)", {
    exact: true,
  });
  fireEvent.change(from, { target: { value: "2020-01-01" } });
  fireEvent.change(until, { target: { value: "2020-02-01" } });
  const dates = { p_from: "2020-01-01", p_until: "2020-02-01" };
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "finance_forecast",
    expect.objectContaining(dates),
  );
  await user.click(screen.getByRole("button", { name: "Zeitraum anzeigen" }));
  await waitFor(() => {
    expect(fake.rpc).toHaveBeenCalledWith("control_center", dates);
    expect(fake.rpc).toHaveBeenCalledWith("finance_forecast", {
      ...dates,
      p_projection: "browser_payments",
      p_pipeline_probability: 0,
    });
  });
  for (const [name, params] of fake.rpc.mock.calls) {
    if (name === "finance_forecast")
      expect(params.p_pipeline_probability).toBe(0);
  }
  expect(
    (await forecast.findByRole("table")).querySelector("caption"),
  ).toHaveTextContent(
    `${formatUtcDate(dates.p_from, "de")} bis ${formatUtcDate(dates.p_until, "de")}`,
  );
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "course_start_planning"),
  ).toEqual([["course_start_planning", {}]]);

  await act(async () => {
    await i18n.changeLanguage("en");
  });
  expect(screen.getByRole("heading", { name: "Control Center" })).toBeVisible();
  expect(starts).toHaveTextContent(
    "First teaching sessions in the past 24 hours and the next seven days.",
  );
  expect(
    screen.getByText("Ratings appear only after at least three responses."),
  ).toBeVisible();
});

/** Navigation uses current permissions even when the separate report has no rows to show. */
it("keeps authorised shortcuts visible while the report loads and after it fails", async () => {
  let finish!: () => void;
  const pending = new Promise((resolve) => {
    finish = () => resolve(null);
  });
  fake.responses.get_my_permissions = ["jobs.manage", "audit.activity.read"];
  fake.responses.control_center = pending;
  fake.errors.control_center = new Error("Fictional report failure");
  mount(<ControlCenterPage />);
  const shortcuts = within(
    await screen.findByRole("navigation", {
      name: "Verwandte Verwaltungsbereiche",
    }),
  );
  expect(screen.getByText("Wird geladen …")).toBeVisible();
  expect(
    shortcuts.getByRole("link", { name: "Auftragsänderungen" }),
  ).toHaveAttribute("href", "/changes");
  expect(
    shortcuts.getByRole("link", { name: "Administrativen Verlauf öffnen" }),
  ).toHaveAttribute("href", "/admin/audit");
  await act(async () => finish());
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(shortcuts.getAllByRole("link")).toHaveLength(2);
});

it("keeps a compact request queue and searches across its entire permitted result set", async () => {
  const user = userEvent.setup();
  let reportIntersection: IntersectionObserverCallback | undefined;
  vi.stubGlobal(
    "IntersectionObserver",
    class {
      constructor(callback: IntersectionObserverCallback) {
        reportIntersection = callback;
      }
      observe() {}
      disconnect() {}
    },
  );
  const scrollToMore = () =>
    act(() => {
      expect(reportIntersection).toBeDefined();
      reportIntersection!(
        [{ isIntersecting: true }] as IntersectionObserverEntry[],
        {} as IntersectionObserver,
      );
    });
  const control = fake.responses.control_center as ControlCenter;
  control.requests = Array.from({ length: 25 }, (_, index) => ({
    id: `c3000000-0000-4000-8000-${String(index).padStart(12, "0")}`,
    organisation_id: teacher,
    organisation_name:
      index === 24 ? "Fictional partner academy" : "Fictional academy",
    title: `Fictional request ${index + 1}`,
    status: "submitted",
    job_id: index === 24 ? job : null,
    created_at: "2020-01-20T14:00:00Z",
  }));
  mount(<ControlCenterPage />);
  const queue = within(
    await screen.findByRole("region", { name: "Unternehmensanfragen" }),
  );
  expect(
    queue.getByRole("group", { name: "Unternehmensanfragen" }),
  ).toHaveAttribute("tabindex", "0");
  expect(queue.getAllByRole("listitem")).toHaveLength(8);
  expect(
    screen.queryByRole("link", { name: "Administrativen Verlauf öffnen" }),
  ).toBeNull();
  expect(queue.getByRole("status")).toHaveTextContent("8 von 25 Anfragen");
  const initialSearch = queue.getByRole("searchbox", {
    name: "Anfragen nach Titel oder Unternehmen suchen",
  });
  await user.type(initialSearch, "partner");
  expect(queue.getAllByRole("listitem")).toHaveLength(1);
  expect(queue.getByText("Fictional request 25")).toBeVisible();
  expect(queue.getByRole("link", { name: "Auftrag öffnen" })).toHaveAttribute(
    "href",
    `/jobs/${job}`,
  );
  await user.clear(initialSearch);
  expect(queue.getAllByRole("listitem")).toHaveLength(8);
  scrollToMore();
  expect(queue.getByRole("status")).toHaveTextContent("16 von 25 Anfragen");
  scrollToMore();
  expect(queue.getByRole("status")).toHaveTextContent("24 von 25 Anfragen");
  await user.click(
    queue.getByRole("button", { name: "Weitere Anfragen anzeigen" }),
  );
  expect(queue.getAllByRole("listitem")).toHaveLength(25);
  expect(queue.queryByRole("link", { name: "Anfragen verwalten" })).toBeNull();
  act(() =>
    client.setQueryData(
      ["permissions", teacher],
      [
        "jobs.manage",
        "finance.manage",
        "finance.gross.read",
        "audit.activity.read",
      ],
    ),
  );
  expect(
    (await queue.findAllByRole("link", { name: "Anfragen verwalten" }))[0],
  ).toHaveAttribute("href", "/courses");
  expect(
    screen.getByRole("link", { name: "Administrativen Verlauf öffnen" }),
  ).toHaveAttribute("href", "/admin/audit");
});

it.each([false, true])(
  "only opens staff contracts for the lecturer when contract management is granted (%s)",
  async (manage) => {
    fake.responses.get_my_permissions = [
      "jobs.manage",
      "contracts.read",
      ...(manage ? ["contracts.manage"] : []),
    ];
    const control = fake.responses.control_center as ControlCenter;
    control.contracts_expiring = [
      {
        id: job,
        user_id: teacher,
        expires_at: "2020-01-20T14:00:00Z",
      },
    ];
    mount(<ControlCenterPage />);
    const panel = within(
      await screen.findByRole("region", { name: "Auslaufende Verträge" }),
    );
    expect(panel.getByRole("time")).toHaveAttribute(
      "datetime",
      "2020-01-20T14:00:00Z",
    );
    const link = panel.queryByRole("link", { name: "Vertragsübersicht" });
    if (manage)
      expect(link).toHaveAttribute("href", `/admin/contracts?user=${teacher}`);
    else expect(link).toBeNull();
  },
);

// The forecast table deliberately overflows on narrow screens. Its wrapper
// must be reachable by normal Tab navigation so keyboard users can scroll it.
it("makes the forecast table a bilingual keyboard-reachable scroll group", async () => {
  const user = userEvent.setup();
  mount(<ControlCenterPage />);
  const table = await screen.findByRole("table");
  const scroll = table.parentElement!;
  const exportButton = screen.getByRole("button", {
    name: "Finanzübersicht als CSV herunterladen",
  });
  exportButton.focus();
  await user.tab();
  expect(scroll).toHaveFocus();
  expect(
    screen.getByRole("group", { name: "Finanzen bestätigter Aufträge" }),
  ).toBe(scroll);
  expect(scroll).toContainElement(table);
  await act(async () => {
    await i18n.changeLanguage("en");
  });
  expect(
    screen.getByRole("group", { name: "Confirmed assignment finances" }),
  ).toBe(scroll);
  expect(scroll).toHaveFocus();
  expect(within(scroll).getByRole("table")).toBe(table);
});

it.each([true, false])(
  "exports confirmed finances with current gross permission %s",
  async (allowed) => {
    const user = userEvent.setup();
    const period = { from: "2020-01-01", until: "2020-02-01" };
    const forecast = fake.responses.finance_forecast as {
      gross_authorized: boolean;
      months: Array<Record<string, unknown>>;
    };
    forecast.gross_authorized = true;
    Object.assign(forecast.months[0], {
      accepted_gross_known: 5500,
      priced_lecturer_cost: 0,
      unknown_gross_claims: 1,
      lecturer_invoice_payments: 123.45,
    });
    fake.responses.get_my_permissions = [
      "jobs.manage",
      "finance.manage",
      ...(allowed ? ["finance.gross.read"] : []),
    ];
    mount(
      <ForecastExport
        actor={teacher}
        boundary={null}
        period={period}
        probability={0}
        hasRows
      />,
    );
    await user.click(
      screen.getByRole("button", {
        name: "Finanzübersicht als CSV herunterladen",
      }),
    );
    await waitFor(() => expect(fake.download).toHaveBeenCalledTimes(1));
    expect(fake.rpc).toHaveBeenCalledWith("finance_forecast", {
      p_from: period.from,
      p_until: period.until,
      p_pipeline_probability: 0,
      p_projection: "browser_payments",
    });
    const [file, [header, row]] = fake.download.mock.calls[0]!;
    expect(file).toBe("luminovia-confirmed-2020-01-01-2020-02-01.csv");
    expect(header).not.toContain("Angenommene Wahrscheinlichkeit (%)");
    expect(header).not.toContain("Gewichtete Marge bepreister Angebote");
    expect(row).toHaveLength(header.length);
    expect(row[header.indexOf("Erfasste Dozentenzahlungen")]).toBe(123.45);
    if (allowed) {
      expect(row[header.indexOf("Bekannte Marge")]).toBe(5500);
      expect(row[header.indexOf("Zuweisungen ohne bekannten Bruttowert")]).toBe(
        1,
      );
    } else {
      expect(header).not.toContain("Bekannte Marge");
      expect(row).not.toContain(5500);
    }
  },
);

it("keeps the existing CSV shape and verifies the current gross permission", async () => {
  const user = userEvent.setup();
  const period = { from: "2020-01-01", until: "2020-02-01" };
  const forecast = fake.responses.finance_forecast as {
    gross_authorized: boolean;
    months: Array<Record<string, unknown>>;
  };
  forecast.gross_authorized = true;
  Object.assign(forecast.months[0], {
    accepted_gross_known: 500,
    accepted_margin_known: 200,
    unknown_gross_claims: 1,
    pipeline_lecturer_cost_known: null,
    pipeline_cost_unknown_positions: 2,
    pipeline_margin_known: -50,
    pipeline_margin_unknown_positions: 3,
  });
  mount(
    <ForecastExport
      actor={teacher}
      boundary={null}
      period={period}
      probability={0}
      hasRows
    />,
  );
  const button = screen.getByRole("button", {
    name: "Finanzübersicht als CSV herunterladen",
  });
  await user.click(screen.getByRole("checkbox", { name: /Offene Angebote/ }));
  await user.click(button);
  await waitFor(() => expect(fake.download).toHaveBeenCalledTimes(1));
  const [filename, [header, row]] = fake.download.mock.calls[0]!;
  expect(filename).toBe("luminovia-forecast-2020-01-01-2020-02-01.csv");
  expect(header).not.toContain("Bekannter Bruttoumsatz");
  expect(header).not.toContain("Gewichtete Marge bepreister Angebote");
  expect(row[header.indexOf("Angenommene Wahrscheinlichkeit (%)")]).toBe(0);
  expect(row).toContain(null);
  expect(row).toContain(2);
  await waitFor(() => expect(button).toBeEnabled());
  fake.responses.get_my_permissions = [
    "jobs.manage",
    "finance.manage",
    "finance.gross.read",
  ];
  await user.click(button);
  await waitFor(() => expect(fake.download).toHaveBeenCalledTimes(2));
  const [, [authorisedHeader, authorisedRow]] = fake.download.mock.calls[1]!;
  expect(authorisedHeader).toContain("Bekannter Bruttoumsatz");
  expect(authorisedRow).toContain(500);
  expect(
    authorisedRow[
      authorisedHeader.indexOf("Gewichtete Marge bepreister Angebote")
    ],
  ).toBe(-50);
  expect(
    authorisedRow[
      authorisedHeader.indexOf("Offene Positionen ohne berechenbare Marge")
    ],
  ).toBe(3);
});

it("does not fetch any privileged Control Center or forecast data without current management permission", async () => {
  fake.responses.get_my_permissions = [];
  mount(<ControlCenterPage />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Managementberechtigung",
  );
  expect(fake.rpc).toHaveBeenCalledTimes(1);
  expect(fake.rpc).toHaveBeenCalledWith("get_my_permissions");
});

it("shows the original currencies and unknown confirmed gross in both languages", async () => {
  fake.responses.get_my_permissions = [
    "jobs.manage",
    "finance.manage",
    "finance.gross.read",
  ];
  const forecast = fake.responses.finance_forecast as {
    gross_authorized: boolean;
    months: Array<Record<string, unknown>>;
  };
  forecast.gross_authorized = true;
  Object.assign(forecast.months[0], {
    accepted_gross_known: null,
    accepted_margin_known: null,
    unknown_gross_claims: 3,
    pipeline_lecturer_cost_known: null,
    pipeline_cost_unknown_positions: 7,
  });
  forecast.months.push({
    ...forecast.months[0],
    currency: "AUD",
    accepted_lecturer_cost: 410,
    accepted_gross_known: 580,
    accepted_margin_known: 170,
    unknown_gross_claims: 0,
  });
  mount(<ControlCenterPage />);
  const table = within(await screen.findByRole("table"));
  expect(table.getByRole("cell", { name: "EUR" })).toBeVisible();
  expect(table.getByRole("cell", { name: "AUD" })).toBeVisible();
  const marker = table.getByText("3 Zuweisungen ohne bekannten Bruttowert");
  const cell = marker.closest("td")!;
  expect(cell).toHaveTextContent("Nicht verfügbar");
  expect(cell).not.toHaveTextContent(/0[,.]00/);
  expect(table.queryByText(/7 offene Positionen/)).toBeNull();
  await act(async () => {
    await i18n.changeLanguage("en");
  });
  expect(cell).toHaveTextContent("Not available");
  expect(cell).toHaveTextContent("3 assignments without a known gross value");
});

it("rejects impossible and oversized periods before any new data request", () => {
  for (const period of [
    { from: "2020-02-30", until: "2020-03-02" },
    { from: "2020-01-01", until: "2020-01-01" },
    { from: "2020-01-01", until: "2021-01-01" },
  ])
    expect(financePeriodSchema.safeParse(period).success).toBe(false);
  expect(
    financePeriodSchema.safeParse({ from: "2020-01-01", until: "2020-02-01" })
      .success,
  ).toBe(true);
});

it.each([
  { assigned: 120, open: 40, label: "75%" },
  { assigned: 0, open: 60, label: "0%" },
  { assigned: 0, open: 0, label: "No teaching hours required" },
])(
  "shows staffing coverage for $assigned assigned and $open open minutes",
  async ({ assigned, open, label }) => {
    await i18n.changeLanguage("en");
    fake.responses.training_control_center = {
      time_zone: "UTC",
      filters: { organisations: [], topics: [] },
      operations: {
        upcoming: 1,
        active: 0,
        assigned_minutes: assigned,
        unassigned_minutes: open,
        unstaffed: 0,
        partly_staffed: 0,
        attention: 0,
        issues: [],
      },
      capacity: null,
      receivables: null,
    };
    mount(
      <TrainingControl
        actor={teacher}
        period={{ from: "2030-01-01", until: "2030-02-01" }}
      />,
    );

    const coverage = await screen.findByText("Staffing coverage");
    expect(coverage.nextElementSibling).toHaveTextContent(label);
  },
);

it("marks escalations overdue at their deadline without polling the report", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    fake.responses.training_control_center = {
      time_zone: "UTC",
      filters: { organisations: [], topics: [] },
      operations: {
        upcoming: 1,
        active: 0,
        assigned_minutes: 0,
        unassigned_minutes: 60,
        unstaffed: 1,
        partly_staffed: 0,
        attention: 1,
        issues: [
          {
            run_id: job,
            title: "Fiktive Eskalation mit Frist",
            starts_at: "2030-01-05T08:00:00Z",
            code: "staffing",
            fingerprint: "ab".repeat(16),
            acknowledged: false,
            escalation: {
              id: job,
              state: "open",
              due_at: new Date(Date.now() + 2_000).toISOString(),
              assignee: "Fiktive Verwaltung",
            },
          },
        ],
      },
      capacity: null,
      receivables: null,
    };
    mount(
      <TrainingControl
        actor={teacher}
        period={{ from: "2030-01-01", until: "2030-02-01" }}
      />,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    const issue = screen
      .getByRole("link", { name: "Fiktive Eskalation mit Frist" })
      .closest("li");
    expect(issue).not.toHaveTextContent("Überfällig");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_900);
    });
    expect(issue).toHaveTextContent("Überfällig");
    expect(
      fake.rpc.mock.calls.filter(
        ([name]) => name === "training_control_center",
      ),
    ).toHaveLength(1);
  } finally {
    vi.useRealTimers();
  }
});

it("acknowledges the exact displayed issue and retains its corrective link", async () => {
  const user = userEvent.setup();
  fake.responses.get_my_permissions = [
    "jobs.manage",
    "courses.manage",
    "finance.gross.read",
  ];
  const fingerprint = "ab".repeat(16);
  const issue = {
    run_id: job,
    title: "Fiktive Schulung",
    starts_at: "2030-01-05T08:00:00Z",
    code: "staffing",
    fingerprint,
    acknowledged: false,
    escalation: null as null | {
      id: string;
      state: string;
      due_at: string;
      assignee: string;
    },
  };
  fake.responses.training_control_center = {
    time_zone: "UTC",
    filters: {
      organisations: [{ id: job, name: "Fiktives Unternehmen" }],
      topics: [
        { id: job, label_de: "Fiktives Thema", label_en: "Fictional topic" },
      ],
    },
    operations: {
      upcoming: 2,
      active: 1,
      assigned_minutes: 60,
      unassigned_minutes: 120,
      unstaffed: 1,
      partly_staffed: 0,
      attention: 1,
      issues: [issue],
    },
    capacity: {
      weeks: [{ week: "2029-12-31", people: 1, free_minutes: 90 }],
      absences: [],
    },
    receivables: {
      currencies: [
        { currency: "EUR", invoiced: 100, received: 20, outstanding: 80 },
        { currency: "AUD", invoiced: 50, received: 0, outstanding: 50 },
      ],
      overdue: [
        {
          id: job,
          number: "FICT-001",
          organisation: "Fiktives Unternehmen",
          due_on: "2029-12-31",
          currency: "EUR",
          outstanding_total: 80,
        },
      ],
    },
  };
  fake.responses.training_escalation_assignees = [
    { id: teacher, name: "Fiktive Verwaltung" },
  ];
  const rpc = fake.rpc.getMockImplementation()!;
  fake.rpc.mockImplementation((name: string, args: unknown) => {
    if (name === "escalate_training_issue") {
      issue.escalation = {
        id: job,
        state: "open",
        due_at: "2030-01-05T07:00:00Z",
        assignee: "Fiktive Verwaltung",
      };
      return Promise.resolve({ data: issue.escalation, error: null });
    }
    if (name === "acknowledge_training_issue") {
      issue.acknowledged = (args as { p_acknowledged: boolean }).p_acknowledged;
      return Promise.resolve({ data: true, error: null });
    }
    return rpc(name, args);
  });
  mount(<ControlCenterPage />);
  await user.click(await screen.findByText("Kursbetrieb und Forderungen"));
  const link = await screen.findByRole("link", { name: issue.title });
  expect(link).toHaveAttribute("href", `/courses?run=${job}`);
  expect(screen.getByRole("link", { name: "FICT-001" })).toHaveAttribute(
    "href",
    `/admin/finance/accounting?customerInvoice=${job}`,
  );
  expect(screen.getByLabelText("EUR")).toHaveTextContent("80,00");
  expect(screen.getByLabelText("AUD")).toHaveTextContent("50,00");
  expect(screen.getByLabelText("EUR")).toHaveTextContent(
    "Davon überfällig80,00",
  );
  expect(screen.getByLabelText("AUD")).toHaveTextContent(
    "Davon überfällig0,00",
  );
  await user.selectOptions(screen.getByLabelText("Unternehmen"), job);
  await user.selectOptions(screen.getByLabelText("Kursthema"), job);
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "training_control_center",
      expect.objectContaining({ p_organisation_id: job, p_topic_id: job }),
    ),
  );
  await screen.findByRole("link", { name: issue.title });

  await user.click(
    screen.getByRole("button", {
      name: /Hinweis zu Fiktive Schulung bestätigen/,
    }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("link", { name: issue.title }),
    ).not.toBeInTheDocument(),
  );
  expect(fake.rpc).toHaveBeenCalledWith("acknowledge_training_issue", {
    p_run_id: job,
    p_issue: "staffing",
    p_fingerprint: fingerprint,
    p_acknowledged: true,
  });
  await user.click(
    screen.getByRole("checkbox", { name: "Bestätigte Hinweise anzeigen" }),
  );
  expect(screen.getByRole("link", { name: issue.title })).toBeVisible();
  await user.click(
    screen.getByRole("button", {
      name: /Hinweis zu Fiktive Schulung erneut anzeigen/,
    }),
  );
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "acknowledge_training_issue",
      expect.objectContaining({ p_acknowledged: false }),
    ),
  );
  await user.click(
    screen.getByRole("button", { name: /Fiktive Schulung eskalieren/ }),
  );
  const dialog = within(
    await screen.findByRole("dialog", { name: "Eskalieren" }),
  );
  const submit = await dialog.findByRole("button", { name: "Eskalieren" });
  expect(submit).toBeDisabled();
  const due = dialog.getByLabelText("Frist (UTC)");
  fireEvent.change(due, { target: { value: "2030-01-05T07:00" } });
  await user.type(
    dialog.getByLabelText("Nächster Schritt"),
    "Vertretung abstimmen",
  );
  const assignee = dialog.getByLabelText("Zuständig");
  await user.selectOptions(assignee, "");
  expect(submit).toBeDisabled();
  fireEvent.submit(due.closest("form")!);
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "escalate_training_issue",
    expect.anything(),
  );
  await user.selectOptions(assignee, teacher);
  expect(submit).toBeEnabled();
  const clock = vi
    .spyOn(Date, "now")
    .mockReturnValue(Date.parse("2030-01-05T07:01:00Z"));
  try {
    fireEvent.submit(due.closest("form")!);
    expect(submit).toBeDisabled();
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "escalate_training_issue",
      expect.anything(),
    );
  } finally {
    clock.mockRestore();
  }
  fireEvent.change(due, { target: { value: "2030-01-05T07:30" } });
  await user.click(submit);
  expect(
    await screen.findByRole("link", { name: "Aufgabe ansehen" }),
  ).toHaveAttribute("href", `/workbench?escalation=${job}`);
  expect(fake.rpc).toHaveBeenCalledWith(
    "escalate_training_issue",
    expect.objectContaining({
      p_run_id: job,
      p_assignee_id: teacher,
      p_due_at: "2030-01-05T07:30:00.000Z",
      p_organisation_id: job,
      p_topic_id: job,
    }),
  );
});
