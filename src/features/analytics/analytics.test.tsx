import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { MemoryRouter, Outlet, Route, Routes } from "react-router-dom";
import userEvent from "@testing-library/user-event";
import { DateTime } from "luxon";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { AnalyticsPage, FinanceAnalyticsExports } from "./analytics";
import { analyticsReportQuery } from "./api";
import { FinanceReportExport } from "./finance-report-export";
import { ProfileOutlook } from "./profile-outlook";
import RevenueForecast from "./revenue-forecast";
import { analyticsPreset, analyticsUntil } from "./period";
import type { AnalyticsAccess, AnalyticsReport } from "./schema";
import i18n from "../../lib/i18n";

const { rpc, getSession, saveBlob, setHeader } = vi.hoisted(() => ({
  rpc: vi.fn(),
  getSession: vi.fn(),
  saveBlob: vi.fn(),
  setHeader: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc, auth: { getSession } }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session }),
}));

const company = "9b542f92-ed1d-43a0-a51f-28ab7042f8a1";
const session = {
  user: { id: "fictional-actor" },
  access_token: `header.${btoa(
    JSON.stringify({
      session_id: "0269277e-2278-4734-aa99-c74166f6f0ae",
      aal: "aal1",
    }),
  )}.fixture`,
};

function fakeReport(scope: string): AnalyticsReport {
  return {
    time_zone: "Europe/Berlin",
    can_model_pipeline: false,
    months: [
      {
        month: "2026-11-01",
        history: true,
        forecast: true,
        past_assignments: 2,
        future_assignments: 3,
        past_minutes: 120,
        future_minutes: 360,
        open_positions: scope === "staff" ? 4 : null,
        currencies: Object.fromEntries(
          (["EUR", "AUD", "USD", "CHF"] as const).map((currency) => [
            currency,
            {
              past_net: scope !== "company" ? 50 : null,
              future_net: scope !== "company" ? 100 : null,
              past_gross:
                scope !== "personal"
                  ? { EUR: 250, AUD: 450, USD: 650, CHF: 850 }[currency]
                  : null,
              future_gross: scope !== "personal" ? 100 : null,
              missing_gross: scope === "company" ? 1 : null,
              ...(scope === "staff" && {
                known_platform_margin: currency === "EUR" ? 200 : 300,
              }),
              lecturer_cash: scope === "personal" ? 25 : null,
              customer_cash: scope === "company" ? -20 : null,
            },
          ]),
        ) as AnalyticsReport["months"][number]["currencies"],
      },
    ],
  };
}

