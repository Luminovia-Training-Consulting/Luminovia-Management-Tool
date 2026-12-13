/**
 * Regressions for confirmed board transitions and prohibition of drag-based claim success. UI
 * fixtures do not replace actual transactional allocation checks.
 */
import { afterEach, expect, it, vi } from "vitest";
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  QueryClient,
  QueryClientProvider,
  QueryObserver,
} from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../lib/i18n";
import { OfferBoard } from "./board";

const state = vi.hoisted(() => ({ rpc: vi.fn(), online: true }));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: "actor" } } }),
}));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc: state.rpc }) }));
vi.mock("../../lib/online", () => ({
  useOnline: () => state.online,
  requireOnline: () => {
    if (!state.online) throw Error("offline");
  },
}));
const clients: QueryClient[] = [];
afterEach(async () => {
  cleanup();
  clients.splice(0).forEach((c) => c.clear());
  vi.clearAllMocks();
  state.online = true;
  await i18n.changeLanguage("de");
});
const initial = [
  {
    id: "offer",
    title: "Fictional open course",
    status: "draft",
    version: 2,
    capacity: 3,
    confirmed_count: 0,
    can_transition: true,
  },
  {
    id: "accepted",
    title: "Fictional accepted course",
    status: "published",
    version: 4,
    capacity: 3,
    confirmed_count: 1,
    can_transition: false,
  },
];

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(
  write: (
    args: Record<string, unknown>,
  ) => Promise<{ data: unknown; error: unknown }> = async () => ({
    data: "offer",
    error: null,
  }),
  seed = initial,
) {
  let offers = structuredClone(seed);
  state.rpc.mockImplementation(
    (name: string, args: Record<string, unknown>) => {
      const response =
        name === "job_board"
          ? Promise.resolve({ data: structuredClone(offers), error: null })
          : write(args).then((r) => {
              if (!r.error)
                offers = offers.map((o) =>
                  o.id === args.p_job_id
                    ? {
                        ...o,
                        status: String(args.p_action),
                        version: o.version + 1,
                      }
                    : o,
                );
              return r;
            });
      return Object.assign(response, { abortSignal: () => response });
    },
  );
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false, staleTime: Infinity },
      mutations: { retry: false },
    },
  });
  clients.push(client);
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter>
        <OfferBoard />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return client;
}

it("settles a publication while another offer view is refreshing", async () => {
  const client = setup();
  // A warm catalogue must stop advertising the draft as soon as the
  // publication is confirmed, even if a different job query is still loading.
  const catalogue = ["operations", "runs", "actor", "assignments"];
  const forecast = [
    "finance-forecast",
    "actor",
    { from: "2040-01-01", until: "2041-01-01" },
    0,
    "confirmed",
  ];
  for (const projection of [catalogue, forecast])
    client.setQueryData(projection, initial);
  const key = ["jobs", "synthetic-other-offers"];
  client.setQueryData(key, initial);
  let release!: () => void;
  const observer = new QueryObserver(client, {
    queryKey: key,
    queryFn: () =>
      new Promise((resolve) => {
        release = () => resolve(initial);
      }),
  });
  const unsubscribe = observer.subscribe(() => {});
  const user = userEvent.setup();
  try {
    await user.selectOptions(
      await screen.findByRole("combobox", {
        name: "Status: Fictional open course",
      }),
      "published",
    );
    const dialog = screen.getByRole("dialog", {
      name: "Veröffentlichung prüfen",
    });
    await user.click(
      within(dialog).getByRole("button", { name: "Veröffentlichen" }),
    );
    const destination = within(
      screen.getByRole("region", { name: "Offen", hidden: true }),
    );
    await destination.findByRole("link", {
      name: "Fictional open course",
      hidden: true,
    });
    expect(observer.getCurrentResult().isFetching).toBe(true);
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    expect(observer.getCurrentResult().isFetching).toBe(true);
    for (const projection of [catalogue, forecast])
      expect(client.getQueryState(projection)?.isInvalidated).toBe(true);
  } finally {
    release?.();
    unsubscribe();
  }
});

it("renders one batch per column and finds offers across the loaded board", async () => {
  const seed = Array.from({ length: 60 }, (_, index) => ({
    ...initial[0],
    id: `draft-${index}`,
    title:
      index === 55
        ? "Fictional later search result"
        : `Fictional draft ${index}`,
  }));
  setup(undefined, seed);
  const user = userEvent.setup();
  const column = within(await screen.findByRole("region", { name: "Entwurf" }));
  const search = screen.getByRole("searchbox", {
    name: "Aufträge im Board suchen",
  });
  expect(column.getByRole("heading")).toHaveTextContent("Entwurf 60");
  expect(column.getAllByRole("link")).toHaveLength(24);
  state.online = false;
  await user.type(search, "draft");
  await user.click(column.getByRole("button", { name: "Weitere 24 anzeigen" }));
  expect(column.getAllByRole("link")).toHaveLength(48);
  expect(
    column.getByRole("link", { name: "Fictional draft 24" }),
  ).toHaveFocus();
  await user.clear(search);
  await user.type(search, "later search");
  expect(column.getByRole("heading")).toHaveTextContent("Entwurf 1");
  expect(column.getAllByRole("link")).toHaveLength(1);
  expect(column.getByRole("link", { name: seed[55].title })).toBeVisible();
  expect(
    state.rpc.mock.calls.filter(([name]) => name === "job_board"),
  ).toHaveLength(1);
});

