/** Exercise company choice, explicit pricing and pending submission through the normal portal dialog. */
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
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { DateTime } from "luxon";
import i18n from "../../lib/i18n";
import { internalLmsAvailabilityKey } from "../learning/platform-lms-access";
import { ClientPortalPage } from "./client-portal";
import { commissionKeys, type ClientRequest } from "./commission-api";

const mock = vi.hoisted(() => ({
  rpc: vi.fn(),
  from: vi.fn(),
  setHeader: vi.fn(),
  auth: { getSession: vi.fn() },
  session: {
    access_token: "fictional-requester-token",
    user: { id: "requester" },
  },
}));
vi.mock("../../lib/supabase", () => ({ db: () => mock }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: mock.session }),
}));
// The surrounding portal sections have independent data owners and tests.
vi.mock("../operations/company-contract-trigger", () => ({
  CompanyContracts: () => null,
}));
vi.mock("../operations/company-dispatch-settings", async (importOriginal) => {
  const { CompanyDispatchEditor } =
    await importOriginal<
      typeof import("../operations/company-dispatch-settings")
    >();
  return { CompanyDispatchEditor, CompanyDispatchSettings: () => null };
});
vi.mock("../operations/company-lecturer-blocks", () => ({
  CompanyLecturerBlocks: () => null,
}));
vi.mock("../operations/company-lecturers", () => ({
  CompanyLecturers: () => null,
}));
vi.mock("../operations/company-integrations", () => ({
  CompanyIntegrationPicker: () => null,
}));
vi.mock("../deletions/deletions", () => ({
  CompanyJobDeletions: () => null,
}));
const companies = [
  { id: "4c022cca-fe1a-4472-b4b2-fad7408cb5a2", name: "Fiktive Akademie" },
  { id: "622e5b34-4ed1-420b-be28-530be8e9fdb9", name: "Fiktives Lernteam" },
];
const createdRequestId = "1b21da2f-8412-4c02-9494-83d6480fbd22";
let queryClient: QueryClient;

function response(data: unknown, error: { code: string } | null = null) {
  const result = Promise.resolve(data).then((value) => ({
    data: value,
    error,
  }));
  const request = Object.assign(result, {
    abortSignal: () => request,
    setHeader: (name: string, value: string) => {
      mock.setHeader(name, value);
      return request;
    },
  });
  return request;
}

/** Use the fluent monthly transport so scoped chart tests exercise its real query builder. */
function spendingResponse(data: unknown, error?: { code: string }) {
  const request = Object.assign(response(data, error), {
    order: () => request,
    range: () => request,
  });
  return request;
}

beforeEach(async () => {
  await i18n.changeLanguage("de");
  mock.setHeader.mockReset();
  mock.auth.getSession
    .mockReset()
    .mockResolvedValue({ data: { session: mock.session }, error: null });
  mock.from.mockReset().mockImplementation((relation) => ({
    select: () => ({
      eq: () => ({
        maybeSingle: () => response({ time_zone: "Europe/Berlin" }),
      }),
      order: () => response(relation === "topics" ? [] : null),
    }),
  }));
  mock.rpc.mockReset().mockImplementation((name: string, args) => {
    switch (name) {
      case "commission_access":
        return response({ can_request: true, can_manage_gross: false });
      case "client_organisations":
        return response(companies);
      case "company_monthly_spending_window":
        return spendingResponse([]);
      case "installation_capabilities":
        return response({ edition: "internal", lms_available: true });
      case "company_lms_activation":
        return response({
          entitled: false,
          active: false,
          delegated: false,
          can_delegate: false,
          version: 0,
        });
      case "company_participant_access":
        return response({
          organisation_id: args.p_organisation_id,
          standard_enabled: true,
        });
      case "company_lecturer_roster":
        return response({
          members: [{ id: "lecturer", display_name: "Testperson" }],
        });
      case "create_client_request_with_brief":
        return response(createdRequestId);
      default:
        return response([]);
    }
  });
  queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
});

afterEach(() => {
  cleanup();
  queryClient.clear();
});

