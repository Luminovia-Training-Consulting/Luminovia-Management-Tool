/** Component/DTO regressions protect cursor fidelity, draft lifetime and safe links. */
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  onlineManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import { useState } from "react";
import { MemoryRouter, Outlet, Route, Routes } from "react-router-dom";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import i18n from "../../lib/i18n";
import { PortalSearch, type SearchSession } from "./search";
import { unifiedSearchQuery } from "./unified-api";
import { unifiedSearchPageSchema } from "./unified-schema";

const state = vi.hoisted(() => ({
  rpc: vi.fn(),
  actor: "actor-a",
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: state.actor } } }),
}));
const clients: QueryClient[] = [];
const row = {
  id: "48a4e00a-5dbb-44f5-8bc0-5a52f77c771d",
  kind: "forum",
  title: "Needle discussion",
  detail: "",
  url: "/forum?thread=48a4e00a-5dbb-44f5-8bc0-5a52f77c771d",
};
beforeEach(async () => {
  await i18n.changeLanguage("de");
  state.actor = "actor-a";
  state.rpc.mockImplementation((_name, args) => {
    const data = args.p_after_id
      ? { items: [], has_more: false, next_cursor: null }
      : {
          items: [row],
          has_more: true,
          next_cursor: {
            kind: "forum",
            title: "i\u0307 server cursor",
            id: row.id,
          },
        };
    const request = Promise.resolve({ data, error: null });
    return Object.assign(request, { abortSignal: () => request });
  });
});
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.clearAllMocks();
  vi.restoreAllMocks();
  onlineManager.setOnline(true);
});

function view(kind = "forum") {
  function FixtureShell() {
    const search: SearchSession = useState({ q: "Needle", kind });
    return <Outlet context={search} />;
  }
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  clients.push(client);
  return render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={["/search"]}>
        <Routes>
          <Route element={<FixtureShell />}>
            <Route path="search" element={<PortalSearch />} />
          </Route>
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

it("uses authenticated server search and exact server-provided stable cursor rather than locale-guessing or client-side truncation", async () => {
  view();
  expect(
    await screen.findByRole("link", { name: /Needle discussion/ }),
  ).toHaveAttribute("href", "/chats/forum?thread=" + row.id);
  await userEvent.click(
    screen.getByRole("button", { name: "Weitere Treffer laden" }),
  );
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith("unified_search", {
      p_query: "Needle",
      p_kind: "forum",
      p_after_kind: "forum",
      p_after_title: "i\u0307 server cursor",
      p_after_id: row.id,
      p_limit: 40,
    }),
  );
  expect(state.rpc.mock.calls.every(([, args]) => !("p_user_id" in args))).toBe(
    true,
  );
  expect(unifiedSearchQuery("actor-a", "Needle", "").queryKey).not.toEqual(
    unifiedSearchQuery("actor-b", "Needle", "").queryKey,
  );
});
it("keeps forum hits and stops at the retired articles in all-area search", async () => {
  const article = {
    id: "fc41566c-414f-4773-bd13-a4654e314656",
    kind: "wiki",
    title: "Needle historic article",
    detail: "Unlisted content",
    url: "/wiki?page=fc41566c-414f-4773-bd13-a4654e314656",
  };
  state.rpc.mockImplementation(() => ({
    abortSignal: async () => ({
      data: {
        items: [row, article],
        has_more: true,
        next_cursor: { kind: "wiki", title: article.title, id: article.id },
      },
      error: null,
    }),
  }));
  view("");
  expect(
    await screen.findByRole("link", { name: /Needle discussion/ }),
  ).toBeVisible();
  expect(screen.queryByText(article.title)).not.toBeInTheDocument();
  expect(
    screen.queryByRole("option", { name: "Fachartikel" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Weitere Treffer laden" }),
  ).not.toBeInTheDocument();
  expect(state.rpc).toHaveBeenCalledOnce();
});
it("resubmits the same search from the first page without replaying previously loaded pages", async () => {
  view();
  await screen.findByRole("link", { name: /Needle discussion/ });
  await userEvent.click(
    screen.getByRole("button", { name: "Weitere Treffer laden" }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: "Weitere Treffer laden" }),
    ).not.toBeInTheDocument(),
  );
  const data = {
    items: [{ ...row, title: "Fresh result" }],
    has_more: false,
    next_cursor: null,
  };
  state.rpc.mockImplementation(() => ({
    abortSignal: async () => ({ data, error: null }),
  }));
  await userEvent.click(screen.getByRole("button", { name: "Suchen" }));
  expect(
    await screen.findByRole("link", { name: /Fresh result/ }),
  ).toBeVisible();
  expect(state.rpc.mock.calls.map(([, args]) => args.p_after_id)).toEqual([
    null,
    row.id,
    null,
  ]);
});

