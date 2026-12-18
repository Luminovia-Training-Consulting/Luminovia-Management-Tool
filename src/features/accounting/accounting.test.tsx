/** Component-level visibility and online controls. Query fixtures are fictional;
 * actual Auth/Storage permissions are exercised by separate SQL/API suites. */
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
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import { analyticsReportQuery } from "../analytics/api";
import { commissionKeys } from "../commercial/commission-api";
import { AccountingPage } from "./accounting";
import { accountingKeys } from "./api";
const { rpc, upload, download, auth, getSession, saveBlob } = vi.hoisted(
  () => ({
    rpc: vi.fn(),
    upload: vi.fn(),
    download: vi.fn(),
    getSession: vi.fn(),
    saveBlob: vi.fn(),
    auth: {
      session: { user: { id: "teacher" }, access_token: "fictional-initial" },
    },
  }),
);
vi.mock("../../lib/supabase", () => ({
  db: () => ({ rpc, auth: { getSession } }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => auth,
}));
vi.mock("../accounts/api", () => ({ accountMemberships: async () => [] }));
vi.mock("../commercial/finance", () => ({ FinancePage: () => null }));
vi.mock("../analytics/analytics", () => ({
  FinanceAnalyticsExports: () => null,
}));
vi.mock("../files/api", () => ({
  uploadDocument: upload,
  saveDownload: download,
}));
const acceptedAt = "2026-11-30T12:15:00Z";
const agreementPage = (items: readonly object[], hasMore = false) => ({
  items: items.map((item) => ({ ...item, accepted_at: acceptedAt })),
  has_more: hasMore,
});

/** Seed only the current actor's cache; no mocked business mutation is accepted
 * as evidence that a server-side invoice or export was created. */
function show(
  gross = false,
  companyView = false,
  personalView = false,
  exportsOnly = false,
  entry = "/",
) {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  client.setQueryData(["commercial-access", "teacher"], {
    can_submit_invoice: true,
  });
  client.setQueryData([...accountingKeys.all("teacher"), "access"], {
    can_export_all_lecturers: false,
    can_manage_customer_invoices: gross,
    can_export_customer: gross || companyView,
  });
  client.setQueryData([...accountingKeys.all("teacher"), "invoices", "own"], {
    pages: [{ items: [], has_more: false }],
    pageParams: [null],
  });
  for (const source of ["customer", "company"])
    client.setQueryData(
      [...accountingKeys.all("teacher"), "invoices", source],
      {
        pages: [{ items: [], has_more: false }],
        pageParams: [null],
      },
    );
  client.setQueryData([...accountingKeys.customerClaims("teacher"), ""], {
    pages: [agreementPage([])],
    pageParams: [null],
  });
  if (companyView && !exportsOnly)
    client.setQueryData(commissionKeys.monthlySpending("teacher", null), []);
  const page = () => (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[entry]}>
        <AccountingPage
          exportsOnly={exportsOnly}
          scope={
            personalView
              ? "personal"
              : companyView
                ? "company"
                : gross
                  ? "staff"
                  : "personal"
          }
        />
      </MemoryRouter>
    </QueryClientProvider>
  );
  const view = render(page());
  return { client, rerender: () => view.rerender(page()) };
}
afterEach(async () => {
  cleanup();
  vi.clearAllMocks();
  rpc.mockReset();
  getSession.mockReset();
  auth.session.access_token = "fictional-initial";
  Object.defineProperty(navigator, "onLine", {
    configurable: true,
    value: true,
  });
  onlineManager.setOnline(true);
  await i18n.changeLanguage("de");
});
it("keeps a dual-role firm's accounting tab separate from platform invoice management and omits invoice upload", async () => {
  const { client } = show(true, true);
  client.setQueryData(accountingKeys.invoices("teacher", "company"), {
    pages: [
      {
        items: [
          {
            ...pagedInvoice,
            kind: "customer_invoice",
            status: "registered",
            organisation_id: "a6000000-0000-4000-8000-000000000003",
            organisation_name: "Fictional own company",
          },
        ],
        has_more: false,
      },
    ],
    pageParams: [null],
  });
  expect(document.getElementById("accounting-source")).toHaveValue("customer");
  expect(
    screen.queryByRole("button", {
      name: "Externe Rechnung an ein Unternehmen erfassen",
    }),
  ).not.toBeInTheDocument();
  expect(document.getElementById("company-invoice-intake")).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Rechnung zur Prüfung einreichen" }),
  ).not.toBeInTheDocument();
  expect(
    await screen.findByRole("heading", { name: pagedInvoice.number }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", {
      name: "Geprüfte Rechnungs-PDF herunterladen",
    }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Unternehmenssaldo" }),
  ).toBeVisible();
});

