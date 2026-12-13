// @vitest-environment node
/** Query adapter regressions for independent room access checks and canceled history reads. */
import { QueryClient } from "@tanstack/react-query";
import { afterEach, expect, test, vi } from "vitest";
import {
  chatKeys,
  chatMessagesQuery,
  chatRoomArchivesQuery,
  chatRoomPinsQuery,
  chatRoomsQuery,
  decorateChatRooms,
} from "./api";

const { rpc } = vi.hoisted(() => ({ rpc: vi.fn() }));
vi.mock("../../lib/supabase", () => ({ db: () => ({ rpc }) }));
const client = new QueryClient({
  defaultOptions: { queries: { retry: false } },
});
afterEach(() => {
  client.clear();
  vi.resetAllMocks();
});

test("room invalidations reuse personal preferences and omit a revoked room even if preferences fail", async () => {
  const actor = "actor";
  const room = { id: "room" };
  const remaining = { id: "remaining" };
  const rooms = chatRoomsQuery(actor);
  const pins = chatRoomPinsQuery(actor);
  const archives = chatRoomArchivesQuery(actor);
  let visible = [room, remaining];
  rpc.mockImplementation(async (name: string) => ({
    data:
      name === "chat_rooms_with_manual_unread"
        ? visible
        : name === "chat_pinned_rooms"
          ? ["room"]
          : ["remaining"],
    error: null,
  }));
  const initialRooms = await client.fetchQuery(rooms);
  const initialPins = await client.fetchQuery(pins);
  const initialArchives = await client.fetchQuery(archives);
  expect(
    decorateChatRooms(initialRooms, initialPins, initialArchives),
  ).toMatchObject([
    { id: "room", pinned: true, pinOrder: 0, personal_archived: false },
    { id: "remaining", pinned: false, personal_archived: true },
  ]);

  // A published directory update must not request either personal projection.
  visible = [remaining];
  await client.invalidateQueries({ queryKey: chatKeys.rooms(actor) });
  expect(await client.fetchQuery(pins)).toBe(initialPins);
  expect(await client.fetchQuery(archives)).toBe(initialArchives);
  const afterRevocation = await client.fetchQuery(rooms);
  expect(rpc.mock.calls.map(([name]) => name)).toEqual([
    "chat_rooms_with_manual_unread",
    "chat_pinned_rooms",
    "chat_personal_archives",
    "chat_rooms_with_manual_unread",
  ]);

  const error = { code: "503", message: "Preferences unavailable" };
  rpc.mockResolvedValue({ data: null, error });
  await client.invalidateQueries({ queryKey: chatKeys.roomPreferences(actor) });
  await expect(client.fetchQuery(pins)).rejects.toEqual(error);
  await expect(client.fetchQuery(archives)).rejects.toEqual(error);
  expect(
    decorateChatRooms(
      afterRevocation,
      client.getQueryData(pins.queryKey),
      client.getQueryData(archives.queryKey),
    ),
  ).toMatchObject([{ id: "remaining", personal_archived: true }]);
});

test("canceling history aborts its only request and discards a late response", async () => {
  const query = chatMessagesQuery("actor", "room", "old search");
  let resolveResponse!: (value: { data: unknown; error: null }) => void;
  let recordSignal!: (signal: AbortSignal) => void;
  const response = new Promise<{ data: unknown; error: null }>((resolve) => {
    resolveResponse = resolve;
  });
  const activeRequest = new Promise<AbortSignal>((resolve) => {
    recordSignal = resolve;
  });
  rpc.mockImplementation(() => ({
    abortSignal(signal: AbortSignal) {
      recordSignal(signal);
      return response;
    },
  }));
  const canceled = expect(
    client.fetchInfiniteQuery(query),
  ).rejects.toHaveProperty("name", "Error");
  const signal = await activeRequest;
  await client.cancelQueries({ queryKey: query.queryKey });
  expect(signal.aborted).toBe(true);
  resolveResponse({ data: [{ id: "message" }], error: null });
  await canceled;
  await Promise.resolve();
  expect(client.getQueryData(query.queryKey)).toBeUndefined();
  expect(rpc).toHaveBeenCalledExactlyOnceWith("chat_history_page", {
    p_room_id: "room",
    p_before_at: null,
    p_before_id: null,
    p_search: "old search",
  });
});