function openPortal(path = "/client") {
  render(
    <QueryClientProvider client={queryClient}>
      <MemoryRouter initialEntries={[path]}>
        <ClientPortalPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const participantReads = () =>
  mock.rpc.mock.calls.filter(([name]) =>
    ["company_participant_access", "company_participants"].includes(name),
  );

it("loads the roster only after opening participant tools and choosing a company", async () => {
  const user = userEvent.setup();
  openPortal();
  await screen.findByRole("heading", { name: `LMS für ${companies[0].name}` });
  expect(participantReads()).toEqual([]);

  const trigger = await screen.findByText("Teilnehmende verwalten", {
    selector: "summary",
  });
  const tools = within(trigger.closest("details")!);
  await user.click(trigger);
  const company = await tools.findByRole("combobox", { name: "Organisation" });
  expect(participantReads()).toEqual([]);

  await user.selectOptions(company, companies[1].id);
  expect(
    await tools.findByRole("heading", { name: "Teilnehmende" }),
  ).toBeVisible();
  expect(participantReads()).toEqual([
    ["company_participant_access", { p_organisation_id: companies[1].id }],
    ["company_participants", { p_organisation_id: companies[1].id }],
  ]);

  const connection = vi.spyOn(navigator, "onLine", "get");
  try {
    connection.mockReturnValue(false);
    fireEvent(window, new Event("offline"));
    expect(company).toHaveValue(companies[1].id);
    expect(tools.queryByRole("heading", { name: "Teilnehmende" })).toBeNull();

    connection.mockReturnValue(true);
    fireEvent(window, new Event("online"));
    expect(company).toHaveValue(companies[1].id);
    expect(
      await tools.findByRole("heading", { name: "Teilnehmende" }),
    ).toBeVisible();
  } finally {
    connection.mockRestore();
  }
});

it("does not offer or load participant tools with platform LMS disabled", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  mock.rpc.mockImplementation((name, args) => {
    if (name === "installation_capabilities")
      return response({ edition: "internal", lms_available: false });
    if (name === "company_participant_access")
      return response({
        organisation_id: args.p_organisation_id,
        standard_enabled: false,
      });
    return defaults(name, args);
  });
  openPortal();
  await screen.findByRole("region", { name: "Kursanfragen" });
  await waitFor(() =>
    expect(queryClient.getQueryData(internalLmsAvailabilityKey)).toBe(false),
  );
  expect(participantReads()).toEqual([]);
  await waitFor(() =>
    expect(
      screen.queryByText("Teilnehmende verwalten"),
    ).not.toBeInTheDocument(),
  );
});

const linkedEnquiry: ClientRequest = {
  id: "f6164ed8-b3c1-4092-8d15-fdfa5408a6de",
  organisation_id: companies[0].id,
  organisation_name: companies[0].name,
  title: "Anfrage mit verknüpftem Auftrag",
  description: "Fiktiver Kurs",
  delivery_type: "online",
  location: "Online",
  time_zone: "Europe/Berlin",
  gross_amount: 540,
  gross_total_amount: 540,
  currency: "EUR",
  rate_unit: "fixed_total",
  sessions: [],
  topic_ids: [],
  status: "published",
  job_id: "8f9db98a-734e-4023-9969-a41492410c78",
  assigned_lecturer_id: null,
  assigned_lecturer_name: null,
  created_at: "2040-01-03T08:00:00Z",
};

it.each([
  "/client?request=invalid",
  "/client?request=",
  `/client?request=${linkedEnquiry.id}&company=invalid`,
  `/client?request=${linkedEnquiry.id}&request=another`,
])(
  "shows a recovery action for an invalid exact enquiry link %s",
  async (path) => {
    const user = userEvent.setup();
    openPortal(path);
    expect(
      await screen.findByText("Die verlinkte Anfrage ist nicht verfügbar."),
    ).toBeVisible();
    expect(mock.rpc.mock.calls.map(([name]) => name)).toEqual([
      "commission_access",
    ]);
    expect(mock.from).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Kurs anfragen" }),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Alle Anfragen anzeigen" }),
    );
    expect(
      await screen.findByRole("heading", { name: "Kursanfragen" }),
    ).toBeVisible();
  },
);

