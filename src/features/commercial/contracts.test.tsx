/** Exercise scoped registration and exact-version access using isolated SDK and file-gateway fixtures. */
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
import { afterEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { PersonContractAction } from "../accounts/person-contract-action";
import { ContractsPage, ProfileContract } from "./contracts";
import type { ContractRecord } from "./types";

const target = "d415d832-e22e-4e32-bacc-180811de988c";
const second = "8dfbba01-bc2e-406e-b5d5-86eccfee37c7";
const fake = vi.hoisted(() => ({
  roles: vi.fn(),
  rpc: vi.fn(),
  contractFilter: vi.fn(),
  readVersion: vi.fn(),
  saveDownload: vi.fn(),
  saveContractReview: vi.fn(),
  uploadDocument: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: fake.rpc,
    from: (table: string) => ({
      select: (columns: string) => {
        const filters: Record<string, string | string[]> = {};
        const query = {
          eq: (key: string, value: string) => {
            filters[key] = value;
            return query;
          },
          in: (key: string, values: string[]) => {
            filters[key] = values;
            return query;
          },
          abortSignal: () => fake.readVersion(table, columns, filters),
        };
        return query;
      },
    }),
  }),
}));
vi.mock("../../lib/queries", () => ({
  userRolesQuery: (id: string) => ({
    queryKey: ["user-roles", id],
    queryFn: () => fake.roles(id),
  }),
  profileQuery: (id: string) => ({
    queryKey: ["profile", id],
    queryFn: async () => ({ time_zone: "Europe/Berlin" }),
  }),
}));
vi.mock("../files/files", () => ({
  SubjectDocuments: ({ ownerId, kind }: { ownerId: string; kind: string }) => (
    <p>
      {ownerId}/{kind}
    </p>
  ),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "actor" } } }),
}));
vi.mock("../files/api", () => ({
  saveDownload: fake.saveDownload,
  saveContractReview: fake.saveContractReview,
  uploadDocument: fake.uploadDocument,
}));
let client: QueryClient;

afterEach(() => {
  cleanup();
  client.clear();
  vi.unstubAllEnvs();
  vi.resetAllMocks();
});

/** Produce one exact registered version per record; the ID is unrelated to the current document version. */
function record(id: string, user: string, title: string): ContractRecord {
  return {
    id,
    user_id: user,
    user_name: user === target ? "Fictional lecturer" : "Another lecturer",
    title,
    kind: "master",
    parent_contract_id: null,
    status: "active",
    effective_from: "2026-04-01T00:00:00Z",
    expires_at: null,
    version: 1,
    document_version_id: `${id}-version`,
    document_id: `${id}-document`,
    sha256: `${id}-hash`,
    acknowledged_at: null,
    created_at: "2026-04-01T00:00:00Z",
  };
}

