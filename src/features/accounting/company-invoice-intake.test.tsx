/** Component regression for company selection, verified PDF and explicit review decisions. */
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
import i18n from "../../lib/i18n";
import {
  CompanyInvoiceIntake,
  CompanyInvoiceReviewPage,
} from "./company-invoice-intake";

const fake = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  getSession: vi.fn(),
  saveBlob: vi.fn(),
  uploadDocument: vi.fn(),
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
  uploadDocument: fake.uploadDocument,
  downloadDocument: fake.downloadDocument,
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: fake.session }),
}));

const company = "00000000-0000-4000-8000-000000000002";
const unrelatedCompany = "00000000-0000-4000-8000-000000000003";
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
  fake.uploadDocument.mockResolvedValue({
    id: documentId,
    current_version_id: versionId,
    original_name: "original.pdf",
    status: "clean",
  });
  fake.downloadDocument.mockResolvedValue(
    new Blob(["fictional PDF bytes"], { type: "application/pdf" }),
  );
});
afterEach(async () => {
  cleanup();
  await i18n.changeLanguage("de");
});

function renderWorkflow(page: "company" | "review") {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      {page === "company" ? (
        <CompanyInvoiceIntake />
      ) : (
        <CompanyInvoiceReviewPage />
      )}
    </QueryClientProvider>,
  );
  return client;
}

