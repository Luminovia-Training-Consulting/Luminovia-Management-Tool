/** Exercise server-confirmed planning token setup and one-time credential handling with fictional data. */
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, expect, it, vi } from "vitest";
import { AccountApiAccessPanel } from "./account-api-access";
import type { AccountApiScope } from "./account-api-access-api";

const rpc = vi.hoisted(() => vi.fn());
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));

const target = "0b4b1b94-97d9-4bf8-adf8-4253440d59ee";
const token = {
  id: "0829bc28-80e8-496a-8042-f1560a1e4fab",
  label: "Fiktiver Planer",
  scopes: ["planning.read"],
  created_at: "2026-12-10T10:00:00+00:00",
  expires_at: "2027-01-09T10:00:00+00:00",
  last_used_at: null,
  revoked_at: null as string | null,
};
const secret = `lvp_${token.id}_${"a".repeat(64)}`;
let client: QueryClient;

/** Render the panel with a disposable query cache containing no other account data. */
function panel() {
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const busy = vi.fn();
  const renderPanel = () => (
    <QueryClientProvider client={client}>
      <AccountApiAccessPanel
        actorId="fictional-admin"
        userId={target}
        onBusyChange={busy}
      />
    </QueryClientProvider>
  );
  const result = render(renderPanel());
  return { ...result, busy, renderPanel };
}

afterEach(async () => {
  cleanup();
  await client.cancelQueries();
  client.clear();
  rpc.mockReset();
});

it("grants access, issues a narrower token, forgets the credential on close, and revokes the exact token", async () => {
  let scopes: AccountApiScope[] = [];
  let tokens: (typeof token)[] = [];
  rpc.mockImplementation(
    (operation: string, args: { p_scopes: AccountApiScope[] }) => {
      if (operation === "account_api_access")
        return {
          abortSignal: async () => ({
            data: { eligible: true, scopes, tokens },
            error: null,
          }),
        };
      if (operation === "set_account_api_access") {
        scopes = args.p_scopes;
        return { data: { eligible: true, scopes, tokens }, error: null };
      }
      if (operation === "issue_account_api_token") {
        tokens = [token];
        return { data: { token, credential: secret }, error: null };
      }
      if (operation === "revoke_account_api_token") {
        tokens = [{ ...token, revoked_at: "2026-12-10T11:00:00+00:00" }];
        return { data: tokens[0], error: null };
      }
      throw new Error("Unexpected fictional RPC");
    },
  );
  const user = userEvent.setup();
  const first = panel();
  const read = "Kurse, Kursvorlagen und Aufträge lesen";
  const grant = await screen.findByRole("group", {
    name: "Für das Konto freigegebene Rechte",
  });
  expect(
    screen.queryByRole("button", { name: "Token erstellen" }),
  ).not.toBeInTheDocument();
  await user.click(within(grant).getByRole("checkbox", { name: read }));
  await user.click(
    within(grant).getByRole("checkbox", { name: /prüfen und anwenden/ }),
  );
  await user.click(
    screen.getByRole("button", { name: "API-Rechte speichern" }),
  );
  const tokenPermissions = await screen.findByRole("group", {
    name: "Rechte des neuen Tokens",
  });
  await waitFor(() =>
    expect(
      within(tokenPermissions).getByRole("checkbox", { name: read }),
    ).toBeEnabled(),
  );
  await user.type(screen.getByLabelText("Token-Name"), token.label);
  await user.click(
    within(tokenPermissions).getByRole("checkbox", { name: read }),
  );
  await user.click(screen.getByRole("button", { name: "Token erstellen" }));
  expect(await screen.findByText(secret)).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("set_account_api_access", {
    p_user_id: target,
    p_scopes: ["planning.read", "planning.write"],
    p_expected_scopes: [],
  });
  expect(rpc).toHaveBeenCalledWith("issue_account_api_token", {
    p_user_id: target,
    p_label: token.label,
    p_scopes: ["planning.read"],
    p_days: 30,
  });
  expect(
    JSON.stringify(
      client
        .getQueryCache()
        .getAll()
        .map((entry) => entry.state.data),
    ),
  ).not.toContain(secret);
  expect(client.getMutationCache().getAll()).toHaveLength(0);
  expect(first.busy).toHaveBeenCalledWith(true);
  first.unmount();
  render(first.renderPanel());
  await screen.findByText(token.label);
  expect(screen.queryByText(secret)).not.toBeInTheDocument();
  const revoke = screen.getByRole("button", { name: "Token widerrufen" });
  await waitFor(() => expect(revoke).toBeEnabled());
  await user.click(revoke);
  expect(rpc).not.toHaveBeenCalledWith(
    "revoke_account_api_token",
    expect.anything(),
  );
  await user.click(screen.getByRole("button", { name: "Widerruf bestätigen" }));
  expect(await screen.findByText("Widerrufen")).toBeVisible();
  expect(rpc).toHaveBeenCalledWith("revoke_account_api_token", {
    p_user_id: target,
    p_token_id: token.id,
  });
});

it("keeps a stale permission draft from overwriting the concurrent server selection", async () => {
  let scopes: AccountApiScope[] = [];
  rpc.mockImplementation((operation: string) => {
    if (operation === "account_api_access")
      return {
        abortSignal: async () => ({
          data: { eligible: true, scopes, tokens: [] },
          error: null,
        }),
      };
    if (operation === "set_account_api_access") {
      scopes = ["planning.write"];
      return {
        data: null,
        error: { code: "40001", message: "private error details" },
      };
    }
    throw new Error("Unexpected fictional RPC");
  });
  const user = userEvent.setup();
  panel();
  const grant = await screen.findByRole("group", {
    name: "Für das Konto freigegebene Rechte",
  });
  const read = within(grant).getByRole("checkbox", {
    name: "Kurse, Kursvorlagen und Aufträge lesen",
  });
  const write = within(grant).getByRole("checkbox", {
    name: /prüfen und anwenden/,
  });
  await user.click(read);
  await user.click(
    screen.getByRole("button", { name: "API-Rechte speichern" }),
  );
  const reload = await screen.findByRole("button", {
    name: "Aktuelle API-Rechte übernehmen",
  });
  expect(screen.queryByText("private error details")).not.toBeInTheDocument();
  await user.click(reload);
  expect(read).not.toBeChecked();
  expect(write).toBeChecked();
  expect(
    screen.getByRole("button", { name: "API-Rechte speichern" }),
  ).toBeDisabled();
});