/** Mount either the legacy page or the same contextual action used on a selected person's profile. */
async function show(
  manager: boolean,
  contextual = false,
  location = `/admin/contracts?user=${target}`,
  roles: string[] = [],
  additionalContracts = 0,
) {
  await i18n.changeLanguage("de");
  vi.stubEnv("PORTAL_STORAGE_ONLY", "");
  fake.roles.mockResolvedValue(roles);
  fake.rpc.mockImplementation(
    (name: string, args?: { p_all?: boolean; p_user_id?: string }) => {
      let data: unknown = null;
      switch (name) {
        case "commercial_access":
          data = { can_manage_contracts: manager };
          break;
        case "commercial_people": {
          const people = [
            { id: target, display_name: "Fictional lecturer" },
            { id: second, display_name: "Another lecturer" },
          ];
          return Object.assign(Promise.resolve({ data: people, error: null }), {
            select: () => ({
              eq: (_column: string, id: string) => {
                const match = people.find((person) => person.id === id) ?? null;
                return {
                  limit: (count: number) => ({
                    abortSignal: async () => ({
                      data: match ? [match].slice(0, count) : [],
                      error: null,
                    }),
                  }),
                  abortSignal: () => ({
                    maybeSingle: async () => ({
                      data: match,
                      error: null,
                    }),
                  }),
                };
              },
            }),
          });
        }
        case "contract_records": {
          const records = args?.p_all
            ? [
                record("delegated", target, "Delegated contract"),
                record("private", target, "Lecturer's own upload"),
                record("other", second, "Other person's contract"),
                ...Array.from({ length: additionalContracts }, (_, index) =>
                  record(
                    `history-${index + 1}`,
                    target,
                    `Historical contract ${index + 1}`,
                  ),
                ),
              ]
            : [record("personal", "actor", "Personal contract")];
          let matching = records;
          let page = records;
          const request = {
            eq: (column: string, lecturer: string) => {
              fake.contractFilter(column, lecturer);
              matching = records.filter(({ user_id }) => user_id === lecturer);
              return request;
            },
            order: () => request,
            range: (from: number, to: number) => {
              page = matching.slice(from, to + 1);
              return request;
            },
            abortSignal: async () => ({ data: page, error: null }),
          };
          return request;
        }
        case "contract_registration_candidates":
          data = [
            {
              version_id: `scan-${args?.p_user_id}`,
              file_name: "Format-validated contract.pdf",
            },
          ];
          break;
        case "document_index": {
          const missing = Promise.resolve({
            data: null,
            error: { code: "PGRST202", message: "document_index" },
          });
          return Object.assign(missing, { abortSignal: () => missing });
        }
        case "register_executed_contract":
          data = "new-contract";
      }
      return Promise.resolve({ data, error: null });
    },
  );
  fake.readVersion.mockImplementation(async (_table, _columns, filters) => ({
    data: filters.id.includes("delegated-version")
      ? [
          { id: "delegated-version", document_id: "delegated-document" },
          { id: "private-version", document_id: "unrelated-document" },
        ]
      : [],
    error: null,
  }));
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = (id: string) => (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={[location]}>
        {contextual ? (
          <PersonContractAction
            actor="actor"
            id={id}
            name={id === target ? "Fictional lecturer" : "Another lecturer"}
          />
        ) : (
          <ContractsPage
            scope={location.startsWith("/admin/") ? "staff" : "personal"}
          />
        )}
      </MemoryRouter>
    </QueryClientProvider>
  );
  const { rerender } = render(view(target));
  return { select: (id: string) => rerender(view(id)) };
}

it("preselects the lecturer and loads the scanned-file candidates in the registration dialog", async () => {
  await show(true);
  expect(
    await screen.findByRole("heading", { name: "Delegated contract" }),
  ).toBeVisible();
  expect(fake.contractFilter).toHaveBeenCalledExactlyOnceWith(
    "user_id",
    target,
  );
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "contract_records"),
  ).toHaveLength(1);
  await userEvent.click(
    await screen.findByRole("button", {
      name: "Ausgeführten Vertrag hinterlegen",
    }),
  );
  expect(await screen.findByLabelText("Dozent:in")).toHaveValue(target);
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("contract_registration_candidates", {
      p_user_id: target,
    }),
  );
});

it("avoids a platform-wide contract history read and scopes addendum parents to the current person", async () => {
  await show(true);
  await screen.findByRole("heading", { name: "Delegated contract" });
  const user = userEvent.setup();
  const registration = await openRegistration(user, within(document.body));
  await user.click(
    await registration.findByRole("button", {
      name: "Vorhandene PDF auswählen",
    }),
  );
  expect(
    registration.queryByLabelText("Ausgeführter Vertrag als PDF"),
  ).toBeNull();
  const fileField = registration.getByLabelText("Hochgeladene Vertragsdatei");
  const save = registration.getByRole("button", {
    name: "Vertrag prüfen und freischalten",
  });
  await registration.findByRole("option", {
    name: "Format-validated contract.pdf",
  });
  await user.selectOptions(fileField, `scan-${target}`);
  expect(registration.getByLabelText("Titel")).toHaveValue(
    "Format-validated contract",
  );
  expect(save).toBeEnabled();
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "contract_records"),
  ).toHaveLength(1);

  await user.selectOptions(registration.getByLabelText("Art"), "addendum");
  expect(save).toBeDisabled();
  let parent = registration.getByLabelText("Zugehöriger Vertrag");
  await user.selectOptions(parent, "delegated");
  expect(save).toBeEnabled();

  await user.selectOptions(registration.getByLabelText("Dozent:in"), second);
  parent = registration.getByLabelText("Zugehöriger Vertrag");
  expect(parent).toHaveValue("");
  expect(
    within(parent).queryByRole("option", { name: /Delegated contract/ }),
  ).toBeNull();
  expect(
    await within(parent).findByRole("option", {
      name: /Other person's contract/,
    }),
  ).toBeVisible();
  expect(save).toBeDisabled();
  expect(fake.contractFilter).toHaveBeenLastCalledWith("user_id", second);
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "contract_records"),
  ).toHaveLength(fake.contractFilter.mock.calls.length);
});