function openAnalytics(
  access: AnalyticsAccess,
  canModel = false,
  path = "/analytics",
  scope: "personal" | "company" | "staff" = access.staff ? "staff" : "personal",
  grossForecast = false,
  personalScenario = false,
) {
  rpc.mockImplementation(
    (
      name: string,
      input?: { p_scope: string; p_pipeline_probability?: number },
    ) => {
      const report = fakeReport(input?.p_scope ?? "");
      report.can_model_pipeline = canModel;
      if (grossForecast && input?.p_scope === "staff") {
        const amounts = report.months[0].currencies.EUR;
        amounts.customer_cash = 340;
        amounts.lecturer_cash = 140;
      }
      if (input?.p_scope === "staff") {
        report.months.push({
          ...report.months[0],
          month: "2026-12-01",
          history: false,
          past_assignments: 0,
          past_minutes: 0,
          open_positions: 0,
        });
      }
      if (personalScenario && input?.p_scope === "personal") {
        const month = DateTime.now().setZone(report.time_zone).startOf("month");
        report.months[0].month = month.toISODate()!;
        report.months.push({
          ...report.months[0],
          month: month.plus({ months: 1 }).toISODate()!,
          history: false,
        });
      }
      const forecast = {
        from: "2026-11-01",
        until: "2027-01-30",
        time_zone: "Europe/Berlin",
        pipeline_probability: input?.p_pipeline_probability,
        gross_authorized: grossForecast,
        payment_basis: "lecturer_invoice_payment_records",
        confirmed_course_count: 7,
        confirmed_assignment_count: 9,
        months: [
          {
            month: "2026-11-01",
            currency: "EUR",
            accepted_lecturer_cost: 0,
            accepted_gross_known: grossForecast ? 1000 : null,
            accepted_margin_known: null,
            priced_lecturer_cost: grossForecast ? 800 : null,
            unknown_gross_claims: grossForecast ? 1 : null,
            pipeline_lecturer_cost_known: null,
            pipeline_cost_unknown_positions: 1,
            pipeline_gross_known: grossForecast
              ? 400 * (input?.p_pipeline_probability ?? 0)
              : null,
            lecturer_invoice_payments: 0,
          },
          {
            month: "2026-12-01",
            currency: "EUR",
            accepted_lecturer_cost: 0,
            accepted_gross_known: grossForecast ? 500 : null,
            accepted_margin_known: null,
            priced_lecturer_cost: grossForecast ? 525 : null,
            unknown_gross_claims: grossForecast ? 0 : null,
            pipeline_lecturer_cost_known: 100,
            pipeline_cost_unknown_positions: 0,
            pipeline_gross_known: grossForecast
              ? 200 * (input?.p_pipeline_probability ?? 0)
              : null,
            lecturer_invoice_payments: 0,
          },
        ],
      };
      const data =
        name === "analytics_access"
          ? access
          : name === "finance_forecast"
            ? forecast
            : report;
      return { abortSignal: async () => ({ data, error: null }) };
    },
  );
  const cache = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={cache}>
      <MemoryRouter initialEntries={[path]}>
        <AnalyticsPage scope={scope} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(async () => {
  rpc.mockReset();
  getSession.mockReset().mockResolvedValue({ data: { session }, error: null });
  saveBlob.mockReset();
  setHeader.mockReset();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  await i18n.changeLanguage("en");
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const staffExportAccess: AnalyticsAccess = {
  personal: false,
  staff: true,
  time_zone: "Europe/Berlin",
  organisations: [
    {
      id: company,
      name: "Fictional Academy",
      time_zone: "Europe/Berlin",
      company: false,
    },
  ],
};
const exportPath = "/admin/finance/exports";
const exportPeriod = { from: "2026-10-01", through: "2026-11-30" };

function openFinanceExport(
  path: string,
  linkedOrganisation?: string,
  scope: "staff" | "company" = "staff",
) {
  const cache = new QueryClient();
  rpc.mockImplementation((name: string) => {
    const response = {
      data:
        name === "analytics_access"
          ? {
              ...staffExportAccess,
              organisations: staffExportAccess.organisations.map(
                (organisation) => ({
                  ...organisation,
                  company: scope === "company",
                }),
              ),
            }
          : {
              ...fakeReport(scope),
              unrelated_private_field: "must not appear",
            },
      error: null,
    };
    return {
      abortSignal: async () => response,
      setHeader: (header: string, value: string) => {
        setHeader(header, value);
        return { abortSignal: () => Promise.resolve(response) };
      },
    };
  });
  const state = linkedOrganisation
    ? {
        financeAnalytics: {
          actor: session.user.id,
          scope,
          organisation: linkedOrganisation,
          period: exportPeriod,
        },
      }
    : undefined;
  render(
    <QueryClientProvider client={cache}>
      <MemoryRouter initialEntries={[{ pathname: path, state }]}>
        <Routes>
          <Route element={<Outlet context={{ financeExports: true }} />}>
            <Route
              path="/admin/finance/analytics"
              element={<AnalyticsPage scope="staff" />}
            />
            <Route
              path={
                scope === "company" ? "/client/finance/exports" : exportPath
              }
              element={<FinanceAnalyticsExports scope={scope} />}
            />
          </Route>
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return cache;
}

it("carries the applied company and report dates into Exporte and downloads the validated fresh JSON", async () => {
  openFinanceExport("/admin/finance/analytics");
  const user = userEvent.setup();
  await user.click(
    await screen.findByText("Filter report", { selector: "summary" }),
  );
  await user.selectOptions(screen.getByLabelText("Company"), company);
  await user.selectOptions(screen.getByLabelText("Reporting period"), "custom");
  fireEvent.change(screen.getByLabelText("From"), {
    target: { value: exportPeriod.from },
  });
  fireEvent.change(screen.getByLabelText("Through"), {
    target: { value: exportPeriod.through },
  });
  await user.click(screen.getByRole("button", { name: "Apply dates" }));

  const context = {
    p_scope: "staff",
    p_organisation_id: company,
    p_from: exportPeriod.from,
    p_until: "2026-12-01",
  };
  await waitFor(() =>
    expect(rpc).toHaveBeenLastCalledWith("analytics_report", context),
  );
  const link = await screen.findByRole("link", {
    name: "Exports for this report",
  });
  expect(link).toHaveAttribute(
    "href",
    `${exportPath}#finance-analytics-export`,
  );
  const reads = () =>
    rpc.mock.calls.filter(([name]) => name === "analytics_report").length;
  const priorReads = reads();
  await user.click(link);
  const download = await screen.findByRole("button", {
    name: "Finance analytics JSON",
  });
  expect(
    screen.getByRole("region", { name: "Finance analytics" }),
  ).toHaveFocus();
  expect(reads()).toBe(priorReads);
  expect(
    screen.getByText("Fictional Academy", { selector: "strong" }),
  ).toBeVisible();
  await user.click(download);

  await waitFor(() => expect(saveBlob).toHaveBeenCalledOnce());
  expect(rpc).toHaveBeenLastCalledWith("analytics_report", context);
  expect(reads()).toBe(priorReads + 1);
  const [blob, filename] = saveBlob.mock.calls[0];
  const payload = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsText(blob);
  });
  expect(filename).toBe(
    "luminovia-finance-analytics-staff-2026-10-01-2026-11-30.json",
  );
  expect(JSON.parse(payload)).toEqual({
    schema_version: "luminovia.finance-analytics/1",
    scope: "staff",
    organisation_id: company,
    period: exportPeriod,
    report: fakeReport("staff"),
  });
  expect(getSession).toHaveBeenCalledTimes(2);
  expect(setHeader).toHaveBeenCalledExactlyOnceWith(
    "Authorization",
    `Bearer ${session.access_token}`,
  );
});

it("exports company finance analytics as separate workload and original-currency CSV rows", async () => {
  openFinanceExport("/client/finance/exports", company, "company");
  const button = await screen.findByRole("button", {
    name: "Finance analytics CSV",
  });
  expect(rpc).toHaveBeenCalledExactlyOnceWith("analytics_access");
  await userEvent.click(button);
  await waitFor(() => expect(saveBlob).toHaveBeenCalledOnce());
  expect(rpc).toHaveBeenLastCalledWith("analytics_report", {
    p_scope: "company",
    p_organisation_id: company,
    p_from: exportPeriod.from,
    p_until: "2026-12-01",
  });
  expect(getSession).toHaveBeenCalledTimes(2);
  expect(setHeader).toHaveBeenCalledExactlyOnceWith(
    "Authorization",
    `Bearer ${session.access_token}`,
  );
  const [blob, filename] = saveBlob.mock.calls[0];
  expect(filename).toBe(
    "luminovia-finance-analytics-company-2026-10-01-2026-11-30.csv",
  );
  const csv = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = reject;
    reader.readAsText(blob);
  });
  expect(csv).not.toContain("unrelated_private_field");
  const [columns, ...lines] = csv
    .trim()
    .split("\r\n")
    .map((row) => row.slice(1, -1).split('","'));
  const rows = lines.map((values) =>
    Object.fromEntries(columns.map((name, i) => [name, values[i]])),
  );
  expect(rows).toHaveLength(5);
  expect(rows.filter((row) => row.row_type === "workload")).toEqual([
    expect.objectContaining({
      month: "2026-11-01",
      past_assignments: "2",
      past_minutes: "120",
      currency: "",
      past_gross: "",
    }),
  ]);
  expect(rows.find((row) => row.currency === "AUD")).toMatchObject({
    scope: "company",
    organisation_id: company,
    past_assignments: "",
    past_net: "",
    past_gross: "450",
    customer_cash: "-20",
    known_platform_margin: "",
  });
  expect(
    rows
      .filter((row) => row.row_type === "currency")
      .map((row) => row.currency),
  ).toEqual(["EUR", "AUD", "USD", "CHF"]);
});