it("keeps valid enquiry links exact and loads only that request", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  mock.rpc.mockImplementation((name: string, args: unknown) =>
    name === "client_requests"
      ? response([linkedEnquiry])
      : defaults(name, args),
  );
  openPortal(`/client?request=${linkedEnquiry.id}&company=${companies[0].id}`);
  expect(
    await screen.findByRole("heading", { name: linkedEnquiry.title }),
  ).toBeVisible();
  expect(screen.getByRole("link", { name: "Auftrag öffnen" })).toHaveAttribute(
    "href",
    `/jobs/${linkedEnquiry.job_id}`,
  );
  expect(mock.rpc.mock.calls).toEqual([
    ["commission_access"],
    [
      "client_requests",
      { p_organisation_id: companies[0].id, p_request_id: linkedEnquiry.id },
    ],
  ]);
  expect(mock.from).not.toHaveBeenCalled();
});

it("waits for pending enquiries before classifying other assignments and follows the selected company", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  let resolveEnquiries!: (rows: ClientRequest[]) => void;
  const enquiries = new Promise<ClientRequest[]>((resolve) => {
    resolveEnquiries = resolve;
  });
  const rows = [
    {
      id: linkedEnquiry.job_id,
      title: linkedEnquiry.title,
      organisation_id: companies[0].id,
      organisation_name: companies[0].name,
    },
    ...companies.map((company, index) => ({
      id: `own-job-${index}`,
      title: `Direkt angelegter Auftrag ${index + 1}`,
      organisation_id: company.id,
      organisation_name: company.name,
    })),
  ];
  mock.rpc.mockImplementation(
    (name: string, args: { p_organisation_id?: string }) => {
      if (name === "client_requests")
        return response(args.p_organisation_id ? [] : enquiries);
      if (name === "company_jobs_for_deletion") return response(rows);
      return defaults(name, args);
    },
  );

  const user = userEvent.setup();
  openPortal();
  await waitFor(() =>
    expect(
      queryClient.getQueryState(["company-decision-jobs", mock.session.user.id])
        ?.status,
    ).toBe("success"),
  );
  expect(
    screen.queryByRole("heading", { name: "Weitere Aufträge" }),
  ).not.toBeInTheDocument();
  await act(async () => resolveEnquiries([linkedEnquiry]));
  expect(
    await screen.findByRole("heading", { name: "Direkt angelegter Auftrag 1" }),
  ).toBeVisible();
  expect(
    screen.getByRole("heading", { name: "Direkt angelegter Auftrag 2" }),
  ).toBeVisible();
  expect(
    screen.getAllByRole("heading", { name: linkedEnquiry.title }),
  ).toHaveLength(1);

  const filters = within(screen.getByRole("region", { name: "Kursanfragen" }));
  await user.click(filters.getByText("Filter", { exact: true }));
  await user.selectOptions(
    filters.getByRole("combobox", { name: "Organisation" }),
    companies[1].id,
  );
  expect(
    await screen.findByRole("heading", { name: "Direkt angelegter Auftrag 2" }),
  ).toBeVisible();
  expect(
    screen.queryByRole("heading", { name: "Direkt angelegter Auftrag 1" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("heading", { name: linkedEnquiry.title }),
  ).not.toBeInTheDocument();
  expect(
    mock.rpc.mock.calls.filter(
      ([name]) => name === "company_jobs_for_deletion",
    ),
  ).toHaveLength(1);
});

it("opens and saves the readiness contact only for the linked company", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  const contact = {
    id: "9d5003b8-3d49-44d0-b729-8ed4e7769b58",
    name: "Kontakt des zweiten Unternehmens",
    email: "second@example.invalid",
    phone: null,
  };
  mock.rpc.mockImplementation((name, args) => {
    if (name === "client_organisations") return response([companies[1]]);
    if (name === "company_class_directory")
      return response({
        classes: [],
        contacts: args.p_organisation_id === companies[1].id ? [contact] : [],
        contact_id: null,
      });
    if (name === "save_company_dispatch_settings")
      return response({
        classes: [],
        contacts: [contact],
        contact_id: contact.id,
      });
    return defaults(name, args);
  });
  const user = userEvent.setup();
  openPortal(`/client?company=${companies[1].id}#company-dispatch`);
  expect(
    await screen.findByRole("heading", { name: companies[1].name }),
  ).toBeVisible();
  const selector = await screen.findByLabelText("Standardkontakt für Aufträge");
  await user.selectOptions(selector, contact.id);
  await user.click(screen.getByRole("button", { name: "Speichern" }));
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith("save_company_dispatch_settings", {
      p_organisation_id: companies[1].id,
      p_contact_id: contact.id,
    }),
  );
  expect(mock.rpc).not.toHaveBeenCalledWith("company_class_directory", {
    p_organisation_id: companies[0].id,
  });
});

