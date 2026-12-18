/** Component regression for company selection, verified PDF and explicit review decisions. */
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../lib/i18n";
import { CompanyInvoiceReviewPage } from "./company-invoice-intake";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  getSession: vi.fn(),
  saveBlob: vi.fn(),
  downloadDocument: vi.fn(),
  header: vi.fn(),
  session: {
    user: { id: "00000000-0000-4000-8000-000000000001" },
    access_token: "fictional-company-authorization",
  },
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: fake.rpc,
    from: fake.from,
    auth: { getSession: fake.getSession },
  }),
}));
vi.mock("../../lib/blob-download", () => ({ saveBlob: fake.saveBlob }));
vi.mock("../files/api", () => ({
  downloadDocument: fake.downloadDocument,
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: fake.session }),
}));

const company = "00000000-0000-4000-8000-000000000002";
const claim = "00000000-0000-4000-8000-000000000004";
const job = "00000000-0000-4000-8000-000000000005";
const documentId = "00000000-0000-4000-8000-000000000006";
const versionId = "00000000-0000-4000-8000-000000000007";
const request = "00000000-0000-4000-8000-000000000008";
const invoice = "00000000-0000-4000-8000-000000000009";
const row = {
  id: request,
  organisation_id: company,
  organisation_name: "Fictional employer",
  number: "INV-1",
  issued_on: "2027-01-05",
  due_on: "2027-02-05",
  currency: "EUR",
  total_amount: "120.00",
  accepted_amount: "100.00",
  difference_reason: "Fictional agreed copy difference",
  review_reason: null,
  document_id: documentId,
  document_version_id: versionId,
  pdf_name: "original.pdf",
  status: "pending",
  version: 3,
  submitted_at: "2027-01-05T07:00:00+00:00",
  reviewed_at: null,
  invoice_id: null,
  agreements: [
    {
      claim_id: claim,
      job_id: job,
      title: "Confirmed course",
      accepted_charge: "100.00",
    },
  ],
};

function binding(data: unknown, error: unknown = null, status = 200) {
  const query = Object.assign(Promise.resolve({ data, error, status }), {
    select: () => query,
    eq: () => query,
    is: () => query,
    in: () => query,
    abortSignal: () => query,
    setHeader: (name: string, value: string) => {
      fake.header(name, value);
      return query;
    },
  });
  return query;
}

const intakePage = (items: unknown[]) => binding({ items, next_cursor: null });

beforeEach(async () => {
  vi.clearAllMocks();
  await i18n.changeLanguage("en");
  fake.getSession.mockResolvedValue({
    data: { session: fake.session },
    error: null,
  });
  fake.from.mockImplementation(() => binding([{ organisation_id: company }]));
  fake.downloadDocument.mockResolvedValue(
    new Blob(["fictional PDF bytes"], { type: "application/pdf" }),
  );
});
afterEach(async () => {
  cleanup();
  await i18n.changeLanguage("de");
});

function renderWorkflow() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <CompanyInvoiceReviewPage />
    </QueryClientProvider>,
  );
  return client;
}