it("uses the checked bearer for a separate file read even when the matching report query is pending", async () => {
  const cache = openFinanceExport(exportPath, company);
  const button = await screen.findByRole("button", {
    name: "Finance analytics JSON",
  });
  let resolveQuery!: (report: AnalyticsReport) => void;
  const pending = new Promise<AnalyticsReport>((resolve) => {
    resolveQuery = resolve;
  });
  const { queryKey } = analyticsReportQuery(
    session.user.id,
    "staff",
    company,
    exportPeriod,
  );
  const inFlight = cache.fetchQuery({ queryKey, queryFn: () => pending });
  const refreshed = {
    ...session,
    access_token: session.access_token.replace(/\.fixture$/, ".refreshed"),
  };
  getSession
    .mockResolvedValueOnce({ data: { session }, error: null })
    .mockResolvedValueOnce({ data: { session: refreshed }, error: null });
  try {
    await userEvent.click(button);
    await waitFor(() => expect(saveBlob).toHaveBeenCalledOnce());
    expect(setHeader).toHaveBeenCalledExactlyOnceWith(
      "Authorization",
      `Bearer ${session.access_token}`,
    );
    expect(cache.getQueryState(queryKey)?.fetchStatus).toBe("fetching");
    expect(cache.getQueryData(queryKey)).toBeUndefined();
  } finally {
    await act(async () => {
      resolveQuery(fakeReport("staff"));
      await inFlight;
    });
  }
});

it("aborts an abandoned finance export before reading the session again or saving it", async () => {
  const result = { data: fakeReport("company"), error: null };
  let finish!: (value: typeof result) => void;
  const pending = new Promise<typeof result>((resolve) => {
    finish = resolve;
  });
  const abortSignal = vi.fn<(signal: AbortSignal) => typeof pending>(
    () => pending,
  );
  rpc.mockReturnValue({
    setHeader: setHeader.mockReturnValue(
      Object.assign(pending, { abortSignal }),
    ),
  });
  const { unmount } = render(
    <QueryClientProvider client={new QueryClient()}>
      <FinanceReportExport
        selection={{
          actor: session.user.id,
          scope: "company",
          organisation: company,
          period: exportPeriod,
        }}
        boundary="0269277e-2278-4734-aa99-c74166f6f0ae:aal1"
      />
    </QueryClientProvider>,
  );
  await userEvent.click(
    screen.getByRole("button", { name: "Finance analytics CSV" }),
  );
  await waitFor(() => expect(abortSignal).toHaveBeenCalledOnce());
  unmount();
  expect(abortSignal.mock.calls[0][0].aborted).toBe(true);
  await act(async () => finish(result));
  expect(getSession).toHaveBeenCalledTimes(1);
  expect(saveBlob).not.toHaveBeenCalled();
});

it("blocks a stale exact company selection without falling back to an account-wide export", async () => {
  openFinanceExport(exportPath, "ffcbb71b-d68b-4bfc-baa3-8092d9c0eb00");
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The selected company is unavailable for this report.",
  );
  expect(
    screen.queryByRole("button", { name: "Finance analytics JSON" }),
  ).toBeNull();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("analytics_access");
});