it.each(["ac335df0-065b-40cb-82da-55213ab642b0", "invalid-company"])(
  "does not substitute another company for unavailable readiness link %s",
  async (id) => {
    openPortal(`/client?company=${id}#company-dispatch`);
    expect(
      await screen.findByText(
        "Die Kontakte des verlinkten Unternehmens sind nicht verfügbar.",
      ),
    ).toBeVisible();
    expect(
      screen.getByRole("link", { name: "Unternehmensportal" }),
    ).toHaveAttribute("href", "/client");
    expect(
      mock.rpc.mock.calls.some(([name]) => name === "company_class_directory"),
    ).toBe(false);
  },
);

function fillRequestDetails(dialog: ReturnType<typeof within>, title: string) {
  fireEvent.change(dialog.getByLabelText("Titel"), {
    target: { value: title },
  });
  fireEvent.change(dialog.getByLabelText("Beschreibung"), {
    target: { value: "Fiktiver Inhalt" },
  });
}

it("saves the entered rate for the selected company and opens the exact request despite list filters", async () => {
  const user = userEvent.setup();
  openPortal();
  const requests = within(
    await screen.findByRole("region", { name: "Kursanfragen" }),
  );
  expect(
    requests.getByRole("searchbox", { name: "Anfragen suchen" }),
  ).toBeVisible();
  await user.type(
    requests.getByRole("searchbox", { name: "Anfragen suchen" }),
    "Anderer Kurs",
  );
  const filter = requests.getByText("Filter", { exact: true });
  expect(filter.closest("details")).not.toHaveAttribute("open");
  await user.click(filter);
  expect(filter.closest("details")).toHaveAttribute("open");
  const companyFilter = await requests.findByRole("combobox", {
    name: "Organisation",
  });
  await user.selectOptions(companyFilter, companies[1].id);
  await user.click(screen.getByRole("button", { name: "Kurs anfragen" }));
  const dialog = within(screen.getByRole("dialog"));
  expect(dialog.getByRole("combobox", { name: "Organisation" })).toHaveValue(
    companies[1].id,
  );
  expect(
    dialog.getByRole("spinbutton", { name: "Höchstbetrag für den Auftrag" }),
  ).toHaveValue(null);
  fillRequestDetails(dialog, "Fiktiver Python-Kurs");
  const submit = dialog.getByRole("button", {
    name: "Anfrage verbindlich speichern",
  });
  await user.click(submit);
  expect(mock.rpc).not.toHaveBeenCalledWith(
    "create_client_request_with_brief",
    expect.anything(),
  );
  const budget = within(dialog.getByRole("group", { name: "Budget" }));
  await user.selectOptions(budget.getByLabelText("Abrechnung"), "per_hour");
  await user.type(
    budget.getByLabelText("Höchstbetrag pro Unterrichtsstunde"),
    "125.01",
  );
  expect(budget.getByRole("status")).toHaveTextContent(
    "× 6 Unterrichtsstunden",
  );
  expect(budget.getByRole("status")).toHaveTextContent("750,06");
  await user.selectOptions(budget.getByLabelText("Abrechnung"), "per_day");
  await user.clear(budget.getByLabelText("Höchstbetrag pro Unterrichtstag"));
  await user.type(
    budget.getByLabelText("Höchstbetrag pro Unterrichtstag"),
    "125.01",
  );
  await user.selectOptions(budget.getByLabelText("Währung"), "CHF");
  expect(budget.getByRole("status")).toHaveTextContent("× 1 Unterrichtstag");
  expect(budget.getByRole("status")).toHaveTextContent("125,01");
  expect(budget.getByRole("status")).toHaveTextContent("CHF");

  let finish!: () => void;
  const receipt = new Promise((resolve) => {
    finish = () => resolve({ data: createdRequestId, error: null });
  });
  const defaults = mock.rpc.getMockImplementation();
  mock.rpc.mockImplementation((name, args) => {
    if (name === "create_client_request_with_brief") {
      return Object.assign(receipt, {
        setHeader: (name: string, value: string) => {
          mock.setHeader(name, value);
          return receipt;
        },
      });
    }
    if (name === "client_requests" && args?.p_request_id === createdRequestId) {
      return response([
        {
          ...linkedEnquiry,
          id: createdRequestId,
          organisation_id: companies[1].id,
          organisation_name: companies[1].name,
          title: "Fiktiver Python-Kurs",
          status: "submitted",
          job_id: null,
        },
      ]);
    }
    return defaults?.(name, args);
  });
  await user.click(submit);
  await waitFor(() =>
    expect(mock.rpc).toHaveBeenCalledWith(
      "create_client_request_with_brief",
      expect.objectContaining({
        p_organisation_id: companies[1].id,
        p_payload: expect.objectContaining({
          currency: "CHF",
          gross_amount: 125.01,
          gross_total_amount: 125.01,
          rate_unit: "per_day",
        }),
      }),
    ),
  );
  expect(mock.setHeader).toHaveBeenCalledWith(
    "Authorization",
    "Bearer fictional-requester-token",
  );
  await waitFor(() =>
    expect(dialog.getByRole("button", { name: "Schließen" })).toBeDisabled(),
  );
  await user.keyboard("{Escape}");
  expect(screen.getByRole("dialog")).toBeVisible();
  const callsBeforeReceipt = mock.rpc.mock.calls.length;
  await act(async () => finish());
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  expect(
    await screen.findByRole("heading", { name: "Fiktiver Python-Kurs" }),
  ).toBeVisible();
  expect(screen.getByText("Eingereicht")).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Alle Anfragen anzeigen" }),
  ).toBeVisible();
  expect(mock.rpc.mock.calls.slice(callsBeforeReceipt)).toEqual([
    [
      "client_requests",
      { p_organisation_id: companies[1].id, p_request_id: createdRequestId },
    ],
  ]);
});

