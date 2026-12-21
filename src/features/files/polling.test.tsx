/**
 * Regressions for bounded fast scan polling and slow revalidation of settled metadata. Timer/SDK
 * fixtures do not replace actual scanning/Storage acceptance.
 */
import { afterEach, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
} from "@testing-library/react";
import {
  QueryClient,
  QueryClientProvider,
  useQuery,
} from "@tanstack/react-query";
import { DocumentAttachment } from "./document-attachment";
import { documentsQuery } from "./api";

const state = vi.hoisted(() => ({
  actor: "actor-a",
  status: "clean",
  name: "Fictional lesson A.pdf",
  error: null as null | { code: string },
  read: vi.fn(),
  saveDownload: vi.fn().mockResolvedValue(undefined),
  hold: false,
  signals: [] as AbortSignal[],
  pages: null as null | unknown[][],
  pageFilter: vi.fn(),
  select: vi.fn(),
}));
vi.mock("./api", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./api")>()),
  saveDownload: state.saveDownload,
}));
vi.mock("../auth/auth-context", () => ({
  useAuth: () => ({ session: { user: { id: state.actor } } }),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (name: string, args: Record<string, unknown>) => {
      if (name !== "document_index") throw new Error(`Unexpected RPC ${name}`);
      const single = args.p_lookup === "documents";
      const result = {
        setHeader() {
          return this;
        },
        abortSignal(signal: AbortSignal) {
          state.signals.push(signal);
          return this;
        },
        then(
          onFulfilled?: (value: unknown) => unknown,
          onRejected?: (reason: unknown) => unknown,
        ) {
          if (single) {
            state.read("attachment");
          } else {
            state.read("list");
            if (args.before_at || args.before_id) {
              state.pageFilter({
                before_at: args.before_at,
                before_id: args.before_id,
              });
            }
          }
          state.select(args);
          const file = {
            id: "file",
            original_name: state.name,
            status: state.status,
            current_version_id: "reviewed-version",
            deleted_at: null,
          };
          const payload = state.hold
            ? new Promise<never>(() => undefined)
            : Promise.resolve({
                data: state.error
                  ? null
                  : single
                    ? [file]
                    : (state.pages?.shift() ?? [file]),
                error: state.error,
              });
          return payload.then(onFulfilled, onRejected);
        },
      };
      return result;
    },
  }),
}));
const clients: QueryClient[] = [];
afterEach(() => {
  cleanup();
  clients.splice(0).forEach((client) => client.clear());
  vi.useRealTimers();
  vi.clearAllMocks();
  state.actor = "actor-a";
  state.status = "clean";
  state.name = "Fictional lesson A.pdf";
  state.error = null;
  state.signals = [];
  state.hold = false;
  state.pages = null;
});

/** Observe the real file-list query so its polling interval is measurable independently of attachment UI. */
function List() {
  const files = useQuery(documentsQuery(state.actor));
  return <p>{files.data?.length ?? 0} files</p>;
}

/** Render the subject with local provider/router fixtures and an isolated QueryClient. */
function setup(list = false) {
  vi.useFakeTimers();
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  clients.push(client);
  const element = () => (
    <QueryClientProvider client={client}>
      {list && <List />}
      <DocumentAttachment documentId="file" />
      <DocumentAttachment documentId="file" />
    </QueryClientProvider>
  );
  const view = render(element());
  return { client, view, element };
}

/** Advance the controlled clock inside act so timer-driven React updates settle before assertions. */
async function advance(ms = 1) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