it("does not expose customer registration, gross data or management export to ordinary lecturers", () => {
  show(false, false, false, true);
  expect(
    screen.getByRole("heading", { level: 1, name: "Exporte" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", {
      name: "Externe Rechnung an ein Unternehmen erfassen",
    }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("option", { name: "Alle Dozierendenrechnungen" }),
  ).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: "JSON-Export erstellen" }),
  ).toBeDisabled();
  expect(rpc).not.toHaveBeenCalled();
});
it("does not expose platform data or actions in the personal accounting tab of a dual-role account", () => {
  show(true, false, true);
  expect(screen.queryByLabelText("Rechnungsquelle")).not.toBeInTheDocument();
  expect(
    screen.getByRole("link", { name: "Kursrechnung einreichen" }),
  ).toHaveAttribute("href", "/finance?invoice=new");
  expect(
    screen.queryByRole("option", { name: "Unternehmensrechnungen" }),
  ).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Abrechnungsjournal" }),
  ).toBeNull();
  expect(
    screen.queryByRole("button", {
      name: "Externe Rechnung an ein Unternehmen erfassen",
    }),
  ).toBeNull();
});

it("distinguishes a fully credited closing invoice from a payment", async () => {
  const { client } = show();
  const closingInvoice = {
    id: "b749e404-89bf-4c7d-9a89-5dfdf029b0b8",
    kind: "lecturer_invoice",
    number: "FICTIONAL-CLOSING",
    issued_on: "2026-11-30",
    due_on: "2026-11-22",
    currency: "EUR",
    recorded_total: "0.00",
    paid_total: "0.00",
    outstanding_total: "0.00",
    status: "paid",
    assignments: [],
    payments: [],
  };
  client.setQueryData([...accountingKeys.all("teacher"), "invoices", "own"], {
    pages: [{ items: [closingInvoice], has_more: false }],
    pageParams: [null],
  });
  expect(
    await screen.findByText("Vollständig verrechnet", { exact: true }),
  ).toBeVisible();
  expect(
    screen.queryByText("Bezahlt", { exact: true }),
  ).not.toBeInTheDocument();
});

it("offers CSV, JSON and the settlement journal on the export tab", async () => {
  await i18n.changeLanguage("en");
  show(true, false, false, true);
  expect(
    screen.getByRole("button", { name: "Create JSON export" }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Create CSV export" }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Settlement journal" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("button", {
      name: "Record an external invoice to a company",
    }),
  ).toBeNull();
});

it("requires accessible external-document confirmation in accounting", async () => {
  await i18n.changeLanguage("en");
  show(true);
  expect(
    screen.queryByRole("button", { name: "Create JSON export" }),
  ).toBeNull();
  await userEvent.click(
    screen.getByRole("button", {
      name: "Record an external invoice to a company",
    }),
  );
  expect(
    screen.getByRole("dialog", {
      name: "Record an external invoice to a company",
    }),
  ).toBeVisible();
  expect(screen.getByLabelText("Recorded invoice total")).toBeVisible();
  expect(
    screen.getByRole("checkbox", { name: /I checked the number/ }),
  ).toBeVisible();
  expect(screen.getByRole("button", { name: "Record invoice" })).toBeDisabled();
});
const pagedInvoice = {
  id: "b749e404-89bf-4c7d-9a89-5dfdf029b0b8",
  kind: "lecturer_invoice",
  number: "FICTIONAL-PAGE-ONE",
  created_at: "2026-11-30T11:00:00Z",
  issued_on: "2026-11-30",
  due_on: "2026-12-01",
  currency: "EUR",
  recorded_total: "100.00",
  paid_total: "0.00",
  outstanding_total: "100.00",
  status: "approved",
  document_id: "b749e404-89bf-4c7d-9a89-5dfdf029b0b9",
  document_version_id: "b749e404-89bf-4c7d-9a89-5dfdf029b0ba",
  document_sha256: "a".repeat(64),
  organisation_id: null,
  organisation_name: null,
  accepted_charge_total: null,
  difference_reason: null,
  assignments: [],
  payments: [],
  tax: {
    status: "not_recorded",
    net: null,
    gross: null,
    vat_amount: null,
    vat_rate: null,
  },
  credit_note_reference: null,
};

it("filters a complete company register locally by literal invoice number or organisation", async () => {
  const { client } = show(true, true, false, true);
  const items = [
    {
      ...pagedInvoice,
      kind: "customer_invoice",
      number: "INV-%_1",
      organisation_name: "Nord GmbH",
    },
    {
      ...pagedInvoice,
      kind: "customer_invoice",
      number: "INV-001",
      organisation_name: "West GmbH",
      id: "a6000000-0000-4000-8000-000000000007",
    },
  ];
  client.setQueryData(accountingKeys.invoices("teacher", "company"), {
    pages: [{ items, has_more: false }],
    pageParams: [null],
  });
  await screen.findByRole("heading", { name: "INV-001" });
  const field = screen.getByRole("searchbox", {
    name: "Rechnungsnummer oder Unternehmen suchen",
  });
  fireEvent.change(field, { target: { value: " %_ " } });
  expect(screen.getByRole("heading", { name: "INV-%_1" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: "INV-001" })).toBeNull();
  fireEvent.change(field, { target: { value: "wEsT" } });
  expect(screen.getByRole("heading", { name: "INV-001" })).toBeVisible();
  expect(screen.queryByRole("heading", { name: "INV-%_1" })).toBeNull();
  expect(
    rpc.mock.calls.filter(([name]) => name === "accounting_invoice_search"),
  ).toHaveLength(0);
});

it("searches the whole company scope with matching cursors and keeps explicit export selections", async () => {
  const companyInvoice = {
    ...pagedInvoice,
    kind: "customer_invoice",
    status: "registered",
    organisation_id: "a6000000-0000-4000-8000-000000000003",
    organisation_name: "Fictional %_ company",
  };
  const found = {
    ...companyInvoice,
    number: "FICTIONAL-MATCH",
    id: "a6000000-0000-4000-8000-000000000007",
    created_at: "2026-10-25T10:00:00.123456+00:00",
  };
  rpc.mockImplementation((name: string, page?: { p_before_id?: string }) => {
    if (name === "commission_access")
      return Promise.resolve({ data: { can_request: false }, error: null });
    expect(name).toBe("accounting_invoice_search");
    const older = {
      ...found,
      id: "a6000000-0000-4000-8000-000000000006",
      number: "FICTIONAL-OLDER-MATCH",
    };
    return {
      abortSignal: async () => ({
        data: page?.p_before_id
          ? { items: [older], has_more: false }
          : { items: [found], has_more: true },
        error: null,
      }),
    };
  });
  const { client } = show(true, true, false, true);
  client.setQueryData(accountingKeys.invoices("teacher", "company"), {
    pages: [{ items: [companyInvoice], has_more: true }],
    pageParams: [null],
  });
  const searchCalls = () =>
    rpc.mock.calls.filter(([name]) => name === "accounting_invoice_search");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("checkbox", {
      name: new RegExp(companyInvoice.number),
    }),
  );
  const search = screen.getByRole("searchbox", {
    name: "Rechnungsnummer oder Unternehmen suchen",
  });
  await user.type(search, " %_ {Enter}");
  expect(
    await screen.findByRole("heading", { name: found.number }),
  ).toBeVisible();
  expect(searchCalls()).toHaveLength(1);
  expect(searchCalls()[0]?.[1]).toEqual({
    p_source: "company",
    p_search: "%_",
    p_before_at: null,
    p_before_id: null,
    p_limit: 40,
  });
  expect(screen.queryByText(companyInvoice.number)).toBeNull();
  expect(screen.getByText("1 ausgewählt")).toBeVisible();
  await user.click(
    screen.getByRole("button", { name: "Weitere Rechnungen laden" }),
  );
  expect(
    await screen.findByRole("heading", { name: "FICTIONAL-OLDER-MATCH" }),
  ).toBeVisible();
  expect(searchCalls()).toHaveLength(2);
  expect(searchCalls()[1]?.[1]).toEqual({
    p_source: "company",
    p_search: "%_",
    p_before_at: found.created_at,
    p_before_id: found.id,
    p_limit: 40,
  });
  await user.click(
    screen.getByRole("button", { name: "Rechnungssuche zurücksetzen" }),
  );
  expect(search).toHaveFocus();
  expect(search).toHaveValue("");
  expect(
    await screen.findByRole("checkbox", {
      name: new RegExp(companyInvoice.number),
    }),
  ).toBeChecked();
});

