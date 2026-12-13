/**
 * Exercise the invoice/payment UI through real React Hook Form and
 * QueryClient state. Only Auth, RPC responses and document transport are mocked;
 * fictional fees protect retry, currency and confirmation boundaries without
 * claiming database, uploaded-byte, banking or native browser acceptance.
 */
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
import { Settings } from "luxon";
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createClient } from "@supabase/supabase-js";
import i18n from "../../lib/i18n";
import { monthlyInvoiceTrend } from "../../test/monthly-invoice-trend";
import { analyticsAccessQuery, analyticsReportQuery } from "../analytics/api";
import { staffLecturerFinanceReportQuery } from "../analytics/lecturer-finance-api";
import { runsQuery, type CourseRun } from "../operations/data";
import { FinancePage } from "./finance";
import { FinanceTrendChart } from "./finance-trend";
import * as commercialApi from "./api";
import * as dateFormatting from "../../lib/dates";
import { commercialKeys, earningsQuery } from "./api";
import type { CommercialAccess, EarningRecord, InvoiceRecord } from "./types";
import type { InvoiceException } from "./invoice-exception-schema";
import type { InvoiceSeriesRecord } from "./invoice-series-schema";
import type {
  InvoiceSeriesCorrection,
  InvoiceSeriesCorrectionOptions,
} from "./invoice-series-correction-schema";

const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  mutate: vi.fn(),
  upload: vi.fn(),
  download: vi.fn(),
  exportCsv: vi.fn(),
  getSession: vi.fn(),
}));
const authFixture = vi.hoisted(() => ({
  user: { id: "76e94c94-b3fb-45b7-84c1-faf3ee7f52a1" },
  access_token: `header.${btoa(
    JSON.stringify({
      session_id: "76e94c94-b3fb-45b7-84c1-faf3ee7f52a0",
      aal: "aal1",
    }),
  )}.fixture`,
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: state.rpc,
    from: state.from,
    auth: { getSession: state.getSession },
  }),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: authFixture }),
}));
vi.mock("../files/api", () => ({
  uploadDocument: state.upload,
  saveDownload: state.download,
}));
vi.mock("../../lib/csv", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/csv")>()),
  downloadCsv: state.exportCsv,
}));
const actor = "76e94c94-b3fb-45b7-84c1-faf3ee7f52a1";
const clients: QueryClient[] = [];
let earnings: EarningRecord[];
let internalRuns: CourseRun[];
let reviewCandidates: Record<string, unknown>[];
let exceptionalApprovals: InvoiceException[];
let seriesEntries: InvoiceSeriesRecord[];
let corrections: InvoiceSeriesCorrection[];
let correctionOptions: InvoiceSeriesCorrectionOptions | null;
let invoices: InvoiceRecord[];
let snapshotLimit: number;
let access: CommercialAccess;
let invoiceReadError: Error | null;
let earningsReadError: Error | null;

/** Return an actor-owned accepted fee in its original currency. */
function earning(id: string, currency: "EUR" | "AUD" = "EUR"): EarningRecord {
  return {
    claim_id: id,
    job_id: `job-${id}`,
    lecturer_id: actor,
    lecturer_name: "Fictional Rowan",
    title: `Fictional course ${id}`,
    customer_name: "Fictional academy",
    starts_at: "2030-05-06T08:00:00Z",
    ends_at: "2030-05-06T09:00:00Z",
    amount: 120,
    rate_unit: "fixed_total",
    total_amount: 120,
    currency,
    stage: "completed",
    invoice_id: null,
    invoice_eligible_at: "2000-01-01T00:00:00Z",
    invoice_review_required: false,
    invoice_review_reason: null,
    invoice_review_status: null,
    invoice_review_note: null,
  };
}

/** Supply a confirmed invoice with a known remaining payment balance. */
function invoice(): InvoiceRecord {
  return {
    id: "invoice-a",
    user_id: actor,
    user_name: "Fictional Rowan",
    number: "FICTIONAL-001",
    issued_on: "2030-05-06",
    due_on: "2030-06-06",
    currency: "EUR",
    total_amount: 120,
    paid_amount: 20,
    status: "approved",
    document_id: "document-a",
    document_version_id: "document-version-a",
    claim_ids: ["eur-a"],
    created_at: "2030-05-06T08:00:00Z",
    paid_at: null,
    note: null,
    labels: [],
  };
}

const rawRequest = vi.fn();
const readClient = createClient("https://example.invalid", "fictional", {
  accessToken: async () => "fictional",
  global: { fetch: async (url) => rawRequest(new URL(String(url))) },
});
const secondOwner = "76e94c94-b3fb-45b7-84c1-faf3ee7f52a2";
function rawRows(all: boolean) {
  return invoices.slice(0, snapshotLimit).map((invoice, index) => ({
    ...invoice,
    user_id: all && index % 2 ? secondOwner : actor,
    total_amount: String(invoice.total_amount),
    entries: [{ id: invoice.id, amount: String(invoice.paid_amount) }],
    last_entry: [{ id: invoice.id }],
  }));
}
function snapshotResponse(rows: unknown[]) {
  return new Response(JSON.stringify(rows), {
    headers: { "content-range": `0-${rows.length - 1}/${invoices.length}` },
  });
}

beforeEach(async () => {
  snapshotLimit = 1000;
  state.from
    .mockReset()
    .mockImplementation((name: string) => readClient.from(name));
  rawRequest
    .mockReset()
    .mockImplementation((url: URL) =>
      snapshotResponse(rawRows(!url.searchParams.has("user_id"))),
    );
  vi.spyOn(navigator, "onLine", "get").mockReturnValue(true);
  onlineManager.setOnline(true);
  await i18n.changeLanguage("de");
  access = {
    can_submit_invoice: true,
    can_manage_finance: true,
    can_manage_contracts: false,
  };
  earnings = [earning("eur-a"), earning("aud-a", "AUD")];
  internalRuns = [];
  reviewCandidates = [];
  exceptionalApprovals = [];
  seriesEntries = [];
  corrections = [];
  correctionOptions = null;
  invoices = [invoice()];
  invoiceReadError = null;
  earningsReadError = null;
  state.rpc.mockReset();
  state.mutate
    .mockReset()
    .mockResolvedValue({ data: "committed-id", error: null });
  state.upload.mockReset().mockResolvedValue({
    id: "uploaded-document",
    current_version_id: "uploaded-immutable-version",
    owner_id: actor,
    original_name: "fictional.pdf",
    status: "clean",
  });
  state.download.mockReset().mockResolvedValue(undefined);
  state.exportCsv.mockReset();
  state.getSession.mockReset().mockResolvedValue({
    data: { session: authFixture },
    error: null,
  });
  state.rpc.mockImplementation((name: string, payload?: unknown) => {
    if (name === "commercial_access")
      return Promise.resolve({ data: access, error: null });
    if (name === "commission_access")
      return Promise.resolve({
        data: {
          can_manage_gross: false,
          can_manage_client_memberships: false,
          can_request: false,
        },
        error: null,
      });
    if (name === "finance_earnings_snapshot") {
      const { p_claim_id } = payload as { p_claim_id?: string };
      return {
        abortSignal: async () => ({
          data: p_claim_id
            ? earnings.filter((row) => row.claim_id === p_claim_id)
            : earnings,
          error: earningsReadError,
        }),
      };
    }
    if (name === "finance_earnings_export")
      return {
        abortSignal: async () => ({
          data: earnings.map(
            ({
              title,
              lecturer_name,
              customer_name,
              starts_at,
              total_amount,
              currency,
              stage,
            }) => ({
              title,
              lecturer_name,
              customer_name,
              starts_at,
              total_amount: Number(total_amount).toFixed(2),
              currency,
              stage,
            }),
          ),
          error: earningsReadError,
        }),
      };
    // The lazy outlook read must not consume a mocked response for a finance write.
    if (name === "finance_forecast") {
      const { p_from, p_until, p_pipeline_probability } = payload as {
        p_from: string;
        p_until: string;
        p_pipeline_probability: number;
      };
      return {
        abortSignal: async () => ({
          data: {
            from: p_from,
            until: p_until,
            time_zone: "Europe/Berlin",
            pipeline_probability: p_pipeline_probability,
            gross_authorized: false,
            payment_basis: "lecturer_invoice_payment_records",
            months: [],
          },
          error: null,
        }),
      };
    }
    if (name === "my_invoice_review_candidates")
      return Promise.resolve({ data: reviewCandidates, error: null });
    if (name === "my_invoice_exceptions")
      return Promise.resolve({ data: exceptionalApprovals, error: null });
    if (
      name === "invoice_review_cases" ||
      name === "finance_pending_invoice_exceptions"
    )
      return Promise.resolve({ data: [], error: null });
    if (name === "invoice_history") {
      const { p_today, p_cursor, p_limit, p_filters } = payload as {
        p_today: string | null;
        p_cursor: { id: string } | null;
        p_limit: number;
        p_filters: commercialApi.InvoiceHistoryFilters;
      };
      const needle = p_filters.search?.toLowerCase();
      const matched = invoices.filter(
        (row) =>
          (!p_filters.status || row.status === p_filters.status) &&
          (!p_filters.currency || row.currency === p_filters.currency) &&
          (!p_filters.label || row.labels.includes(p_filters.label)) &&
          (!needle ||
            `${row.number} ${row.user_name} ${row.note ?? ""}`
              .toLowerCase()
              .includes(needle)),
      );
      const ordered = p_today
        ? commercialApi.invoicesDueFirst(matched, p_today)
        : matched;
      const start = p_cursor
        ? ordered.findIndex(({ id }) => id === p_cursor.id) + 1
        : 0;
      const items = ordered.slice(start, start + p_limit);
      const last = items.at(-1);
      return {
        abortSignal: async () => ({
          data: {
            items,
            next_cursor:
              last && start + items.length < ordered.length
                ? {
                    id: last.id,
                    created_at: last.created_at,
                    rank: 0,
                    due: last.due_on,
                  }
                : null,
          },
          error: invoiceReadError,
          status: invoiceReadError ? 400 : 200,
        }),
      };
    }
    if (name === "invoice_history_overview") {
      const original = monthlyInvoiceTrend(invoices);
      const months = original.map((row) => ({
        ...row,
        invoiced: row.invoiced.toFixed(2),
        paid: row.paid.toFixed(2),
        outstanding: row.outstanding.toFixed(2),
      }));
      const totals = [...new Set(original.map(({ currency }) => currency))].map(
        (currency) => {
          const scope = original.filter((row) => row.currency === currency);
          const sum = (field: "invoiced" | "paid" | "outstanding") =>
            scope.reduce((total, row) => total + row[field], 0).toFixed(2);
          return {
            currency,
            invoiced: sum("invoiced"),
            paid: sum("paid"),
            outstanding: sum("outstanding"),
          };
        },
      );
      return {
        abortSignal: async () => ({
          data: {
            labels: [...new Set(invoices.flatMap(({ labels }) => labels))],
            totals,
            months,
          },
          error: null,
        }),
      };
    }
    if (name === "invoice_record") {
      const { p_invoice_id } = payload as { p_invoice_id: string };
      return {
        abortSignal: async () => ({
          data: invoices.filter(({ id }) => id === p_invoice_id),
          error: null,
        }),
      };
    }
    if (name === "invoice_series_records")
      return Promise.resolve({ data: seriesEntries, error: null });
    if (name === "invoice_series_corrections")
      return Promise.resolve({
        data: {
          entries: corrections,
          options: (payload as { p_all: boolean }).p_all
            ? correctionOptions
            : null,
        },
        error: null,
      });
    if (name === "invoice_payments")
      return { abortSignal: async () => ({ data: [], error: null }) };
    if (name === "company_invoice_reviews")
      return Promise.resolve({ data: [], error: null });
    return state.mutate(name, payload);
  });
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.restoreAllMocks();
});