it("discards unobserved private results rather than replaying loaded cursors on return", async () => {
  const { unmount } = view();
  await screen.findByRole("link", { name: /Needle discussion/ });
  const client = clients.at(-1)!;
  const key = unifiedSearchQuery("actor-a", "Needle", "forum").queryKey;
  expect(client.getQueryData(key)).toBeDefined();
  unmount();
  await waitFor(() => expect(client.getQueryState(key)).toBeUndefined());
});

it("keeps the same focused field when a new search is submitted via Enter", async () => {
  view();
  const user = userEvent.setup();
  const field = screen.getByRole("searchbox", { name: "Suchbegriff" });
  await user.clear(field);
  await user.type(field, "  Different search  {Enter}");
  expect(screen.getByRole("searchbox", { name: "Suchbegriff" })).toBe(field);
  expect(field).toHaveFocus();
  expect(field).toHaveValue("Different search");
  await waitFor(() =>
    expect(state.rpc).toHaveBeenCalledWith(
      "unified_search",
      expect.objectContaining({ p_query: "Different search", p_kind: "forum" }),
    ),
  );
});

it("preserves an unsaved search across language changes", async () => {
  view();
  const field = await screen.findByRole("searchbox", { name: "Suchbegriff" });
  await userEvent.clear(field);
  await userEvent.type(field, "My draft");
  await act(() => i18n.changeLanguage("en"));
  expect(screen.getByRole("searchbox", { name: "Search term" })).toBe(field);
  expect(field).toHaveValue("My draft");
});
it.each([
  {
    items: [{ ...row, kind: "tasks", url: "/workbench?task=" + row.id }],
    has_more: false,
    next_cursor: null,
  },
  {
    items: [{ ...row, url: "javascript:alert(1)" }],
    has_more: false,
    next_cursor: null,
  },
  {
    items: [{ ...row, url: "/\\foreign.example.invalid" }],
    has_more: false,
    next_cursor: null,
  },
  {
    items: [{ ...row, url: "//foreign.example.invalid" }],
    has_more: false,
    next_cursor: null,
  },
  {
    items: [{ ...row, kind: "private-database" }],
    has_more: false,
    next_cursor: null,
  },
  { items: [row], has_more: true, next_cursor: null },
])(
  "rejects malformed or executable results before rendering: %j",
  (invalid) => {
    expect(unifiedSearchPageSchema.safeParse(invalid).success).toBe(false);
  },
);

it("reports offline search and hides previous results until the browser reconnects", async () => {
  const connectivity = vi
    .spyOn(navigator, "onLine", "get")
    .mockReturnValue(true);
  view();
  const hit = await screen.findByRole("link", { name: /Needle discussion/ });
  const requests = state.rpc.mock.calls.length;
  connectivity.mockReturnValue(false);
  act(() => window.dispatchEvent(new Event("offline")));
  expect(
    await screen.findByText(
      "Verbinde dich mit dem Internet, um die Suche zu verwenden.",
    ),
  ).toBeVisible();
  expect(hit).not.toBeInTheDocument();
  expect(state.rpc).toHaveBeenCalledTimes(requests);
  connectivity.mockReturnValue(true);
  act(() => window.dispatchEvent(new Event("online")));
  expect(
    await screen.findByRole("link", { name: /Needle discussion/ }),
  ).toBeVisible();
  await waitFor(() =>
    expect(state.rpc.mock.calls.length).toBeGreaterThan(requests),
  );
});

it.each([503, 403])(
  "handles HTTP %s on the second page according to the failure type",
  async (status) => {
    const normal = state.rpc.getMockImplementation()!;
    let fail = true;
    state.rpc.mockImplementation((name, args) => {
      if (args.p_after_id && fail) {
        fail = false;
        return {
          abortSignal: async () => ({
            data: null,
            status,
            error: { code: status === 403 ? "42501" : "" },
          }),
        };
      }
      return normal(name, args);
    });
    view();
    const user = userEvent.setup();
    const hit = await screen.findByRole("link", {
      name: /Needle discussion/,
    });
    await user.click(
      screen.getByRole("button", { name: "Weitere Treffer laden" }),
    );
    if (status === 503) {
      const retry = await screen.findByRole("button", {
        name: "Weitere Ergebnisse erneut laden",
      });
      expect(hit).toBeVisible();
      await user.click(retry);
      await waitFor(() =>
        expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
      );
      expect(state.rpc.mock.calls.map(([, args]) => args.p_after_id)).toEqual([
        null,
        row.id,
        row.id,
      ]);
    } else {
      expect(await screen.findByRole("alert")).toBeVisible();
      expect(hit).not.toBeInTheDocument();
      expect(
        screen.getByRole("button", { name: "Erneut versuchen" }),
      ).toBeVisible();
    }
  },
);