const snapshot = {
  schema_version: "luminovia.accounting/1",
  id: "5b49e404-89bf-4c7d-9a89-5dfdf029b0b8",
  source: "own",
  created_at: "2026-11-30T12:00:00Z",
  sha256: "b".repeat(64),
  invoices: [pagedInvoice],
};

/** Give the fictional accounting actor a native session and select its only invoice. */
async function selectExportInvoice(source: "own" | "company" = "own") {
  const claims = {
    session_id: "c1726d7f-2828-45b0-aadc-d7b034bbb757",
    aal: "aal1",
  };
  auth.session.access_token = `header.${btoa(JSON.stringify(claims))}.fixture`;
  getSession.mockResolvedValue({
    data: { session: auth.session },
    error: null,
  });
  const company = source === "company";
  const invoice = company
    ? {
        ...pagedInvoice,
        kind: "customer_invoice",
        status: "registered",
        organisation_id: "a6000000-0000-4000-8000-000000000003",
        organisation_name: "Fictional own company",
      }
    : pagedInvoice;
  const { client } = show(company, company, false, true);
  client.setQueryData([...accountingKeys.all("teacher"), "invoices", source], {
    pages: [{ items: [invoice], has_more: false }],
    pageParams: [null],
  });
  await userEvent.click(
    await screen.findByRole("checkbox", {
      name: new RegExp(pagedInvoice.number),
    }),
  );
  return invoice;
}

it.each([
  ["own", "CSV"],
  ["own", "JSON"],
  ["company", "CSV"],
  ["company", "JSON"],
] as const)(
  "exports the %s invoice scope as %s for the active session",
  async (source, format) => {
    const invoice = await selectExportInvoice(source);
    rpc.mockResolvedValueOnce({
      data: {
        ...snapshot,
        source: source === "company" ? "customer" : "own",
        invoices: [invoice],
      },
      error: null,
    });
    await userEvent.click(
      screen.getByRole("button", { name: `${format}-Export erstellen` }),
    );
    await waitFor(() => {
      expect(saveBlob).toHaveBeenCalledWith(
        expect.any(Blob),
        `luminovia-accounting-${snapshot.id}.${format.toLowerCase()}`,
      );
    });
    expect(rpc).toHaveBeenCalledWith("create_accounting_export", {
      p_source: source,
      p_invoice_ids: [invoice.id],
      p_request_id: expect.any(String),
    });
    expect(await screen.findByText(new RegExp(snapshot.id))).toBeVisible();
  },
);