/** Mount real commercial queries with a fresh actor-scoped cache per test. */
function view(
  initialEntries = ["/"],
  roles = ["lecturer"],
  scope: "personal" | "staff" = roles.includes("management")
    ? "staff"
    : "personal",
) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity, gcTime: 0 },
      mutations: { retry: false },
    },
  });
  clients.push(client);
  client.setQueryData(["profile", actor], { time_zone: "Europe/Berlin" });
  client.setQueryData(["user-roles", actor], roles);
  const internalRunsKey = runsQuery(
    actor,
    false,
    false,
    true,
    undefined,
    undefined,
    true,
  ).queryKey;
  client.setQueryDefaults(internalRunsKey, { gcTime: Infinity });
  client.setQueryData(internalRunsKey, internalRuns);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={initialEntries}>
        <Routes>
          <Route
            path="/finance/exports"
            element={<FinancePage scope="personal" exportsOnly />}
          />
          <Route
            path="/admin/finance/exports"
            element={<FinancePage scope="staff" exportsOnly />}
          />
          <Route path="*" element={<FinancePage scope={scope} />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("keeps available earnings usable and retries only the failed invoice list", async () => {
  invoiceReadError = new Error("Temporary invoice read failure");
  view();
  const list = within(
    (await screen.findByRole("heading", { name: "Rechnungen" })).closest(
      "section",
    )!,
  );
  const earnings = within(
    screen
      .getByRole("heading", { name: "Vereinbarte Honorare" })
      .closest("section")!,
  );
  expect(
    await earnings.findByText("Fictional course eur-a", { exact: true }),
  ).toBeVisible();
  expect(await list.findByRole("alert")).toBeVisible();
  invoiceReadError = null;
  await userEvent.click(list.getByRole("button", { name: i18n.t("retry") }));
  expect(
    await list.findByRole("heading", { name: "FICTIONAL-001" }),
  ).toBeVisible();
  expect(calls("finance_earnings_snapshot")).toHaveLength(1);
  expect(calls("invoice_history")).toHaveLength(2);
});

it("keeps the invoice list visible when earnings fail independently", async () => {
  earningsReadError = new Error("Temporary earnings read failure");
  view();
  const list = within(
    (await screen.findByRole("heading", { name: "Rechnungen" })).closest(
      "section",
    )!,
  );
  const earnings = within(
    screen
      .getByRole("heading", { name: "Vereinbarte Honorare" })
      .closest("section")!,
  );
  expect(
    await list.findByRole("heading", { name: "FICTIONAL-001" }),
  ).toBeVisible();
  expect(await earnings.findByRole("alert")).toBeVisible();
});

it("opens the exact staff invoice beyond the first page for a manager who also teaches", async () => {
  const target = "d0226e87-5623-48fb-ac25-d32bf4427afa";
  invoices = [
    ...Array.from({ length: 250 }, (_, index) => ({
      ...invoice(),
      id: `other-${index}`,
      number: `UNRELATED-${index}`,
    })),
    {
      ...invoice(),
      id: target,
      user_id: "another-lecturer",
      status: "submitted",
    },
  ];
  view([`/admin/finance?reviewInvoice=${target}`], ["lecturer", "management"]);
  expect(
    await screen.findByRole("heading", { name: "FICTIONAL-001" }),
  ).toBeVisible();
  expect(screen.queryByText("UNRELATED-0")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Rechnung prüfen" })).toBeEnabled();
  expect(calls("invoice_record")).toEqual([
    [
      "invoice_record",
      {
        p_all: true,
        p_invoice_id: target,
      },
    ],
  ]);
  expect(calls("invoice_history")).toHaveLength(0);
});

it("opens a paid personal invoice directly for a lecturer who also manages finance", async () => {
  const target = "a7e71db2-c502-4bc8-ac9b-1d97c2b9bb1a";
  invoices = [
    ...Array.from({ length: 250 }, (_, index) => ({
      ...invoice(),
      id: `open-${index}`,
      number: `OPEN-${index}`,
    })),
    { ...invoice(), id: target, status: "paid", paid_amount: 120 },
  ];
  view([`/finance?invoice=${target}`], ["lecturer", "management"], "personal");
  expect(
    await screen.findByRole("heading", { name: "FICTIONAL-001" }),
  ).toBeVisible();
  expect(screen.queryByText("OPEN-0")).not.toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Rechnung prüfen" })).toBeNull();
  expect(screen.getByRole("link", { name: "Finanzübersicht" })).toHaveAttribute(
    "href",
    "/finance",
  );
  expect(calls("invoice_record")).toEqual([
    ["invoice_record", { p_invoice_id: target, p_all: false }],
  ]);
  expect(calls("invoice_history")).toHaveLength(0);
  expect(calls("finance_earnings_snapshot")).toHaveLength(0);
});

it("keeps another lecturer’s invoice out of a personal receipt link even for finance staff", async () => {
  const target = "8e105458-e134-41e2-a8e3-adb057e03b37";
  invoices = [{ ...invoice(), id: target, user_id: "another-lecturer" }];
  view([`/finance?invoice=${target}`], ["lecturer", "management"], "personal");
  expect(
    await screen.findByText("Die verlinkte Rechnung ist nicht verfügbar."),
  ).toBeVisible();
  expect(screen.queryByText("FICTIONAL-001")).not.toBeInTheDocument();
});

it("starts a correction from a rejected personal receipt using only assignments that still qualify", async () => {
  const source = "a7e71db2-c502-4bc8-ac9b-1d97c2b9bb1a";
  const submitted = "a7e71db2-c502-4bc8-ac9b-1d97c2b9bb1b";
  invoices = [
    {
      ...invoice(),
      id: source,
      status: "rejected",
      claim_ids: ["eur-a", "no-longer-eligible"],
      note: "Fictional PDF issue",
    },
  ];
  state.mutate.mockResolvedValue({ data: submitted, error: null });
  view([`/finance?invoice=${source}`], ["lecturer"], "personal");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", {
      name: "Korrigierte Rechnung einreichen",
    }),
  );
  const editor = within(
    await screen.findByRole("dialog", {
      name: "Korrigierte Rechnung einreichen",
    }),
  );
  expect(
    editor.getByText(/Prüfe die Aufträge aus Rechnung FICTIONAL-001/),
  ).toBeVisible();
  expect(
    await editor.findByRole("checkbox", { name: /Fictional course eur-a/ }),
  ).toBeChecked();
  expect(
    editor.getByRole("checkbox", { name: /Fictional course aud-a/ }),
  ).toBeDisabled();
  const submit = editor.getByRole("button", { name: "Rechnung einreichen" });
  await user.type(editor.getByLabelText("Rechnungsnummer"), invoice().number);
  fireEvent.change(
    editor.getByLabelText("Rechnung als PDF", { selector: "input" }),
    {
      target: {
        files: [
          new File(["fictional"], "corrected.pdf", { type: "application/pdf" }),
        ],
      },
    },
  );
  await editor.findByText(/PDF geprüft und bereit/);
  expect(submit).toBeDisabled();
  await user.click(
    editor.getByRole("button", { name: "Nicht verfügbare Aufträge abwählen" }),
  );
  await user.click(submit);
  expect(await editor.findByRole("alert")).toHaveTextContent(
    "Diese Rechnungsnummer ist bereits vergeben",
  );
  expect(calls("submit_invoice")).toHaveLength(0);
  await user.clear(editor.getByLabelText("Rechnungsnummer"));
  await user.type(
    editor.getByLabelText("Rechnungsnummer"),
    "FICTIONAL-CORRECTED",
  );
  await user.click(submit);
  expect(
    await screen.findByText("Rechnung FICTIONAL-CORRECTED wurde eingereicht."),
  ).toBeVisible();
  expect(
    screen.getByRole("link", { name: "Rechnung ansehen" }),
  ).toHaveAttribute("href", `/finance?invoice=${submitted}`);
  expect(screen.getByRole("heading", { name: "FICTIONAL-001" })).toBeVisible();
  expect(calls("submit_invoice")).toEqual([
    [
      "submit_invoice",
      expect.objectContaining({
        p_number: "FICTIONAL-CORRECTED",
        p_claim_ids: ["eur-a"],
        p_document_version_id: "uploaded-immutable-version",
      }),
    ],
  ]);
});

it("opens only the linked pending request in staff finance without loading the invoice list", async () => {
  const target = "6813095c-1d92-4053-a444-c7b7183da989";
  const previous = state.rpc.getMockImplementation()!;
  const readExact = vi.fn().mockResolvedValue({
    data: [
      {
        id: target,
        claim_id: "fictional-claim",
        job_id: "fictional-job",
        title: "Exact review request",
        lecturer_id: "another-lecturer",
        lecturer_name: "Fictional lecturer",
        reason: "cancelled",
        requested_at: "2026-11-20T10:00:00Z",
        scheduled_end: null,
        currency: "EUR",
        accepted_total: 200,
      },
    ],
    error: null,
  });
  state.rpc.mockImplementation((name: string, payload?: unknown) =>
    name === "invoice_review_cases"
      ? { eq: readExact }
      : previous(name, payload),
  );
  view([`/admin/finance?reviewRequest=${target}`], ["lecturer", "management"]);
  expect(await screen.findByText("Exact review request")).toBeVisible();
  expect(readExact).toHaveBeenCalledWith("id", target);
  expect(
    state.rpc.mock.calls.some(([name]) => name === "invoice_history"),
  ).toBe(false);
});

it("pages accepted earnings within their own region", async () => {
  earnings = Array.from({ length: 25 }, (_, index) =>
    earning(`batch-${index + 1}`),
  );
  view();
  const list = within(
    await screen.findByRole("region", { name: "Vereinbarte Honorare" }),
  );
  expect(list.getAllByRole("row")).toHaveLength(13);
  const loadMore = () =>
    list.getByRole("button", { name: "Weitere Einträge laden" });
  await userEvent.click(loadMore());
  expect(list.getAllByRole("row")).toHaveLength(25);
  await userEvent.click(loadMore());
  expect(list.getAllByRole("row")).toHaveLength(26);
  expect(
    list.queryByRole("button", { name: "Weitere Einträge laden" }),
  ).not.toBeInTheDocument();
});

it("summarises agreed fees and partial invoice payments from separate sources", async () => {
  earnings = [
    { ...earning("eur-a"), stage: "invoiced", invoice_id: "invoice-a" },
    { ...earning("eur-b"), stage: "invoiced", invoice_id: "invoice-a" },
    earning("aud-a", "AUD"),
  ];
  invoices = [{ ...invoice(), claim_ids: ["eur-a", "eur-b"] }];
  view();
  const work = within(
    await screen.findByRole("region", { name: "Meine bestätigten Aufträge" }),
  );
  expect(
    (await work.findByText("Vereinbartes Honorar (EUR)")).nextElementSibling,
  ).toHaveTextContent(/240,00\s*€/);
  expect(work.getByText("Vereinbartes Honorar (AUD)")).toBeVisible();

  const summary = await screen.findByRole("region", {
    name: "Rechnungen und Zahlungen",
  });
  const euro = within(
    within(summary).getByRole("heading", { name: "EUR" }).closest("section")!,
  );
  expect(
    euro.getByText("In Rechnung gestellt").nextElementSibling,
  ).toHaveTextContent(/120,00\s*€/);
  expect(euro.getByText("Offener Betrag").nextElementSibling).toHaveTextContent(
    /100,00\s*€/,
  );
  expect(euro.getByText("Bezahlt").nextElementSibling).toHaveTextContent(
    /20,00\s*€/,
  );
  expect(within(summary).queryByRole("heading", { name: "AUD" })).toBeNull();
});

it("keeps the whole confirmed fee in its start period and excludes cancelled assignments", async () => {
  vi.spyOn(Settings, "now").mockReturnValue(Date.UTC(2026, 11, 13, 12));
  earnings = [
    {
      ...earning("new-year"),
      starts_at: "2026-12-31T23:30:00Z",
      total_amount: 2500,
    },
    {
      ...earning("year-end"),
      starts_at: "2027-12-31T18:00:00Z",
      total_amount: 1750,
    },
    {
      ...earning("old-year"),
      starts_at: "2026-10-12T08:00:00Z",
      total_amount: 170,
    },
    {
      ...earning("cancelled"),
      starts_at: "2027-02-01T08:00:00Z",
      stage: "review",
      invoice_review_reason: "cancelled",
      total_amount: 10000,
    },
  ];
  internalRuns = [
    {
      id: "internal-run",
      template_id: "template",
      organisation_id: null,
      time_zone: "Europe/Berlin",
      delivery_type: "online",
      venue: "",
      published: true,
      archived_at: null,
      course_sessions: [
        {
          id: "session",
          starts_at: "2027-02-04T08:00:00Z",
          ends_at: "2027-02-04T13:00:00Z",
        },
      ],
      jobs: [
        {
          id: "internal-job",
          title: "Fiktiver interner Kurs",
          status: "filled",
          company_internal: true,
          own_claim: [{ lecturer_id: actor }],
        },
      ],
    },
  ];
  view();

  const summary = within(
    await screen.findByRole("region", { name: "Meine bestätigten Aufträge" }),
  );
  const amount = () =>
    summary.getByText("Vereinbartes Honorar (EUR)").nextElementSibling;
  const billable = () =>
    summary.getByText("Bestätigte Aufträge mit Honorar").nextElementSibling;
  const period = summary.getByLabelText("Zeitraum");
  expect(await summary.findByText("Vereinbartes Honorar (EUR)")).toBeVisible();
  expect(amount()).toHaveTextContent(/4.420,00\s*€/);
  expect(billable()).toHaveTextContent("3");

  await userEvent.selectOptions(period, "nextYear");
  expect(amount()).toHaveTextContent(/4.250,00\s*€/);
  expect(billable()).toHaveTextContent("2");
  const internalCount = summary
    .getAllByText("Bestätigte interne Durchführungen")
    .find((element) => element.tagName === "DT");
  expect(internalCount?.nextElementSibling).toHaveTextContent("1");
  expect(
    summary.getByRole("heading", { name: "Interne Kurse und Termine" }),
  ).toBeVisible();
  expect(summary.getAllByText(/04\.02\.2027/)).toHaveLength(2);
  expect(
    summary.queryByRole("summary", { name: "Interne Kurse und Termine" }),
  ).toBeNull();
  expect(summary.getByRole("link", { name: "Auftrag öffnen" })).toHaveAttribute(
    "href",
    "/jobs/internal-job",
  );

  await userEvent.selectOptions(period, "90");
  expect(amount()).toHaveTextContent(/2.500,00\s*€/);
  expect(billable()).toHaveTextContent("1");
  expect(calls("finance_earnings_snapshot")).toHaveLength(1);
});