it("discards the fresh report if the native account changes before download", async () => {
  openFinanceExport(exportPath, company);
  getSession
    .mockResolvedValueOnce({ data: { session }, error: null })
    .mockResolvedValueOnce({
      data: { session: { ...session, user: { id: "different-actor" } } },
      error: null,
    });
  await userEvent.click(
    await screen.findByRole("button", { name: "Finance analytics JSON" }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Could not export the current finance report.",
  );
  expect(saveBlob).not.toHaveBeenCalled();
});

it("shows known platform margin as a signed period total, with a missing-revenue warning", async () => {
  openAnalytics(
    {
      staff: true,
      personal: false,
      time_zone: "Europe/Berlin",
      organisations: [],
    },
    true,
    "/admin/finance/analytics",
    "staff",
    true,
  );
  const outlook = within(
    (
      await screen.findByRole("heading", { name: "Confirmed course finances" })
    ).closest("section")!,
  );
  expect(
    await outlook.findByText("Platform contribution from confirmed work", {
      selector: "dt",
    }),
  ).toBeVisible();
  expect(outlook.getByText("€175.00", { selector: "dd" })).toBeVisible();
  expect(outlook.getByText(/has no contract amount/)).toBeVisible();
  await userEvent.click(outlook.getByText("Monthly values as a table"));
  expect(outlook.getByText("-€25.00", { selector: "td" })).toBeVisible();
});

it("adds a currency-specific personal scenario without requesting administrative forecast data", async () => {
  openAnalytics(
    {
      staff: false,
      personal: true,
      time_zone: "Europe/Berlin",
      organisations: [],
    },
    false,
    "/finance/analytics",
    "personal",
    false,
    true,
  );
  const scenario = within(
    (
      await screen.findByRole("heading", {
        name: "Personal income scenario",
      })
    ).closest("section")!,
  );
  const amount = scenario.getByLabelText(
    "Extra income per full future month (EUR)",
  );
  await userEvent.type(amount, "75.25");
  expect(scenario.getByText("€75.25", { selector: "dd" })).toBeVisible();
  expect(scenario.getByText("€275.25", { selector: "dd" })).toBeVisible();
  await userEvent.selectOptions(screen.getByLabelText("Currency"), "AUD");
  expect(
    scenario.getByLabelText("Extra income per full future month (AUD)"),
  ).toHaveValue(null);
  expect(rpc.mock.calls.some(([name]) => name === "finance_forecast")).toBe(
    false,
  );
});

it("requests only the actor's next 90 days for the private profile outlook", async () => {
  rpc.mockReturnValue({
    abortSignal: async () => ({ data: fakeReport("personal"), error: null }),
  });
  const zone = "Australia/Brisbane";
  const now = DateTime.now().setZone(zone);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter>
        <ProfileOutlook actor="fictional-actor" zone={zone} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  expect(await screen.findByText("6 hr", { selector: "dd" })).toBeVisible();
  expect(document.querySelector(".analytics-data table")).toBeNull();
  await userEvent.click(screen.getByText("Monthly values as a table"));
  const table = await screen.findByRole("table");
  expect(within(table).getByText("6 hr", { selector: "td" })).toBeVisible();
  await userEvent.click(screen.getByText("Monthly values as a table"));
  await waitFor(() => expect(table).not.toBeInTheDocument());
  expect(
    screen.getByRole("link", { name: "Open my finance analytics" }),
  ).toHaveAttribute("href", "/finance/analytics");
  expect(rpc.mock.calls).toEqual([
    [
      "analytics_report",
      {
        p_scope: "personal",
        p_organisation_id: null,
        p_from: now.toISODate(),
        p_until: now.plus({ days: 90 }).toISODate(),
      },
    ],
  ]);
});

it("keeps company finance separate from teaching income and uses original currency", async () => {
  const user = userEvent.setup();
  const access: AnalyticsAccess = {
    time_zone: "Europe/Berlin",
    staff: false,
    personal: true,
    organisations: [
      {
        id: company,
        name: "Fictional Academy",
        time_zone: "Australia/Brisbane",
        company: true,
      },
    ],
  };
  openAnalytics(access, false, "/finance/analytics", "personal");

  await screen.findByRole("heading", { name: "Financial trend" });
  expect(
    screen.getByText("My assignments", { selector: "strong" }),
  ).toBeVisible();
  expect(
    screen.getByRole("option", { name: "Lecturer compensation" }),
  ).toBeInTheDocument();
  expect(
    screen.queryByRole("option", { name: "Contract fees" }),
  ).not.toBeInTheDocument();
  expect(screen.queryByLabelText("Show in the assignment chart")).toBeNull();
  cleanup();
  openAnalytics(access, false, "/client/finance/analytics", "company");
  await screen.findByRole("option", { name: "Contract fees" });
  expect(
    screen.getByText("Fictional Academy", { selector: "strong" }),
  ).toBeVisible();
  await user.click(screen.getByText("Filter report", { selector: "summary" }));
  expect(
    screen.getByText("Reporting time zone: Australia/Brisbane"),
  ).toBeInTheDocument();
  expect(screen.getByText("€250.00", { selector: "dd" })).toBeInTheDocument();
  expect(rpc).toHaveBeenCalledWith(
    "analytics_report",
    expect.objectContaining({
      p_scope: "company",
      p_organisation_id: company,
    }),
  );
  expect(
    screen.queryByRole("option", { name: "Recorded lecturer payments" }),
  ).not.toBeInTheDocument();
  await user.selectOptions(screen.getByLabelText("Currency"), "USD");
  expect(screen.getByText("$650.00", { selector: "dd" })).toBeInTheDocument();
  await user.selectOptions(screen.getByLabelText("Currency"), "CHF");
  expect(
    screen.getByText(/CHF\s*850\.00/, { selector: "dd" }),
  ).toBeInTheDocument();
  await user.selectOptions(screen.getByLabelText("Currency"), "AUD");
  expect(screen.getByText("A$450.00", { selector: "dd" })).toBeInTheDocument();
  await user.selectOptions(screen.getByLabelText("Metric"), "customerCash");
  expect(screen.getByText("-A$20.00", { selector: "dd" })).toBeInTheDocument();

  await user.click(screen.getAllByText("Monthly values as a table")[2]);
  const finance = screen
    .getByRole("heading", { name: "Financial trend" })
    .closest("section");
  expect(
    within(finance!).getByRole("columnheader", { name: "Recorded" }),
  ).toBeInTheDocument();
});

it("applies a selected staff company and an inclusive date range, with German labels", async () => {
  const user = userEvent.setup();
  await act(() => i18n.changeLanguage("de"));
  openAnalytics({
    time_zone: "Europe/Berlin",
    staff: true,
    personal: false,
    organisations: [
      {
        id: company,
        name: "Fiktive Akademie",
        time_zone: "Europe/Berlin",
        company: false,
      },
    ],
  });

  await screen.findByRole("heading", { name: "Bestätigte Aufträge" });
  expect(
    screen.getByRole("heading", { name: "Unterrichtszeit laut Terminplan" }),
  ).toBeInTheDocument();
  expect(screen.getAllByText("Offene Plätze")).not.toHaveLength(0);
  await user.selectOptions(
    screen.getByLabelText("Kennzahl im Monatsvergleich"),
    "monthlyHours",
  );
  expect(
    screen.getByRole("heading", { name: "Unterrichtsstunden pro Monat" }),
  ).toBeInTheDocument();
  await user.click(
    screen.getByText("Auswertung filtern", { selector: "summary" }),
  );
  await user.selectOptions(screen.getByLabelText("Unternehmen"), company);

  expect(screen.queryByLabelText("Von")).not.toBeInTheDocument();
  const reportCalls = rpc.mock.calls.filter(
    ([name]) => name === "analytics_report",
  ).length;
  await user.selectOptions(screen.getByLabelText("Zeitraum"), "custom");
  fireEvent.change(screen.getByLabelText("Von"), {
    target: { value: "2026-10-01" },
  });
  fireEvent.change(screen.getByLabelText("Bis einschließlich"), {
    target: { value: "2026-10-31" },
  });
  expect(
    rpc.mock.calls.filter(([name]) => name === "analytics_report"),
  ).toHaveLength(reportCalls);
  await user.click(screen.getByRole("button", { name: "Zeitraum anwenden" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith("analytics_report", {
      p_scope: "staff",
      p_from: "2026-10-01",
      p_until: "2026-11-01",
      p_organisation_id: company,
    }),
  );
});

it("shows only confirmed costs, supports changing the window, and hides the global outlook for one company", async () => {
  const user = userEvent.setup();
  openAnalytics(
    {
      time_zone: "Europe/Berlin",
      personal: false,
      staff: true,
      organisations: [
        {
          id: company,
          name: "Fictional Academy",
          time_zone: "Europe/Berlin",
          company: false,
        },
      ],
    },
    true,
  );
  const scenario = within(
    (
      await screen.findByRole("heading", { name: "Confirmed course finances" })
    ).closest("section")!,
  );
  await scenario.findByText("Confirmed lecturer costs", { selector: "dt" });
  expect(scenario.getByLabelText("Course finance period")).toHaveValue(
    "report",
  );
  const dates = rpc.mock.calls.find(
    ([name]) => name === "analytics_report",
  )?.[1];
  expect(rpc).toHaveBeenCalledWith(
    "finance_forecast",
    expect.objectContaining({
      p_from: dates.p_from,
      p_until: dates.p_until,
      p_projection: "browser_confirmed",
    }),
  );
  expect(scenario.queryByText("Confirmed revenue (known)")).toBeNull();
  expect(
    scenario.queryByText("Platform contribution from confirmed work"),
  ).toBeNull();
  expect(scenario.queryByLabelText("Acceptance probability")).toBeNull();
  await user.click(scenario.getByText("Monthly values as a table"));
  expect(scenario.getAllByText("€0.00", { selector: "td" })).toHaveLength(2);
  await user.selectOptions(
    screen.getByLabelText("Course finance period"),
    "30",
  );
  const request = rpc.mock.calls
    .filter(([name]) => name === "finance_forecast")
    .at(-1)?.[1];
  expect(
    DateTime.fromISO(request.p_until).diff(
      DateTime.fromISO(request.p_from),
      "days",
    ).days,
  ).toBe(30);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "finance_forecast",
      expect.objectContaining({
        p_pipeline_probability: 0,
        p_projection: "browser_confirmed",
      }),
    ),
  );
  await user.click(screen.getByText("Filter report", { selector: "summary" }));
  await user.selectOptions(screen.getByLabelText("Company"), company);
  await screen.findByRole("heading", { name: "Confirmed assignments" });
  expect(
    screen.queryByRole("heading", { name: "Confirmed course finances" }),
  ).not.toBeInTheDocument();
});

it("keeps a zero margin visible and switches between a full year and rolling windows", async () => {
  const user = userEvent.setup();
  rpc.mockImplementation(
    (
      _name: string,
      input: {
        p_from: string;
        p_until: string;
        p_pipeline_probability: number;
      },
    ) => ({
      abortSignal: async () => ({
        error: null,
        data: {
          from: input.p_from,
          until: input.p_until,
          time_zone: "Europe/Berlin",
          pipeline_probability: input.p_pipeline_probability,
          gross_authorized: true,
          payment_basis: "lecturer_invoice_payment_records",
          months:
            DateTime.fromISO(input.p_until).diff(
              DateTime.fromISO(input.p_from),
              "days",
            ).days === 90
              ? [
                  {
                    month: "2026-11-01",
                    currency: "EUR",
                    accepted_lecturer_cost: 100,
                    accepted_gross_known: 100,
                    accepted_margin_known: 0,
                    unknown_gross_claims: 0,
                    pipeline_cost_unknown_positions: 0,
                    pipeline_lecturer_cost_known: 0,
                    pipeline_gross_known: 0,
                    pipeline_margin_known: 0,
                    lecturer_invoice_payments: 0,
                  },
                ]
              : [],
        },
      }),
    }),
  );
  const cache = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={cache}>
      <RevenueForecast actor="fictional-actor" zone="Europe/Berlin" compact />
    </QueryClientProvider>,
  );
  const margin = await screen.findByText(
    "Platform contribution from confirmed work",
    {
      selector: "dt",
    },
  );
  expect(
    within(margin.parentElement!).getByText("€0.00", {
      selector: "dd",
    }),
  ).toBeVisible();

  await user.selectOptions(
    screen.getByLabelText("Course finance period"),
    "30",
  );
  expect(
    await screen.findByText("There are no forecast values in this currency."),
  ).toBeVisible();
  expect(
    screen.queryByText("Platform contribution from confirmed work", {
      selector: "dt",
    }),
  ).not.toBeInTheDocument();

  const nextYear = DateTime.now().setZone("Europe/Berlin").year + 1;
  await user.selectOptions(
    screen.getByLabelText("Course finance period"),
    "year",
  );
  const yearPicker = screen.getByLabelText("Select calendar year");
  expect(yearPicker).toHaveValue(String(nextYear));
  const year = nextYear - 3;
  await user.selectOptions(yearPicker, String(year));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "finance_forecast",
      expect.objectContaining({
        p_from: `${year}-01-01`,
        p_until: `${year + 1}-01-01`,
      }),
    ),
  );
});

