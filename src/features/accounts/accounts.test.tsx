/**
 * Regressions for permission checks before account search and retained search focus during
 * pending page requests. SDK/DOM fixtures do not replace real account API/database acceptance.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  notifyManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { FunctionsHttpError } from "@supabase/supabase-js";
import {
  act,
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { AccountsPage } from "./accounts";
import { accountRoles } from "./api";

const fake = vi.hoisted(() => ({
  adminCatalog: false,
  currentRoles: [] as string[],
  capabilities: [] as string[],
  companyAccess: false,
  directory: vi.fn(),
  invoke: vi.fn(),
  sendSetup: vi.fn(),
  rpc: vi.fn(),
}));
vi.mock("../commercial/lecturer-compensation", () => ({
  LecturerCompensation: ({ userId }: { userId: string }) => (
    <span data-testid="lecturer-compensation">{userId}</span>
  ),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "own-actor" } } }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (route: string, ...args: unknown[]) =>
      route === "session_directory" || route === "organisation_directory"
        ? fake.directory(route, ...args)
        : fake.rpc(route, ...args),
    functions: { invoke: fake.invoke },
    auth: {
      getSession: async () => ({
        data: { session: { user: { id: "own-actor" } } },
        error: null,
      }),
      resetPasswordForEmail: fake.sendSetup,
    },
  }),
}));
let client: QueryClient;

/** Render the real page in its router/query context for the interaction checks below. */
function page(entry = "/admin/accounts") {
  render(
    <MemoryRouter initialEntries={[entry]}>
      <QueryClientProvider client={client}>
        <AccountsPage />
      </QueryClientProvider>
    </MemoryRouter>,
  );
}