it("formats only the latest twelve months per currency and reuses the history calculation", () => {
  const history = [
    ...Array.from({ length: 18 }, (_, index) => {
      const starts_at = new Date(Date.UTC(2030, index, 15)).toISOString();
      return { ...earning(`month-${index}`), starts_at, ends_at: starts_at };
    }),
    earning("aud-month", "AUD"),
  ];
  const grouped = vi.spyOn(commercialApi, "monthlyEarningsTrend");
  const format = vi.spyOn(dateFormatting, "money");
  const { rerender } = render(
    <FinanceTrendChart
      earnings={history}
      source="earnings"
      zone="Europe/Berlin"
    />,
  );
  expect(screen.getAllByRole("progressbar")).toHaveLength(13);
  expect(document.querySelector("time[datetime='2030-06-01']")).toBeNull();
  expect(document.querySelector("time[datetime='2030-07-01']")).not.toBeNull();
  expect(format).toHaveBeenCalledTimes(26);
  rerender(
    <FinanceTrendChart
      earnings={history}
      invoiceMonths={monthlyInvoiceTrend([invoice()])}
      source="earnings"
      zone="Europe/Berlin"
    />,
  );
  expect(grouped).toHaveBeenCalledOnce();
});

it.each([40, 1000])(
  "keeps all invoice labels when the projection is capped at %i rows",
  async (cap) => {
    snapshotLimit = cap;
    const template = invoice();
    invoices = Array.from({ length: 41 }, (_, index) => ({
      ...template,
      id: `76e94c94-b3fb-45b7-84c1-${String(index + 1).padStart(12, "0")}`,
      number: `INV-${index + 1}`,
      labels: index === 40 ? ["last-page"] : [],
    }));
    view();
    await screen.findByRole("heading", { name: "INV-1" });
    await waitFor(() =>
      expect(
        rawRequest.mock.calls.map(([url]) => url.searchParams.get("limit")),
      ).toEqual(["160", "1000"]),
    );
    expect(screen.queryByRole("heading", { name: "INV-41" })).toBeNull();
    await userEvent.click(
      screen.getByText("Rechnungen filtern", {
        selector: "summary",
        exact: true,
      }),
    );
    expect(
      await screen.findByRole("option", { name: "last-page" }),
    ).toBeInTheDocument();
    expect(calls("invoice_history_overview")).toHaveLength(cap === 40 ? 1 : 0);
    expect(state.from).toHaveBeenCalledWith("invoices");
  },
);

it.each([false, true])(
  "computes a complete 1000-row invoice snapshot locally (all=%s)",
  async (all) => {
    const template = invoice();
    invoices = Array.from({ length: 1000 }, (_, index) => ({
      ...template,
      id: `76e94c94-b3fb-45b7-84c1-${String(index + 1).padStart(12, "0")}`,
    }));
    const result = await new QueryClient().fetchQuery(
      commercialApi.invoiceOverviewQuery(actor, all),
    );
    expect(result.totals).toEqual([
      {
        currency: "EUR",
        invoiced: "120000.00",
        paid: "20000.00",
        outstanding: "100000.00",
      },
    ]);
    const url: URL = rawRequest.mock.calls[0][0];
    expect(url.pathname).toBe("/rest/v1/invoices");
    expect(url.searchParams.get("user_id")).toBe(all ? null : `eq.${actor}`);
    expect(Object.fromEntries(url.searchParams)).toMatchObject({
      "entries.voided_at": "is.null",
      "last_entry.voided_at": "is.null",
      "entries.order": "id.asc",
      "last_entry.order": "id.desc",
      "last_entry.limit": "1",
      "entries.limit": "32",
      limit: "1000",
    });
    expect(calls("invoice_records")).toHaveLength(0);
    expect(calls("invoice_history_overview")).toHaveLength(0);
  },
);

it.each(["partial", "duplicate", "foreign", "subcent", "ambiguous", "valid"])(
  "checks embedded payment rows before showing totals (%s)",
  async (mode) => {
    invoices = [{ ...invoice(), id: actor }];
    const [row] = rawRows(false);
    row.entries = [
      { id: actor, amount: "9.99" },
      { id: secondOwner, amount: "10.01" },
    ];
    row.last_entry = [{ id: secondOwner }];
    if (mode === "partial") row.entries.pop();
    if (mode === "duplicate") row.entries[0].id = secondOwner;
    if (mode === "foreign") row.user_id = secondOwner;
    if (mode === "subcent") row.entries[0].amount = "9.991";
    rawRequest.mockImplementationOnce(() => snapshotResponse([row]));
    const result = await new QueryClient().fetchQuery(
      commercialApi.invoiceOverviewQuery(actor, mode === "ambiguous"),
    );
    expect(calls("invoice_history_overview")).toHaveLength(
      mode === "valid" ? 0 : 1,
    );
    if (mode === "valid") expect(result.totals[0].paid).toBe("20.00");
  },
);

it("propagates denied invoice table access without a second request", async () => {
  rawRequest.mockImplementationOnce(
    () =>
      new Response(JSON.stringify({ message: "denied", code: "42501" }), {
        status: 403,
      }),
  );
  await expect(
    new QueryClient().fetchQuery(
      commercialApi.invoiceOverviewQuery(actor, true),
    ),
  ).rejects.toMatchObject({ code: "42501" });
  expect(calls("invoice_history_overview")).toHaveLength(0);
});

function personalSnapshot() {
  return {
    ...rawRows(false)[0],
    id: actor,
    number: "P1",
    note: "",
    document_version_id: secondOwner,
    version: { document_id: actor },
    profile: { display_name: "Rowan" },
    entries: [
      {
        id: actor,
        amount: "10.01",
        paid_at: "2030-05-07T10:00:00.123456+00:00",
      },
      {
        id: secondOwner,
        amount: "9.99",
        paid_at: "2030-05-07T10:00:00.123455+00:00",
      },
    ],
    last_entry: [{ id: secondOwner }],
    claims: [{ claim_id: actor }],
    last_claim: [{ claim_id: actor }],
  };
}

it("limits a personal receipt to the requested invoice and actor and sums payments once", async () => {
  rawRequest.mockImplementationOnce(() =>
    snapshotResponse([personalSnapshot()]),
  );
  const rows = await new QueryClient().fetchQuery(
    commercialApi.invoiceRecordQuery(actor, false, actor),
  );
  expect(rows).toMatchObject([
    { id: actor, user_id: actor, number: "P1", paid_amount: 20 },
  ]);
  expect(
    Object.fromEntries(rawRequest.mock.calls[0][0].searchParams),
  ).toMatchObject({
    user_id: `eq.${actor}`,
    id: `eq.${actor}`,
    limit: "1",
  });
  expect(calls("invoice_record")).toHaveLength(0);
});

it.each(["other-id", "other-owner", "incomplete"])(
  "does not display an unrelated receipt (%s)",
  async (mode) => {
    const raw = personalSnapshot();
    if (mode === "other-id") raw.id = secondOwner;
    if (mode === "other-owner") raw.user_id = secondOwner;
    if (mode === "incomplete") raw.entries.pop();
    rawRequest.mockImplementationOnce(() => snapshotResponse([raw]));
    expect(
      await new QueryClient().fetchQuery(
        commercialApi.invoiceRecordQuery(actor, false, actor),
      ),
    ).toEqual([]);
    expect(calls("invoice_record")).toEqual([
      ["invoice_record", { p_invoice_id: actor, p_all: false }],
    ]);
  },
);

it.each([false, true])(
  "exports a fresh filtered projection in one request (all=%s)",
  async (all) => {
    invoices = [invoice(), invoice()];
    const rows = rawRows(all).map((row, i) => ({
      ...row,
      id: i ? secondOwner : actor,
      number: `P${i}`,
      profile: { display_name: "Rowan" },
      note: i ? "other" : "a %_ note",
      labels: ["Work"],
      entries: [{ id: i ? secondOwner : actor, amount: "20.01" }],
      last_entry: [{ id: i ? secondOwner : actor }],
    }));
    rawRequest.mockImplementationOnce(() => snapshotResponse(rows));
    const result = await commercialApi.collectInvoiceHistory(
      actor,
      all,
      {
        status: "approved",
        currency: "EUR",
        label: "Work",
        search: "  %_ NOTE ",
      },
      new AbortController().signal,
    );
    expect(result).toMatchObject([
      { number: "P0", user_name: "Rowan", paid_amount: 20.01 },
    ]);
    expect(rawRequest).toHaveBeenCalledTimes(1);
    const url: URL = rawRequest.mock.calls[0][0];
    expect(Object.fromEntries(url.searchParams)).toMatchObject({
      currency: "eq.EUR",
      status: "eq.approved",
      order: "created_at.desc,id.asc",
    });
    expect(url.searchParams.get("user_id")).toBe(all ? null : `eq.${actor}`);
    expect(url.searchParams.get("select")).not.toMatch(/claim|document/);
    expect(calls("invoice_history")).toHaveLength(0);
  },
);

it("omits notes without a search and never switches readers after a denial", async () => {
  rawRequest.mockImplementationOnce(
    () =>
      new Response(JSON.stringify({ message: "denied", code: "42501" }), {
        status: 403,
      }),
  );
  await expect(
    commercialApi.collectInvoiceHistory(
      actor,
      false,
      {},
      new AbortController().signal,
    ),
  ).rejects.toMatchObject({ code: "42501" });
  expect(rawRequest.mock.calls[0][0].searchParams.get("select")).not.toContain(
    "note",
  );
  expect(calls("invoice_history")).toHaveLength(0);
});

it("stops a cancelled CSV before reading records", async () => {
  const controller = new AbortController();
  controller.abort();
  await expect(
    commercialApi.collectInvoiceHistory(actor, false, {}, controller.signal),
  ).rejects.toMatchObject({ name: "AbortError" });
  expect(rawRequest).not.toHaveBeenCalled();
  expect(calls("invoice_history")).toHaveLength(0);
});

it("ranks personal invoices from fresh receipts, preserves precise dates and propagates denials", async () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  const query = {
    ...commercialApi.invoiceHistoryQuery(actor, false, "2030-05-10", {}),
    staleTime: 0,
  };
  const first = personalSnapshot();
  const late = {
    ...first,
    id: secondOwner,
    number: "P2",
    due_on: "2030-05-09",
    entries: [],
    last_entry: [],
  };
  invoices = [invoice(), invoice()];
  rawRequest.mockImplementationOnce(() => snapshotResponse([first, late]));
  const result = await client.fetchInfiniteQuery(query);
  expect(result.pages[0].items).toMatchObject([
    { number: "P2", paid_amount: 0, paid_at: null },
    {
      number: "P1",
      user_name: "Rowan",
      document_id: actor,
      claim_ids: [actor],
      paid_amount: 20,
      paid_at: first.entries[0].paid_at,
    },
  ]);
  const url: URL = rawRequest.mock.calls[0][0];
  expect(Object.fromEntries(url.searchParams)).toMatchObject({
    user_id: `eq.${actor}`,
    order: "created_at.desc,id.asc",
    limit: "160",
    "last_claim.order": "claim_id.desc",
    "last_claim.limit": "1",
    "entries.voided_at": "is.null",
    "last_entry.voided_at": "is.null",
  });
  rawRequest.mockImplementationOnce(
    () =>
      new Response(JSON.stringify({ message: "denied", code: "42501" }), {
        status: 403,
      }),
  );
  await expect(client.fetchInfiniteQuery(query)).rejects.toBeDefined();
  expect(calls("invoice_history")).toHaveLength(0);
});