it("breaks out confirmed fees and recorded payments without counting the open pipeline", async () => {
  const user = userEvent.setup();
  openAnalytics(
    {
      time_zone: "Europe/Berlin",
      staff: true,
      personal: false,
      organisations: [],
    },
    true,
    "/admin/finance/analytics",
    "staff",
    true,
  );
  const revenue = within(
    (
      await screen.findByRole("heading", { name: "Confirmed course finances" })
    ).closest("section")!,
  );
  expect(
    await revenue.findByText("€1,500.00", { selector: "dd" }),
  ).toBeVisible();
  expect(revenue.getByText(/one confirmed assignment/i)).toBeVisible();
  expect(
    revenue.getByText("Confirmed courses").parentElement,
  ).toHaveTextContent("7");
  expect(
    revenue.getByText("Confirmed allocations").parentElement,
  ).toHaveTextContent("9");
  const cash = within(
    screen
      .getByRole("heading", { name: "Recorded monthly payments" })
      .closest("section")!,
  );
  await user.click(cash.getByText("Payments as a table"));
  expect(cash.getByText("€340.00", { selector: "td" })).toBeVisible();
  expect(cash.getByText("€140.00", { selector: "td" })).toBeVisible();
  await user.click(revenue.getByText("Monthly values as a table"));
  expect(revenue.getByText("€1,000.00", { selector: "td" })).toBeVisible();
  expect(revenue.queryByLabelText("Acceptance probability")).toBeNull();
  expect(revenue.queryByText("Estimated known contract fees")).toBeNull();
});