it("uses only current company membership and stages a JSON invoice before submitting exact evidence and claims", async () => {
  const user = userEvent.setup();
  let submissions = 0;
  fake.rpc.mockImplementation((name: string) => {
    if (name === "organisation_directory")
      return binding([{ id: company, name: "Fictional employer" }]);
    if (name === "client_organisations")
      return binding([
        { id: company, name: "Fictional employer" },
        { id: unrelatedCompany, name: "An unrelated employer" },
      ]);
    if (name === "company_invoice_intake_candidates_page")
      return binding({
        items: [
          {
            claim_id: claim,
            job_id: job,
            currency: "EUR",
            title: "Confirmed course",
            accepted_charge: "100.00",
          },
        ],
        next_cursor: null,
        selected: [],
      });
    if (name === "submit_company_invoice_intake") {
      if (++submissions === 1)
        return binding(null, { message: "Response unavailable" }, 503);
      return binding({ ...row, total_amount: "100.00", difference_reason: "" });
    }
    return intakePage([]);
  });
  renderWorkflow("company");
  await user.click(
    await screen.findByRole("button", { name: "Submit an invoice for review" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.queryByText("An unrelated employer")).not.toBeInTheDocument();
  const proposal = new File(["fictional"], "invoice.json", {
    type: "application/json",
  });
  Object.defineProperty(proposal, "text", {
    value: async () =>
      JSON.stringify({
        schema_version: "luminovia.invoice-metadata/1",
        number: "INV-1",
        issued_on: "2027-01-05",
        due_on: "2027-02-05",
        total_amount: "100.00",
      }),
  });
  fireEvent.change(dialog.getByLabelText("Fill invoice details from JSON"), {
    target: { files: [proposal] },
  });
  await waitFor(() =>
    expect(dialog.getByLabelText("Invoice number")).toHaveValue("INV-1"),
  );
  fireEvent.change(dialog.getByLabelText("Due on"), {
    target: { value: "2027-01-04" },
  });
  expect(
    dialog.getByText("The invoice cannot be due before its issue date."),
  ).toBeVisible();
  fireEvent.change(dialog.getByLabelText("Due on"), {
    target: { value: "2027-02-05" },
  });
  const amount = dialog.getByLabelText("Recorded invoice total");
  await user.clear(amount);
  await user.type(amount, "1.000,00");
  expect(
    dialog.getByText("Enter a positive amount with up to two decimal places."),
  ).toBeVisible();
  await user.clear(amount);
  await user.type(amount, "100,0");
  await user.click(
    await dialog.findByRole("checkbox", { name: /Confirmed course/ }),
  );
  const pdf = new File(["%PDF-1.6 fictional"], "original.pdf", {
    type: "application/pdf",
  });
  await user.upload(dialog.getByLabelText("Invoice PDF"), pdf);
  expect(await dialog.findByText("original.pdf")).toBeVisible();
  const submit = dialog.getByRole("button", { name: "Submit invoice" });
  expect(submit).toBeDisabled();
  expect(
    fake.rpc.mock.calls.some(
      ([name]) => name === "submit_company_invoice_intake",
    ),
  ).toBe(false);
  const confirmation = dialog.getByRole("checkbox", { name: /I checked.*PDF/ });
  await user.click(confirmation);
  expect(submit).toBeEnabled();
  fake.uploadDocument.mockRejectedValueOnce(new Error("upload_failed"));
  await user.upload(
    dialog.getByLabelText("Invoice PDF"),
    new File(["A fictional file that failed validation"], "replacement.pdf", {
      type: "application/pdf",
    }),
  );
  const restore = await dialog.findByRole("button", {
    name: "Use the previous verified PDF",
  });
  expect(submit).toBeDisabled();
  await user.click(restore);
  expect(dialog.getByText("original.pdf")).toBeVisible();
  expect(confirmation).not.toBeChecked();
  expect(submit).toBeDisabled();
  await user.click(confirmation);
  await user.click(submit);
  expect(
    await dialog.findByText(
      "The submission could not be confirmed. Retry with the same details.",
    ),
  ).toBeVisible();
  expect(
    dialog.queryByRole("button", { name: "Refresh agreements" }),
  ).not.toBeInTheDocument();
  expect(confirmation).toBeChecked();
  expect(submit).toBeEnabled();
  await user.click(submit);
  expect(
    await screen.findByText("The invoice was submitted for review."),
  ).toBeVisible();
  const attempts = fake.rpc.mock.calls.filter(
    ([name]) => name === "submit_company_invoice_intake",
  );
  expect(attempts).toHaveLength(2);
  expect(attempts[1]).toEqual(attempts[0]);
  expect(fake.rpc).toHaveBeenCalledWith("submit_company_invoice_intake", {
    p_organisation_id: company,
    p_request_id: expect.any(String),
    p_payload: {
      claim_ids: [claim],
      number: "INV-1",
      issued_on: "2027-01-05",
      due_on: "2027-02-05",
      total_amount: "100.00",
      currency: "EUR",
      document_version_id: versionId,
      difference_reason: "",
    },
  });
  expect(fake.uploadDocument).toHaveBeenCalledWith(
    pdf,
    expect.objectContaining({
      expectedActor: fake.session.user.id,
      expectedSession: fake.session,
    }),
  );
  expect(fake.uploadDocument).toHaveBeenCalledTimes(2);
  expect(fake.header).toHaveBeenCalledWith(
    "Authorization",
    "Bearer fictional-company-authorization",
  );
  expect(
    fake.rpc.mock.calls.some(([name]) => name === "register_customer_invoice"),
  ).toBe(false);
});

it("recovers from a submission conflict by refreshing agreements in place", async () => {
  const first = {
    claim_id: claim,
    job_id: job,
    currency: "EUR",
    title: "Confirmed course",
    accepted_charge: "100.00",
  };
  const second = { ...first, claim_id: request, title: "Second course" };
  let candidates = [first, second];
  let submissions = 0;
  fake.rpc.mockImplementation(
    (name: string, args?: { p_search: string; p_selected_ids: string[] }) => {
      if (name === "organisation_directory")
        return binding([{ id: company, name: row.organisation_name }]);
      if (name === "client_organisations")
        return binding([{ id: company, name: row.organisation_name }]);
      if (name === "company_invoice_intake_candidates_page")
        return binding({
          items: candidates.filter(({ title }) =>
            title.toLowerCase().includes(args!.p_search),
          ),
          next_cursor: null,
          selected: candidates.filter(({ claim_id }) =>
            args!.p_selected_ids.includes(claim_id),
          ),
        });
      if (name === "submit_company_invoice_intake") {
        if (++submissions === 1) {
          candidates = [first];
          return binding(
            null,
            { code: "PT409", message: "Fictional unavailable agreement" },
            409,
          );
        }
        return binding(row);
      }
      return intakePage([]);
    },
  );
  renderWorkflow("company");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Submit an invoice for review" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  await user.type(dialog.getByLabelText("Invoice number"), "INV-1");
  fireEvent.change(dialog.getByLabelText("Invoice date"), {
    target: { value: "2027-01-05" },
  });
  fireEvent.change(dialog.getByLabelText("Due on"), {
    target: { value: "2027-02-05" },
  });
  await user.type(dialog.getByLabelText("Recorded invoice total"), "100");

  const search = dialog.getByRole("searchbox", { name: "Find agreements" });
  await user.type(search, "non-existent course");
  expect(
    await dialog.findByText("No agreements match the search."),
  ).toBeVisible();
  await user.clear(search);
  await user.click(
    await dialog.findByRole("checkbox", { name: /Confirmed course/ }),
  );
  await user.type(search, "second");
  expect(
    dialog.getByRole("checkbox", { name: /Confirmed course/ }),
  ).toBeChecked();
  await user.click(
    await dialog.findByRole("checkbox", { name: /Second course/ }),
  );
  expect(
    dialog.getByText(/Explain the difference from the agreed amount/),
  ).toBeVisible();
  await user.type(
    dialog.getByLabelText("Explanation of a difference"),
    "Only the first course is on the invoice.",
  );
  await user.upload(
    dialog.getByLabelText("Invoice PDF"),
    new File(["%PDF-1.6 fictional"], "original.pdf", {
      type: "application/pdf",
    }),
  );
  expect(await dialog.findByText("original.pdf")).toBeVisible();

  const confirmation = dialog.getByRole("checkbox", { name: /I checked.*PDF/ });
  const submit = dialog.getByRole("button", { name: "Submit invoice" });
  await user.click(confirmation);
  await user.click(submit);
  const refresh = await dialog.findByRole("button", {
    name: "Refresh agreements",
  });
  expect(submit).toBeDisabled();
  expect(confirmation).not.toBeChecked();
  expect(submissions).toBe(1);
  await user.click(refresh);
  const remove = await dialog.findByRole("button", {
    name: "Remove unavailable agreements",
  });
  expect(submit).toBeDisabled();
  await user.click(remove);
  expect(dialog.getByLabelText("Invoice number")).toHaveValue("INV-1");
  expect(dialog.getByLabelText("Due on")).toHaveValue("2027-02-05");
  expect(dialog.getByLabelText("Recorded invoice total")).toHaveValue("100");
  expect(dialog.getByText("original.pdf")).toBeVisible();
  expect(confirmation).not.toBeChecked();
  await user.click(confirmation);
  await user.click(submit);
  expect(
    await screen.findByText("The invoice was submitted for review."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith(
    "submit_company_invoice_intake",
    expect.objectContaining({
      p_payload: expect.objectContaining({
        claim_ids: [claim],
        document_version_id: versionId,
        total_amount: "100.00",
      }),
    }),
  );
  expect(fake.uploadDocument).toHaveBeenCalledTimes(1);
  expect(submissions).toBe(2);
});

it("pages company agreements with the exact cursor and retains a selection while searching", async () => {
  const recent = { ...row.agreements[0], currency: "EUR" };
  const older = { ...recent, claim_id: request, title: "An older course" };
  const cursor = { accepted_at: row.submitted_at, claim_id: recent.claim_id };
  fake.rpc.mockImplementation(
    (name: string, args?: { p_search: string; p_before_id: string | null }) => {
      if (name === "organisation_directory")
        return binding([{ id: company, name: row.organisation_name }]);
      if (name === "client_organisations")
        return binding([{ id: company, name: row.organisation_name }]);
      if (name === "company_invoice_intake_candidates_page")
        return binding({
          items: [args!.p_before_id || args!.p_search ? older : recent],
          next_cursor: args!.p_before_id || args!.p_search ? null : cursor,
          selected: [],
        });
      return intakePage([]);
    },
  );

  renderWorkflow("company");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Submit an invoice for review" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  await user.click(
    await dialog.findByRole("checkbox", { name: /Confirmed course/ }),
  );
  await user.click(
    dialog.getByRole("button", { name: "Load more agreements" }),
  );
  expect(await dialog.findByText(older.title)).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledWith(
    "company_invoice_intake_candidates_page",
    {
      p_organisation_id: company,
      p_search: "",
      p_before_at: cursor.accepted_at,
      p_before_id: cursor.claim_id,
      p_selected_ids: [],
    },
  );
  await user.type(
    dialog.getByRole("searchbox", { name: "Find agreements" }),
    "older",
  );
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "company_invoice_intake_candidates_page",
      {
        p_organisation_id: company,
        p_search: "older",
        p_before_at: null,
        p_before_id: null,
        p_selected_ids: [],
      },
    ),
  );
  expect(
    dialog.getByRole("checkbox", { name: /Confirmed course/ }),
  ).toBeChecked();
  expect(await dialog.findByText(older.title)).toBeVisible();
});

it("hides prior company names and rows when a membership refresh is denied", async () => {
  let denied = false;
  fake.from.mockImplementation(() =>
    binding([
      { organisation_id: company },
      { organisation_id: unrelatedCompany },
    ]),
  );
  fake.rpc.mockImplementation((name: string) =>
    name === "organisation_directory"
      ? denied
        ? binding(null, { code: "42501" })
        : binding([
            { id: company, name: "Fictional employer" },
            { id: unrelatedCompany, name: "Another fictional employer" },
          ])
      : name === "client_organisations"
        ? binding([
            { id: company, name: "Fictional employer" },
            { id: unrelatedCompany, name: "Another fictional employer" },
          ])
        : intakePage([row]),
  );
  const client = renderWorkflow("company");
  const user = userEvent.setup();
  const selector = await screen.findByRole("combobox", { name: "Company" });
  expect(
    within(selector).getByRole("option", {
      name: "Another fictional employer",
    }),
  ).toBeVisible();
  await user.selectOptions(selector, company);
  expect(await screen.findByText(row.number)).toBeVisible();

  denied = true;
  fake.from.mockImplementation(() => binding(null, { code: "42501" }));
  await act(() =>
    client.invalidateQueries({
      predicate: (query) => query.queryKey.includes("memberships"),
    }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("combobox", { name: "Company" }),
    ).not.toBeInTheDocument(),
  );
  expect(
    screen.queryByText("Another fictional employer"),
  ).not.toBeInTheDocument();
  expect(screen.queryByText(row.number)).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Submit an invoice for review" }),
  ).not.toBeInTheDocument();
});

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
  renderWorkflow("review");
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
    renderWorkflow("review");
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
  renderWorkflow("review");
  expect(
    await screen.findByText("Your account cannot access invoice review."),
  ).toBeVisible();
  expect(fake.rpc).toHaveBeenCalledTimes(1);
  expect(fake.rpc).toHaveBeenCalledWith("accounting_access", undefined);
});

it.each(["company", "review"] as const)(
  "keeps paged invoice history scoped in the %s view",
  async (view) => {
    let failures = 0;
    const older = { ...row, id: invoice, number: "INV-OLDER" };
    fake.rpc.mockImplementation(
      (name: string, args?: { p_before_id?: string | null }) => {
        if (name === "organisation_directory")
          return binding([{ id: company, name: row.organisation_name }]);
        if (name === "client_organisations")
          return binding([{ id: company, name: row.organisation_name }]);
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
    renderWorkflow(view);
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
      p_organisation_id: view === "company" ? company : null,
      p_status: view === "review" ? "pending" : null,
      p_before_submitted_at: row.submitted_at,
      p_before_id: row.id,
    });
  },
);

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
  renderWorkflow("review");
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
  renderWorkflow("review");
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
  const client = renderWorkflow("review");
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
  renderWorkflow("review");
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