it.each(["claims", "payments", "version", "duplicate"])(
  "requests the scoped history when personal data is incomplete (%s)",
  async (mode) => {
    const raw = personalSnapshot();
    if (mode === "claims") raw.claims = [];
    if (mode === "payments") raw.entries.pop();
    if (mode === "version") Object.assign(raw, { version: null });
    const rows =
      mode === "duplicate"
        ? [raw, { ...raw, entries: [], last_entry: [] }]
        : [raw];
    invoices = rows.map(() => invoice());
    rawRequest.mockImplementationOnce(() => snapshotResponse(rows));
    await new QueryClient().fetchInfiniteQuery(
      commercialApi.invoiceHistoryQuery(actor, false, "2030-05-10", {}),
    );
    expect(calls("invoice_history")).toHaveLength(1);
  },
);

it.each([false, true])(
  "refreshes a complete filtered ledger in creation order and ranks fresh rows locally (all=%s)",
  async (all) => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    clients.push(client);
    const today = "2030-05-10";
    const request = {
      ...commercialApi.invoiceHistoryQuery(actor, all, today, {
        currency: "EUR",
      }),
      staleTime: 0,
    };
    invoices = [invoice()];
    await client.fetchInfiniteQuery(request);
    invoices = [
      { ...invoice(), id: "paid", status: "paid" },
      { ...invoice(), id: "later" },
      { ...invoice(), id: "overdue", due_on: "2030-05-09" },
      { ...invoice(), id: "same-date", due_on: "2030-05-09" },
    ];
    const refreshed = await client.fetchInfiniteQuery(request);
    expect(refreshed.pages[0].items.map((item) => item.id)).toEqual([
      "overdue",
      "same-date",
      "later",
      "paid",
    ]);
    expect(calls("invoice_history").map(([, args]) => args)).toEqual([
      expect.objectContaining({ p_today: today, p_all: all }),
      expect.objectContaining({ p_today: null, p_all: all, p_cursor: null }),
    ]);
    invoiceReadError = new Error("permission revoked");
    await expect(client.fetchInfiniteQuery(request)).rejects.toThrow(
      "permission revoked",
    );
    expect(calls("invoice_history")).toHaveLength(3);
  },
);

function fullWindow(size: number, staff: boolean) {
  const base = personalSnapshot();
  return Array.from({ length: size }, (_, i) => ({
    ...base,
    id: `76e94c94-b3fb-45b7-84c1-${String(i + 1).padStart(12, "0")}`,
    user_id: staff && i % 2 ? secondOwner : actor,
    number: `CASE-${i}`,
    entries: [],
    last_entry: [],
    claims: [],
    last_claim: [],
    profile: { display_name: staff && i % 2 ? "Another teacher" : "Rowan" },
    due_on: i === size - 1 ? "2029-01-01" : "2030-07-01",
  }));
}

it.each([false, true])(
  "ranks across four batches and loads more cards locally (staff=%s)",
  async (staff) => {
    const rows = fullWindow(160, staff);
    invoices = rows.map(({ id, user_id }) => ({ ...invoice(), id, user_id }));
    rawRequest.mockImplementationOnce(() => snapshotResponse(rows));
    view(
      staff ? ["/admin/finance"] : ["/finance"],
      staff ? ["management"] : ["lecturer"],
    );
    const region = within(
      await screen.findByRole("region", { name: "Rechnungen" }),
    );
    await region.findByRole("heading", { name: "CASE-159" });
    expect(region.getAllByRole("article")).toHaveLength(40);
    expect(region.queryByText("CASE-39")).toBeNull();
    const url: URL = rawRequest.mock.calls[0][0];
    expect(url.searchParams.get("user_id")).toBe(staff ? null : `eq.${actor}`);
    expect(url.searchParams.get("limit")).toBe("160");
    await userEvent.click(
      region.getByRole("button", { name: "Weitere Rechnungen laden" }),
    );
    expect(await region.findByText("CASE-78")).toBeVisible();
    expect(region.getAllByRole("article")).toHaveLength(80);
    const search = region.getByRole("searchbox", {
      name: "Rechnungen durchsuchen",
    });
    await userEvent.type(search, "CASE-158");
    expect(await region.findByText("CASE-158")).toBeVisible();
    expect(region.getAllByRole("article")).toHaveLength(1);
    expect(rawRequest).toHaveBeenCalledTimes(1);
    expect(calls("invoice_history")).toHaveLength(0);
    expect(calls("invoice_history_overview")).toHaveLength(0);
  },
  15000,
);

it("preserves staff invoice owners and rejects silently restricted or incomplete snapshots", async () => {
  const rows = fullWindow(41, true);
  invoices = rows.map(({ id, user_id }) => ({ ...invoice(), id, user_id }));
  const request = commercialApi.invoiceHistoryQuery(
    actor,
    true,
    "2030-05-10",
    {},
  );
  rawRequest.mockImplementationOnce(() => snapshotResponse(rows));
  const result = await new QueryClient().fetchInfiniteQuery(request);
  expect(
    result.pages[0].items.find((r) => r.number === "CASE-1"),
  ).toMatchObject({ user_id: secondOwner, user_name: "Another teacher" });
  expect(calls("invoice_history")).toHaveLength(0);
  rawRequest.mockImplementationOnce(() =>
    snapshotResponse(rows.map((row) => ({ ...row, user_id: actor }))),
  );
  await new QueryClient().fetchInfiniteQuery(request);
  expect(calls("invoice_history")).toHaveLength(1);
  rawRequest.mockImplementationOnce(() =>
    snapshotResponse(
      rows.map((row, i) => (i === 40 ? { ...row, profile: null } : row)),
    ),
  );
  await new QueryClient().fetchInfiniteQuery(request);
  expect(calls("invoice_history")).toHaveLength(2);
});

it("discards a partial creation-order page when the invoice ledger grows", async () => {
  const client = new QueryClient();
  clients.push(client);
  const today = "2030-05-10";
  const request = {
    ...commercialApi.invoiceHistoryQuery(actor, false, today, {}),
    staleTime: 0,
  };
  invoices = [invoice()];
  rawRequest.mockImplementationOnce(() =>
    snapshotResponse([personalSnapshot()]),
  );
  await client.fetchInfiniteQuery(request);
  invoices = Array.from({ length: 161 }, (_, i) => ({
    ...invoice(),
    id: `76e94c94-b3fb-45b7-84c1-${String(i + 1).padStart(12, "0")}`,
    due_on: i === 160 ? "2030-05-07" : "2030-06-06",
  }));
  const result = await client.fetchInfiniteQuery(request);
  expect(rawRequest).toHaveBeenCalledTimes(2);
  expect(result.pages[0].items[0].id).toBe(invoices[160].id);
  expect(result.pages[0].next_cursor?.id).toBe(invoices[38].id);
  expect(calls("invoice_history").map(([, args]) => args)).toEqual(
    [today].map((p_today) =>
      expect.objectContaining({ p_today, p_cursor: null }),
    ),
  );
  await client.fetchInfiniteQuery(request);
  expect(calls("invoice_history")).toHaveLength(2);
  expect(calls("invoice_history").at(-1)?.[1]).toMatchObject({
    p_today: today,
  });
});

it("limits mounted invoices while searches and exports span the REST response cap", async () => {
  const template = invoice();
  invoices = Array.from({ length: 1_001 }, (_, index) => ({
    ...template,
    id: `76e94c94-b3fb-45b7-84c1-${String(index + 1).padStart(12, "0")}`,
    number: `FICT-INVOICE-${String(index + 1).padStart(4, "0")}`,
  }));
  view();
  const region = within(
    await screen.findByRole("region", { name: "Rechnungen" }),
  );
  await region.findByRole("heading", { name: "FICT-INVOICE-0001" });
  expect(region.getAllByRole("article")).toHaveLength(40);
  expect(calls("invoice_history")).toHaveLength(1);
  expect(calls("invoice_history_overview")).toHaveLength(1);
  expect(region.queryByText("FICT-INVOICE-1001")).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Rechnungen als CSV" }),
  ).toBeNull();
  await userEvent.click(
    region.getByRole("button", { name: "Weitere Rechnungen laden" }),
  );
  await region.findByText("FICT-INVOICE-0080");
  expect(region.getAllByRole("article")).toHaveLength(80);
  const search = screen.getByRole("searchbox", {
    name: "Rechnungen durchsuchen",
  });
  const user = userEvent.setup();
  await user.click(search);
  await user.paste("FICT-INVOICE-1001");
  await region.findByText("FICT-INVOICE-1001", {}, { timeout: 3_000 });
  expect(
    region.getByRole("heading", { name: "FICT-INVOICE-1001" }),
  ).toBeVisible();
  expect(region.getAllByRole("article")).toHaveLength(1);
  expect(calls("invoice_history").at(-1)).toEqual([
    "invoice_history",
    expect.objectContaining({
      p_all: false,
      p_limit: 40,
      p_cursor: null,
      p_filters: expect.objectContaining({ search: "FICT-INVOICE-1001" }),
    }),
  ]);
  expect(
    calls("invoice_history").some(
      ([, args]) => (args as { p_today: string | null }).p_today === null,
    ),
  ).toBe(false);
  await userEvent.click(screen.getByRole("link", { name: "Exporte" }));
  const exportButton = await screen.findByRole("button", {
    name: "Rechnungen als CSV",
  });
  const exportSearch = screen.getByRole("searchbox", {
    name: "Rechnungen durchsuchen",
  });
  expect(exportSearch).toHaveValue("FICT-INVOICE-1001");
  await userEvent.click(exportButton);
  await waitFor(() =>
    expect(state.exportCsv.mock.calls[0]?.[1]).toHaveLength(2),
  );
  await userEvent.clear(exportSearch);
  await waitFor(() => expect(exportButton).toBeEnabled());
  await userEvent.click(exportButton);
  await waitFor(() => expect(state.exportCsv).toHaveBeenCalledTimes(2));
  expect(state.exportCsv).toHaveBeenLastCalledWith(
    "luminovia-invoices.csv",
    expect.arrayContaining([expect.arrayContaining(["FICT-INVOICE-1001"])]),
  );
  expect(state.exportCsv.mock.calls[1][1]).toHaveLength(1_002);
});

it("prepares the complete earnings CSV only when the user requests it", async () => {
  earnings = Array.from({ length: 1201 }, (_, index) => ({
    ...earning(`export-${index + 1}`),
    total_amount: 120.09,
    currency: "CHF",
  }));
  view(["/finance/exports"]);
  await screen.findByRole("heading", { name: "Rechnungsliste" });
  expect(calls("finance_earnings_snapshot")).toHaveLength(0);
  expect(calls("finance_earnings_export")).toHaveLength(0);
  await userEvent.click(
    screen.getByRole("button", { name: "Honorare als CSV" }),
  );
  await waitFor(() => expect(state.exportCsv).toHaveBeenCalledOnce());
  expect(calls("finance_earnings_snapshot")).toHaveLength(0);
  expect(calls("finance_earnings_export")).toEqual([
    ["finance_earnings_export", { p_all: false }],
  ]);
  const [name, rows] = state.exportCsv.mock.calls[0];
  expect(name).toBe("luminovia-earnings.csv");
  expect(rows).toHaveLength(1202);
  expect(rows.at(-1)).toEqual(
    expect.arrayContaining(["Fictional course export-1201", "120.09", "CHF"]),
  );
});

function deferEarningsExport() {
  const prior = state.rpc.getMockImplementation()!;
  let signal: AbortSignal | undefined;
  let release!: () => void;
  const response = new Promise((resolve) => {
    release = () =>
      resolve({
        data: [
          {
            title: "Fictional pending export receipt",
            lecturer_name: "Fictional Rowan",
            customer_name: "Fictional training customer",
            starts_at: "2030-05-06T08:00:00Z",
            total_amount: "120.09",
            currency: "EUR",
            stage: "completed",
          },
        ],
        error: null,
      });
  });
  state.rpc.mockImplementation((name: string, args: unknown) =>
    name === "finance_earnings_export"
      ? {
          abortSignal: (current: AbortSignal) => {
            signal = current;
            return response;
          },
        }
      : prior(name, args),
  );
  return { signal: () => signal, release };
}

