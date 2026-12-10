/** Exercise company choice, explicit pricing and pending submission through the normal portal dialog. */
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
import { MemoryRouter } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { ClientPortalPage } from "./client-portal";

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
vi.mock("../operations/company-participants", () => ({
  CompanyParticipantsPanel: () => null,
}));
vi.mock("../deletions/deletions", () => ({
  CompanyJobDeletions: () => null,
}));
vi.mock("./company-decisions", () => ({
  CompanyDecisionDisclosure: () => null,
  AdditionalCompanyDecisions: () => null,
}));

const companies = [
  { id: "4c022cca-fe1a-4472-b4b2-fad7408cb5a2", name: "Fiktive Akademie" },
  { id: "622e5b34-4ed1-420b-be28-530be8e9fdb9", name: "Fiktives Lernteam" },
];
let queryClient: QueryClient;

function response(data: unknown) {
  const request = Object.assign(Promise.resolve({ data, error: null }), {
    abortSignal: () => request,
    setHeader: (name: string, value: string) => {
      mock.setHeader(name, value);
      return request;
    },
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
  mock.rpc.mockReset().mockImplementation((name: string) => {
    switch (name) {
      case "commission_access":
        return response({ can_request: true, can_manage_gross: false });
      case "client_organisations":
        return response(companies);
      case "company_lecturer_roster":
        return response({
          members: [{ id: "lecturer", display_name: "Testperson" }],
        });
      case "create_client_request_with_brief":
        return response("request");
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

it("starts from the selected company and submits the entered rate and currency", async () => {
  const user = userEvent.setup();
  openPortal();
  const requests = within(
    await screen.findByRole("region", { name: "Kursanfragen" }),
  );
  expect(
    requests.getByRole("searchbox", { name: "Anfragen suchen" }),
  ).toBeVisible();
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
  await user.type(dialog.getByLabelText("Titel"), "Fiktiver Python-Kurs");
  await user.type(dialog.getByLabelText("Beschreibung"), "Fiktiver Inhalt");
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
    finish = () => resolve({ data: "request", error: null });
  });
  const defaults = mock.rpc.getMockImplementation();
  mock.rpc.mockImplementation((name, args) =>
    name === "create_client_request_with_brief"
      ? Object.assign(receipt, {
          setHeader: (name: string, value: string) => {
            mock.setHeader(name, value);
            return receipt;
          },
        })
      : defaults?.(name, args),
  );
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
  await act(async () => finish());
  await waitFor(() =>
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
  );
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
  await user.type(dialog.getByLabelText("Titel"), "Fiktive interne Schulung");
  await user.type(dialog.getByLabelText("Beschreibung"), "Fiktiver Inhalt");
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
