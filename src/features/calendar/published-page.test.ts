// @vitest-environment node
import { createClient } from "@supabase/supabase-js";
import { QueryClient } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { globalEventsQuery } from "./publications-api";

const request = vi.fn();
const legacy = vi.fn();
const client = createClient("https://example.invalid", "fictional", {
  accessToken: async () => "fictional",
  global: { fetch: async (url) => request(new URL(String(url))) },
});
vi.mock("../../lib/supabase", () => ({
  db: () => ({ from: client.from.bind(client), rpc: legacy }),
}));
const from = "2060-03-01T00:00:00.000Z";
const to = "2060-04-10T00:00:00.000Z";
const at = "2060-01-01T08:30:00.123456+00:00";
function event(n: number) {
  return {
    id: `c8000000-0000-4000-8000-${String(n).padStart(12, "0")}`,
    updated_at: at,
    title: "Fictional lesson",
    description: "",
    link_url: "",
    starts_at: from,
    ends_at: to,
    time_zone: "UTC",
    published: true,
    archived_at: null,
    version: 1,
  };
}
function response(rows: unknown[], count?: number) {
  return new Response(JSON.stringify(rows), {
    headers:
      count === undefined
        ? {}
        : { "content-range": `0-${rows.length - 1}/${count}` },
  });
}
beforeEach(() => {
  request.mockReset();
  legacy.mockReset().mockReturnValue({
    abortSignal: async () => ({
      data: { items: [], has_more: false, next_cursor: null },
      error: null,
    }),
  });
});
it("pages past a low row cap with equal microsecond timestamps", async () => {
  request
    .mockResolvedValueOnce(response([event(3), event(2)], 3))
    .mockResolvedValueOnce(response([event(1)], 1));
  const result = await new QueryClient().fetchInfiniteQuery({
    ...globalEventsQuery("user", from, to),
    pages: 3,
    retry: false,
  });
  expect(result.pages.flatMap((p) => p.items.map((e) => e.id))).toEqual(
    [3, 2, 1].map((n) => event(n).id),
  );
  expect(legacy).not.toHaveBeenCalled();
  expect(request).toHaveBeenCalledTimes(2);
  const url: URL = request.mock.calls[1][0];
  expect(url.pathname).toBe("/rest/v1/global_events");
  expect(Object.fromEntries(url.searchParams)).toMatchObject({
    published: "eq.true",
    archived_at: "is.null",
    order: "updated_at.desc,id.desc",
    limit: "50",
    starts_at: `lt.${to}`,
    ends_at: `gt.${from}`,
    or: `(updated_at.lt.${at},and(updated_at.eq.${at},id.lt.${event(2).id}))`,
  });
});
it.each([{ published: false }, { archived_at: from }])(
  "rejects unpublished data even for a manager",
  async (change) => {
    request.mockResolvedValueOnce(response([{ ...event(1), ...change }], 1));
    await expect(
      new QueryClient().fetchInfiniteQuery({
        ...globalEventsQuery("user", from, to),
        retry: false,
      }),
    ).rejects.toThrow();
    expect(legacy).not.toHaveBeenCalled();
  },
);
it("never retries a denial via the legacy reader", async () => {
  request.mockResolvedValueOnce(
    new Response(JSON.stringify({ code: "42501", message: "denied" }), {
      status: 403,
    }),
  );
  await expect(
    new QueryClient().fetchInfiniteQuery(globalEventsQuery("user", from, to)),
  ).rejects.toMatchObject({ code: "42501" });
  expect(legacy).not.toHaveBeenCalled();
});
it("keeps the explicit scope checks for management, literal searches and invalid windows", async () => {
  for (const options of [
    globalEventsQuery("user", from, to, true),
    globalEventsQuery("user", from, to, false, "%_"),
    globalEventsQuery("user", to, from),
  ])
    await new QueryClient().fetchInfiniteQuery(options);
  expect(legacy).toHaveBeenCalledTimes(3);
  expect(request).not.toHaveBeenCalled();
});
it("falls back when the transport does not establish completeness", async () => {
  request.mockResolvedValueOnce(response([event(1)]));
  await new QueryClient().fetchInfiniteQuery(
    globalEventsQuery("user", from, to),
  );
  expect(legacy).toHaveBeenCalledTimes(1);
});