it("does not grant management authority to a contract link", async () => {
  await show(false);
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("commercial_access"),
  );
  expect(
    screen.queryByRole("button", { name: "Ausgeführten Vertrag hinterlegen" }),
  ).not.toBeInTheDocument();
  expect(fake.rpc).not.toHaveBeenCalledWith("contract_records", {
    p_all: true,
  });
});

it.each([false, true])(
  "shows registered personal contracts without teaching-role upload or staff registration (manager: %s)",
  async (manager) => {
    await show(manager, false, `/profile/contracts?user=${target}`);
    expect(
      await screen.findByRole("heading", { name: "Personal contract" }),
    ).toBeVisible();
    expect(
      screen.queryByLabelText("Ausgeführter Vertrag als PDF"),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByLabelText("Eigenen Vertrag hochladen"),
    ).not.toBeInTheDocument();
    expect(fake.rpc).not.toHaveBeenCalledWith("commercial_access");
    expect(fake.rpc).not.toHaveBeenCalledWith("contract_records", {
      p_all: true,
    });
    expect(
      screen.queryByRole("button", {
        name: "Ausgeführten Vertrag hinterlegen",
      }),
    ).not.toBeInTheDocument();
  },
);

it.each(["lecturer", "senior_lecturer"])(
  "saves the contract file in the signed-in %s's personal files without registration",
  async (role) => {
    await show(false, false, `/profile/contracts?user=${target}`, [role]);
    const section = within(
      await screen.findByRole("region", { name: "Eigene Vertragsdateien" }),
    );
    expect(await section.findByText("actor/contract")).toBeVisible();
    const file = new File(["%PDF-1.5"], "Personal agreement.pdf", {
      type: "application/pdf",
    });
    fake.uploadDocument.mockResolvedValue({ original_name: file.name });
    await userEvent.upload(
      section.getByLabelText("Eigenen Vertrag hochladen"),
      file,
    );
    expect(await section.findByText(/Personal agreement\.pdf/)).toBeVisible();
    expect(fake.uploadDocument).toHaveBeenCalledWith(
      file,
      {
        ownerId: "actor",
        expectedActor: "actor",
        scope: "personal",
        kind: "contract",
        clientId: expect.any(String),
      },
      expect.any(Function),
    );
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "register_executed_contract",
      expect.anything(),
    );
  },
);

async function openContext(user: ReturnType<typeof userEvent.setup>) {
  await user.click(
    await screen.findByRole("button", { name: /Verträge verwalten:/ }),
  );
  return within(
    await screen.findByRole("dialog", { name: "Verträge verwalten" }),
  );
}

async function openRegistration(
  user: ReturnType<typeof userEvent.setup>,
  context: ReturnType<typeof within>,
) {
  await user.click(
    await context.findByRole("button", {
      name: "Ausgeführten Vertrag hinterlegen",
    }),
  );
  return within(
    await screen.findByRole("dialog", {
      name: "Ausgeführten Vertrag hinterlegen",
    }),
  );
}