it("discards a delayed invoice export after the native account changes", async () => {
  await selectExportInvoice();
  let release!: () => void;
  rpc.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        release = () => resolve({ data: snapshot, error: null });
      }),
  );
  const exportButton = screen.getByRole("button", {
    name: "CSV-Export erstellen",
  });
  await userEvent.click(exportButton);
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(1));
  // The shared browser has switched accounts while the rendered page retires.
  getSession.mockResolvedValue({
    data: {
      session: { ...auth.session, user: { id: "other-fictional-user" } },
    },
    error: null,
  });
  await act(async () => release());
  await waitFor(() => expect(exportButton).toBeEnabled());
  expect(saveBlob).not.toHaveBeenCalled();
  expect(screen.queryByText(new RegExp(snapshot.id))).not.toBeInTheDocument();
  expect(screen.getByRole("alert")).toBeVisible();
});

async function openNextInvoicePage() {
  const { client } = show(false, false, false, true);
  client.setQueryData([...accountingKeys.all("teacher"), "invoices", "own"], {
    pages: [{ items: [pagedInvoice], has_more: true }],
    pageParams: [null],
  });
  const user = userEvent.setup();
  await screen.findByRole("heading", { name: pagedInvoice.number });
  await user.click(
    screen.getByRole("checkbox", { name: new RegExp(pagedInvoice.number) }),
  );
  await user.click(
    screen.getByRole("button", { name: "Weitere Rechnungen laden" }),
  );
  return user;
}

it("keeps confirmed invoice pages and export selection while retrying a temporary continuation failure", async () => {
  rpc.mockReset();
  rpc
    .mockReturnValueOnce({
      abortSignal: async () => ({
        data: null,
        error: { message: "temporarily unavailable" },
        status: 503,
      }),
    })
    .mockReturnValueOnce({
      abortSignal: async () => ({
        data: {
          items: [
            {
              ...pagedInvoice,
              id: "b749e404-89bf-4c7d-9a89-5dfdf029b0bb",
              number: "FICTIONAL-PAGE-TWO",
              created_at: "2026-11-29T11:00:00Z",
            },
          ],
          has_more: false,
        },
        error: null,
        status: 200,
      }),
    });

  const user = await openNextInvoicePage();
  const retry = await screen.findByRole("button", {
    name: "Weitere Ergebnisse erneut laden",
  });
  expect(
    screen.getByRole("heading", { name: pagedInvoice.number }),
  ).toBeVisible();
  expect(
    screen.getByRole("checkbox", { name: new RegExp(pagedInvoice.number) }),
  ).toBeChecked();
  expect(
    screen.getByRole("button", { name: "CSV-Export erstellen" }),
  ).toBeEnabled();
  await user.click(retry);
  expect(
    await screen.findByRole("heading", { name: "FICTIONAL-PAGE-TWO" }),
  ).toBeVisible();
  expect(rpc.mock.calls).toEqual(
    Array.from({ length: 2 }, () => [
      "accounting_invoices",
      {
        p_source: "own",
        p_before_at: pagedInvoice.created_at,
        p_before_id: pagedInvoice.id,
        p_limit: 40,
      },
    ]),
  );
});

