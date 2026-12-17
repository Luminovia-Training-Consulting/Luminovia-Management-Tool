// @vitest-environment node
/** Exercise selected versions, batch bounds and recovery through the existing worker contract. */
import { QueryClient } from "@tanstack/react-query";
import type { Session } from "@supabase/supabase-js";
import { beforeEach, expect, it, vi } from "vitest";
import { deletionReceiptsQuery, type DeletionPreview } from "./api";
import {
  executeBulkDocumentDeletion,
  reviewBulkDocumentDeletions,
} from "./bulk-document-deletion-api";

const state = vi.hoisted(() => ({
  invoke: vi.fn(),
  metadata: vi.fn(),
  checked: vi.fn(),
  pinnedHeader: vi.fn(),
}));
vi.mock("../../lib/supabase", () => ({
  db: () => ({
    rpc: (route: string, args: { ids?: string[] }) => {
      const result =
        route === "document_index"
          ? state.metadata(args.ids ?? [])
          : Promise.resolve({ data: null, error: null });
      const request = {
        setHeader: (name: string, value: string) => {
          state.pinnedHeader(name, value);
          return request;
        },
        abortSignal: () => request,
        then: result.then.bind(result),
      };
      return request;
    },
  }),
}));
vi.mock("../accounts/api", () => ({ accountRequest: state.invoke }));
vi.mock("../auth/mutation-session", () => ({
  checkedMutationSession: state.checked,
}));
vi.mock("../../lib/online", () => ({ requireOnline: () => {} }));

const session = {
  user: { id: "actor" },
  access_token: "expected-token",
} as Session;
const document = (id: string) => ({
  id,
  original_name: `${id}.pdf`,
  current_version_id: `version-${id}`,
});
const plan = (id: string): DeletionPreview => ({
  id,
  plan_id: `plan-${id}`,
  label: `${id}.pdf`,
  kind: "document",
  can_confirm: true,
  counts: { documents: 1 },
  blockers: [],
  expires_at: "2099-01-01T00:00:00Z",
});
const receipt = (id: string, status: "pending" | "completed") => ({
  id,
  operation_id: `operation-${id}`,
  kind: "document",
  status,
});

beforeEach(() => {
  vi.resetAllMocks();
  state.metadata.mockImplementation((ids: string[]) =>
    Promise.resolve({ data: ids.map(document), error: null }),
  );
  state.checked.mockImplementation(async () => ({
    session,
    client: {
      from: () => {
        let selected: string[] = [];
        const request = {
          select: () => request,
          in: (_column: string, ids: string[]) => {
            selected = ids;
            return request;
          },
          setHeader: (name: string, value: string) => {
            state.pinnedHeader(name, value);
            return request;
          },
          abortSignal: () => state.metadata(selected),
        };
        return request;
      },
    },
  }));
});

it("reviews every selected file above a page with bounded chunks and pinned sessions", async () => {
  const targets = Array.from({ length: 53 }, (_, index) =>
    document(`file-${index}`),
  );
  let active = 0;
  let mostActive = 0;
  state.invoke.mockImplementation(async (_path, _method, { id }) => {
    mostActive = Math.max(mostActive, ++active);
    await Promise.resolve();
    active -= 1;
    return plan(id);
  });
  const signal = new AbortController().signal;
  const reviewed = await reviewBulkDocumentDeletions(targets, session, signal);
  expect(reviewed.map(({ plan }) => plan?.id)).toEqual(
    targets.map(({ id }) => id),
  );
  expect(state.metadata.mock.calls.map(([ids]) => ids.length)).toEqual([
    50, 3, 50, 3,
  ]);
  expect(mostActive).toBe(4);
  expect(state.invoke).toHaveBeenLastCalledWith(
    "deletions/preview",
    "POST",
    { kind: "document", id: "file-52" },
    signal,
    session,
  );
  expect(state.pinnedHeader).toHaveBeenCalledWith(
    "Authorization",
    "Bearer expected-token",
  );

  const client = new QueryClient();
  state.invoke
    .mockClear()
    .mockImplementation(async (_path, _method, body) =>
      receipt(body.plan_id.slice("plan-".length), "completed"),
    );
  await expect(
    executeBulkDocumentDeletion(
      client,
      session,
      reviewed.flatMap(({ plan }) => (plan ? [plan] : [])),
    ),
  ).resolves.toEqual({ completed: targets.map(({ id }) => id) });
  expect(state.invoke).toHaveBeenCalledTimes(targets.length);
  client.clear();
});

it("withholds a stale selection and a file changed while the preview was loading", async () => {
  const unchanged = document("unchanged");
  const before = document("before");
  const during = document("during");
  state.metadata
    .mockResolvedValueOnce({
      data: [
        unchanged,
        { ...before, current_version_id: "new-before" },
        during,
      ],
      error: null,
    })
    .mockResolvedValueOnce({
      data: [unchanged, { ...during, current_version_id: "new-during" }],
      error: null,
    });
  state.invoke.mockImplementation(async (_path, _method, { id }) => plan(id));
  const result = await reviewBulkDocumentDeletions(
    [unchanged, before, during],
    session,
    new AbortController().signal,
  );
  expect(result.map(({ plan }) => plan?.id)).toEqual([
    "unchanged",
    undefined,
    undefined,
  ]);
  expect(state.invoke.mock.calls.map(([, , { id }]) => id)).toEqual([
    "unchanged",
    "during",
  ]);
});

it("stops a file confirmation batch at a pending worker receipt", async () => {
  const client = new QueryClient();
  state.invoke
    .mockResolvedValueOnce(receipt("first", "completed"))
    .mockResolvedValueOnce(receipt("second", "pending"));
  const results = await executeBulkDocumentDeletion(
    client,
    session,
    ["first", "second", "third"].map(plan),
  );
  expect(results).toMatchObject({
    completed: ["first"],
    stopped: { id: "second", reason: "pending" },
  });
  expect(state.invoke).toHaveBeenCalledTimes(2);
  expect(state.invoke).toHaveBeenLastCalledWith(
    "deletions/confirm",
    "POST",
    {
      plan_id: "plan-second",
      request_id: expect.any(String),
      confirmation: "DELETE",
    },
    undefined,
    session,
  );
  expect(
    client.getQueryData(deletionReceiptsQuery(session.user.id).queryKey),
  ).toEqual([receipt("first", "completed"), receipt("second", "pending")]);
  client.clear();
});

it("revalidates the file list when the first worker fences a pending file", async () => {
  const client = new QueryClient();
  const files = ["documents", session.user.id];
  client.setQueryData(files, [document("pending")]);
  state.invoke.mockResolvedValueOnce(receipt("pending", "pending"));

  await expect(
    executeBulkDocumentDeletion(client, session, [plan("pending")]),
  ).resolves.toMatchObject({
    completed: [],
    stopped: { id: "pending", reason: "pending" },
  });
  await vi.waitFor(() =>
    expect(client.getQueryState(files)?.isInvalidated).toBe(true),
  );
  client.clear();
});