it("does not deliver earnings after a native session changes during the read", async () => {
  const pending = deferEarningsExport();
  view(["/finance/exports"]);
  await userEvent.click(
    await screen.findByRole("button", { name: "Honorare als CSV" }),
  );
  await waitFor(() => expect(pending.signal()).toBeDefined());
  state.getSession.mockResolvedValue({
    data: {
      session: {
        ...authFixture,
        access_token: `header.${btoa(
          JSON.stringify({
            session_id: "36b7b302-bb4d-45d7-be45-b11d880be210",
            aal: "aal1",
          }),
        )}.fixture`,
      },
    },
    error: null,
  });
  await act(async () => pending.release());
  expect(
    await screen.findByText(/Honorarexport konnte nicht abgeschlossen werden/),
  ).toBeVisible();
  expect(state.exportCsv).not.toHaveBeenCalled();
});

it("aborts an in-progress earnings export when leaving the route", async () => {
  const pending = deferEarningsExport();
  view(["/finance/exports"]);
  await userEvent.click(
    await screen.findByRole("button", { name: "Honorare als CSV" }),
  );
  await waitFor(() => expect(pending.signal()).toBeDefined());
  cleanup();
  expect(pending.signal()?.aborted).toBe(true);
  await act(async () => pending.release());
  expect(state.exportCsv).not.toHaveBeenCalled();
});

it("keeps invoice search and recovery visible when advanced filters are closed", async () => {
  invoices = [
    invoice(),
    {
      ...invoice(),
      id: "invoice-b",
      number: "FICTIONAL-002",
      status: "submitted",
    },
  ];
  view();
  const search = await screen.findByRole("searchbox", {
    name: "Rechnungen durchsuchen",
  });
  const filters = screen.getByText("Rechnungen filtern", {
    selector: "summary",
    exact: true,
  });
  expect(filters.closest("details")).not.toHaveAttribute("open");
  expect(search).toBeVisible();

  const user = userEvent.setup();
  expect(calls("invoice_history_overview")).toHaveLength(0);
  await user.type(search, "  fictional-001  ");
  expect(
    await screen.findByText("1 Rechnung", { selector: "p[role=status]" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "FICTIONAL-002" }),
  ).not.toBeInTheDocument();

  expect(calls("invoice_history_overview")).toHaveLength(0);
  expect(calls("invoice_history")).toHaveLength(1);
  await user.click(filters);
  const status = screen.getByRole("combobox", { name: "Rechnungsstatus" });
  await user.selectOptions(status, "submitted");
  await user.keyboard("{Escape}");
  expect(filters.closest("details")).not.toHaveAttribute("open");
  expect(filters).toHaveFocus();
  expect(
    await screen.findByText(
      "Keine Rechnung passt zu deiner Suche oder den gewählten Filtern.",
    ),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: "Exporte" })).toHaveAttribute(
    "href",
    "/finance/exports#finance-lists",
  );

  await user.click(
    screen.getByRole("button", { name: "Rechnungsfilter zurücksetzen" }),
  );
  expect(search).toHaveFocus();
  expect(search).toHaveValue("");
  expect(
    await screen.findByText("2 Rechnungen", { selector: "p[role=status]" }),
  ).toBeVisible();
});

it("keeps invoice review open when a pending search narrows to that invoice", async () => {
  invoices = [
    { ...invoice(), status: "submitted" },
    { ...invoice(), id: "invoice-b", number: "FICTIONAL-002" },
  ];
  view(["/admin/finance"], ["management"]);
  const search = await screen.findByRole("searchbox", {
    name: "Rechnungen durchsuchen",
  });
  const target = await screen.findByRole("heading", { name: "FICTIONAL-001" });
  const card = within(target.closest("article")!);
  await userEvent.click(card.getByRole("button", { name: "Rechnung prüfen" }));
  // Model the deferred search committing after the user opened the review.
  fireEvent.change(search, { target: { value: "FICTIONAL-001" } });
  await waitFor(() =>
    expect(screen.queryByText("FICTIONAL-002")).not.toBeInTheDocument(),
  );
  expect(screen.getByRole("dialog", { name: "Rechnung prüfen" })).toBeVisible();
});

it("hides cached monthly earnings when the server no longer permits the read", async () => {
  const client = view();
  const trend = { name: "Monatliche Entwicklung" };
  expect(await screen.findByRole("heading", trend)).toBeVisible();
  const rpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args?: unknown) =>
    name === "finance_earnings_snapshot"
      ? { abortSignal: async () => ({ data: null, error: { code: "42501" } }) }
      : rpc(name, args),
  );
  await act(() =>
    client.invalidateQueries({
      queryKey: earningsQuery(actor, false).queryKey,
    }),
  );
  expect(await screen.findByRole("alert")).toBeVisible();
  expect(screen.queryByRole("heading", trend)).not.toBeInTheDocument();
});

it("opens the invoice form from an accepted-course deep link and keeps future claims unselectable", async () => {
  const ready = earning("ready-claim"),
    future = earning("future-claim");
  future.invoice_eligible_at = "2099-05-06T09:00:00Z";
  earnings = [ready, future];
  view(["/finance?claim=ready-claim"]);

  const dialog = await screen.findByRole("dialog", {
    name: "Rechnung einreichen",
  });
  expect(
    await within(dialog).findByRole("checkbox", {
      name: /Fictional course ready-claim/,
    }),
  ).toBeChecked();
  expect(
    within(dialog).getByText(
      /Fictional course future-claim.*Der letzte geplante/,
    ),
  ).toBeVisible();
  expect(
    within(dialog).queryByRole("checkbox", { name: /future-claim/ }),
  ).not.toBeInTheDocument();
});

it("enables invoicing when a scheduled assignment becomes eligible on the open page", async () => {
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    const upcoming = earning("becomes-ready");
    upcoming.invoice_eligible_at = new Date(Date.now() + 2_000).toISOString();
    earnings = [upcoming];
    view(["/finance?claim=becomes-ready"]);
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    const dialog = within(
      screen.getByRole("dialog", { name: "Rechnung einreichen" }),
    );
    const startInvoice = { name: "Für diesen Kurs abrechnen" };
    const claim = { name: /Fictional course becomes-ready/ };
    expect(dialog.queryByRole("checkbox", claim)).toBeNull();
    const earningsReads = calls("finance_earnings_snapshot").length;

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_900);
    });
    expect(dialog.getByRole("checkbox", claim)).toBeChecked();
    expect(calls("finance_earnings_snapshot")).toHaveLength(earningsReads);
    fireEvent.click(dialog.getByRole("button", { name: "Schließen" }));
    const row = within(
      screen.getByRole("row", {
        name: /Fictional course becomes-ready/,
      }),
    );
    expect(row.getByRole("button", startInvoice)).toBeEnabled();
  } finally {
    vi.useRealTimers();
  }
});

it("waits for series eligibility before displaying regular invoice assignments", async () => {
  earnings = [earning("pending-series")];
  let rejectRead!: (error: unknown) => void;
  let blocked = true;
  const rpc = state.rpc.getMockImplementation()!;
  state.rpc.mockImplementation((name: string, args?: unknown) => {
    if (name === "invoice_series_records" && blocked) {
      return new Promise((_resolve, reject) => {
        rejectRead = reject;
      });
    }
    return rpc(name, args);
  });
  view(["/finance?claim=pending-series"]);
  const dialog = within(
    await screen.findByRole("dialog", { name: "Rechnung einreichen" }),
  );
  const number = await dialog.findByLabelText("Rechnungsnummer");
  fireEvent.change(number, { target: { value: "FICT-DRAFT" } });
  const claim = { name: /Fictional course pending-series/ };
  expect(dialog.queryByRole("checkbox", claim)).toBeNull();
  await waitFor(() => expect(rejectRead).toBeTypeOf("function"));
  await act(async () => rejectRead(new Error("series lookup unavailable")));
  const retry = await dialog.findByRole("button", { name: "Erneut versuchen" });
  expect(dialog.queryByRole("checkbox", claim)).toBeNull();
  expect(state.upload).not.toHaveBeenCalled();
  expect(calls("submit_invoice")).toHaveLength(0);
  blocked = false;
  await userEvent.click(retry);
  expect(await dialog.findByRole("checkbox", claim)).toBeChecked();
  expect(number).toHaveValue("FICT-DRAFT");
});

it.each(["management", "client", "participant", "admin", "owner"])(
  "does not open the invoice upload from a direct claim link for %s without a teaching role",
  async (role) => {
    view(["/finance?claim=eur-a"], [role], "personal");
    await screen.findByRole("heading", { name: "Meine Finanzen" });
    expect(screen.queryByRole("heading", { name: "FICTIONAL-001" })).toBeNull();
    expect(calls("finance_earnings_snapshot")).toHaveLength(0);
    expect(
      screen.queryByRole("button", { name: "Rechnung einreichen" }),
    ).not.toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(state.upload).not.toHaveBeenCalled();
  },
);

/** Prepare an owned format-validated PDF fixture and one real claim selection. */
async function invoiceForm({ open = true } = {}) {
  if (open) {
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Rechnung einreichen",
      }),
    );
  }
  const dialog = await screen.findByRole("dialog", {
    name: "Rechnung einreichen",
  });
  const fields = within(dialog);
  fireEvent.change(await fields.findByLabelText("Rechnungsnummer"), {
    target: { value: "FICT-NEW" },
  });
  fireEvent.change(fields.getByLabelText("Rechnungsdatum"), {
    target: { value: "2030-05-06" },
  });
  fireEvent.change(fields.getByLabelText("Fällig am"), {
    target: { value: "2030-06-06" },
  });
  await userEvent.click(
    await fields.findByRole("checkbox", { name: /Fictional course eur-a/ }),
  );
  await userEvent.upload(
    fields.getByLabelText("Rechnung als PDF"),
    new File(["%PDF-1.7"], "fictional.pdf", { type: "application/pdf" }),
  );
  await fields.findByText(/PDF geprüft und bereit/);
  return {
    dialog,
    fields,
    submit: fields.getByRole("button", {
      name: "Rechnung einreichen",
    }),
  };
}

/** Open the real payment form using an explicit Berlin local timestamp. */
async function paymentForm() {
  await userEvent.click(
    await screen.findByRole("button", {
      name: "Zahlung eintragen",
    }),
  );
  const dialog = screen.getByRole("dialog", { name: "Zahlung eintragen" });
  const fields = within(dialog);
  fireEvent.change(fields.getByLabelText("Zahlungszeitpunkt (Europe/Berlin)"), {
    target: { value: "2030-05-06T10:00" },
  });
  fireEvent.change(fields.getByLabelText("Verwendungszweck / Referenz"), {
    target: { value: "Fictional received payment" },
  });
  return {
    dialog,
    fields,
    submit: fields.getByRole("button", { name: "Zahlung speichern" }),
  };
}

const calls = (name: string) =>
  state.rpc.mock.calls.filter(([endpoint]) => endpoint === name);