it("shows an operations or a finance comparison without reloading the scoped report", async () => {
  const user = userEvent.setup();
  openAnalytics({
    time_zone: "Europe/Berlin",
    staff: true,
    personal: false,
    organisations: [],
  });
  const assignmentHeading = await screen.findByRole("heading", {
    name: "Confirmed assignments",
  });
  const assignments = within(assignmentHeading.closest("section")!);
  await user.selectOptions(
    assignments.getByLabelText("Show in the assignment chart"),
    "open",
  );
  expect(assignments.getByText("4", { selector: "dd" })).toBeVisible();
  expect(assignments.queryByText("Past", { selector: "dt" })).toBeNull();
  const finance = within(
    screen
      .getByRole("heading", { name: "Financial trend" })
      .closest("section")!,
  );
  await user.selectOptions(finance.getByLabelText("Metric"), "comparison");
  await user.selectOptions(finance.getByLabelText("Display"), "cumulative");
  await user.click(finance.getByText("Cumulative values as a table"));
  expect(
    finance.getByRole("columnheader", { name: "Contract fees" }),
  ).toBeVisible();
  expect(
    finance.getByRole("columnheader", { name: "Lecturer compensation" }),
  ).toBeVisible();
  expect(finance.getByText("€350.00", { selector: "td" })).toBeVisible();
  expect(finance.getByText("€450.00", { selector: "td" })).toBeVisible();
  expect(finance.getByText("€250.00", { selector: "td" })).toBeVisible();
  expect(
    rpc.mock.calls.filter(([name]) => name === "analytics_report"),
  ).toHaveLength(1);
  await user.click(screen.getByRole("button", { name: "Reset filters" }));
  expect(screen.getByLabelText("Show in the assignment chart")).toHaveValue(
    "all",
  );
  expect(screen.getByLabelText("Display")).toHaveValue("monthly");
});