it("discards visible invoices and selection actions when a continuation denies access", async () => {
  rpc.mockReset();
  rpc.mockReturnValueOnce({
    abortSignal: async () => ({
      data: null,
      error: { code: "42501" },
      status: 403,
    }),
  });
  await openNextInvoicePage();
  await screen.findByRole("button", { name: "Erneut versuchen" });
  expect(
    screen.queryByRole("heading", { name: pagedInvoice.number }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Weitere Rechnungen laden" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "CSV-Export erstellen" }),
  ).not.toBeInTheDocument();
});

it("disables new exports when connectivity is lost", async () => {
  show(true, false, false, true);
  Object.defineProperty(navigator, "onLine", {
    configurable: true,
    value: false,
  });
  window.dispatchEvent(new Event("offline"));
  await waitFor(() =>
    expect(screen.getByText(/Online-Verbindung erforderlich/)).toBeVisible(),
  );
  expect(
    screen.getByRole("button", { name: "CSV-Export erstellen" }),
  ).toBeDisabled();
  expect(rpc).not.toHaveBeenCalled();
});
it("hides a cached customer projection when current server capabilities remove access", async () => {
  const { client } = show(true, false, false, true);
  client.setQueryData(
    [...accountingKeys.all("teacher"), "invoices", "customer"],
    {
      pages: [
        {
          items: [
            {
              id: "a6000000-0000-4000-8000-000000000001",
              number: "FICTIONAL-PRIVATE-CUSTOMER",
              organisation_name: "Fictional private customer",
              kind: "customer_invoice",
              recorded_total: "999.99",
              paid_total: "0.00",
              outstanding_total: "999.99",
              currency: "AUD",
              issued_on: "2001-01-01",
              due_on: "2001-02-01",
              status: "registered",
              assignments: [],
              payments: [],
            },
          ],
          has_more: false,
        },
      ],
      pageParams: [null],
    },
  );
  await userEvent.selectOptions(
    screen.getByLabelText("Rechnungsquelle"),
    "customer",
  );
  expect(screen.getByText("FICTIONAL-PRIVATE-CUSTOMER")).toBeVisible();
  await act(async () => {
    client.setQueryData([...accountingKeys.all("teacher"), "access"], {
      can_export_all_lecturers: false,
      can_manage_customer_invoices: false,
      can_export_customer: false,
    });
  });
  await waitFor(() =>
    expect(
      screen.queryByText("FICTIONAL-PRIVATE-CUSTOMER"),
    ).not.toBeInTheDocument(),
  );
  expect(
    screen.getByRole("button", { name: "JSON-Export erstellen" }),
  ).toBeDisabled();
});

const reviewClaims = ["01", "02"].map((suffix, index) => ({
  claim_id: `a6000000-0000-4000-8000-0000000000${suffix}`,
  job_id: `a6000000-0000-4000-8000-0000000001${suffix}`,
  title: `Fictional reviewed agreement ${index === 0 ? "A" : "B"}`,
  organisation_id: "a6000000-0000-4000-8000-000000000003",
  organisation_name: "Fictional reviewed customer",
  currency: "AUD",
  accepted_charge: "200.03",
}));

/** Complete an actual rendered declaration using fictional uploaded metadata.
 * These mocks prove local consent binding, never scanner or database acceptance. */
async function reviewedForm() {
  await i18n.changeLanguage("en");
  const view = show(true),
    user = userEvent.setup();
  view.client.setQueryData([...accountingKeys.customerClaims("teacher"), ""], {
    pages: [agreementPage(reviewClaims)],
    pageParams: [null],
  });
  upload.mockImplementation(async (file: File) => ({
    id: "a6000000-0000-4000-8000-000000000004",
    current_version_id: file.name.includes("replacement")
      ? "a6000000-0000-4000-8000-000000000006"
      : "a6000000-0000-4000-8000-000000000005",
    original_name: file.name,
    status: "clean",
  }));
  // A simulated lost response retains the draft and permits inspecting exact
  // unchanged retry keys; this is not a mocked successful invoice mutation.
  rpc.mockResolvedValue({
    data: null,
    error: { code: "08006", message: "Fictional response lost" },
  });
  await user.click(
    screen.getByRole("button", {
      name: "Record an external invoice to a company",
    }),
  );
  await user.click(
    screen.getByRole("checkbox", { name: /Fictional reviewed agreement A/ }),
  );
  await user.type(
    screen.getByLabelText("Invoice number"),
    "FICTIONAL-REVIEW-001",
  );
  await user.type(screen.getByLabelText("Invoice date"), "2001-01-01");
  await user.type(screen.getByLabelText("Due on"), "2001-02-01");
  await user.type(screen.getByLabelText("Recorded invoice total"), "200.03");
  await user.type(
    screen.getByLabelText(i18n.t("difference", { ns: "accounting" })),
    "Fictional documented difference when required",
  );
  const fileInput = screen.getByLabelText(i18n.t("pdf", { ns: "accounting" }));
  expect(fileInput).toBeEnabled();
  fireEvent.change(fileInput, {
    target: {
      files: [
        new File(["fictional PDF fixture"], "Fictional-original.pdf", {
          type: "application/pdf",
        }),
      ],
    },
  });
  await waitFor(() => expect(upload).toHaveBeenCalledTimes(1));
  await screen.findByText("Fictional-original.pdf");
  const declaration = screen.getByRole("checkbox", {
    name: /I checked the number/,
  });
  await user.click(declaration);
  expect(declaration).toBeChecked();
  expect(screen.getByRole("button", { name: "Record invoice" })).toBeEnabled();
  return { ...view, user, declaration, fileInput };
}

it("loads only invoice metadata and requires a fresh declaration against the existing PDF", async () => {
  const { user, declaration } = await reviewedForm();
  const field = screen.getByLabelText("Fill invoice details from JSON");
  const save = screen.getByRole("button", { name: "Record invoice" });
  const metadata = {
    schema_version: "luminovia.invoice-metadata/1",
    number: "FICTIONAL-JSON-001",
    issued_on: "2001-01-03",
    due_on: "2001-02-03",
    total_amount: "200.03",
  };
  const json = (value: object) => {
    const text = JSON.stringify(value);
    const file = new File([text], "fictional.json", {
      type: "application/json",
    });
    Object.defineProperty(file, "text", { value: async () => text });
    return file;
  };
  await user.upload(field, json({ ...metadata, paid_total: "200.03" }));
  await screen.findByText(
    "Could not read the JSON file. Use the template format.",
  );
  expect(screen.getByLabelText("Invoice number")).toHaveValue(
    "FICTIONAL-REVIEW-001",
  );
  expect(declaration).not.toBeChecked();
  await user.upload(field, json(metadata));
  await screen.findByText(
    "Invoice details loaded. Review them against the document.",
  );
  expect(screen.getByLabelText("Invoice number")).toHaveValue(metadata.number);
  expect(screen.getByLabelText("Due on")).toHaveValue(metadata.due_on);
  expect(declaration).not.toBeChecked();
  expect(save).toBeDisabled();
  expect(rpc).not.toHaveBeenCalled();
  await user.click(declaration);
  await user.click(save);
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "register_customer_invoice",
      expect.objectContaining({
        p_payload: expect.objectContaining({
          number: metadata.number,
          document_version_id: "a6000000-0000-4000-8000-000000000005",
        }),
      }),
    ),
  );
});