describe("invoice confirmation and safe retry", () => {
  it("submits an approved exception using its scanned PDF and fixed due date", async () => {
    const exception = {
      id: "3bc476a0-e8d7-4b16-9ed2-09068e1fd313",
      claim_id: "18f8117f-e577-4a11-b5ef-4f21a5ff381c",
      title: "Fictional reviewed assignment",
      contract_version: 2,
      amount: 85.2,
      currency: "EUR",
      due_on: "2030-03-02",
      approved_at: "2030-03-01T15:00:00Z",
    } as const;
    exceptionalApprovals = [exception];
    view();
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Ausnahmerechnung einreichen",
      }),
    );
    const dialog = within(
      await screen.findByRole("dialog", {
        name: "Ausnahmerechnung einreichen",
      }),
    );
    const due = dialog.getByLabelText("Fällig am");
    expect(due).toHaveValue(exception.due_on);
    expect(due).toHaveAttribute("readonly");
    expect(dialog.getByText(/^85,20\s€$/)).toBeVisible();
    expect(dialog.queryByRole("checkbox")).not.toBeInTheDocument();
    await userEvent.type(dialog.getByLabelText("Rechnungsnummer"), "FIX-EX-1");
    fireEvent.change(dialog.getByLabelText("Rechnungsdatum"), {
      target: { value: "2030-03-10" },
    });
    const submit = dialog.getByRole("button", { name: "Rechnung einreichen" });
    expect(submit).toBeDisabled();
    await userEvent.upload(
      dialog.getByLabelText("Rechnung als PDF"),
      new File(["%PDF-1.7"], "reviewed.pdf", { type: "application/pdf" }),
    );
    await dialog.findByText(/PDF geprüft und bereit/);
    await userEvent.click(submit);
    await waitFor(() =>
      expect(calls("submit_exception_invoice")).toHaveLength(1),
    );
    expect(calls("submit_invoice")).toHaveLength(0);
    expect(calls("submit_exception_invoice").at(0)?.[1]).toEqual({
      p_number: "FIX-EX-1",
      p_document_version_id: "uploaded-immutable-version",
      p_issued_on: "2030-03-10",
      p_exception_id: exception.id,
      p_client_id: expect.any(String),
    });
  });

  it("submits an eligible assignment from a stale deep link and uses the changed issue date for the default term", async () => {
    view(["/finance?claim=unavailable-assignment"]);
    const { fields, submit } = await invoiceForm({ open: false });
    fireEvent.change(fields.getByLabelText("Rechnungsdatum"), {
      target: { value: "2024-01-30" },
    });
    fireEvent.change(fields.getByLabelText("Fällig am"), {
      target: { value: "" },
    });
    expect(fields.getByLabelText("Fällig am")).toHaveAccessibleDescription(
      /29.02.2024|29\. Feb\. 2024/,
    );
    await userEvent.click(submit);
    await waitFor(() => expect(calls("submit_invoice")).toHaveLength(1));
    expect(calls("submit_invoice")[0][1]).toMatchObject({
      p_issued_on: "2024-01-30",
      p_due_on: "2024-02-29",
      p_claim_ids: ["eur-a"],
    });
  });

  it("opens the invoice form with only the selected completed course preselected", async () => {
    earnings.push({
      ...earning("future"),
      invoice_eligible_at: "2099-01-01T00:00:00Z",
    });
    view();
    const course = await screen.findByRole("row", {
      name: /Fictional course eur-a/,
    });
    const future = screen.getByRole("row", { name: /Fictional course future/ });
    expect(
      within(future).queryByRole("button", {
        name: "Für diesen Kurs abrechnen",
      }),
    ).toBeNull();
    await userEvent.click(
      await within(course).findByRole("button", {
        name: "Für diesen Kurs abrechnen",
      }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Rechnung einreichen" }),
    );
    expect(
      dialog.getByRole("checkbox", { name: /Fictional course eur-a/ }),
    ).toBeChecked();
    expect(
      dialog.getByRole("checkbox", { name: /Fictional course aud-a/ }),
    ).not.toBeChecked();
  });

  it("requires explicit removal when a manually selected assignment becomes unavailable during editing", async () => {
    earnings.push(earning("eur-b"));
    const client = view();
    const { fields, submit } = await invoiceForm();
    await userEvent.click(
      fields.getByRole("checkbox", { name: /Fictional course eur-b/ }),
    );
    await act(async () => {
      client.setQueryData(
        earningsQuery(actor, false).queryKey,
        earnings.filter((row) => row.claim_id !== "eur-a"),
      );
    });
    await waitFor(() => expect(submit).toBeDisabled());
    expect(calls("submit_invoice")).toHaveLength(0);
    await userEvent.click(
      fields.getByRole("button", {
        name: "Nicht verfügbare Aufträge abwählen",
      }),
    );
    await userEvent.click(submit);
    await waitFor(() => expect(calls("submit_invoice")).toHaveLength(1));
    expect(calls("submit_invoice")[0][1].p_claim_ids).toEqual(["eur-b"]);
  });

  it.each([
    [
      "invoice_not_ready: final scheduled session has not ended",
      /letzte geplante Unterrichtstermin/,
    ],
    [
      "invoice_review_required: partial or inconsistent assignment block",
      /muss vor einer Rechnung geprüft werden/,
    ],
  ])(
    "shows the server's specific invoicing decision for %s",
    async (message, expected) => {
      state.mutate.mockResolvedValueOnce({
        data: null,
        error: { code: "22023", message },
      });
      view();
      const { fields, submit } = await invoiceForm();
      await userEvent.click(submit);
      expect(await fields.findByRole("alert")).toHaveTextContent(expected);
      expect(fields.getByText(/PDF geprüft und bereit/)).toBeVisible();
    },
  );

  it("retains the scanned version and inputs after an uncertain response, then retries the same operation identity", async () => {
    state.mutate.mockRejectedValueOnce(new TypeError("Network response lost"));
    const client = view();
    const { dialog, fields, submit } = await invoiceForm();
    await userEvent.click(submit);
    expect(await fields.findByRole("alert")).toHaveTextContent(
      "Die Änderung wurde nicht bestätigt",
    );
    expect(dialog).toBeVisible();
    expect(fields.getByLabelText("Rechnungsnummer")).toHaveValue("FICT-NEW");
    expect(
      fields.getByRole("checkbox", { name: /Fictional course eur-a/ }),
    ).toBeChecked();
    expect(fields.getByText(/PDF geprüft und bereit/)).toBeVisible();
    expect(
      client.getQueriesData({
        queryKey: [...commercialKeys.finance(actor), "invoice-history", false],
      })[0]?.[1],
    ).toMatchObject({ pages: [{ items: invoices }] });
    await userEvent.click(submit);
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    const attempts = calls("submit_invoice");
    expect(attempts).toHaveLength(2);
    expect(attempts[0][1]).toEqual(attempts[1][1]);
    expect(attempts[0][1]).toMatchObject({
      p_number: "FICT-NEW",
      p_claim_ids: ["eur-a"],
      p_document_version_id: "uploaded-immutable-version",
      p_issued_on: "2030-05-06",
      p_due_on: "2030-06-06",
      p_client_id: expect.any(String),
    });
  });

  it("blocks duplicate submissions while pending and confirms the invoice before history refresh completes", async () => {
    const confirmed = "a7e71db2-c502-4bc8-ac9b-1d97c2b9bb1a";
    let finish!: (value: { data: string; error: null }) => void;
    state.mutate.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    const client = view();
    const { dialog, fields, submit } = await invoiceForm();
    const refresh = vi
      .spyOn(client, "invalidateQueries")
      .mockImplementation(() => new Promise(() => {}));
    await userEvent.click(submit);
    expect(
      await fields.findByText("Rechnung wird eingereicht …"),
    ).toBeVisible();
    expect(dialog).toBeVisible();
    expect(submit).toBeDisabled();
    expect(fields.getByLabelText("Rechnungsnummer")).toBeDisabled();
    await userEvent.click(submit);
    expect(calls("submit_invoice")).toHaveLength(1);
    expect(fields.getByRole("button", { name: "Schließen" })).toBeDisabled();
    await userEvent.keyboard("{Escape}");
    expect(dialog).toBeVisible();
    await act(async () => finish({ data: confirmed, error: null }));
    expect(
      await screen.findByText("Rechnung FICT-NEW wurde eingereicht."),
    ).toBeVisible();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(refresh).toHaveBeenCalled();
    expect(
      screen.getByRole("link", { name: "Rechnung ansehen" }),
    ).toHaveAttribute("href", `/finance?invoice=${confirmed}`);
  });

  it("uses a new operation identity after changing a rejected invoice payload", async () => {
    state.mutate.mockResolvedValue({
      data: null,
      error: { code: "42501", message: "denied" },
    });
    view();
    const { fields, submit } = await invoiceForm();
    await userEvent.click(submit);
    await fields.findByRole("alert");
    await userEvent.clear(fields.getByLabelText("Rechnungsnummer"));
    await userEvent.type(
      fields.getByLabelText("Rechnungsnummer"),
      "FICT-CHANGED",
    );
    await userEvent.click(submit);
    await waitFor(() => expect(calls("submit_invoice")).toHaveLength(2));
    const [first, second] = calls("submit_invoice");
    expect(second[1].p_client_id).not.toBe(first[1].p_client_id);
    expect(second[1].p_number).toBe("FICT-CHANGED");
    expect(fields.getByLabelText("Rechnungsnummer")).toHaveValue(
      "FICT-CHANGED",
    );
    expect(screen.getByRole("dialog")).toBeVisible();
  });

  it("does not accept a successful HTTP response without a committed invoice identifier", async () => {
    state.mutate.mockResolvedValue({ data: null, error: null });
    view();
    const { dialog, fields, submit } = await invoiceForm();
    await userEvent.click(submit);
    expect(await fields.findByRole("alert")).toHaveTextContent(
      "Die Änderung wurde nicht bestätigt",
    );
    expect(dialog).toBeVisible();
    expect(fields.getByLabelText("Rechnungsnummer")).toHaveValue("FICT-NEW");
  });

  it("refuses a due date before issue without contacting the invoice endpoint", async () => {
    view();
    const { fields, submit } = await invoiceForm();
    fireEvent.change(fields.getByLabelText("Fällig am"), {
      target: { value: "2030-05-05" },
    });
    await userEvent.click(submit);
    expect(await fields.findByRole("alert")).toHaveTextContent(
      "Das Fälligkeitsdatum darf nicht vor dem Rechnungsdatum liegen",
    );
    expect(calls("submit_invoice")).toHaveLength(0);
  });

  it("refuses a foreign PDF even if an upload response incorrectly supplied it", async () => {
    state.upload.mockResolvedValue({
      id: "foreign-document",
      current_version_id: "foreign-version",
      owner_id: "different-fictional-person",
      original_name: "fictional.pdf",
      status: "clean",
    });
    view();
    const { fields, submit } = await invoiceForm();
    await userEvent.click(submit);
    await fields.findByRole("alert");
    expect(calls("submit_invoice")).toHaveLength(0);
    expect(fields.getByLabelText("Rechnungsnummer")).toHaveValue("FICT-NEW");
  });

  it("keeps currencies separate and only offers the actor's not-yet-invoiced assignments", async () => {
    earnings.push({
      ...earning("foreign"),
      lecturer_id: "another-fictional-person",
    });
    earnings.push({
      ...earning("already-invoiced"),
      invoice_id: "old-invoice",
    });
    view();
    const { fields } = await invoiceForm();
    const eur = fields.getByRole("checkbox", {
      name: /Fictional course eur-a/,
    });
    const aud = fields.getByRole("checkbox", {
      name: /Fictional course aud-a/,
    });
    expect(aud).toBeDisabled();
    expect(
      fields.queryByRole("checkbox", { name: /Fictional course foreign/ }),
    ).not.toBeInTheDocument();
    expect(
      fields.queryByRole("checkbox", {
        name: /Fictional course already-invoiced/,
      }),
    ).not.toBeInTheDocument();
    await userEvent.click(eur);
    expect(aud).toBeEnabled();
    await userEvent.click(aud);
    expect(eur).toBeDisabled();
    expect(aud).toBeChecked();
  });
});