it.each([24, 40])(
  "keeps a moved offer visible after %i destination records and counts only hidden offers",
  async (length) => {
    const seed = Array.from({ length }, (_, index) => ({
      ...initial[0],
      id: `archived-${index}`,
      title: `Fictional archived offer ${index}`,
      status: "archived",
    }));
    setup(undefined, [...seed, initial[0]]);
    const select = await screen.findByRole("combobox", {
      name: "Status: Fictional open course",
    });
    await userEvent.selectOptions(select, "archived");
    const destination = within(
      screen.getByRole("region", { name: "Archiviert" }),
    );
    const moved = await destination.findByRole("combobox", {
      name: "Status: Fictional open course",
    });
    expect(moved).toHaveValue("archived");
    expect(destination.getAllByRole("link")).toHaveLength(25);
    await waitFor(() => expect(moved).toHaveFocus());
    if (length === 40) {
      await userEvent.click(
        destination.getByRole("button", { name: "Weitere 16 anzeigen" }),
      );
      expect(destination.getAllByRole("link")).toHaveLength(41);
    }
    expect(
      destination.queryByRole("button", { name: /Weitere/ }),
    ).not.toBeInTheDocument();
  },
);

it("uses a single batch and provides a server-confirmed status fallback without exposing acceptance transitions", async () => {
  let resolve!: (r: { data: unknown; error: unknown }) => void;
  setup(
    () =>
      new Promise((r) => {
        resolve = r;
      }),
  );
  const select = await screen.findByRole("combobox", {
    name: "Status: Fictional open course",
  });
  expect(
    within(select).queryByRole("option", { name: "Vergeben" }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("combobox", {
      name: "Status: Fictional accepted course",
    }),
  ).not.toBeInTheDocument();
  expect(
    screen.queryByRole("button", {
      name: "Fictional accepted course verschieben",
    }),
  ).not.toBeInTheDocument();
  select.focus();
  await userEvent.selectOptions(select, "published");
  const review = screen.getByRole("dialog", {
    name: "Veröffentlichung prüfen",
  });
  expect(within(review).getByText("Fictional open course")).toBeVisible();
  expect(select).toHaveValue("draft");
  expect(
    state.rpc.mock.calls.some(([name]) => name === "manage_job_offer"),
  ).toBe(false);
  await userEvent.keyboard("{Escape}");
  await waitFor(() => expect(select).toHaveFocus());
  await userEvent.selectOptions(select, "published");
  await userEvent.click(
    within(screen.getByRole("dialog")).getByRole("button", {
      name: "Veröffentlichen",
    }),
  );
  expect(select).toBeDisabled();
  expect(state.rpc.mock.calls.filter(([n]) => n === "job_board")).toHaveLength(
    1,
  );
  const [, args] = state.rpc.mock.calls.find(
    ([n]) => n === "manage_job_offer",
  )!;
  expect(args).toMatchObject({
    p_job_id: "offer",
    p_action: "published",
    p_expected_version: 2,
  });
  resolve({ data: "offer", error: null });
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Status: Fictional open course" }),
    ).toHaveValue("published"),
  );
  expect(state.rpc.mock.calls.filter(([n]) => n === "job_board")).toHaveLength(
    2,
  );
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Status: Fictional open course" }),
    ).toHaveFocus(),
  );
  expect(state.rpc.mock.calls.some(([n]) => n === "claim_job")).toBe(false);
});
it("retains the original state after a refused change and retries the identical idempotency key", async () => {
  let tries = 0;
  setup(async () =>
    ++tries === 1
      ? { data: null, error: { message: "lost response" } }
      : { data: "offer", error: null },
  );
  const select = await screen.findByRole("combobox", {
    name: "Status: Fictional open course",
  });
  await userEvent.selectOptions(select, "published");
  const confirm = within(screen.getByRole("dialog")).getByRole("button", {
    name: "Veröffentlichen",
  });
  await userEvent.click(confirm);
  await screen.findByText(
    /Die Änderung wurde verweigert|Die Änderung wurde abgelehnt/,
  );
  expect(select).toHaveValue("draft");
  await userEvent.click(confirm);
  await waitFor(() =>
    expect(
      screen.getByRole("combobox", { name: "Status: Fictional open course" }),
    ).toHaveValue("published"),
  );
  const writes = state.rpc.mock.calls.filter(([n]) => n === "manage_job_offer");
  expect(writes[0][1].p_request_id).toBe(writes[1][1].p_request_id);
});
it("disables online-only move controls and translates keyboard instructions", async () => {
  state.online = false;
  await i18n.changeLanguage("en");
  setup();
  expect(
    await screen.findByRole("combobox", {
      name: "Status: Fictional open course",
    }),
  ).toBeDisabled();
  expect(
    screen.getByRole("button", { name: "Move Fictional open course" }),
  ).toBeDisabled();
  expect(screen.getByRole("button", { name: "Refresh board" })).toBeDisabled();
  expect(
    await screen.findByText(/Press Space to pick up an offer/),
  ).toBeInTheDocument();
  expect(state.rpc.mock.calls.filter(([n]) => n !== "job_board")).toHaveLength(
    0,
  );
});