it("registers only the selected lecturer and offers only their parent contracts and validated files", async () => {
  await show(true, true);
  const user = userEvent.setup();
  const context = await openContext(user);
  expect(
    await context.findByRole("heading", { name: "Delegated contract" }),
  ).toBeVisible();
  expect(context.queryByText("Other person's contract")).toBeNull();
  expect(fake.contractFilter).toHaveBeenCalledExactlyOnceWith(
    "user_id",
    target,
  );
  const registration = await openRegistration(user, context);
  expect(registration.queryByLabelText("Dozent:in")).toBeNull();
  await user.type(registration.getByLabelText("Titel"), "Fictional addendum");
  await user.selectOptions(registration.getByLabelText("Art"), "addendum");
  const parent = registration.getByLabelText("Zugehöriger Vertrag");
  expect(
    within(parent).queryByRole("option", { name: /Other person's contract/ }),
  ).toBeNull();
  await user.selectOptions(parent, "delegated");
  await user.click(
    await registration.findByRole("button", {
      name: "Vorhandene PDF auswählen",
    }),
  );
  await registration.findByRole("option", {
    name: "Format-validated contract.pdf",
  });
  expect(fake.rpc).toHaveBeenCalledWith("contract_registration_candidates", {
    p_user_id: target,
  });
  expect(fake.rpc).not.toHaveBeenCalledWith(
    "contract_registration_candidates",
    { p_user_id: second },
  );
  await user.selectOptions(
    registration.getByLabelText("Hochgeladene Vertragsdatei"),
    `scan-${target}`,
  );
  await user.click(
    registration.getByRole("button", { name: "PDF zur Prüfung herunterladen" }),
  );
  await waitFor(() =>
    expect(fake.saveContractReview).toHaveBeenCalledWith(
      target,
      `scan-${target}`,
      "Format-validated contract.pdf",
    ),
  );
  expect(
    fake.rpc.mock.calls.some(([name]) => name === "register_executed_contract"),
  ).toBe(false);
  await user.click(
    registration.getByRole("button", {
      name: "Vertrag prüfen und freischalten",
    }),
  );
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "register_executed_contract",
      expect.objectContaining({
        p_user_id: target,
        p_parent_id: "delegated",
        p_document_version_id: `scan-${target}`,
      }),
    ),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("dialog", {
        name: "Ausgeführten Vertrag hinterlegen",
      }),
    ).toBeNull(),
  );
});

it("uses the scanner upload workflow with the lecturer as owner and registers the confirmed version", async () => {
  await show(true, true);
  fake.uploadDocument.mockResolvedValue({
    original_name: "Uploaded.pdf",
    current_version_id: "clean-upload-version",
  });
  const user = userEvent.setup();
  const registration = await openRegistration(user, await openContext(user));
  const save = registration.getByRole("button", {
    name: "Vertrag prüfen und freischalten",
  });
  expect(save).toBeDisabled();
  await user.type(
    registration.getByLabelText("Titel"),
    "Fictional uploaded contract",
  );
  expect(
    registration.queryByLabelText("Hochgeladene Vertragsdatei"),
  ).toBeNull();
  const pdf = new File(["%PDF"], "Uploaded.pdf", { type: "application/pdf" });
  await user.upload(
    registration.getByLabelText("Ausgeführter Vertrag als PDF"),
    pdf,
  );
  expect(fake.uploadDocument).toHaveBeenCalledWith(
    pdf,
    expect.objectContaining({
      kind: "contract",
      ownerId: target,
      scope: "personal",
    }),
    expect.any(Function),
  );
  await waitFor(() => expect(save).toBeEnabled());
  expect(registration.getByLabelText("Titel")).toHaveValue(
    "Fictional uploaded contract",
  );
  await user.click(save);
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "register_executed_contract",
      expect.objectContaining({
        p_user_id: target,
        p_document_version_id: "clean-upload-version",
      }),
    ),
  );
});

it("downloads only the exact registered PDF that the file policy allows and does not acknowledge for the owner", async () => {
  await show(true, true);
  const user = userEvent.setup();
  const context = await openContext(user);
  const [allowed, denied] = await context.findAllByRole("button", {
    name: "Dokument herunterladen",
  });
  await waitFor(() => expect(allowed).toBeEnabled());
  expect(fake.readVersion).toHaveBeenCalledExactlyOnceWith(
    "document_versions",
    "id,document_id",
    {
      id: ["delegated-version", "private-version"],
      status: "clean",
      mime_type: "application/pdf",
    },
  );
  expect(denied).toBeDisabled();
  await user.click(denied);
  expect(fake.saveDownload).not.toHaveBeenCalled();
  await user.click(allowed);
  expect(fake.saveDownload).toHaveBeenCalledWith(
    "delegated-document",
    "Delegated contract.pdf",
    "delegated-version",
  );
  expect(
    context.queryByRole("button", { name: "Empfang bestätigen" }),
  ).toBeNull();
});

it("finds authorised contracts past the Data API table cap", async () => {
  await show(true, false, "/admin/contracts", [], 1205);
  await screen.findByRole("heading", { name: "Delegated contract" });
  await userEvent.type(
    screen.getByRole("searchbox", { name: "Verträge" }),
    "Historical contract 1205",
  );
  expect(
    await screen.findByRole("heading", { name: "Historical contract 1205" }),
  ).toBeVisible();
  expect(
    fake.rpc.mock.calls.filter(([name]) => name === "contract_records"),
  ).toHaveLength(5);
});