beforeEach(() => {
  client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  });
  fake.adminCatalog = false;
  fake.currentRoles = [];
  fake.capabilities = [];
  fake.companyAccess = false;
  fake.directory
    .mockReset()
    .mockImplementation(
      (route: string, args: { p_lookup: string; user?: string }) => {
        const lookup = route + "/" + args.p_lookup;
        const data =
          lookup === "session_directory/roles"
            ? fake.currentRoles
            : lookup === "session_directory/profile"
              ? {
                  id: args.user,
                  display_name: "Anna",
                  active: true,
                  time_zone: "Europe/Berlin",
                }
              : lookup === "organisation_directory/companies"
                ? [{ id: "company-a", name: "Fictional conversion company" }]
                : [];
        const request = Promise.resolve({ data, error: null });
        return Object.assign(request, { abortSignal: () => request });
      },
    );
  fake.invoke.mockReset();
  fake.sendSetup.mockReset().mockResolvedValue({ error: null });
  fake.rpc.mockReset();
  fake.rpc.mockImplementation(async (name: string) => ({
    data:
      name === "commission_access"
        ? { can_manage_client_memberships: fake.companyAccess }
        : fake.capabilities,
    error: null,
  }));
  fake.invoke.mockImplementation(async (path: string) => {
    if (path.endsWith("/roles"))
      return {
        data: accountRoles.map((role) => ({
          role,
          permissions: [],
          assignable: [
            ...(fake.adminCatalog ? ["admin", "management"] : []),
            "lecturer",
            "senior_lecturer",
            "client",
            "participant",
            "guest",
          ].includes(role),
        })),
        error: null,
      };
    return {
      data: {
        items: [
          {
            id: "teacher-id",
            luminovia_user_id: "LV-ABCD-1234-5678-9ABC-DEF0",
            display_name: "Anna",
            email: "anna@example.invalid",
            active: true,
            locale: "de",
            time_zone: "Europe/Berlin",
            roles: ["lecturer"],
            can_assign_roles: true,
            can_change_active: true,
          },
        ],
        total: 1,
        limit: 25,
        offset: 0,
      },
      error: null,
    };
  });
});
afterEach(async () => {
  // Detach React observers before cancelling pending search requests.
  cleanup();
  await client.cancelQueries();
  client.clear();
  // The mocked transport ignores cancellation; let its real promises finish.
  await Promise.all(
    [...fake.rpc.mock.results, ...fake.invoke.mock.results]
      .filter((result) => result.type === "return")
      .map((result) => result.value),
  );
  // Flush already-queued query notifications while jsdom still owns window.
  await act(async () => {
    await new Promise<void>((resolve) => notifyManager.schedule(resolve));
  });
});
describe("Account administration", () => {
  it.each([
    "pending",
    "changed",
    "inactive",
    "completed",
    "revoked",
    "different",
    "privileged",
  ])(
    "checks the current company account before requesting a setup link (%s)",
    async (mode) => {
      fake.capabilities = ["users.manage", "users.roles.manage"];
      fake.currentRoles = ["management"];
      const original = fake.invoke.getMockImplementation()!;
      fake.invoke.mockImplementation(async (path: string) => {
        const response = await original(path);
        if (!path.includes("/users?")) return response;
        const exact = path.includes("q=teacher-id&limit=1&offset=0");
        Object.assign(response.data.items[0], {
          roles:
            exact && mode === "privileged" ? ["client", "admin"] : ["client"],
          can_resend_setup: !(exact && mode === "completed"),
          active: !(exact && mode === "inactive"),
          can_assign_roles: !(exact && mode === "revoked"),
          id: exact && mode === "different" ? "another-id" : "teacher-id",
          email:
            exact && mode === "changed"
              ? "other@example.invalid"
              : "anna@example.invalid",
        });
        return response;
      });
      page();
      const button = await screen.findByRole("button", {
        name: "Einrichtungslink erneut senden",
      });
      expect(fake.sendSetup).not.toHaveBeenCalled();
      await userEvent.click(button);
      if (mode === "pending") {
        expect(
          await screen.findByText(/Einrichtungs-E-Mail angefordert/),
        ).toBeVisible();
        expect(fake.sendSetup).toHaveBeenCalledExactlyOnceWith(
          "anna@example.invalid",
          {
            redirectTo: window.location.origin + "/auth/callback?setup=1",
          },
        );
      } else {
        expect(await screen.findByText(/Prüfe Kontostatus/)).toBeVisible();
        expect(fake.sendSetup).not.toHaveBeenCalled();
      }
    },
  );
  it("shows account API controls only to an administrator and loads the selected target on demand", async () => {
    fake.capabilities = ["users.manage"];
    fake.currentRoles = ["management"];
    const user = userEvent.setup();
    page();
    await user.click(await screen.findByRole("button", { name: "Anna" }));
    expect(
      screen.queryByRole("button", { name: "Mein API-Zugriff" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "API-Zugriff" }),
    ).not.toBeInTheDocument();
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "account_api_access",
      expect.anything(),
    );
  });

  it("uses separate account identities for the selected target and the administrator's shortcut", async () => {
    fake.capabilities = ["users.manage"];
    fake.currentRoles = ["admin"];
    const original = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation((name: string) =>
      name === "account_api_access"
        ? {
            abortSignal: async () => ({
              data: { eligible: false, scopes: [], tokens: [] },
              error: null,
            }),
          }
        : original(name),
    );
    const user = userEvent.setup();
    page();
    const ownShortcut = await screen.findByRole("button", {
      name: "Mein API-Zugriff",
    });
    await user.click(await screen.findByRole("button", { name: "Anna" }));
    const details = screen.getByRole("dialog", { name: "Kontodetails" });
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "account_api_access",
      expect.anything(),
    );
    await user.click(
      within(details).getByRole("button", { name: "API-Zugriff" }),
    );
    expect(
      await within(details).findByText(
        /Dieses Konto kann aktuell keine neuen API-Tokens/,
      ),
    ).toBeInTheDocument();
    expect(fake.rpc).toHaveBeenCalledWith("account_api_access", {
      p_user_id: "teacher-id",
    });
    expect(
      within(details).queryByRole("button", { name: "Token erstellen" }),
    ).not.toBeInTheDocument();
    await user.keyboard("{Escape}");
    await user.click(ownShortcut);
    expect(
      await screen.findByText(
        /Dieses Konto kann aktuell keine neuen API-Tokens/,
      ),
    ).toBeInTheDocument();
    expect(fake.rpc).toHaveBeenCalledWith("account_api_access", {
      p_user_id: "own-actor",
    });
  });

  it.each(["lecturer", "admin"] as const)(
    "opens the person-bound contracts dialog in account details for a %s",
    async (role) => {
      fake.capabilities = ["users.manage", "contracts.manage"];
      const originalInvoke = fake.invoke.getMockImplementation()!;
      fake.invoke.mockImplementation(async (path: string) => {
        const result = await originalInvoke(path);
        if (path.includes("/users?")) result.data.items[0].roles = [role];
        return result;
      });
      const previous = fake.rpc.getMockImplementation()!;
      const contractPage = {
        order: () => contractPage,
        range: () => contractPage,
        abortSignal: async () => ({ data: [], error: null }),
      };
      const filter = vi.fn(() => contractPage);
      fake.rpc.mockImplementation((name: string) => {
        if (name === "commercial_access")
          return { data: { can_manage_contracts: true }, error: null };
        if (name === "commercial_people")
          return {
            select: () => ({
              eq: (_column: string, id: string) => ({
                limit: () => ({
                  abortSignal: async () => ({
                    data: id === "teacher-id" ? [{ id }] : [],
                    error: null,
                  }),
                }),
              }),
            }),
          };
        if (name === "contract_records") return { eq: filter };
        return previous(name);
      });
      page();
      const user = userEvent.setup();
      const account = await screen.findByRole("button", { name: "Anna" });
      expect(
        screen.queryByRole("button", { name: "Verträge verwalten: Anna" }),
      ).not.toBeInTheDocument();
      expect(fake.rpc).not.toHaveBeenCalledWith("commercial_people");
      await user.click(account);
      const details = await screen.findByRole("dialog", {
        name: "Kontodetails",
      });
      const contracts = await within(details).findByRole("button", {
        name: "Verträge verwalten: Anna",
      });
      await user.click(contracts);
      const dialog = await screen.findByRole("dialog", {
        name: "Verträge verwalten",
      });
      expect(dialog).toHaveAccessibleDescription("Anna");
      expect(
        await within(dialog).findByRole("button", {
          name: "Ausgeführten Vertrag hinterlegen",
        }),
      ).toBeVisible();
      expect(fake.rpc).toHaveBeenCalledWith("contract_records", {
        p_all: true,
      });
      expect(filter).toHaveBeenCalledWith("user_id", "teacher-id");
      await user.keyboard("{Escape}");
      expect(contracts).toHaveFocus();
    },
  );

  it("opens profile and expertise for the selected account and preserves profile drafts across views", async () => {
    fake.capabilities = ["users.manage", "qualifications.verify"];
    const previous = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation(async (name: string) =>
      name === "managed_profile"
        ? {
            data: {
              display_name: "Anna",
              locale: "de",
              time_zone: "Europe/Berlin",
            },
            error: null,
          }
        : previous(name),
    );
    page();
    await userEvent.click(await screen.findByRole("button", { name: "Anna" }));
    const details = within(
      screen.getByRole("dialog", { name: "Kontodetails" }),
    );
    const name = await details.findByLabelText("Anzeigename");
    await userEvent.type(name, " QA");
    expect(fake.directory).not.toHaveBeenCalledWith(
      "session_directory",
      expect.objectContaining({ p_lookup: "profile", user: "teacher-id" }),
    );
    await userEvent.click(
      details.getByRole("button", { name: "Person & Expertise" }),
    );
    expect(
      details.getByRole("button", { name: "Person & Expertise" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(details.getByTestId("lecturer-compensation")).toHaveTextContent(
      "teacher-id",
    );
    expect(details.getByTestId("lecturer-compensation")).toBeVisible();
    await waitFor(() => {
      expect(fake.directory).toHaveBeenCalledWith(
        "session_directory",
        expect.objectContaining({ p_lookup: "profile", user: "teacher-id" }),
      );
      expect(fake.directory).toHaveBeenCalledWith(
        "session_directory",
        expect.objectContaining({ p_lookup: "expertise", user: "teacher-id" }),
      );
    });
    await userEvent.click(details.getByRole("button", { name: "Profil" }));
    expect(details.getByLabelText("Anzeigename")).toHaveValue("Anna QA");
  });
  it("does not request the private account directory before administrative permission is available", async () => {
    page();
    await screen.findByText(
      /Für die Kontoverwaltung sind aktuelle Verwaltungsrechte/,
    );
    expect(fake.invoke).not.toHaveBeenCalled();
    expect(screen.queryByText("anna@example.invalid")).not.toBeInTheDocument();
  });
  it("coalesces typing, retains focus and cancels the pending search before displaying its successor", async () => {
    fake.capabilities = ["users.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    let pendingSignal: AbortSignal | undefined;
    fake.invoke.mockImplementation(
      (path: string, options?: { signal?: AbortSignal }) => {
        if (path.includes("q=Other")) {
          pendingSignal = options?.signal;
          return new Promise((resolve) => {
            options?.signal?.addEventListener("abort", () =>
              resolve({ data: null, error: new Error("aborted") }),
            );
            if (!options?.signal)
              resolve({ data: null, error: new Error("missing signal") });
          });
        }
        return previous(path);
      },
    );
    const directoryRequests = () =>
      fake.invoke.mock.calls
        .map(([path]) => path)
        .filter((path) => String(path).startsWith("accounts/v1/users?"));
    page();
    const input = await screen.findByRole("searchbox", {
      name: "Konten suchen",
    });
    await userEvent.type(input, "Other");
    expect(directoryRequests()).toEqual([
      "accounts/v1/users?q=&limit=25&offset=0",
    ]);
    await waitFor(() => expect(pendingSignal).toBeInstanceOf(AbortSignal));
    expect(input).toHaveFocus();
    expect(input).toHaveValue("Other");
    await userEvent.clear(input);
    await userEvent.type(input, "Anna");
    await waitFor(() => expect(pendingSignal?.aborted).toBe(true));
    expect(directoryRequests()).toEqual([
      "accounts/v1/users?q=&limit=25&offset=0",
      "accounts/v1/users?q=Other&limit=25&offset=0",
      "accounts/v1/users?q=Anna&limit=25&offset=0",
    ]);
    expect(input).toHaveFocus();
    expect(input).toHaveValue("Anna");
    expect(await screen.findByText("anna@example.invalid")).toBeVisible();
    expect(
      screen.getByText("LV-ABCD-1234-5678-9ABC-DEF0", { exact: true }),
    ).toBeVisible();
  });

  it("keeps the search usable after a failed directory request", async () => {
    fake.capabilities = ["users.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation((path: string) =>
      path.includes("q=missing")
        ? Promise.resolve({ data: null, error: new Error("request failed") })
        : previous(path),
    );
    page();
    const input = await screen.findByRole("searchbox", {
      name: "Konten suchen",
    });
    await userEvent.type(input, "missing");
    await screen.findByRole("alert");
    expect(input).toBeVisible();
    expect(input).toHaveFocus();
    expect(input).toHaveValue("missing");
    await userEvent.clear(input);
    await userEvent.type(input, "Anna");
    await waitFor(() =>
      expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
    );
    expect(await screen.findByText("anna@example.invalid")).toBeVisible();
  });

  it("opens one invitation workflow and preserves a pending draft until email delivery is confirmed", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    let deliver!: (value: { data: { status: "sent" }; error: null }) => void;
    const delivery = new Promise((resolve) => {
      deliver = resolve;
    });
    fake.invoke.mockImplementation((path: string) =>
      path.endsWith("/invitations") ? delivery : previous(path),
    );
    page();
    const user = userEvent.setup();
    const entry = await screen.findByRole("button", {
      name: "Benutzerkonto erstellen",
    });
    expect(screen.queryByText("Konto einladen")).not.toBeInTheDocument();
    await user.click(entry);
    const dialog = within(
      await screen.findByRole("dialog", { name: "Benutzerkonto erstellen" }),
    );
    const role = dialog.getByLabelText("Kontorolle");
    await dialog.findByRole("option", { name: "Gast" });
    expect(
      dialog.queryByRole("option", { name: "Administration" }),
    ).not.toBeInTheDocument();
    await user.selectOptions(role, "lecturer");
    expect(role).toHaveAccessibleDescription(/Lehraufträge übernehmen/);
    await user.selectOptions(role, "guest");
    expect(role).toHaveAccessibleDescription(
      /Eigenes Profil und Einstellungen/,
    );
    await user.type(dialog.getByLabelText("E-Mail"), "Guest@EXAMPLE.INVALID");
    await user.click(dialog.getByRole("button", { name: "Einladung senden" }));
    await waitFor(() =>
      expect(fake.invoke).toHaveBeenCalledWith("accounts/v1/invitations", {
        method: "POST",
        body: {
          email: "guest@example.invalid",
          display_name: "",
          role: "guest",
          organisation_id: null,
          idempotency_key: expect.any(String),
        },
      }),
    );
    await user.keyboard("{Escape}");
    expect(dialog.getByRole("button", { name: "Schließen" })).toBeDisabled();
    await act(async () => deliver({ data: { status: "sent" }, error: null }));
    expect(await dialog.findByText(/Einladung wurde versandt/)).toBeVisible();
  });

  it("shows a confirmed invitation limit and retains the email and role", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation((path: string) =>
      path.endsWith("/invitations")
        ? Promise.resolve({
            data: null,
            error: new FunctionsHttpError(
              Response.json({ status: "throttled" }, { status: 429 }),
            ),
          })
        : previous(path),
    );
    page();
    const user = userEvent.setup();
    await user.click(
      await screen.findByRole("button", { name: "Benutzerkonto erstellen" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Benutzerkonto erstellen" }),
    );
    const email = dialog.getByLabelText("E-Mail");
    const role = dialog.getByLabelText("Kontorolle");
    await dialog.findByRole("option", { name: "Gast" });
    await user.type(email, "guest@example.invalid");
    await user.selectOptions(role, "guest");
    await user.click(dialog.getByRole("button", { name: "Einladung senden" }));
    expect(await dialog.findByRole("alert")).toHaveTextContent(
      "Das Einladungslimit ist erreicht",
    );
    expect(email).toHaveValue("guest@example.invalid");
    expect(role).toHaveValue("guest");
  });

  it("opens the same invitation with inline company creation selected from the company directory", async () => {
    fake.capabilities = [
      "users.manage",
      "users.roles.manage",
      "organisations.manage",
    ];
    fake.companyAccess = true;
    page("/admin/accounts?company=new");
    const user = userEvent.setup();
    const dialog = within(
      await screen.findByRole("dialog", { name: "Benutzerkonto erstellen" }),
    );
    await dialog.findByRole("option", { name: "Unternehmen" });
    expect(dialog.getByLabelText("Kontorolle")).toHaveValue("client");
    expect(await dialog.findByLabelText("Name der Organisation")).toBeVisible();
    await user.keyboard("{Escape}");
    await user.click(
      screen.getByRole("button", { name: "Benutzerkonto erstellen" }),
    );
    expect(screen.getByLabelText("Kontorolle")).toHaveValue("");
    expect(
      screen.queryByLabelText("Name der Organisation"),
    ).not.toBeInTheDocument();
  });

  it("offers only server-approved subordinate roles in editing and invitations", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    await userEvent.click(edit);
    expect(
      await screen.findByRole("checkbox", { name: "Senior-Dozent:in" }),
    ).toBeVisible();
    expect(
      screen.getByRole("checkbox", { name: "Gast" }),
    ).toHaveAccessibleDescription(/Eigenes Profil und Einstellungen/);

    const roleGroup = within(screen.getByRole("group", { name: "Kontorolle" }));
    expect(
      roleGroup.getByRole("checkbox", { name: "Kursteilnehmer:in" }),
    ).toBeVisible();
    for (const option of roleGroup.getAllByRole("checkbox")) {
      expect(option).toHaveAccessibleDescription(/\S+/);
    }
    expect(
      screen.queryByRole("checkbox", { name: "Plattformmanagement" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("checkbox", { name: "Administration" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("option", { name: "Plattformmanagement" }),
    ).not.toBeInTheDocument();
  });
  it("lets administrators edit a peer's roles and profile and offers reviewed deletion", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    fake.adminCatalog = true;
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation(async (path: string) => {
      if (path.endsWith("/deletions/access"))
        return { data: { can_admin: true, kinds: ["account"] }, error: null };
      const result = await previous(path);
      if (path.includes("/users?"))
        Object.assign(result.data.items[0], {
          roles: ["admin"],
          can_change_active: true,
        });
      return result;
    });
    const rpc = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation(async (name: string) =>
      name === "managed_profile"
        ? {
            data: {
              display_name: "Anna",
              locale: "de",
              time_zone: "Europe/Berlin",
            },
            error: null,
          }
        : rpc(name),
    );
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    expect(
      await screen.findByRole("button", { name: "Endgültig löschen: Anna" }),
    ).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "Anna" }));
    const details = within(await screen.findByRole("dialog"));
    expect(await details.findByLabelText("Anzeigename")).toHaveValue("Anna");
    await userEvent.click(
      details.getByRole("button", { name: "Zugang sperren" }),
    );
    expect(
      await screen.findByRole("dialog", { name: "Zugang sperren" }),
    ).toBeVisible();
    expect(fake.rpc).not.toHaveBeenCalledWith(
      "set_user_active",
      expect.anything(),
    );
    await userEvent.keyboard("{Escape}");
    await userEvent.keyboard("{Escape}");
    await userEvent.click(edit);
    expect(
      await screen.findByRole("checkbox", { name: "Administration" }),
    ).toBeChecked();
    expect(
      screen.getByRole("checkbox", { name: "Plattformmanagement" }),
    ).toBeVisible();
    expect(
      screen.queryByRole("checkbox", {
        name: "Plattformleitung",
      }),
    ).not.toBeInTheDocument();
  });
  it("adds management and learner capabilities while preserving the existing lecturer role", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    fake.adminCatalog = true;
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    await userEvent.click(edit);
    expect(screen.getByRole("checkbox", { name: "Dozent:in" })).toBeChecked();
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Plattformmanagement" }),
    );
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Kursteilnehmer:in" }),
    );
    expect(
      screen.getByText(/An eingeschriebenen Kursen teilnehmen/),
    ).toBeVisible();
    await userEvent.click(
      screen.getByRole("button", { name: "Rollen speichern" }),
    );
    const confirmation = await screen.findByRole("dialog", {
      name: "Rollen für Anna ändern?",
    });
    await userEvent.click(
      within(confirmation).getByRole("button", { name: "Rollen speichern" }),
    );
    await waitFor(() =>
      expect(fake.invoke).toHaveBeenCalledWith(
        "accounts/v1/users/teacher-id/roles",
        {
          method: "PUT",
          body: {
            roles: ["lecturer", "management", "participant"],
            expected_roles: ["lecturer"],
          },
        },
      ),
    );
  });
  it("rebases role choices after a conflicting update and requires a new confirmation", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    let conflicts = 0;
    fake.invoke.mockImplementation(
      async (path: string, options: { method: string }) => {
        if (options.method === "PUT" && conflicts++ === 0) {
          return {
            data: null,
            error: new FunctionsHttpError(
              new Response(
                JSON.stringify({ error: "account_access_conflict" }),
                { status: 409 },
              ),
            ),
          };
        }
        const result = await previous(path);
        if (path.includes("q=teacher-id"))
          result.data.items[0].roles = ["guest", "lecturer"];
        return result;
      },
    );
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    await userEvent.click(edit);
    let editor = within(
      screen.getByRole("dialog", { name: "Rollen bearbeiten" }),
    );
    await userEvent.click(
      editor.getByRole("checkbox", { name: "Kursteilnehmer:in" }),
    );
    await userEvent.click(
      editor.getByRole("button", { name: "Rollen speichern" }),
    );
    let confirm = within(
      await screen.findByRole("dialog", { name: "Rollen für Anna ändern?" }),
    );
    await userEvent.click(
      confirm.getByRole("button", { name: "Rollen speichern" }),
    );
    await userEvent.click(
      await confirm.findByRole("button", { name: "Aktuelle Rollen laden" }),
    );
    editor = within(
      await screen.findByRole("dialog", { name: "Rollen bearbeiten" }),
    );
    expect(editor.getByRole("checkbox", { name: "Gast" })).toBeChecked();
    expect(
      editor.getByRole("checkbox", { name: "Kursteilnehmer:in" }),
    ).toBeChecked();
    expect(conflicts).toBe(1);
    await userEvent.click(
      editor.getByRole("button", { name: "Rollen speichern" }),
    );
    confirm = within(
      await screen.findByRole("dialog", { name: "Rollen für Anna ändern?" }),
    );
    await userEvent.click(
      confirm.getByRole("button", { name: "Rollen speichern" }),
    );
    await waitFor(() =>
      expect(fake.invoke).toHaveBeenCalledWith(
        "accounts/v1/users/teacher-id/roles",
        {
          method: "PUT",
          body: {
            roles: ["guest", "lecturer", "participant"],
            expected_roles: ["guest", "lecturer"],
          },
        },
      ),
    );
  });
  it("requires an authorised organisation before converting a lecturer to a company", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    await userEvent.click(edit);
    await userEvent.click(
      await screen.findByRole("checkbox", { name: "Dozent:in" }),
    );
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Unternehmen" }),
    );
    expect(
      screen.getByRole("button", { name: "Rollen speichern" }),
    ).toBeDisabled();
    expect(
      screen.getByText(
        "Für die Zuordnung eines Unternehmens sind aktuelle Verwaltungsrechte erforderlich.",
      ),
    ).toBeVisible();
    expect(
      fake.invoke.mock.calls.some((call) => call[1]?.method === "PUT"),
    ).toBe(false);
  });
  it("sends company role conversion and chosen organisation together after confirmation", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    fake.companyAccess = true;
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    await userEvent.click(edit);
    await userEvent.click(
      await screen.findByRole("checkbox", { name: "Dozent:in" }),
    );
    await userEvent.click(
      screen.getByRole("checkbox", { name: "Unternehmen" }),
    );
    expect(
      screen.getByRole("button", { name: "Rollen speichern" }),
    ).toBeDisabled();
    await userEvent.selectOptions(
      await screen.findByLabelText("Zugeordnetes Unternehmen"),
      "company-a",
    );
    await userEvent.click(
      screen.getByRole("button", { name: "Rollen speichern" }),
    );
    await userEvent.click(
      screen.getAllByRole("button", { name: "Rollen speichern" }).at(-1)!,
    );
    await waitFor(() =>
      expect(fake.invoke).toHaveBeenCalledWith(
        "accounts/v1/users/teacher-id/roles",
        {
          method: "PUT",
          body: {
            roles: ["client"],
            expected_roles: ["lecturer"],
            organisation_id: "company-a",
          },
        },
      ),
    );
  });
  it("assigns an existing organisation directly from a company account's details", async () => {
    fake.capabilities = [
      "users.manage",
      "users.roles.manage",
      "organisations.manage",
    ];
    fake.companyAccess = true;
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation(async (path: string) => {
      const result = await previous(path);
      if (path.includes("/users?")) result.data.items[0].roles = ["client"];
      return result;
    });
    page();
    await userEvent.click(await screen.findByRole("button", { name: "Anna" }));
    const details = within(
      screen.getByRole("dialog", { name: "Kontodetails" }),
    );
    await userEvent.type(
      await details.findByRole("searchbox", { name: "Organisationen suchen" }),
      "conversion",
    );
    await userEvent.selectOptions(
      details.getByLabelText("Zugeordnetes Unternehmen"),
      "company-a",
    );
    await userEvent.click(
      details.getByRole("button", { name: "Organisation zuordnen" }),
    );
    expect(fake.invoke).toHaveBeenCalledWith(
      "accounts/v1/users/teacher-id/organisations/company-a",
      {
        method: "PUT",
      },
    );
    await details.findByText("Organisationszugriff wurde aktualisiert.");
    expect(fake.invoke).not.toHaveBeenCalledWith(
      "accounts/v1/users/teacher-id/roles",
      expect.anything(),
    );
  });
  it("does not mount lecturer compensation for a company account", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation(async (path: string) => {
      const result = await previous(path);
      if (path.includes("/users?")) result.data.items[0].roles = ["client"];
      return result;
    });
    page();
    const edit = await screen.findByRole("button", {
      name: "Rollen bearbeiten",
    });
    await waitFor(() => expect(edit).toBeEnabled());
    await userEvent.click(edit);
    expect(
      screen.queryByTestId("lecturer-compensation"),
    ).not.toBeInTheDocument();
  });
  it("shows own shortcuts and saves the administrator’s combined roles and company together", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    fake.adminCatalog = true;
    fake.companyAccess = true;
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation(async (path: string) => {
      const result = await previous(path);
      if (path.includes("/users?")) {
        Object.assign(result.data.items[0], {
          id: "own-actor",
          roles: ["admin"],
          can_assign_roles: false,
          can_change_active: false,
        });
      }
      return result;
    });
    page();
    await userEvent.click(await screen.findByRole("button", { name: "Anna" }));
    expect(
      await screen.findByRole("link", {
        name: "Mein Profil und meine Expertise",
      }),
    ).toHaveAttribute("href", "/profile");
    await userEvent.keyboard("{Escape}");
    expect(
      screen.getByRole("link", { name: "Meine Verträge" }),
    ).toHaveAttribute("href", "/profile/contracts");
    const roles = await screen.findByRole("button", { name: "Meine Rollen" });
    await waitFor(() => expect(roles).toBeEnabled());
    await userEvent.click(roles);
    const dialog = within(screen.getByRole("dialog", { name: "Meine Rollen" }));
    expect(dialog.getAllByRole("checkbox")).toHaveLength(5);
    expect(
      dialog.getByRole("checkbox", { name: "Administration" }),
    ).toBeChecked();
    expect(
      dialog.queryByRole("checkbox", { name: "Senior-Dozent:in" }),
    ).not.toBeInTheDocument();
    for (const name of [
      "Plattformmanagement",
      "Dozent:in",
      "Kursteilnehmer:in",
      "Unternehmen",
    ])
      await userEvent.click(dialog.getByRole("checkbox", { name }));
    const save = dialog.getByRole("button", { name: "Rollen speichern" });
    expect(save).toBeDisabled();
    await userEvent.selectOptions(
      await dialog.findByLabelText("Zugeordnetes Unternehmen"),
      "company-a",
    );
    await userEvent.click(save);
    const confirm = within(
      await screen.findByRole("dialog", { name: "Rollen für Anna ändern?" }),
    );
    await userEvent.click(
      confirm.getByRole("button", { name: "Rollen speichern" }),
    );
    await waitFor(() =>
      expect(fake.rpc).toHaveBeenCalledWith("set_account_roles_checked", {
        p_user_id: "own-actor",
        p_roles: ["admin", "management", "lecturer", "participant", "client"],
        p_expected_roles: ["admin"],
        p_organisation_id: "company-a",
      }),
    );
  });
  it("confirms relinquishing administration and surfaces the last-admin denial", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    fake.adminCatalog = true;
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation(async (path: string) => {
      const result = await previous(path);
      if (path.includes("/users?"))
        Object.assign(result.data.items[0], {
          id: "own-actor",
          roles: ["admin", "management"],
        });
      return result;
    });
    const priorRpc = fake.rpc.getMockImplementation()!;
    fake.rpc.mockImplementation((name: string, args: unknown) =>
      name === "set_account_roles_checked"
        ? Promise.resolve({
            data: null,
            error: { message: "Last active administrator protected" },
          })
        : priorRpc(name, args),
    );
    page();
    const own = await screen.findByRole("button", { name: "Meine Rollen" });
    await waitFor(() => expect(own).toBeEnabled());
    await userEvent.click(own);
    const dialog = within(screen.getByRole("dialog", { name: "Meine Rollen" }));
    await userEvent.click(
      dialog.getByRole("checkbox", { name: "Administration" }),
    );
    await userEvent.click(
      dialog.getByRole("button", { name: "Rollen speichern" }),
    );
    const confirm = within(
      await screen.findByRole("dialog", { name: "Rollen für Anna ändern?" }),
    );
    expect(confirm.getByText(/Ein anderes Administrationskonto/)).toBeVisible();
    await userEvent.click(
      confirm.getByRole("button", { name: "Rollen speichern" }),
    );
    expect(await confirm.findByRole("alert")).toHaveTextContent(
      "Mindestens ein anderes aktives Administrationskonto",
    );
    expect(fake.rpc).toHaveBeenCalledWith("set_account_roles_checked", {
      p_user_id: "own-actor",
      p_roles: ["management"],
      p_expected_roles: ["admin", "management"],
    });
  });
  it("does not offer editing for a server-protected target", async () => {
    fake.capabilities = ["users.manage", "users.roles.manage"];
    const previous = fake.invoke.getMockImplementation()!;
    fake.invoke.mockImplementation(async (path: string) => {
      const result = await previous(path);
      if (path.includes("/users?"))
        result.data.items[0].can_assign_roles = false;
      return result;
    });
    page();
    await screen.findByText("anna@example.invalid");
    expect(
      screen.queryByRole("button", {
        name: "Rollen bearbeiten",
      }),
    ).not.toBeInTheDocument();
  });
});