it.each([
  "PDF",
  "number",
  "invoice date",
  "due date",
  "total",
  "agreement",
] as const)(
  "requires a new declaration after changing the reviewed %s",
  async (changed) => {
    const { user, declaration, fileInput } = await reviewedForm();
    if (changed === "PDF") {
      fireEvent.change(fileInput, {
        target: {
          files: [
            new File(["different fictional PDF"], "Fictional-replacement.pdf", {
              type: "application/pdf",
            }),
          ],
        },
      });
      await screen.findByText("Fictional-replacement.pdf");
    } else if (changed === "agreement")
      await user.click(
        screen.getByRole("checkbox", {
          name: /Fictional reviewed agreement B/,
        }),
      );
    else {
      const [label, value] = {
        number: ["Invoice number", "FICTIONAL-REVIEW-002"],
        "invoice date": ["Invoice date", "2001-01-02"],
        "due date": ["Due on", "2001-02-02"],
        total: ["Recorded invoice total", "200.04"],
      }[changed];
      const field = screen.getByLabelText(label);
      await user.clear(field);
      await user.type(field, value);
    }
    expect(declaration).not.toBeChecked();
    const save = screen.getByRole("button", { name: "Record invoice" });
    expect(save).toBeDisabled();
    // The mutation must enforce the binding even if a submit event bypasses
    // the disabled button; button state alone is insufficient evidence.
    fireEvent.submit(save.closest("form")!);
    await screen.findByText(i18n.t("invalid", { ns: "accounting" }));
    expect(rpc).not.toHaveBeenCalled();
    await user.click(declaration);
    expect(save).toBeEnabled();
    await user.click(save);
    await waitFor(() =>
      expect(rpc).toHaveBeenCalledWith(
        "register_customer_invoice",
        expect.any(Object),
      ),
    );
  },
);

it("requires a fresh declaration when the authoritative write rejects a stale selected agreement", async () => {
  const { user, declaration } = await reviewedForm();
  rpc.mockImplementation((name: string) => {
    if (name === "register_customer_invoice")
      return Promise.resolve({
        data: null,
        error: { code: "PT409", message: "customer_staffing_already_billed" },
      });
    if (name === "accounting_customer_claims_page")
      return {
        abortSignal: async () => ({ data: agreementPage([]), error: null }),
      };
    throw new Error(`Unexpected fixture RPC ${name}`);
  });
  const save = screen.getByRole("button", { name: "Record invoice" });
  await user.click(save);
  await screen.findByText(
    "A customer invoice has already been recorded for this assignment.",
  );
  expect(declaration).not.toBeChecked();
  expect(save).toBeDisabled();
  expect(
    screen.queryByText("Operation confirmed by the server."),
  ).not.toBeInTheDocument();
});

it("preserves reviewed drafts and the same request key across language/token refresh and unchanged response-loss retries", async () => {
  const { user, declaration, rerender } = await reviewedForm();
  await user.click(screen.getByRole("button", { name: "Record invoice" }));
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(1));
  const original = rpc.mock.calls[0][1];
  await act(async () => {
    auth.session.access_token = "fictional-refreshed";
    rerender();
    await i18n.changeLanguage("de");
  });
  expect(declaration).toBeChecked();
  expect(screen.getByLabelText("Rechnungsnummer")).toHaveValue(
    "FICTIONAL-REVIEW-001",
  );
  expect(screen.getByText("Fictional-original.pdf")).toBeVisible();
  const retry = screen.getByRole("button", { name: "Rechnung dokumentieren" });
  await waitFor(() => expect(retry).toBeEnabled());
  await user.click(retry);
  await waitFor(() => expect(rpc).toHaveBeenCalledTimes(2));
  expect(rpc.mock.calls[1][1]).toEqual(original);
});

it("loads more agreements and keeps the selected claim across server searches", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  const { client } = show(true);
  const externalClaim = {
    ...reviewClaims[1],
    organisation_id: "a6000000-0000-4000-8000-000000000099",
    organisation_name: "Another fictional company",
  };
  client.setQueryData([...accountingKeys.customerClaims("teacher"), ""], {
    pages: [agreementPage([reviewClaims[0]], true)],
    pageParams: [null],
  });
  rpc.mockImplementation((name: string, args: { p_search: string }) => {
    if (name !== "accounting_customer_claims_page")
      throw new Error(`Unexpected fixture RPC ${name}`);
    const match =
      args.p_search === "" || args.p_search === "Another fictional company";
    return {
      abortSignal: async () => ({
        data: agreementPage(match ? [externalClaim] : []),
        error: null,
      }),
    };
  });
  await user.click(
    screen.getByRole("button", {
      name: "Record an external invoice to a company",
    }),
  );
  const first = screen.getByRole("checkbox", {
    name: /Fictional reviewed agreement A/,
  });
  await user.click(first);
  await user.click(
    screen.getByRole("button", { name: "Load more agreements" }),
  );
  const second = await screen.findByRole("checkbox", {
    name: /Fictional reviewed agreement B/,
  });
  expect(second).toBeDisabled();
  expect(rpc).toHaveBeenCalledWith("accounting_customer_claims_page", {
    p_search: "",
    p_before_at: acceptedAt,
    p_before_id: reviewClaims[0].claim_id,
    p_limit: 40,
  });
  const search = screen.getByRole("searchbox", {
    name: "Search agreements by assignment or company",
  });
  await user.type(search, "Another fictional company{Enter}");
  await waitFor(() => {
    expect(rpc).toHaveBeenCalledWith("accounting_customer_claims_page", {
      p_search: "Another fictional company",
      p_before_at: null,
      p_before_id: null,
      p_limit: 40,
    });
  });
  expect(
    screen.getByRole("checkbox", { name: /Fictional reviewed agreement A/ }),
  ).toBeChecked();
  expect(
    await screen.findByRole("checkbox", {
      name: /Fictional reviewed agreement B/,
    }),
  ).toBeDisabled();
  expect(screen.getByText(/One agreement selected/)).toBeVisible();
  expect(rpc).not.toHaveBeenCalledWith(
    "register_customer_invoice",
    expect.anything(),
  );
});