it("lets narrow management download the pinned PDF and approve the reviewed amount with a reason", async () => {
  const user = userEvent.setup();
  let pending = true;
  fake.rpc.mockImplementation((name: string) => {
    if (name === "accounting_access")
      return binding({
        can_review_company_invoice_intakes: true,
        can_manage_customer_invoices: false,
      });
    if (name === "review_company_invoice_intake") {
      pending = false;
      return binding({
        ...row,
        status: "approved",
        invoice_id: invoice,
        version: 4,
      });
    }
    return intakePage(pending ? [row] : []);
  });
  renderWorkflow();
  await user.click(
    await screen.findByRole("button", { name: "Review invoice INV-1" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByText("original.pdf")).toBeVisible();
  expect(fake.downloadDocument).not.toHaveBeenCalled();
  await user.click(
    dialog.getByRole("button", { name: "Download invoice PDF" }),
  );
  await waitFor(() =>
    expect(fake.saveBlob).toHaveBeenCalledWith(
      expect.any(Blob),
      "original.pdf",
    ),
  );
  expect(fake.downloadDocument).toHaveBeenCalledWith(
    documentId,
    versionId,
    undefined,
    fake.session,
  );
  const approve = dialog.getByRole("button", { name: "Approve invoice" });
  expect(approve).toBeDisabled();
  await user.click(
    dialog.getByRole("checkbox", {
      name: "I checked the PDF against the invoice details.",
    }),
  );
  expect(approve).toBeDisabled();
  await user.type(
    dialog.getByLabelText("Explanation"),
    "The PDF matches the instructed amount.",
  );
  await user.click(approve);
  expect(
    await screen.findByText("The approved invoice was recorded in Accounting."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith("review_company_invoice_intake", {
    p_intake_id: request,
    p_expected_version: 3,
    p_action: "approve",
    p_reason: "The PDF matches the instructed amount.",
    p_request_id: expect.any(String),
  });
  expect(fake.rpc).toHaveBeenCalledWith("company_invoice_intakes", {
    p_organisation_id: null,
    p_status: "pending",
    p_before_submitted_at: null,
    p_before_id: null,
  });
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "company_invoice_intakes"),
  ).toHaveLength(1);
  expect(
    screen.queryByRole("button", { name: "Review invoice INV-1" }),
  ).not.toBeInTheDocument();
  expect(
    fake.rpc.mock.calls.some(([name]) => name === "accounting_invoices"),
  ).toBe(false);
});

it.each([
  { view: "pending", keepRejected: false },
  { view: "", keepRejected: true },
])(
  "shows the committed rejection in the $view queue and keeps its continuation",
  async ({ view, keepRejected }) => {
    const older = { ...row, id: invoice, number: "INV-OLDER" };
    let pageReads = 0;
    fake.rpc.mockImplementation(
      (name: string, args?: { p_before_id?: string | null }) => {
        if (name === "accounting_access")
          return binding({ can_review_company_invoice_intakes: true });
        if (name === "review_company_invoice_intake")
          return binding({
            ...row,
            status: "rejected",
            version: 4,
            review_reason: "This PDF does not match the invoice.",
            document_id: null,
            document_version_id: null,
            pdf_name: null,
          });
        pageReads += 1;
        return args?.p_before_id
          ? intakePage([older])
          : binding({
              items: [row],
              next_cursor: { submitted_at: row.submitted_at, id: row.id },
            });
      },
    );
    const user = userEvent.setup();
    renderWorkflow();
    const status = await screen.findByRole("combobox", {
      name: "Review status",
    });
    if (view === "") await user.selectOptions(status, view);
    const open = await screen.findByRole("button", {
      name: "Review invoice INV-1",
    });
    const before = pageReads;
    await user.click(open);
    const dialog = within(screen.getByRole("dialog"));
    await user.type(
      dialog.getByLabelText("Explanation", { exact: true }),
      "This PDF does not match the invoice.",
    );
    await user.click(dialog.getByRole("button", { name: "Reject submission" }));
    expect(
      await screen.findByText("The submission was rejected."),
    ).toBeVisible();
    expect(open).not.toBeInTheDocument();
    expect(pageReads).toBe(before);
    if (keepRejected) {
      expect(
        screen.getByText("This PDF does not match the invoice."),
      ).toBeVisible();
      expect(
        screen.queryByRole("button", { name: "Download invoice PDF" }),
      ).not.toBeInTheDocument();
    }
    await user.click(
      screen.getByRole("button", { name: "Load more submissions" }),
    );
    expect(
      await screen.findByRole("heading", { name: older.number }),
    ).toBeVisible();
    expect(pageReads).toBe(before + 1);
  },
);

it("does not fetch the queue when the server denies the narrower review capability", async () => {
  fake.rpc.mockImplementation(() =>
    binding({ can_review_company_invoice_intakes: false }),
  );
  renderWorkflow();
  expect(
    await screen.findByText("Your account cannot access invoice review."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledTimes(1);
  expect(fake.rpc).toHaveBeenCalledWith("accounting_access", undefined);
});

it("keeps paged invoice history scoped in the review view", async () => {
  let failures = 0;
  const older = { ...row, id: invoice, number: "INV-OLDER" };
  fake.rpc.mockImplementation(
    (name: string, args?: { p_before_id?: string | null }) => {
      if (name === "accounting_access")
        return binding({ can_review_company_invoice_intakes: true });
      if (!args?.p_before_id)
        return binding({
          items: [row],
          next_cursor: { submitted_at: row.submitted_at, id: row.id },
        });
      if (++failures === 1)
        return binding(null, { message: "Gateway unavailable" }, 503);
      return intakePage([older]);
    },
  );
  const user = userEvent.setup();
  renderWorkflow();
  await user.click(
    await screen.findByRole("button", { name: "Load more submissions" }),
  );
  expect(screen.getByRole("heading", { name: row.number })).toBeVisible();
  await user.click(
    await screen.findByRole("button", {
      name: "Retry loading more submissions",
    }),
  );
  const added = await screen.findByRole("heading", { name: older.number });
  expect(added).toBeVisible();
  await waitFor(() => expect(added).toHaveFocus());
  expect(screen.getByRole("heading", { name: row.number })).toBeVisible();
  expect(fake.rpc).toHaveBeenLastCalledWith("company_invoice_intakes", {
    p_organisation_id: null,
    p_status: "pending",
    p_before_submitted_at: row.submitted_at,
    p_before_id: row.id,
  });
});

it("hides prior invoice rows when reading a further page loses current authority", async () => {
  fake.rpc.mockImplementation(
    (name: string, args?: { p_before_id?: string | null }) => {
      if (name === "accounting_access")
        return binding({ can_review_company_invoice_intakes: true });
      return args?.p_before_id
        ? binding(null, { code: "42501" }, 403)
        : binding({
            items: [row],
            next_cursor: { submitted_at: row.submitted_at, id: row.id },
          });
    },
  );
  renderWorkflow();
  await userEvent.click(
    await screen.findByRole("button", { name: "Load more submissions" }),
  );
  await waitFor(() =>
    expect(screen.queryByRole("heading", { name: row.number })).toBeNull(),
  );
  expect(
    screen.queryByRole("button", { name: "Retry loading more submissions" }),
  ).toBeNull();
});

it("keeps loaded pages on ordinary close and refreshes the queue explicitly after a decision conflict", async () => {
  const older = { ...row, id: invoice, number: "INV-OLDER" };
  let firstPageReads = 0;
  let secondPageReads = 0;
  let conflict = false;
  fake.rpc.mockImplementation(
    (name: string, args?: { p_before_id?: string | null }) => {
      if (name === "accounting_access")
        return binding({ can_review_company_invoice_intakes: true });
      if (name === "review_company_invoice_intake") {
        conflict = true;
        return binding(null, { code: "PT409" }, 409);
      }
      if (args?.p_before_id) {
        secondPageReads += 1;
        return intakePage([older]);
      }
      firstPageReads += 1;
      return conflict
        ? intakePage([older])
        : binding({
            items: [row],
            next_cursor: { submitted_at: row.submitted_at, id: row.id },
          });
    },
  );
  const user = userEvent.setup();
  renderWorkflow();
  await user.click(
    await screen.findByRole("button", { name: "Load more submissions" }),
  );
  expect(
    await screen.findByRole("heading", { name: "INV-OLDER" }),
  ).toBeVisible();
  const open = screen.getByRole("button", { name: "Review invoice INV-1" });
  await user.click(open);
  await user.click(
    within(screen.getByRole("dialog")).getByRole("button", { name: "Close" }),
  );
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(firstPageReads).toBe(1);
  expect(secondPageReads).toBe(1);

  await user.click(open);
  const dialog = within(screen.getByRole("dialog"));
  await user.type(
    dialog.getByLabelText("Explanation"),
    "Wrong invoice attachment.",
  );
  await user.click(dialog.getByRole("button", { name: "Reject submission" }));
  const refresh = await dialog.findByRole("button", {
    name: "Refresh submissions",
  });
  expect(firstPageReads).toBe(1);
  await user.click(refresh);
  await waitFor(() => expect(open).not.toBeInTheDocument());
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(firstPageReads).toBe(2);
  expect(secondPageReads).toBe(1);
});

it.each([
  { update: "advances the revision", rows: [{ ...row, version: 4 }] },
  { update: "removes the pending invoice", rows: [] },
])("closes a captured review when a refresh $update", async ({ rows }) => {
  let queue = [row];
  fake.rpc.mockImplementation((name: string) =>
    name === "accounting_access"
      ? binding({ can_review_company_invoice_intakes: true })
      : intakePage(queue),
  );
  const client = renderWorkflow();
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Review invoice INV-1" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  await user.click(
    dialog.getByRole("checkbox", {
      name: "I checked the PDF against the invoice details.",
    }),
  );
  await user.type(
    dialog.getByLabelText("Explanation"),
    "The PDF matches the instructed amount.",
  );
  expect(dialog.getByRole("button", { name: "Approve invoice" })).toBeEnabled();

  queue = rows;
  await act(() =>
    client.invalidateQueries({
      predicate: (query) => query.queryKey.includes("review"),
    }),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The submission has changed.",
  );
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(
    fake.rpc.mock.calls.some(
      ([name]) => name === "review_company_invoice_intake",
    ),
  ).toBe(false);

  if (rows.length) {
    await user.click(
      screen.getByRole("button", { name: "Review invoice INV-1" }),
    );
    const refreshed = within(screen.getByRole("dialog"));
    expect(refreshed.getByLabelText("Explanation")).toHaveValue("");
    expect(
      refreshed.getByRole("button", { name: "Approve invoice" }),
    ).toBeDisabled();
  } else {
    expect(
      screen.queryByRole("button", { name: "Review invoice INV-1" }),
    ).not.toBeInTheDocument();
  }
});

it("keeps native account switches from authorizing a decision from the still-mounted dialog", async () => {
  const user = userEvent.setup();
  fake.rpc.mockImplementation((name: string) =>
    name === "accounting_access"
      ? binding({ can_review_company_invoice_intakes: true })
      : intakePage([row]),
  );
  renderWorkflow();
  await user.click(
    await screen.findByRole("button", { name: "Review invoice INV-1" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  await user.type(
    dialog.getByLabelText("Explanation"),
    "Wrong invoice attachment.",
  );
  fake.getSession.mockResolvedValue({
    data: {
      session: { ...fake.session, access_token: "changed-authentication" },
    },
    error: null,
  });
  await user.click(dialog.getByRole("button", { name: "Reject submission" }));
  expect(await dialog.findByRole("alert")).toHaveTextContent(
    "The decision could not be saved",
  );
  expect(
    fake.rpc.mock.calls.some(
      ([name]) => name === "review_company_invoice_intake",
    ),
  ).toBe(false);
});