it("narrows a long company list without changing the active company or report", async () => {
  const user = userEvent.setup();
  const organisations = Array.from({ length: 9 }, (_, index) => ({
    id: `00000000-0000-4000-8000-${String(index).padStart(12, "0")}`,
    name: `Fictional company ${index}`,
    time_zone: "Europe/Berlin",
    company: false,
  }));
  openAnalytics({
    time_zone: "Europe/Berlin",
    staff: true,
    personal: false,
    organisations,
  });
  await screen.findByRole("heading", { name: "Confirmed assignments" });
  const context = screen.getByText("All companies and unassigned work", {
    selector: "strong",
  }).parentElement;
  const picker = screen.getByLabelText("Company", { selector: "select" });
  await user.selectOptions(picker, organisations[0].id);
  await screen.findByRole("heading", { name: "Confirmed assignments" });
  const financialTrend = within(
    screen
      .getByRole("heading", { name: "Financial trend" })
      .closest("section")!,
  );
  const margin = financialTrend.getByText(
    "Platform contribution from confirmed work",
    {
      selector: "dt",
    },
  );
  expect(margin.parentElement).toHaveTextContent("€400.00");
  const calls = rpc.mock.calls.length;
  await user.type(
    screen.getByRole("searchbox", { name: "Search companies" }),
    "company 8",
  );
  expect(picker).toHaveValue(organisations[0].id);
  expect(context).toHaveTextContent(organisations[0].name);
  expect(context).not.toHaveTextContent(organisations[8].name);
  expect(
    within(picker).getByRole("option", { name: "Fictional company 8" }),
  ).toBeInTheDocument();
  expect(
    within(picker).queryByRole("option", { name: "Fictional company 1" }),
  ).toBeNull();
  expect(rpc.mock.calls).toHaveLength(calls);
});

it("validates dates and uses a 90-day outlook in the selected reporting zone", () => {
  expect(analyticsUntil({ from: "2024-02-29", through: "2024-02-29" })).toBe(
    "2024-03-01",
  );
  expect(
    analyticsUntil({ from: "2026-02-29", through: "2026-03-01" }),
  ).toBeNull();
  expect(
    analyticsUntil({ from: "2026-03-01", through: "2026-02-28" }),
  ).toBeNull();
  expect(analyticsUntil({ from: "2024-01-01", through: "2025-12-31" })).toBe(
    "2026-01-01",
  );
  expect(
    analyticsUntil({ from: "2024-01-01", through: "2026-01-01" }),
  ).toBeNull();
  const localDate = DateTime.fromISO("2026-12-31T20:30:00Z").setZone(
    "Australia/Brisbane",
  );
  const preset = analyticsPreset("nextQuarter", localDate);
  expect(preset.from).toBe("2027-01-01");
  expect(analyticsUntil(preset)).toBe("2027-04-01");
  expect(analyticsPreset("previousQuarter", localDate)).toEqual({
    from: "2026-10-01",
    through: "2026-12-31",
  });
  expect(analyticsPreset("yearToDate", localDate)).toEqual({
    from: "2027-01-01",
    through: "2027-01-01",
  });
});

it("uses the current membership when opening the company report as staff", async () => {
  openAnalytics(
    {
      staff: true,
      personal: false,
      time_zone: "Europe/Berlin",
      organisations: [
        {
          id: company,
          name: "Fictional Academy",
          time_zone: "Europe/Berlin",
          company: true,
        },
      ],
    },
    false,
    "/client/finance/analytics",
    "company",
  );
  await screen.findByRole("option", { name: "Contract fees" });
  expect(
    rpc.mock.calls.filter(([name]) => name === "analytics_report"),
  ).toEqual([
    [
      "analytics_report",
      expect.objectContaining({
        p_scope: "company",
        p_organisation_id: company,
      }),
    ],
  ]);
});