describe("recorded payment confirmation and validation", () => {
  it("preserves input after a lost response and retries the identical payment without confirming it early", async () => {
    state.mutate.mockRejectedValueOnce(new TypeError("Network response lost"));
    const client = view(["/admin/finance"], ["management"]);
    client.setQueryDefaults(["analytics"], { gcTime: Infinity });
    client.setQueryDefaults(["lecturer-finance"], { gcTime: Infinity });
    const dates = { from: "2030-05-01", through: "2030-05-31" };
    const staffReport = analyticsReportQuery(
      actor,
      "staff",
      null,
      dates,
    ).queryKey;
    const lecturerReport = staffLecturerFinanceReportQuery(
      actor,
      actor,
      dates,
    ).queryKey;
    const accessKey = analyticsAccessQuery(actor).queryKey;
    const time_zone = "Europe/Berlin";
    const totals = {
      assignments: 0,
      sessions: 0,
      teaching_minutes: 0,
      currencies: [],
    };
    client.setQueryData(staffReport, {
      time_zone,
      can_model_pipeline: false,
      months: [],
    });
    client.setQueryData(lecturerReport, {
      lecturer: { id: actor, display_name: "Fictional lecturer" },
      time_zone,
      can_gross: false,
      totals,
      months: [{ month: dates.from, ...totals }],
    });
    client.setQueryData(accessKey, {
      personal: false,
      staff: true,
      time_zone,
      organisations: [],
    });
    const { dialog, fields, submit } = await paymentForm();
    expect(fields.getByLabelText("Zahlungsbetrag (EUR)")).toHaveValue("100.00");
    await userEvent.click(submit);
    expect(await fields.findByRole("alert")).toHaveTextContent(
      "Die Änderung wurde nicht bestätigt",
    );
    expect(dialog).toBeVisible();
    expect(fields.getByLabelText("Verwendungszweck / Referenz")).toHaveValue(
      "Fictional received payment",
    );
    expect(client.getQueryState(staffReport)?.isInvalidated).toBe(false);
    expect(client.getQueryState(lecturerReport)?.isInvalidated).toBe(false);
    await userEvent.click(submit);
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(client.getQueryState(staffReport)?.isInvalidated).toBe(true);
    expect(client.getQueryState(lecturerReport)?.isInvalidated).toBe(true);
    expect(client.getQueryState(accessKey)?.isInvalidated).toBe(false);
    const attempts = calls("record_invoice_payment");
    expect(attempts).toHaveLength(2);
    expect(attempts[0][1]).toEqual(attempts[1][1]);
    expect(attempts[0][1]).toMatchObject({
      p_invoice_id: "invoice-a",
      p_amount: 100,
      p_paid_at: "2030-05-06T08:00:00.000Z",
      p_reference: "Fictional received payment",
      p_client_id: expect.any(String),
    });
  });

  it("changes the operation identity when a rejected localized payment amount changes", async () => {
    state.mutate.mockResolvedValue({
      data: null,
      error: { code: "42501", message: "permission_revoked" },
    });
    view(["/admin/finance"], ["management"]);
    const { fields, submit } = await paymentForm();
    await userEvent.click(submit);
    await fields.findByRole("alert");
    fireEvent.change(fields.getByLabelText("Zahlungsbetrag (EUR)"), {
      target: { value: "40,25" },
    });
    await userEvent.click(submit);
    await waitFor(() =>
      expect(calls("record_invoice_payment")).toHaveLength(2),
    );
    const [first, second] = calls("record_invoice_payment");
    expect(second[1].p_client_id).not.toBe(first[1].p_client_id);
    expect(second[1].p_amount).toBe(40.25);
    expect(screen.getByRole("dialog")).toBeVisible();
    expect(fields.getByLabelText("Zahlungsbetrag (EUR)")).toHaveValue("40,25");
  });

  it.each(["0", "100.01"])(
    "rejects payment amount %s outside the outstanding balance before making a request",
    async (amount) => {
      view(["/admin/finance"], ["management"]);
      const { fields, submit } = await paymentForm();
      fireEvent.change(fields.getByLabelText("Zahlungsbetrag (EUR)"), {
        target: { value: amount },
      });
      await userEvent.click(submit);
      expect(await fields.findByRole("alert")).toHaveTextContent(
        "darf den offenen Rechnungsbetrag nicht überschreiten",
      );
      expect(calls("record_invoice_payment")).toHaveLength(0);
      expect(fields.getByLabelText("Zahlungsbetrag (EUR)")).toHaveValue(amount);
    },
  );

  it.each(["2030-03-31T02:30", "2030-10-27T02:30"])(
    "refuses nonexistent or ambiguous Berlin payment time %s",
    async (paidAt) => {
      view(["/admin/finance"], ["management"]);
      const { fields, submit } = await paymentForm();
      fireEvent.change(
        fields.getByLabelText("Zahlungszeitpunkt (Europe/Berlin)"),
        { target: { value: paidAt } },
      );
      await userEvent.click(submit);
      await fields.findByRole("alert");
      expect(calls("record_invoice_payment")).toHaveLength(0);
      expect(
        fields.getByLabelText("Zahlungszeitpunkt (Europe/Berlin)"),
      ).toHaveValue(paidAt);
    },
  );

  it("does not close or confirm a payment when the server supplies no identifier", async () => {
    state.mutate.mockResolvedValue({ data: null, error: null });
    view(["/admin/finance"], ["management"]);
    const { fields, dialog, submit } = await paymentForm();
    await userEvent.click(submit);
    expect(await fields.findByRole("alert")).toHaveTextContent(
      "Die Änderung wurde nicht bestätigt",
    );
    expect(dialog).toBeVisible();
  });
});

describe("finance capability and connection boundaries", () => {
  it("never loads platform earnings or payment controls in a dual-role account's own overview", async () => {
    view(["/finance"], ["management", "lecturer"], "personal");
    await screen.findByRole("heading", { name: "FICTIONAL-001" });
    expect(
      screen.queryByRole("button", { name: "Zahlung eintragen" }),
    ).toBeNull();
    expect(calls("finance_earnings_snapshot")).toEqual([
      ["finance_earnings_snapshot", { p_all: false }],
    ]);
    expect(calls("invoice_history_overview")).toHaveLength(0);
    expect(calls("invoice_history")).toEqual([
      [
        "invoice_history",
        expect.objectContaining({
          p_all: false,
          p_limit: 40,
          p_cursor: null,
        }),
      ],
    ]);
  });

  it("does not offer management actions or request all-lecturer data for an ordinary lecturer", async () => {
    access.can_manage_finance = false;
    view();
    await screen.findByRole("heading", { name: "FICTIONAL-001" });
    expect(
      screen.queryByLabelText("Alle Dozierenden anzeigen"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Zahlung eintragen" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Rechnung prüfen" }),
    ).not.toBeInTheDocument();
    expect(calls("finance_earnings_snapshot")).toEqual([
      ["finance_earnings_snapshot", { p_all: false }],
    ]);
    expect(calls("invoice_history")).toEqual([
      [
        "invoice_history",
        expect.objectContaining({
          p_all: false,
          p_limit: 40,
          p_cursor: null,
        }),
      ],
    ]);
    expect(calls("commission_report_snapshot")).toHaveLength(0);
  });

  it("hides invoice creation when the current actor cannot submit invoices", async () => {
    access.can_submit_invoice = false;
    view();
    await screen.findByRole("heading", { name: "FICTIONAL-001" });
    expect(
      screen.queryByRole("button", { name: "Rechnung einreichen" }),
    ).not.toBeInTheDocument();
    expect(state.upload).not.toHaveBeenCalled();
  });

  it("preserves an open invoice draft and disables submission after losing connectivity", async () => {
    view();
    const { fields, submit } = await invoiceForm();
    await act(async () => {
      vi.spyOn(navigator, "onLine", "get").mockReturnValue(false);
      window.dispatchEvent(new Event("offline"));
    });
    expect(submit).toBeDisabled();
    expect(fields.getByLabelText("Rechnungsnummer")).toHaveValue("FICT-NEW");
    await userEvent.click(submit);
    expect(calls("submit_invoice")).toHaveLength(0);
  });
});

const seriesClaim = "531235a0-4151-41c6-9dba-97dea50db84a";
const seriesContract = "9fd92d26-da89-4a09-b851-16cdddabd58d";
const seriesEntryId = "8fb55554-e132-4b96-90ae-b298cb3dfdd5";
const invoiceId = "09210f3f-bcd6-4eea-9f14-0ed6dd823624";

function seriesEntry(): InvoiceSeriesRecord {
  return {
    id: seriesEntryId,
    claim_id: seriesClaim,
    title: "Fictional invoice series",
    currency: "EUR",
    kind: "final",
    contract_version: 2,
    gross_amount: 120,
    credit_amount: 50,
    amount: 70,
    due_on: "2030-06-01",
    approved_at: "2030-05-20T10:00:00Z",
    note: "Fictional reviewed reconciliation.",
    state: "ready",
    invoice_id: null,
    invoice_number: null,
    credits: [
      {
        payment_id: "303a180d-a489-414b-a1dd-bd61d03c4f97",
        invoice_id: "2567b478-32e8-4744-8cca-c7d937d9db93",
        invoice_number: "FICT-INTERIM",
        amount: 50,
        paid_at: "2030-05-06T00:00:00Z",
      },
    ],
  };
}

it("opens the reviewed final amount with its earlier PDF due date and exact interim receipt", async () => {
  await i18n.changeLanguage("en");
  seriesEntries = [seriesEntry()];
  view();
  const open = await screen.findByRole("button", {
    name: "Submit final invoice with credits",
  });
  await userEvent.click(open);
  const dialog = within(
    screen.getByRole("dialog", { name: "Submit final invoice with credits" }),
  );
  expect(dialog.getByText(/^Invoice amount: €70.00$/)).toBeVisible();
  await userEvent.click(dialog.getByText("Credited interim payments: €50.00"));
  expect(dialog.getByText(/FICT-INTERIM/)).toBeVisible();
  expect(dialog.getByLabelText("Due date")).toHaveValue("2030-06-01");
  expect(dialog.getByLabelText("Due date")).toHaveAttribute("readonly");
  await userEvent.type(
    dialog.getByLabelText("Invoice number"),
    "FICTIONAL-FINAL",
  );
  fireEvent.change(dialog.getByLabelText("Issue date"), {
    target: { value: "2030-06-10" },
  });
  const submit = dialog.getByRole("button", { name: "Submit invoice" });
  expect(submit).toBeDisabled();
  await userEvent.upload(
    dialog.getByLabelText("Invoice PDF"),
    new File(["%PDF-1.7"], "fictional.pdf", { type: "application/pdf" }),
  );
  await waitFor(() => expect(submit).toBeEnabled());
  await userEvent.click(submit);
  await waitFor(() =>
    expect(calls("submit_invoice_series_entry")).toHaveLength(1),
  );
  expect(calls("submit_invoice_series_entry")[0][1]).toEqual({
    p_approval_id: seriesEntryId,
    p_number: "FICTIONAL-FINAL",
    p_issued_on: "2030-06-10",
    p_document_version_id: "uploaded-immutable-version",
    p_client_id: expect.any(String),
  });
  expect(calls("submit_invoice")).toHaveLength(0);
});