it("bounds permission batches and rendered cards for a long contract history", async () => {
  await show(true, true, undefined, [], 49);
  const user = userEvent.setup();
  const context = await openContext(user);
  await context.findByRole("heading", { name: "Delegated contract" });
  await waitFor(() => expect(fake.readVersion).toHaveBeenCalledTimes(2));
  expect(
    fake.readVersion.mock.calls.map(([, , filters]) => filters.id.length),
  ).toEqual([50, 1]);
  expect(
    context.getAllByRole("button", { name: "Dokument herunterladen" }),
  ).toHaveLength(12);
  await user.click(
    context.getByRole("button", { name: "Weitere Einträge laden" }),
  );
  expect(
    context.getAllByRole("button", { name: "Dokument herunterladen" }),
  ).toHaveLength(24);
  expect(fake.readVersion).toHaveBeenCalledTimes(2);
});

it("discards the open registration draft when the selected person changes", async () => {
  const { select } = await show(true, true);
  const user = userEvent.setup();
  const firstRegistration = await openRegistration(
    user,
    await openContext(user),
  );
  await user.type(
    firstRegistration.getByLabelText("Titel"),
    "First lecturer's draft",
  );
  select(second);
  expect(screen.queryByRole("dialog")).toBeNull();
  const context = await openContext(user);
  expect(
    await context.findByRole("heading", { name: "Other person's contract" }),
  ).toBeVisible();
  expect(context.queryByText("Delegated contract")).toBeNull();
  const registration = await openRegistration(user, context);
  expect(registration.getByLabelText("Titel")).toHaveValue("");
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith("contract_registration_candidates", {
      p_user_id: second,
    }),
  );
});

it("retains the owner's download and version-specific receipt acknowledgement on the personal page", async () => {
  await show(false, false, "/profile/contracts");
  const user = userEvent.setup();
  await user.click(
    await screen.findByRole("button", { name: "Dokument herunterladen" }),
  );
  expect(fake.saveDownload).toHaveBeenCalledWith(
    "personal-document",
    "Personal contract.pdf",
    "personal-version",
  );
  await user.click(screen.getByRole("checkbox"));
  await user.click(screen.getByRole("button", { name: "Empfang bestätigen" }));
  await waitFor(() =>
    expect(fake.rpc).toHaveBeenCalledWith(
      "acknowledge_contract",
      expect.objectContaining({
        p_contract_id: "personal",
        p_sha256: "personal-hash",
      }),
    ),
  );
});

it("shows the current main contract and switches to a newer effective version without refetching", async () => {
  await i18n.changeLanguage("en");
  vi.useFakeTimers({ toFake: ["Date", "setTimeout", "clearTimeout"] });
  try {
    vi.setSystemTime(new Date("2030-04-01T00:00:00Z"));
    const current = record("current", "actor", "Fictional current contract");
    const addendum = {
      ...record("addendum", "actor", "Fictional addendum"),
      kind: "addendum",
      parent_contract_id: current.id,
      version: 2,
    };
    const newer = {
      ...record("newer", "actor", "Fictional scheduled contract"),
      effective_from: new Date(Date.now() + 2_000).toISOString(),
      version: 3,
    };
    const request = {
      order: () => request,
      range: () => request,
      abortSignal: async () => ({
        data: [
          {
            ...record("expired", "actor", "Fictional expired contract"),
            version: 4,
            status: "expired",
          },
          newer,
          addendum,
          current,
          {
            ...record("other", target, "Fictional other contract"),
            version: 9,
          },
        ],
        error: null,
      }),
    };
    fake.rpc.mockReturnValue(request);
    client = new QueryClient();
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <ProfileContract
            actor="actor"
            zone="Europe/Berlin"
            canUpload={false}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await act(async () => {
      await vi.advanceTimersByTimeAsync(100);
    });
    expect(screen.getByRole("heading", { name: current.title })).toBeVisible();
    expect(screen.queryByText(newer.title)).toBeNull();

    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_900);
    });
    expect(screen.getByRole("heading", { name: newer.title })).toBeVisible();
    expect(screen.queryByText(current.title)).toBeNull();
    expect(
      screen.getByRole("link", { name: "Contract history" }),
    ).toHaveAttribute("href", "/profile/contracts");
    expect(fake.rpc).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});
