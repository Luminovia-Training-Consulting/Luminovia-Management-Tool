/**
 * Regressions proving missing organization capability does not query private contacts/notes.
 * Controlled UI data do not establish native business-contact access.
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
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import userEvent from "@testing-library/user-event";
import { internalLmsAvailabilityKey } from "../learning/platform-lms-access";
import { ClientsPage } from "./clients";

vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({
    session: { user: { id: "actor" }, access_token: "initial" },
  }),
}));
const saveBlob = vi.hoisted(() => vi.fn());
vi.mock("../../lib/blob-download", async (original) => ({
  ...(await original<typeof import("../../lib/blob-download")>()),
  saveBlob,
}));
const { from, rpc } = vi.hoisted(() => ({ from: vi.fn(), rpc: vi.fn() }));
const getSession = vi.hoisted(() =>
  vi.fn(async () => ({
    data: { session: { user: { id: "actor" }, access_token: "initial" } },
    error: null,
  })),
);
vi.mock("../../lib/supabase", () => ({
  db: () => ({ from, rpc, auth: { getSession } }),
}));
const { readPlanningRecord } = vi.hoisted(() => ({
  readPlanningRecord: vi.fn(),
}));
vi.mock("../json-planning/api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../json-planning/api")>()),
  readPlanningRecord,
}));
vi.mock("../deletions/deletions", () => ({
  PermanentDeleteAction: ({
    kind,
    id,
    label,
  }: {
    kind: string;
    id: string;
    label: string;
  }) => (
    <button data-kind={kind} data-id={id}>
      Delete {label}
    </button>
  ),
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});
describe("private client directory capability boundary", () => {
  it("does not request organisation/contact/note data without the verified management permission", () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Infinity } },
    });
    client.setQueryData(["permissions", "actor"], []);
    client.setQueryData(["user-roles", "actor"], []);
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ClientsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Für diesen Bereich fehlt dir die Berechtigung.",
    );
    expect(from).not.toHaveBeenCalled();
    expect(
      screen.queryByRole("button", { name: "Organisation anlegen" }),
    ).not.toBeInTheDocument();
  });
  it("targets each contact from its own card and the organisation from its edit dialog", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Infinity } },
    });
    client.setQueryData(["permissions", "actor"], ["organisations.manage"]);
    client.setQueryData(["user-roles", "actor"], ["management"]);
    client.setQueryData(["operations", "company-premium", "actor"], []);
    client.setQueryData(
      ["operations", "organisations", "actor"],
      [
        {
          id: "organisation-a",
          name: "Fictional organisation",
          country: "Germany",
          time_zone: "Europe/Berlin",
          industry: "Training",
          city: "Hamburg",
          tags: [],
          archived_at: null,
        },
      ],
    );
    client.setQueryData(
      ["operations", "contacts", "actor", "organisation-a"],
      ["Fictional first contact", "Fictional second contact"].map(
        (name, index) => ({
          id: `contact-${index + 1}`,
          organisation_id: "organisation-a",
          name,
          email: "",
          phone: "",
          position: "",
          notes: "",
          archived_at: index === 0 ? null : "2026-11-01T10:00:00Z",
        }),
      ),
    );
    client.setQueryData(["operations", "notes", "actor", "organisation-a"], "");
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ClientsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    for (const [name, id] of [
      ["Fictional first contact", "contact-1"],
      ["Fictional second contact", "contact-2"],
    ]) {
      const action = screen.getByRole("button", { name: `Delete ${name}` });
      expect(action).toHaveAttribute("data-kind", "organisation_contact");
      expect(action).toHaveAttribute("data-id", id);
    }
    expect(
      screen.queryByRole("button", { name: "Unternehmensverträge" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Delete Fictional organisation" }),
    ).not.toBeInTheDocument();
    await userEvent.click(
      screen.getByRole("button", {
        name: "Organisation bearbeiten",
      }),
    );
    const action = screen.getByRole("button", {
      name: "Delete Fictional organisation",
    });
    expect(action).toHaveAttribute("data-kind", "organisation");
    expect(action).toHaveAttribute("data-id", "organisation-a");
    client.clear();
  });

  it("replaces organisation panels and requests notes only for the selected company", async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false, staleTime: Infinity } },
    });
    const first = "5a2edf79-bd91-4746-a887-dbcfe7ba1e62";
    const second = "047d63fe-7870-4e7a-af65-f775298598e8";
    const organisations = [
      { id: first, name: "Fictional first organisation" },
      { id: second, name: "Fictional second organisation" },
    ].map((company) => ({
      ...company,
      country: null,
      time_zone: "Europe/Berlin",
      industry: "",
      city: "",
      tags: [],
      archived_at: null,
    }));
    client.setQueryData(
      ["permissions", "actor"],
      ["organisations.manage", "contracts.manage"],
    );
    client.setQueryData(["user-roles", "actor"], ["admin"]);
    client.setQueryData(
      ["operations", "organisations", "actor"],
      organisations,
    );
    for (const id of [first, second])
      client.setQueryData(["operations", "contacts", "actor", id], []);
    const requestNotes = vi.fn(async (id: string) =>
      id === first
        ? { data: "Private first-company note", error: null }
        : { data: null, error: { code: "42501" } },
    );
    const requestContracts = vi.fn(async (args: unknown) => {
      expect(args).toEqual({ p_organisation_id: second });
      return { data: { items: [], has_more: false }, error: null };
    });
    rpc.mockImplementation((name, args) => {
      if (name === "installation_capabilities")
        return {
          abortSignal: async () => ({
            data: { edition: "internal", lms_available: true },
            error: null,
          }),
        };
      if (name === "organisation_contracts")
        return { abortSignal: () => requestContracts(args) };
      if (name === "organisation_directory") {
        expect(args).toMatchObject({ p_lookup: "notes" });
        const result = requestNotes((args as { company: string }).company);
        return Object.assign(result, { abortSignal: () => result });
      }
      return { abortSignal: async () => ({ data: null, error: null }) };
    });
    client.setQueryData(
      ["operations", "company-premium", "actor"],
      [
        { organisation_id: first, enabled: true, version: 1, updated_at: null },
        {
          organisation_id: second,
          enabled: false,
          version: 0,
          updated_at: null,
        },
      ],
    );
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ClientsPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    expect(await screen.findByText("Private first-company note")).toBeVisible();
    expect(from).not.toHaveBeenCalled();
    expect(requestNotes.mock.calls).toEqual([[first]]);
    expect(requestContracts).not.toHaveBeenCalled();
    expect(await screen.findByRole("switch")).toHaveAttribute(
      "aria-checked",
      "true",
    );
    const contacts = screen.getByRole("button", { name: "Ansprechpersonen" });
    await user.click(contacts);
    expect(contacts).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByText("Private first-company note")).not.toBeVisible();
    await user.click(screen.getByRole("button", { name: "Übersicht" }));
    expect(screen.getByText("Private first-company note")).toBeVisible();
    await user.click(contacts);
    await user.click(
      screen.getByRole("button", { name: organisations[1].name }),
    );
    expect(screen.getByRole("switch")).toHaveAttribute("aria-checked", "false");
    expect(requestNotes.mock.calls).toEqual([[first], [second]]);
    await user.click(
      screen.getByRole("button", { name: "Unternehmensverträge" }),
    );
    expect(
      screen.getByRole("dialog", { name: "Unternehmensverträge" }),
    ).toHaveAccessibleDescription(organisations[1].name);
    await waitFor(() =>
      expect(requestContracts).toHaveBeenCalledExactlyOnceWith({
        p_organisation_id: second,
      }),
    );
    await user.keyboard("{Escape}");
    expect(
      screen.queryByText("Private first-company note"),
    ).not.toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "Organisation bearbeiten" }),
    );
    const editor = screen.getByRole("dialog", {
      name: "Organisation bearbeiten",
    });
    expect(editor.querySelector("textarea")).toBeNull();
    expect(editor.querySelector('[role="alert"]')).not.toBeNull();
    await user.keyboard("{Escape}");
    expect(
      screen.getAllByRole("button", { name: "Beibehaltene Kursdaten ansehen" }),
    ).toHaveLength(1);
    await user.click(
      screen.getByRole("button", { name: organisations[0].name }),
    );
    expect(screen.getByRole("switch")).toHaveAttribute("aria-checked", "true");
    expect(screen.getByText("Private first-company note")).toBeVisible();
    const search = screen.getByRole("searchbox", { name: "Suchen" });
    await user.type(search, "second");
    expect(
      screen.getByRole("heading", { name: organisations[1].name }),
    ).toBeVisible();
    expect(
      screen.queryByRole("heading", { name: organisations[0].name }),
    ).not.toBeInTheDocument();
    client.clear();
  });
});

const planningCompanies = [
  {
    id: "5cd43eaf-3b01-4641-8cee-c66b34ff6f94",
    name: "Fiktive Akademie",
    archived_at: null,
  },
  {
    id: "6d69add3-3114-418e-952f-afabd4c7b068",
    name: "Fiktives Archiv",
    archived_at: "2026-11-02T00:00:00Z",
  },
].map((company) => ({
  ...company,
  country: null,
  time_zone: "Europe/Berlin",
  city: "",
  industry: "",
  tags: [],
}));

function renderPlanningCompany(role: string, lmsAvailable: boolean) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false, staleTime: Infinity } },
  });
  client.setQueryData(internalLmsAvailabilityKey, lmsAvailable);
  client.setQueryData(
    ["permissions", "actor"],
    ["organisations.manage", "courses.manage"],
  );
  client.setQueryData(["user-roles", "actor"], [role]);
  client.setQueryData(["operations", "company-premium", "actor"], []);
  client.setQueryData(
    ["operations", "organisations", "actor"],
    planningCompanies,
  );
  for (const { id } of planningCompanies) {
    client.setQueryData(["operations", "contacts", "actor", id], []);
    client.setQueryData(["operations", "notes", "actor", id], "");
  }
  const reply = { data: [], error: null };
  rpc.mockImplementation(() =>
    Object.assign(Promise.resolve(reply), {
      abortSignal: () => Promise.resolve(reply),
    }),
  );
  readPlanningRecord.mockImplementation(async (_session, kind, id) => ({
    kind,
    data: { id, revision: 1, editable: [], values: {} },
  }));
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ClientsPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

describe("company planning actions", () => {
  it("blocks private downloads after a session change and exports the selected contact batch", async () => {
    const client = renderPlanningCompany("management", true);
    const company = planningCompanies[0];
    const contacts = Array.from({ length: 201 }, (_, i) => ({
      id: String(i),
      organisation_id: company.id,
      name: "Name " + i,
      position: "",
      email: "",
      phone: "",
      notes: "",
      archived_at: null,
    }));
    client.setQueryData(
      ["operations", "contacts", "actor", company.id],
      contacts,
    );
    const user = userEvent.setup();
    const button = screen.getByText("Weitere Aktionen");
    await user.click(button);
    const menu = within(button.closest("details")!);
    for (const name of [
      "Firma als JSON exportieren",
      "Aktive Kontakte als JSON exportieren",
    ]) {
      const action = await menu.findByRole(
        "button",
        { name },
        { timeout: 5000 },
      );
      getSession.mockResolvedValueOnce({
        data: {
          session: { user: { id: "actor" }, access_token: "replacement" },
        },
        error: null,
      });
      await user.click(action);
      expect(await menu.findByText("JSON_ACCOUNT_CHANGED")).toBeVisible();
      expect(saveBlob).not.toHaveBeenCalled();
    }
    await user.selectOptions(
      menu.getByRole("combobox", { name: "Kontakte pro JSON-Datei" }),
      "1",
    );
    await user.click(
      menu.getByRole("button", {
        name: "Aktive Kontakte als JSON exportieren",
      }),
    );
    await waitFor(() => expect(saveBlob).toHaveBeenCalledTimes(1));
    expect(saveBlob).toHaveBeenCalledExactlyOnceWith(
      expect.any(Blob),
      "company-contacts-2.json",
    );
    expect(JSON.parse(await saveBlob.mock.calls[0][0].text())).toEqual([
      expect.objectContaining({ name: "Name 200" }),
    ]);
    client.clear();
  });
  it("exports only import columns for the selected company and its active contacts", async () => {
    const client = renderPlanningCompany("management", true);
    const company = planningCompanies[0];
    const contact = {
      name: "Test",
      position: "A",
      email: "",
      phone: "+001",
      notes: "Line 1\nLine 2",
    };
    client.setQueryData(
      ["operations", "notes", "actor", company.id],
      "Internal",
    );
    client.setQueryData(
      ["operations", "contacts", "actor", company.id],
      [
        {
          ...contact,
          id: "one",
          organisation_id: company.id,
          archived_at: null,
        },
        {
          ...contact,
          id: "two",
          organisation_id: company.id,
          archived_at: "2025-01-01",
        },
        {
          ...contact,
          id: "three",
          organisation_id: "other",
          archived_at: null,
        },
      ],
    );
    await userEvent.click(screen.getByText("Weitere Aktionen"));
    await userEvent.click(
      await screen.findByRole("button", { name: "Firma als JSON exportieren" }),
    );
    await userEvent.click(
      await screen.findByRole("button", {
        name: "Aktive Kontakte als JSON exportieren",
      }),
    );
    expect(getSession).toHaveBeenCalledTimes(2);
    expect(JSON.parse(await saveBlob.mock.calls[0][0].text())).toEqual([
      {
        name: company.name,
        city: "",
        industry: "",
        tags: "",
        country: "",
        time_zone: "Europe/Berlin",
        private_notes: "Internal",
      },
    ]);
    expect(JSON.parse(await saveBlob.mock.calls[1][0].text())).toEqual([
      contact,
    ]);
    client.clear();
  });
  it.each(["admin", "management"])(
    "opens both scoped JSON tools for %s and restores focus on Escape",
    async (role) => {
      const client = renderPlanningCompany(role, true);
      const user = userEvent.setup();
      const trigger = screen.getByText("Weitere Aktionen");
      expect(
        screen.queryByRole("button", { name: "Planung per JSON" }),
      ).not.toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "Organisation bearbeiten" }),
      ).toBeVisible();
      expect(readPlanningRecord).not.toHaveBeenCalled();
      await user.click(trigger);
      const companyJson = await screen.findByRole("button", {
        name: "Planung per JSON",
      });
      const lmsJson = screen.getByRole("button", {
        name: "LMS-Einstellungen per JSON",
      });
      expect(readPlanningRecord).not.toHaveBeenCalled();
      for (const [button, kind] of [
        [companyJson, "company"],
        [lmsJson, "company_lms"],
      ] as const) {
        await user.click(button);
        expect(
          await screen.findByRole("dialog", {
            name: "Datensatz per JSON bearbeiten",
          }),
        ).toBeVisible();
        await waitFor(() =>
          expect(readPlanningRecord).toHaveBeenLastCalledWith(
            { user: { id: "actor" }, access_token: "initial" },
            kind,
            planningCompanies[0].id,
          ),
        );
        await user.keyboard("{Escape}");
        await waitFor(() => expect(button).toHaveFocus());
        expect(trigger.closest("details")).toHaveAttribute("open");
      }
      await user.keyboard("{Escape}");
      expect(trigger.closest("details")).not.toHaveAttribute("open");
      expect(trigger).toHaveFocus();
      expect(readPlanningRecord).toHaveBeenCalledTimes(2);
      client.clear();
    },
  );

  it("keeps JSON planning but hides LMS settings when the platform LMS is off or the company is archived", async () => {
    const client = renderPlanningCompany("management", false);
    const user = userEvent.setup();
    await user.click(screen.getByText("Weitere Aktionen"));
    expect(
      await screen.findByRole("button", { name: "Planung per JSON" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "LMS-Einstellungen per JSON" }),
    ).not.toBeInTheDocument();

    await act(async () => {
      client.setQueryData(internalLmsAvailabilityKey, true);
    });
    expect(
      await screen.findByRole("button", { name: "LMS-Einstellungen per JSON" }),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: /Fiktives Archiv/ }));
    expect(
      screen.queryByRole("button", { name: "Planung per JSON" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByText("Weitere Aktionen"));
    expect(
      await screen.findByRole("button", { name: "Planung per JSON" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("button", { name: "LMS-Einstellungen per JSON" }),
    ).not.toBeInTheDocument();
    expect(readPlanningRecord).not.toHaveBeenCalled();
    client.clear();
  });

  it("does not offer planning actions to a non-staff role with company directory access", () => {
    const client = renderPlanningCompany("client", true);
    expect(
      screen.getByRole("heading", { name: planningCompanies[0].name }),
    ).toBeVisible();
    expect(screen.queryByText("Weitere Aktionen")).not.toBeInTheDocument();
    expect(readPlanningRecord).not.toHaveBeenCalled();
    client.clear();
  });
});
