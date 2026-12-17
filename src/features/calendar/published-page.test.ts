// @vitest-environment node
import { QueryClient } from "@tanstack/react-query";
import { beforeEach, expect, it, vi } from "vitest";
import { ZodError } from "zod";
import { isTemporaryReadError } from "../../lib/paged-read";
import { globalEventsQuery } from "./publications-api";

const from = vi.fn();
const rpc = vi.fn();
vi.mock("../../lib/supabase", () => ({
  db: () => ({ from, rpc }),
}));
const fromInstant = "2060-03-01T00:00:00.000Z";
const toInstant = "2060-04-10T00:00:00.000Z";
const at = "2060-01-01T08:30:00.123456+00:00";
function event(n: number) {
  return {
    id: `c8000000-0000-4000-8000-${String(n).padStart(12, "0")}`,
    updated_at: at,
    title: "Fictional lesson",
    description: "",
    link_url: "",
    starts_at: fromInstant,
    ends_at: toInstant,
    time_zone: "UTC",
    published: true,
    archived_at: null,
    version: 1,
  };
}
function reply(
  data: unknown,
  error: unknown = null,
  status = error ? 400 : 200,
) {
  return {
    abortSignal: async () => ({ data, error, status }),
  };
}
beforeEach(() => {
  from.mockReset();
  rpc
    .mockReset()
    .mockImplementation(() =>
      reply({ items: [], has_more: false, next_cursor: null }),
    );
});
it("pages past a low row cap with equal microsecond timestamps", async () => {
  rpc
    .mockReturnValueOnce(
      reply({
        items: [event(3), event(2)],
        has_more: true,
        next_cursor: { at, id: event(2).id },
      }),
    )
    .mockReturnValueOnce(
      reply({ items: [event(1)], has_more: false, next_cursor: null }),
    );
  const result = await new QueryClient().fetchInfiniteQuery({
    ...globalEventsQuery("user", fromInstant, toInstant),
    pages: 3,
    retry: false,
  });
  expect(result.pages.flatMap((p) => p.items.map((e) => e.id))).toEqual(
    [3, 2, 1].map((n) => event(n).id),
  );
  expect(from).not.toHaveBeenCalled();
  expect(rpc).toHaveBeenCalledTimes(2);
  expect(rpc).toHaveBeenNthCalledWith(1, "global_calendar_events", {
    p_from: fromInstant,
    p_to: toInstant,
    p_manage: false,
    p_search: "",
    p_before_at: null,
    p_before_id: null,
    p_limit: 50,
  });
  expect(rpc).toHaveBeenNthCalledWith(2, "global_calendar_events", {
    p_from: fromInstant,
    p_to: toInstant,
    p_manage: false,
    p_search: "",
    p_before_at: at,
    p_before_id: event(2).id,
    p_limit: 50,
  });
});
it.each([
  { items: [], has_more: true, next_cursor: null },
  {
    items: [{ ...event(1), link_url: "javascript:alert(1)" }],
    has_more: false,
    next_cursor: null,
  },
])("rejects invalid page contracts without retrying", async (payload) => {
  rpc.mockReturnValueOnce(reply(payload));
  await expect(
    new QueryClient().fetchInfiniteQuery(
      globalEventsQuery("user", fromInstant, toInstant),
    ),
  ).rejects.toBeInstanceOf(ZodError);
  expect(rpc).toHaveBeenCalledTimes(1);
  expect(from).not.toHaveBeenCalled();
});
it("never retries a permission denial", async () => {
  rpc.mockReturnValueOnce(
    reply(null, { code: "42501", message: "denied" }, 403),
  );
  await expect(
    new QueryClient().fetchInfiniteQuery(
      globalEventsQuery("user", fromInstant, toInstant),
    ),
  ).rejects.toMatchObject({ code: "42501" });
  expect(rpc).toHaveBeenCalledTimes(1);
  expect(from).not.toHaveBeenCalled();
});
it("forwards management, literal searches and window parameters to the RPC", async () => {
  for (const options of [
    globalEventsQuery("user", fromInstant, toInstant, true),
    globalEventsQuery("user", fromInstant, toInstant, false, "%_"),
    globalEventsQuery("user", toInstant, fromInstant),
  ])
    await new QueryClient().fetchInfiniteQuery(options);
  expect(rpc).toHaveBeenNthCalledWith(1, "global_calendar_events", {
    p_from: fromInstant,
    p_to: toInstant,
    p_manage: true,
    p_search: "",
    p_before_at: null,
    p_before_id: null,
    p_limit: 50,
  });
  expect(rpc).toHaveBeenNthCalledWith(2, "global_calendar_events", {
    p_from: fromInstant,
    p_to: toInstant,
    p_manage: false,
    p_search: "%_",
    p_before_at: null,
    p_before_id: null,
    p_limit: 50,
  });
  expect(rpc).toHaveBeenNthCalledWith(3, "global_calendar_events", {
    p_from: toInstant,
    p_to: fromInstant,
    p_manage: false,
    p_search: "",
    p_before_at: null,
    p_before_id: null,
    p_limit: 50,
  });
  expect(from).not.toHaveBeenCalled();
});
it("classifies temporary transport failures as recoverable and retries once", async () => {
  rpc.mockReturnValue(reply(null, { message: "bad gateway" }, 503));
  let caught: unknown;
  try {
    await new QueryClient().fetchInfiniteQuery(
      globalEventsQuery("user", fromInstant, toInstant),
    );
  } catch (error) {
    caught = error;
  }
  expect(isTemporaryReadError(caught)).toBe(true);
  expect(rpc).toHaveBeenCalledTimes(2);
  expect(from).not.toHaveBeenCalled();
});