it("does not request a company report without current membership", async () => {
  openAnalytics(
    {
      staff: false,
      personal: true,
      time_zone: "Europe/Berlin",
      organisations: [],
    },
    false,
    "/client/finance/analytics",
    "company",
  );
  await screen.findByText("Analytics are unavailable for this account.");
  expect(
    rpc.mock.calls.filter(([name]) => name === "analytics_report"),
  ).toEqual([]);
});

it("ignores a platform query parameter in a fixed personal analytics view", async () => {
  const user = userEvent.setup();
  openAnalytics(
    {
      staff: true,
      personal: true,
      time_zone: "Europe/Berlin",
      organisations: [],
    },
    true,
    "/finance/analytics?scope=staff",
    "personal",
  );
  await screen.findByRole("heading", { name: "Financial trend" });
  expect(screen.queryByLabelText("View")).toBeNull();
  const finance = within(
    screen
      .getByRole("heading", { name: "Financial trend" })
      .closest("section")!,
  );
  expect(finance.getByLabelText("Display")).toHaveValue("monthly");
  await user.selectOptions(finance.getByLabelText("Display"), "cumulative");
  const trigger = finance.getByRole("button", {
    name: "Open table for Financial trend",
  });
  expect(finance.queryByRole("table")).not.toBeInTheDocument();
  trigger.focus();
  await user.keyboard("{Enter}");
  const dialog = await screen.findByRole("dialog", { name: "Financial trend" });
  expect(dialog).toHaveAccessibleDescription("Cumulative values as a table");
  expect(
    within(dialog).getByRole("columnheader", { name: "Confirmed, past" }),
  ).toBeInTheDocument();
  await user.keyboard("{Escape}");
  await waitFor(() => expect(trigger).toHaveFocus());
  expect(
    screen.queryByRole("heading", { name: "Confirmed course finances" }),
  ).toBeNull();
  expect(
    rpc.mock.calls.filter(([name]) => name === "analytics_report"),
  ).toEqual([
    [
      "analytics_report",
      expect.objectContaining({ p_scope: "personal", p_organisation_id: null }),
    ],
  ]);
});

it.each([true, false])(
  "loads compact finances once and respects gross visibility (authorized: %s)",
  async (authorized) => {
    type ForecastRequest = {
      p_from: string;
      p_until: string;
      p_pipeline_probability: number;
    };
    rpc.mockImplementation((_name: string, input: ForecastRequest) => ({
      abortSignal: async () => ({
        error: null,
        data: {
          from: input.p_from,
          until: input.p_until,
          time_zone: "Europe/Berlin",
          pipeline_probability: input.p_pipeline_probability,
          gross_authorized: authorized,
          payment_basis: "lecturer_invoice_payment_records",
          confirmed_course_count: 1,
          confirmed_assignment_count: 1,
          months: [
            {
              month: input.p_from.slice(0, 7) + "-01",
              currency: "EUR",
              confirmed_count: 1,
              internal_count: 1,
              unpriced_internal_count: authorized ? 0 : null,
              accepted_lecturer_cost: 0,
              accepted_gross_known: authorized ? 5500 : null,
              accepted_margin_known: authorized ? 5500 : null,
              priced_lecturer_cost: authorized ? 0 : null,
              unknown_gross_claims: authorized ? 0 : null,
              pipeline_lecturer_cost_known: 2500,
              pipeline_cost_unknown_positions: 0,
              pipeline_gross_known: authorized ? 4000 : null,
              pipeline_margin_known: authorized ? 1500 : null,
              pipeline_margin_unknown_positions: authorized ? 0 : null,
              lecturer_invoice_payments: 0,
            },
          ],
        },
      }),
    }));
    render(
      <QueryClientProvider client={new QueryClient()}>
        <RevenueForecast actor="fictional-actor" zone="Europe/Berlin" compact />
      </QueryClientProvider>,
    );

    const costs = await screen.findByText("Confirmed lecturer costs", {
      selector: "dt",
    });
    expect(costs.parentElement).toHaveTextContent("€0.00");
    expect(rpc).toHaveBeenCalledTimes(1);
    expect(rpc).toHaveBeenCalledWith("finance_forecast", {
      p_from: expect.any(String),
      p_until: expect.any(String),
      p_pipeline_probability: 1,
    });
    expect(rpc.mock.calls[0][1]).not.toHaveProperty("p_projection");
    const totals = [
      ["Possible platform profit", "€7,000.00"],
      ["Possible revenue", "€9,500.00"],
      ["Open volume", "€4,000.00"],
    ] as const;
    for (const [label, amount] of totals) {
      if (authorized) {
        const term = screen.getByText(label, { selector: "dt" });
        expect(
          within(term.parentElement!).getByText(amount, { selector: "dd" }),
        ).toBeVisible();
      } else {
        expect(screen.queryByText(label, { selector: "dt" })).toBeNull();
        expect(screen.queryByText(amount, { selector: "dd" })).toBeNull();
      }
    }
  },
);
