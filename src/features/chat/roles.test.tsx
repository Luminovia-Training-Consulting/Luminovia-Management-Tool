/**
 * Regressions for staff capabilities and separate participant controls. Mocked UI projections do
 * not establish database room access.
 */
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { ChatPage } from "./chat";

const { state, rpc } = vi.hoisted(() => ({
  state: { role: "admin" },
  rpc: vi.fn(),
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "actor-a" } } }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc,
    from: () => ({
      select: () => ({
        eq: async () => ({ data: [{ role: state.role }], error: null }),
      }),
    }),
  }),
}));
afterEach(() => {
  cleanup();
  vi.clearAllMocks();
});

/** Return an awaitable RPC response that also supports PostgREST abortSignal chaining. */
function rpcResponse(data: unknown) {
  const result = Promise.resolve({ data, error: null });
  return Object.assign(result, { abortSignal: () => result });
}

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(role: string) {
  state.role = role;
  rpc.mockImplementation((name: string, args?: Record<string, unknown>) => {
    if (name === "ensure_general_chat") return rpcResponse("general-room");
    if (name === "session_directory" && args?.p_lookup === "roles")
      return rpcResponse([state.role]);
    return rpcResponse([]);
  });
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <ChatPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("chat functional role controls", () => {
  it("an administrator can access lecturer lounge and group creation without a separate lecturer role", async () => {
    setup("admin");
    const user = userEvent.setup();
    expect(
      await screen.findByRole("button", {
        name: "Gruppe erstellen",
      }),
    ).toBeEnabled();
    await user.click(
      await screen.findByRole("button", {
        name: /Dozierenden-Lounge öffnen/,
      }),
    );
    expect(rpc).toHaveBeenCalledWith("ensure_general_chat");
  });
  it.each(["participant", "owner"])(
    "%s does not receive staff-only chat controls",
    async (role) => {
      setup(role);
      await screen.findByText("Hier beginnt der Austausch.", { exact: false });
      expect(
        screen.queryByRole("button", { name: "Gruppe erstellen" }),
      ).toBeNull();
      expect(
        screen.queryByRole("button", { name: /Dozierenden-Lounge öffnen/ }),
      ).toBeNull();
    },
  );
});