it("requires a company choice across memberships and omits pricing for company-only teaching", async () => {
  const user = userEvent.setup();
  openPortal();
  await user.click(
    await screen.findByRole("button", { name: "Kurs anfragen" }),
  );
  const dialog = within(screen.getByRole("dialog"));
  const company = dialog.getByRole("combobox", { name: "Organisation" });
  expect(company).toHaveValue("");
  await user.selectOptions(company, companies[0].id);
  await user.click(await dialog.findByRole("switch"));
  expect(
    dialog.queryByRole("group", { name: "Budget" }),
  ).not.toBeInTheDocument();
  fillRequestDetails(dialog, "Fiktive interne Schulung");
  await user.click(
    dialog.getByRole("button", { name: "Anfrage verbindlich speichern" }),
  );
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
  const request = mock.rpc.mock.calls.find(
    ([name]) => name === "create_client_request_with_brief",
  )?.[1];
  expect(request).toMatchObject({
    p_organisation_id: companies[0].id,
    p_payload: { own_lecturers_only: true },
  });
  expect(request.p_payload).not.toHaveProperty("gross_amount");
  expect(request.p_payload).not.toHaveProperty("gross_total_amount");
});

it("switches companies within one monthly snapshot without recomputing the server report", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  const rows = companies.map((company, index) => ({
    organisation_id: company.id,
    organisation_name: company.name,
    time_zone: "Europe/Berlin",
    currency: "EUR",
    month_start: DateTime.now()
      .setZone("Europe/Berlin")
      .startOf("month")
      .toISODate(),
    gross_amount: 250 + index,
    claim_count: 1,
  }));
  mock.rpc.mockImplementation((name: string, args: unknown) =>
    name === "company_monthly_spending_window"
      ? spendingResponse(rows)
      : defaults(name, args),
  );
  const user = userEvent.setup();
  openPortal();
  const first = { name: companies[0].name + " · EUR" };
  const second = { name: companies[1].name + " · EUR" };
  expect(await screen.findByRole("heading", first)).toBeVisible();
  expect(screen.getByRole("heading", second)).toBeVisible();
  const filters = within(screen.getByRole("region", { name: "Kursanfragen" }));
  await user.click(filters.getByText("Filter", { exact: true }));
  const company = filters.getByRole("combobox", { name: "Organisation" });
  await user.selectOptions(company, companies[1].id);
  expect(screen.queryByRole("heading", first)).toBeNull();
  expect(screen.getByRole("heading", second)).toBeVisible();
  await user.selectOptions(company, companies[0].id);
  expect(screen.getByRole("heading", first)).toBeVisible();
  expect(screen.queryByRole("heading", second)).toBeNull();
  expect(
    mock.rpc.mock.calls.filter(
      ([name]) => name === "company_monthly_spending_window",
    ),
  ).toHaveLength(1);
});