it("lets finance approve the agreement, gross final amount, and actual deadline", async () => {
  earnings = [earning(seriesClaim)];
  let settleApproval!: (result: { data: string; error: null }) => void;
  const approval = new Promise<{ data: string; error: null }>((resolve) => {
    settleApproval = resolve;
  });
  state.mutate.mockImplementation((name) =>
    name === "approve_invoice_series_entry"
      ? approval
      : Promise.resolve({
          data:
            name === "invoice_series_options"
              ? {
                  claim_id: seriesClaim,
                  currency: "EUR",
                  ceiling: 120,
                  credited: 50,
                  contracts: [
                    {
                      id: seriesContract,
                      kind: "master",
                      version: 2,
                      effective_from: "2030-01-01T00:00:00Z",
                    },
                  ],
                  can_interim: false,
                  can_final: true,
                  approvals: [],
                }
              : seriesEntryId,
          error: null,
        }),
  );
  view(["/admin/finance"], ["management"]);
  await userEvent.click(
    await screen.findByRole("button", { name: "Rechnungsserie öffnen" }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Rechnungsserie öffnen" }),
  );
  const amount = await dialog.findByLabelText("Geprüfter Gesamtanspruch (EUR)");
  await userEvent.type(amount, "40");
  fireEvent.change(dialog.getByLabelText("Vereinbarte Fälligkeit"), {
    target: { value: "2030-05-01" },
  });
  await userEvent.type(
    dialog.getByLabelText(/Prüfnotiz/),
    "Fiktive Belege geprüft und abgeglichen.",
  );
  const approve = dialog.getByRole("button", { name: "Einreichung freigeben" });
  expect(approve).toBeDisabled();
  await userEvent.clear(amount);
  await userEvent.type(amount, "80,25");
  expect(dialog.getByText(/^Rechnungsbetrag: 30,25\s€$/)).toBeVisible();
  await userEvent.click(approve);
  await waitFor(() =>
    expect(calls("approve_invoice_series_entry")).toHaveLength(1),
  );
  const close = dialog.getByRole("button", { name: "Schließen" });
  expect(close).toBeDisabled();
  await userEvent.keyboard("{Escape}");
  expect(amount).toBeVisible();
  expect(amount).toHaveValue("80,25");
  expect(amount).toBeDisabled();

  expect(calls("approve_invoice_series_entry")[0][1]).toEqual({
    p_claim_id: seriesClaim,
    p_contract_id: seriesContract,
    p_kind: "final",
    p_amount: 80.25,
    p_due_on: "2030-05-01",
    p_note: "Fiktive Belege geprüft und abgeglichen.",
    p_client_id: expect.any(String),
  });
  await act(async () => settleApproval({ data: seriesEntryId, error: null }));
  await waitFor(() => expect(close).toBeEnabled());
  expect(amount).toHaveValue("");
});

it("labels a zero-balance close as fully credited and offers no payment action", async () => {
  invoices = [
    {
      ...invoice(),
      id: invoiceId,
      status: "paid",
      total_amount: 0,
      paid_amount: 0,
    },
  ];
  seriesEntries = [
    {
      ...seriesEntry(),
      invoice_id: invoiceId,
      invoice_number: invoices[0].number,
      state: "paid",
      amount: 0,
      gross_amount: 50,
    },
  ];
  view(["/admin/finance"], ["management"]);
  expect(await screen.findAllByText("Vollständig verrechnet")).not.toHaveLength(
    0,
  );
  expect(
    screen.queryByRole("button", { name: "Zahlung eintragen" }),
  ).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Rechnung prüfen" })).toBeVisible();
});

const correctionId = "265492ea-05d9-4299-b663-6cd9dba13fc0";

function correction(): InvoiceSeriesCorrection {
  return {
    id: correctionId,
    title: "Fictional reviewed overpayment",
    claim_id: seriesClaim,
    currency: "EUR",
    contract_version: 2,
    reviewed_total: 70,
    credited: 90,
    balance: -20,
    repaid: 0,
    outstanding: 20,
    due_on: "2030-06-01",
    proposed_at: "2030-05-20T10:00:00Z",
    responded_at: null,
    withdrawn_at: null,
    withdrawal_note: null,
    dispute_note: null,
    note: "Fictional reviewed correction evidence.",
    state: "proposed",
    credits: seriesEntry().credits,
    repayments: [],
  };
}

function managementCorrection(path = "/finance") {
  earnings = [
    { ...earning(seriesClaim), lecturer_id: "fictional-other-lecturer" },
  ];
  const options = {
    claim_id: seriesClaim,
    currency: "EUR",
    ceiling: 120,
    credited: 90,
    contracts: [
      {
        id: seriesContract,
        kind: "master",
        version: 2,
        effective_from: "2030-01-01T00:00:00Z",
      },
    ],
  } as const;
  correctionOptions = {
    ...options,
    contracts: [...options.contracts],
    can_propose: true,
  };
  state.mutate.mockImplementation((name) =>
    Promise.resolve({
      data:
        name === "invoice_series_options"
          ? {
              ...options,
              can_interim: false,
              can_final: true,
              approvals: [],
            }
          : seriesEntryId,
      error: null,
    }),
  );
  view([path], ["management"]);
}

it("requires the lecturer to confirm the displayed negative balance and reviewed terms", async () => {
  access.can_manage_finance = false;
  await i18n.changeLanguage("en");
  corrections = [correction()];
  view();
  const region = await screen.findByRole("heading", {
    name: "Correction of excess interim payments",
  });
  expect(region).toBeVisible();
  expect(screen.getByText("-€20.00")).toBeVisible();
  const acknowledge = screen.getByRole("button", {
    name: "Acknowledge correction",
  });
  expect(acknowledge).toBeDisabled();
  expect(
    screen.queryByRole("button", { name: "Record received repayment" }),
  ).not.toBeInTheDocument();
  await userEvent.click(
    screen.getByRole("checkbox", { name: /I reviewed the contract version/ }),
  );
  await userEvent.click(acknowledge);
  await waitFor(() =>
    expect(calls("acknowledge_invoice_series_correction")).toEqual([
      [
        "acknowledge_invoice_series_correction",
        { p_correction_id: correctionId },
      ],
    ]),
  );
});

it("lets the lecturer submit a reasoned dispute without acknowledging", async () => {
  access.can_manage_finance = false;
  corrections = [correction()];
  view();
  await userEvent.click(
    await screen.findByRole("button", { name: "Korrektur beanstanden" }),
  );
  const button = screen.getByRole("button", { name: "Korrektur beanstanden" });
  expect(button).toBeDisabled();
  await userEvent.type(
    screen.getByLabelText(/Begründung/),
    "Fiktiver Einwand zur Leistung.",
  );
  await userEvent.click(button);
  await waitFor(() =>
    expect(calls("dispute_invoice_series_correction")).toEqual([
      [
        "dispute_invoice_series_correction",
        {
          p_correction_id: correctionId,
          p_note: "Fiktiver Einwand zur Leistung.",
        },
      ],
    ]),
  );
  expect(calls("acknowledge_invoice_series_correction")).toHaveLength(0);
});

it("lets a manager propose a reviewed zero entitlement without recording money", async () => {
  managementCorrection();
  await userEvent.click(
    await screen.findByRole("button", { name: "Rechnungsserie öffnen" }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Rechnungsserie öffnen" }),
  );
  await userEvent.click(
    await dialog.findByText("Überzahlung zur Prüfung vorlegen", {
      selector: "summary",
    }),
  );
  const form = within(
    await dialog.findByRole("group", {
      name: "Überzahlung zur Prüfung vorlegen",
    }),
  );
  await userEvent.type(
    form.getByLabelText("Geprüfter Gesamtanspruch (EUR)"),
    "0",
  );
  fireEvent.change(form.getByLabelText("Vereinbarte Fälligkeit"), {
    target: { value: "2030-05-01" },
  });
  await userEvent.type(
    form.getByLabelText(/Prüfnotiz/),
    "Fiktive Vertragsfassung geprüft.",
  );
  expect(form.getByText(/Saldo nach Abschlägen: -90,00/)).toBeVisible();
  await userEvent.click(
    form.getByRole("button", { name: "Korrektur vorlegen" }),
  );
  await waitFor(() =>
    expect(calls("propose_invoice_series_correction")).toHaveLength(1),
  );
  expect(calls("propose_invoice_series_correction")[0][1]).toEqual({
    p_claim_id: seriesClaim,
    p_contract_id: seriesContract,
    p_reviewed_total: 0,
    p_due_on: "2030-05-01",
    p_note: "Fiktive Vertragsfassung geprüft.",
    p_client_id: expect.any(String),
  });
  expect(calls("record_invoice_series_repayment")).toHaveLength(0);
});

it("caps the recorded repayment at the acknowledged outstanding amount", async () => {
  corrections = [
    {
      ...correction(),
      state: "acknowledged",
      responded_at: "2030-05-21T10:00:00Z",
    },
  ];
  managementCorrection();
  await userEvent.click(
    await screen.findByRole("button", { name: "Rechnungsserie öffnen" }),
  );
  const dialog = within(
    screen.getByRole("dialog", { name: "Rechnungsserie öffnen" }),
  );
  const receipt = within(
    await dialog.findByRole("group", { name: "Rückzahlungseingang erfassen" }),
  );
  const amount = receipt.getByLabelText("Geprüfter Betrag (EUR)");
  await userEvent.type(amount, "20,01");
  fireEvent.change(receipt.getByLabelText("Eingangsdatum"), {
    target: { value: "2030-05-01" },
  });
  await userEvent.type(
    receipt.getByLabelText("Referenz des Zahlungseingangs"),
    "FIKT-REF",
  );
  const submit = receipt.getByRole("button", {
    name: "Rückzahlungseingang erfassen",
  });
  expect(submit).toBeDisabled();
  await userEvent.clear(amount);
  await userEvent.type(amount, "10,25");
  await userEvent.click(submit);
  await waitFor(() =>
    expect(calls("record_invoice_series_repayment")).toHaveLength(1),
  );
  expect(calls("record_invoice_series_repayment")[0][1]).toEqual({
    p_correction_id: correctionId,
    p_amount: 10.25,
    p_received_on: "2030-05-01",
    p_reference: "FIKT-REF",
    p_client_id: expect.any(String),
  });
});

it("opens the matching management dialogue from an authorized finance notice", async () => {
  corrections = [
    { ...correction(), state: "disputed", dispute_note: "Fiktiver Einwand." },
  ];
  managementCorrection("/finance?series=" + seriesClaim);
  const dialog = within(
    await screen.findByRole("dialog", { name: "Rechnungsserie öffnen" }),
  );
  expect(await dialog.findByText("Beanstandet")).toBeVisible();
  expect(calls("finance_earnings_snapshot")).toEqual([
    ["finance_earnings_snapshot", { p_all: true, p_claim_id: seriesClaim }],
  ]);
  expect(calls("invoice_history")).toHaveLength(0);
  expect(calls("invoice_history_overview")).toHaveLength(0);
  expect(calls("invoice_series_records")).toHaveLength(0);
  expect(calls("finance_forecast")).toHaveLength(0);
  expect(calls("invoice_series_corrections")).toContainEqual([
    "invoice_series_corrections",
    { p_claim_id: seriesClaim, p_all: true },
  ]);
  await userEvent.click(dialog.getByRole("button", { name: "Schließen" }));
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  expect(screen.queryByLabelText("Alle Dozierenden anzeigen")).toBeNull();
  expect(calls("finance_earnings_snapshot")).not.toContainEqual([
    "finance_earnings_snapshot",
    { p_all: false },
  ]);
});

it("keeps a management link out of a lecturer's own finance scope", async () => {
  access.can_manage_finance = false;
  view(["/finance?series=" + seriesClaim]);
  await screen.findByRole("heading", { name: "FICTIONAL-001" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(calls("finance_earnings_snapshot")).toEqual([
    ["finance_earnings_snapshot", { p_all: false }],
  ]);
  expect(calls("invoice_series_corrections")).toEqual([
    ["invoice_series_corrections", { p_claim_id: null, p_all: false }],
  ]);
});

it("focuses the requested own correction after the authorized list loads", async () => {
  access.can_manage_finance = false;
  corrections = [correction()];
  view(["/finance#correction-" + correctionId]);
  const item = await screen.findByText("Fictional reviewed overpayment");
  expect(item.closest("article")).toHaveAttribute(
    "id",
    "correction-" + correctionId,
  );
  expect(item.closest("article")).toHaveFocus();
});
function paymentRow(id: string) {
  return {
    id,
    amount: 10.01,
    currency: "EUR",
    paid_at: "2027-01-03T08:30:00Z",
    created_at: "2027-01-03T09:00:00Z",
    voided_at: null,
    void_reason: null,
    reference: "Partial",
    recorder: { display_name: "Finance" },
  };
}
it("reads the complete timeline including reversed receipts without an RPC", async () => {
  const rows = [
    paymentRow(actor),
    {
      ...paymentRow(secondOwner),
      voided_at: "2027-01-04T10:00:00Z",
      void_reason: "Reversed",
    },
  ];
  rawRequest.mockResolvedValueOnce(
    snapshotResponse([
      { id: actor, payments: rows, last_payment: [{ id: secondOwner }] },
    ]),
  );
  const payments = await new QueryClient().fetchQuery(
    commercialApi.paymentsQuery(actor, actor),
  );
  expect(payments).toEqual(
    rows.map(({ recorder, ...row }) => ({
      ...row,
      recorded_by_name: recorder.display_name,
    })),
  );
  expect(
    Object.fromEntries(rawRequest.mock.calls[0][0].searchParams),
  ).toMatchObject({
    id: "eq." + actor,
    "payments.order": "created_at.asc,id.asc",
    "last_payment.order": "created_at.desc,id.desc",
    "last_payment.limit": "1",
  });
  expect(calls("invoice_payments")).toHaveLength(0);
});
it("distinguishes no payments from a hidden invoice", async () => {
  rawRequest.mockResolvedValueOnce(
    snapshotResponse([{ id: actor, payments: [], last_payment: [] }]),
  );
  expect(
    await new QueryClient().fetchQuery(
      commercialApi.paymentsQuery(actor, actor),
    ),
  ).toEqual([]);
  expect(calls("invoice_payments")).toHaveLength(0);
});
it.each(
  [
    [],
    [
      {
        id: actor,
        payments: [paymentRow(actor)],
        last_payment: [{ id: secondOwner }],
      },
    ],
    [
      {
        id: actor,
        payments: [{ ...paymentRow(actor), recorder: null }],
        last_payment: [{ id: actor }],
      },
    ],
  ].map((data) => ({ data })),
)(
  "requests an authorized timeline when the snapshot is incomplete",
  async ({ data }) => {
    rawRequest.mockResolvedValueOnce(snapshotResponse(data));
    await new QueryClient().fetchQuery(
      commercialApi.paymentsQuery(actor, actor),
    );
    expect(calls("invoice_payments")).toEqual([
      ["invoice_payments", { p_invoice_id: actor }],
    ]);
  },
);
it("does not retry a denied payment read via another route", async () => {
  rawRequest.mockResolvedValueOnce(
    new Response(JSON.stringify({ code: "42501", message: "Denied" }), {
      status: 403,
    }),
  );
  await expect(
    new QueryClient().fetchQuery(commercialApi.paymentsQuery(actor, actor)),
  ).rejects.toMatchObject({ code: "42501" });
  expect(calls("invoice_payments")).toHaveLength(0);
});