it("opens an overdue customer invoice directly with its PDF and payment workflow", async () => {
  const user = userEvent.setup();
  const { id, document_id, document_version_id } = pagedInvoice;
  const number = "FICT-OVERDUE-EXACT";
  let recorded = false;
  rpc.mockImplementation((name: string) => {
    if (name === "accounting_customer_settlement")
      return {
        abortSignal: async () => ({
          error: null,
          data: {
            invoice_id: id,
            invoice_number: number,
            invoice_pdf: { document_id, document_version_id },
            currency: "EUR",
            can_manage: true,
            original_total: "100.00",
            credit_total: "0.00",
            net_total: "100.00",
            received_total: recorded ? "20.00" : "0.00",
            refunded_total: "0.00",
            retained_total: recorded ? "20.00" : "0.00",
            outstanding_total: recorded ? "80.00" : "100.00",
            refund_due_total: "0.00",
            status: recorded ? "partially_paid" : "open",
            credit_applications: [],
            refunds: [],
            payments: [],
          },
        }),
      };
    if (
      name === "accounting_customer_credit_notes" ||
      name === "accounting_invoices"
    )
      return {
        abortSignal: async () => ({
          data: { items: [], has_more: false },
          error: null,
        }),
      };
    if (name === "record_customer_invoice_payment") {
      recorded = true;
      return Promise.resolve({ data: { id }, error: null });
    }
    throw new Error(`Unexpected fixture RPC ${name}`);
  });
  const { client } = show(
    true,
    false,
    false,
    false,
    `/admin/finance/accounting?customerInvoice=${id.toUpperCase()}`,
  );
  const report = analyticsReportQuery("teacher", "staff", null, {
    from: "2001-02-01",
    through: "2001-02-28",
  }).queryKey;
  client.setQueryData(report, {
    time_zone: "Europe/Berlin",
    can_model_pipeline: false,
    months: [],
  });
  const balance = screen.getByRole("dialog", { name: "Unternehmenssaldo" });
  expect(
    await within(balance).findByRole("heading", { name: number }),
  ).toBeVisible();
  expect(
    rpc.mock.calls.filter(([name]) => name === "accounting_invoices"),
  ).toHaveLength(0);
  await user.click(
    within(balance).getByRole("button", {
      name: "Geprüfte Rechnungs-PDF herunterladen",
    }),
  );
  expect(download).toHaveBeenCalledWith(
    document_id,
    `${number}.pdf`,
    document_version_id,
  );
  await user.click(
    within(balance).getByRole("button", { name: "Zahlung dokumentieren" }),
  );
  const payment = screen.getByRole("dialog", { name: "Zahlung dokumentieren" });
  expect(await within(payment).findByText(number)).toBeVisible();
  const amount = within(payment).getByLabelText("Betrag (z. B. 100.01)");
  await user.click(
    within(payment).getByRole("button", { name: "Offenen Betrag übernehmen" }),
  );
  expect(amount).toHaveValue("100.00");
  await user.clear(amount);
  await user.type(amount, "20");
  fireEvent.change(
    within(payment).getByLabelText("Tatsächlicher Zahlungszeitpunkt (UTC)"),
    {
      target: { value: "2001-02-04T12:00" },
    },
  );
  await user.type(
    within(payment).getByLabelText("Zahlungsreferenz"),
    "Fictional bank memo",
  );
  await user.click(
    within(payment).getByRole("button", { name: "Zahlung erfassen" }),
  );
  const updated = await screen.findByRole("dialog", {
    name: "Unternehmenssaldo",
  });
  expect(await within(updated).findByText("80.00 EUR")).toBeVisible();
  expect(client.getQueryState(report)?.isInvalidated).toBe(true);
  expect(rpc).toHaveBeenCalledWith(
    "record_customer_invoice_payment",
    expect.objectContaining({
      p_invoice_id: id,
      p_amount: "20.00",
      p_reference: "Fictional bank memo",
    }),
  );
  expect(
    rpc.mock.calls.filter(([name]) => name === "accounting_invoices"),
  ).toHaveLength(0);
  await user.click(within(updated).getByRole("button", { name: "Schließen" }));
  await waitFor(() =>
    expect(rpc).toHaveBeenCalledWith(
      "accounting_invoices",
      expect.objectContaining({ p_source: "customer" }),
    ),
  );
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("corrects a payment from the fresh invoice history and closes on the confirmed receipt", async () => {
  await i18n.changeLanguage("en");
  const user = userEvent.setup();
  const { client } = show(true);
  const payment = {
    id: "c1726d7f-2828-45b0-aadc-d7b034bbb757",
    amount: "20.00",
    currency: "EUR",
    paid_at: "2001-02-04T12:00:00Z",
    reference: "Fictional payment from the live journal",
    voided_at: null,
    void_reason: null,
    reverses_id: null,
  };
  const reversed = {
    ...payment,
    id: "c1726d7f-2828-45b0-aadc-d7b034bbb758",
    reference: "Fictional previously corrected payment",
  };
  const reversal = {
    ...payment,
    id: "c1726d7f-2828-45b0-aadc-d7b034bbb759",
    reference: "Fictional older correction",
    reverses_id: reversed.id,
  };
  const invoice = {
    ...pagedInvoice,
    kind: "customer_invoice",
    status: "partially_paid",
    paid_total: "20.00",
    outstanding_total: "80.00",
    payments: [{ ...payment, reference: "Fictional stale list reference" }],
  };
  client.setQueryData(accountingKeys.invoices("teacher", "customer"), {
    pages: [{ items: [invoice], has_more: false }],
    pageParams: [null],
  });
  client.setQueryData([...accountingKeys.all("teacher"), "access"], {
    can_export_all_lecturers: true,
    can_manage_customer_invoices: true,
    can_export_customer: true,
  });
  let confirmWrite!: () => void;
  let finishRefresh!: () => void;
  rpc.mockImplementation((name: string) => {
    if (name === "accounting_customer_settlement") {
      return {
        abortSignal: () =>
          Promise.resolve({
            error: null,
            data: {
              invoice_id: invoice.id,
              currency: "EUR",
              can_manage: true,
              original_total: "100.00",
              credit_total: "0.00",
              net_total: "100.00",
              received_total: "20.00",
              refunded_total: "0.00",
              retained_total: "20.00",
              outstanding_total: "80.00",
              refund_due_total: "0.00",
              status: "partially_paid",
              credit_applications: [],
              refunds: [],
              payments: [reversed, reversal, payment],
            },
          }),
      };
    }
    if (name === "reverse_customer_invoice_payment") {
      return new Promise((resolve) => {
        confirmWrite = () =>
          resolve({ data: { id: reversal.id }, error: null });
      });
    }
    if (name === "accounting_invoices") {
      return {
        abortSignal: () =>
          new Promise((resolve) => {
            finishRefresh = () =>
              resolve({
                data: { items: [invoice], has_more: false },
                error: null,
              });
          }),
      };
    }
    throw new Error(`Unexpected fixture RPC ${name}`);
  });
  await screen.findByRole("option", { name: "All lecturer invoices" });
  expect(screen.getByLabelText("Invoice source")).toHaveValue("customer");
  await user.click(
    await screen.findByRole("button", { name: "Record payment" }),
  );
  const dialog = screen.getByRole("dialog", { name: "Record payment" });
  expect(await within(dialog).findByText(/live journal/)).toBeVisible();
  expect(
    within(dialog).queryByText(/stale list reference/),
  ).not.toBeInTheDocument();
  expect(
    within(dialog).getByText(/previously corrected payment/),
  ).toBeVisible();
  await user.click(
    within(dialog).getByRole("button", { name: "Correct a payment entry" }),
  );
  expect(
    within(dialog).getByLabelText("Payment correction explanation"),
  ).toHaveFocus();
  const confirmation = within(dialog).getByRole("button", {
    name: "Record reversal",
  });
  expect(confirmation).toBeDisabled();
  await user.type(
    within(dialog).getByLabelText("Payment correction explanation"),
    "Fictional recorded twice in error",
  );
  await user.click(confirmation);
  await waitFor(() => {
    expect(rpc).toHaveBeenCalledWith(
      "reverse_customer_invoice_payment",
      expect.objectContaining({
        p_invoice_id: invoice.id,
        p_payment_id: payment.id,
        p_reason: "Fictional recorded twice in error",
      }),
    );
  });
  expect(within(dialog).getByRole("button", { name: "Close" })).toBeDisabled();
  await act(async () => confirmWrite());
  await waitFor(() => expect(dialog).not.toBeInTheDocument());
  expect(screen.getByText("Operation confirmed by the server.")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith(
    "accounting_invoices",
    expect.objectContaining({ p_source: "customer" }),
  );
  expect(rpc).not.toHaveBeenCalledWith("accounting_access");
  expect(rpc).not.toHaveBeenCalledWith("accounting_customer_claims");
  await act(async () => finishRefresh());
  rpc.mockReset();
});

it("accepts a decimal comma while sending canonical exact invoice amounts", async () => {
  const { user, declaration } = await reviewedForm();
  const amount = screen.getByLabelText("Recorded invoice total");
  await user.clear(amount);
  await user.type(amount, "200,03");
  expect(declaration).not.toBeChecked();
  await user.click(declaration);
  await user.click(screen.getByRole("button", { name: "Record invoice" }));
  await waitFor(() => {
    expect(rpc).toHaveBeenCalledWith(
      "register_customer_invoice",
      expect.objectContaining({
        p_payload: expect.objectContaining({ total_amount: "200.03" }),
      }),
    );
  });
});