it("keeps monthly spending scoped server-side for direct company links", async () => {
  openPortal(`/client?company=${companies[1].id}`);
  await screen.findByRole("heading", {
    name: "Angenommene Auftragssummen pro Monat",
  });
  expect(
    mock.rpc.mock.calls.filter(
      ([name]) => name === "company_monthly_spending_window",
    ),
  ).toEqual([
    [
      "company_monthly_spending_window",
      expect.objectContaining({ p_organisation_id: companies[1].id }),
    ],
  ]);
});

it("hides prior monthly fees when the current company check is denied", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  let permitted = true;
  const month = DateTime.now()
    .setZone("Europe/Berlin")
    .startOf("month")
    .toISODate();
  mock.rpc.mockImplementation((name: string, args: unknown) => {
    if (name !== "company_monthly_spending_window") return defaults(name, args);
    if (!permitted) return spendingResponse(null, { code: "42501" });
    return spendingResponse([
      {
        organisation_id: companies[0].id,
        organisation_name: companies[0].name,
        time_zone: "Europe/Berlin",
        currency: "EUR",
        month_start: month,
        gross_amount: 250,
        claim_count: 1,
      },
    ]);
  });
  openPortal();
  const heading = "Angenommene Auftragssummen pro Monat";
  expect(await screen.findByRole("heading", { name: heading })).toBeVisible();
  const key = commissionKeys.monthlySpending(mock.session.user.id, null);
  permitted = false;
  await act(async () => queryClient.refetchQueries({ queryKey: key }));
  expect(queryClient.getQueryState(key)?.status).toBe("error");
  expect(queryClient.getQueryData(key)).toBeDefined();
  await waitFor(() =>
    expect(screen.queryByRole("heading", { name: heading })).toBeNull(),
  );
});

it("pages request cards and searches the complete loaded request list", async () => {
  const defaults = mock.rpc.getMockImplementation()!;
  const requests = Array.from({ length: 14 }, (_, index) => ({
    ...linkedEnquiry,
    id: `example-request-${index + 1}`,
    title: `Fiktive Anfrage ${index + 1}`,
    job_id: null,
  }));
  mock.rpc.mockImplementation((name: string, args: unknown) =>
    name === "client_requests" ? response(requests) : defaults(name, args),
  );
  const user = userEvent.setup();
  openPortal();
  const more = () =>
    screen.getByRole("button", { name: "Weitere Anfragen anzeigen" });
  const result = () =>
    screen.queryByRole("heading", { name: "Fiktive Anfrage 14" });
  const search = await screen.findByRole("searchbox", {
    name: "Anfragen suchen",
  });
  await screen.findByRole("heading", { name: "Fiktive Anfrage 12" });
  expect(result()).toBeNull();
  await user.type(search, "14");
  expect(result()).toBeVisible();
  await user.clear(search);
  expect(result()).toBeNull();
  await user.click(more());
  expect(result()).toBeVisible();
  expect(
    screen.queryByRole("button", { name: "Weitere Anfragen anzeigen" }),
  ).toBeNull();
});