it("announces an initial metadata request as loading rather than a failed attachment", async () => {
  state.hold = true;
  setup();
  await advance();
  expect(screen.getAllByRole("status")).toHaveLength(2);
  expect(screen.queryAllByRole("button")).toHaveLength(0);
});
it("shares duplicate attachment metadata and avoids repeated settled-file loads during idle time", async () => {
  setup(true);
  await advance();
  expect(state.read.mock.calls.map(([kind]) => kind).sort()).toEqual([
    "attachment",
    "list",
  ]);
  expect(state.select).toHaveBeenCalledTimes(2);
  expect(state.select).toHaveBeenCalledWith({
    p_lookup: "documents",
    ids: ["file"],
  });
  expect(state.select).toHaveBeenCalledWith({
    p_lookup: "page",
    owner: undefined,
    kind: undefined,
    job: undefined,
    before_at: undefined,
    before_id: undefined,
  });
  await advance(20000);
  expect(state.read).toHaveBeenCalledTimes(2);
  await advance(40000);
  expect(state.read).toHaveBeenCalledTimes(4);
});
it("seeks older scoped files past a full REST page without truncating timestamp ties", async () => {
  const instant = "2026-03-01T10:00:00.321456+00:00";
  const certificate = {
    owner_id: "owner",
    kind: "certificate",
    scope: "personal",
    deleted_at: null,
  };
  const first = Array.from({ length: 250 }, (_, index) => ({
    ...certificate,
    id: `00000000-0000-4000-8000-${String(251 - index).padStart(12, "0")}`,
    created_at: instant,
  }));
  const older = {
    ...certificate,
    id: "00000000-0000-4000-8000-000000000001",
    created_at: instant,
  };
  state.pages = [first, [older]];
  const client = new QueryClient();
  clients.push(client);
  expect(
    await client.fetchQuery(documentsQuery("actor-a", "owner", "certificate")),
  ).toEqual([...first, older]);
  expect(state.pageFilter).toHaveBeenCalledExactlyOnceWith({
    before_at: instant,
    before_id: first.at(-1)?.id,
  });
  expect(state.signals).toHaveLength(2);
});
it("rejects a repeated page before polling or retry can request it again", async () => {
  const rows = Array.from({ length: 250 }, (_, i) => ({
    id: String(250 - i),
    created_at: "2026-03-01T10:00:00Z",
    deleted_at: null,
  }));
  state.pages = [rows, rows];
  const client = new QueryClient();
  clients.push(client);
  await expect(client.fetchQuery(documentsQuery("actor-a"))).rejects.toThrow(
    "document_cursor_did_not_advance",
  );
  expect(state.read).toHaveBeenCalledTimes(2);
});
it("keeps microsecond order when an older page ends on a higher ID", async () => {
  const rows = Array.from({ length: 250 }, (_, i) => ({
    id: String(250 - i),
    created_at: "2026-03-01T10:00:00.321456Z",
    deleted_at: null,
  }));
  const older = {
    id: "z",
    created_at: "2026-03-01T11:00:00.321455+01:00",
    deleted_at: null,
  };
  state.pages = [rows, [older]];
  const client = new QueryClient();
  clients.push(client);
  expect((await client.fetchQuery(documentsQuery("actor-a"))).at(-1)).toEqual(
    older,
  );
});
it("follows an active scan promptly then returns to bounded settled refresh", async () => {
  state.status = "scanning";
  setup();
  await advance();
  expect(state.read).toHaveBeenCalledTimes(1);
  state.status = "clean";
  await advance(3000);
  expect(state.read).toHaveBeenCalledTimes(2);
  expect(
    screen.getAllByRole("button", { name: /Fictional lesson A/ })[0],
  ).toBeEnabled();
  await advance(30000);
  expect(state.read).toHaveBeenCalledTimes(2);
});
it("backs off a stuck scan instead of polling rapidly for the entire session", async () => {
  state.status = "scanning";
  setup();
  await advance();
  await advance(125000);
  const calls = state.read.mock.calls.length;
  await advance(30000);
  expect(state.read).toHaveBeenCalledTimes(calls);
  await advance(30000);
  expect(state.read).toHaveBeenCalledTimes(calls + 1);
});
it("hides revoked metadata and stops recurring forbidden requests until explicit revalidation", async () => {
  const { client } = setup();
  await advance();
  expect(screen.getAllByText(state.name)).toHaveLength(2);
  state.error = { code: "42501" };
  await act(async () => {
    await client.invalidateQueries();
  });
  await advance();
  expect(screen.queryAllByText(state.name)).toHaveLength(0);
  const calls = state.read.mock.calls.length;
  await advance(20000);
  expect(state.read).toHaveBeenCalledTimes(calls);
});
it("keeps attachment metadata keyed to the authenticated actor", async () => {
  const { view, element } = setup();
  await advance();
  state.actor = "actor-b";
  state.name = "Fictional lesson B.pdf";
  view.rerender(element());
  await advance();
  expect(screen.queryAllByText("Fictional lesson A.pdf")).toHaveLength(0);
  expect(screen.getAllByText(state.name)).toHaveLength(2);
  expect(state.read).toHaveBeenCalledTimes(2);
});
it("passes cancellation to metadata requests so discarded observers can abort transport", async () => {
  state.hold = true;
  const { view } = setup();
  await advance();
  expect(state.signals).toHaveLength(1);
  expect(state.signals[0].aborted).toBe(false);
  view.unmount();
  expect(state.signals[0].aborted).toBe(true);
});
it("downloads the exact metadata version so concurrent replacements cannot mismatch its filename", async () => {
  setup();
  await advance();
  fireEvent.click(
    screen.getAllByRole("button", { name: /Fictional lesson A/ })[0],
  );
  await advance();
  expect(state.saveDownload).toHaveBeenCalledWith(
    "file",
    state.name,
    "reviewed-version",
  );
});
