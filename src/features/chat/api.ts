/**
 * Actor-scoped query keys and authorized chat projections. History uses timestamp/ID cursors;
 * Realtime supplements revalidation and never replaces RPC access checks.
 */
import {
  type InfiniteData,
  infiniteQueryOptions,
  type QueryClient,
  queryOptions,
} from "@tanstack/react-query";
import { z } from "zod";
import { readFailure } from "../../lib/database-errors";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import { matchesNativeSession } from "../auth/session-cache-boundary";
import type {
  ChatContact,
  ChatMember,
  ChatMessage,
  ChatRoom,
  MessageCursor,
} from "./types";

/** Shared cache prefixes for targeted revalidation and immediate removal of a revoked room. */
export const chatKeys = {
  rooms: (actor: string) => ["chat-rooms", actor] as const,
  roomPreferences: (actor: string) => ["chat-room-preferences", actor] as const,
  draft: (actor: string, room: string) => ["chat-draft", actor, room] as const,
  contacts: (actor: string) => ["chat-contacts", actor] as const,
  members: (actor: string, room: string) =>
    ["chat-members", actor, room] as const,
  messages: (actor: string, room: string) =>
    ["chat-messages", actor, room] as const,
};
async function readChatRooms() {
  const { data, error, status } = await db().rpc(
    "chat_rooms_with_manual_unread",
  );
  if (error && (status === 401 || status === 403))
    throw Object.assign(new Error("Chat access denied"), {
      code: error.code,
      status,
    });
  if (error) throwPagedReadError(error, status);
  return (data ?? []) as ChatRoom[];
}

/** Observe each personal projection independently of the room catalogue and other preferences. */
export const chatRoomPinsQuery = (actor: string) =>
  queryOptions({
    queryKey: [...chatKeys.roomPreferences(actor), "pins"],
    refetchInterval: 30000,
    staleTime: 30000,
    queryFn: async () => {
      const { data, error } = await db().rpc("chat_pinned_rooms");
      if (error) throw error;
      return (data ?? []) as string[];
    },
  });

export const chatRoomArchivesQuery = (actor: string) =>
  queryOptions({
    queryKey: [...chatKeys.roomPreferences(actor), "archives"],
    refetchInterval: 30000,
    staleTime: 30000,
    queryFn: async () => {
      const { data, error } = await db().rpc("chat_personal_archives");
      if (error) throw error;
      return (data ?? []) as string[];
    },
  });

const roomFreshnessMs = 1000;

/** Poll the authoritative room list even when personal preferences are delayed or fail. */
export const chatRoomsQuery = (actor: string, realtimeConnected = false) =>
  queryOptions({
    queryKey: chatKeys.rooms(actor),
    queryFn: readChatRooms,
    refetchInterval: ({ state }) => {
      if (!state.error) return realtimeConnected ? fullHistoryRecheckMs : 3000;
      const failure = readFailure(state.error);
      if (failure?.key === "readForbidden" || failure?.key === "readSession")
        return false;
      return 30000;
    },
    staleTime: roomFreshnessMs,
  });

/** Apply preferences only to rooms the current directory response still authorizes. */
export function decorateChatRooms(
  rooms: ChatRoom[],
  pins: readonly string[] | undefined,
  archives: readonly string[] | undefined,
) {
  if (!pins && !archives) return rooms;
  const pinOrder = new Map((pins ?? []).map((id, index) => [id, index]));
  const archived = new Set(archives);
  return rooms.map((room) => ({
    ...room,
    personal_archived: archived.has(room.id),
    pinned: pinOrder.has(room.id),
    pinOrder: pinOrder.get(room.id) ?? -1,
  }));
}

const chatFacet = z.object({
  room_id: z.uuid(),
  category: z.enum(["company", "staff", "course", "lecturer"]),
  facet_key: z.string().min(1),
  label: z.string().min(1),
});
export type ChatDirectoryFacet = z.infer<typeof chatFacet>;

export const chatDirectoryFiltersQuery = (
  actor: string,
  realtimeConnected = false,
) =>
  queryOptions({
    queryKey: ["chat-directory-filters", actor],
    queryFn: async () => {
      const { data, error } = await db().rpc("chat_directory_filters");
      if (error) throw error;
      return z.array(chatFacet).parse(data);
    },
    staleTime: 3000,
    refetchInterval: realtimeConnected ? fullHistoryRecheckMs : 5000,
    retry: false,
  });

/** Read the chat_contacts server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const chatContactsQuery = (actor: string) =>
  queryOptions({
    queryKey: chatKeys.contacts(actor),
    queryFn: async () => {
      const { data, error } = await db().rpc("chat_contacts");
      if (error) throw error;
      return (data ?? []) as ChatContact[];
    },
  });
/** Read the chat_room_members server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const chatMembersQuery = (
  actor: string,
  room: string,
  realtimeConnected = false,
) =>
  queryOptions({
    queryKey: chatKeys.members(actor, room),
    queryFn: async () => {
      const { data, error } = await db().rpc("chat_room_members", {
        p_room_id: room,
      });
      if (error) throw error;
      return (data ?? []) as ChatMember[];
    },
    refetchInterval: realtimeConnected ? fullHistoryRecheckMs : 5000,
  });
/** Keep the browser cursor and Realtime burst bound aligned with the SQL page. */
export const chatHistoryPageSize = 40;
const fullHistoryRecheckMs = 30_000;

/** Read one ordered page and its current reply previews in the same server snapshot. */
async function readChatPage(
  room: string,
  search: string,
  cursor: MessageCursor | null,
  signal: AbortSignal,
  accessToken?: string,
) {
  const request = db().rpc("chat_history_page", {
    p_room_id: room,
    p_before_at: cursor?.at ?? null,
    p_before_id: cursor?.id ?? null,
    p_search: search,
  });
  const scoped = accessToken
    ? request.setHeader("Authorization", `Bearer ${accessToken}`)
    : request;
  const { data, error, status } = await scoped.abortSignal(signal);
  signal.throwIfAborted();
  if (error) throwPagedReadError(error, status);
  if (!Array.isArray(data)) throw new Error("Invalid chat history page");
  return data as ChatMessage[];
}

/** Read the authorized transcript using exact timestamp and ID cursors. */
export const chatMessagesQuery = (
  actor: string,
  room: string,
  search: string,
  realtimeConnected = false,
) =>
  infiniteQueryOptions({
    queryKey: [...chatKeys.messages(actor, room), search],
    initialPageParam: null as MessageCursor | null,
    queryFn: ({ pageParam, signal }) =>
      readChatPage(room, search, pageParam, signal),
    getNextPageParam: (page): MessageCursor | undefined => {
      const last = page[page.length - 1];
      return page.length === chatHistoryPageSize && last
        ? { at: last.created_at, id: last.id }
        : undefined;
    },
    staleTime: 1000,
    // Preserve periodic revalidation of all loaded history and membership.
    refetchInterval: (query) =>
      realtimeConnected
        ? fullHistoryRecheckMs
        : Math.min(
            fullHistoryRecheckMs,
            10_000 * (query.state.data?.pages.length || 1),
          ),
  });

/** Read a bounded historical context from the current room without paging the transcript. */
export const chatHistoryContextQuery = (
  actor: string,
  room: string,
  messageId: string,
  realtimeConnected = false,
) =>
  queryOptions({
    queryKey: [...chatKeys.messages(actor, room), "context", messageId],
    gcTime: 0,
    staleTime: 0,
    refetchOnMount: "always",
    refetchInterval: realtimeConnected ? fullHistoryRecheckMs : 10000,
    queryFn: async ({ signal }) => {
      const { data, error, status } = await db()
        .rpc("chat_history_context", {
          p_room_id: room,
          p_message_id: messageId,
        })
        .abortSignal(signal);
      signal.throwIfAborted();
      if (error) throwPagedReadError(error, status);
      if (data === null) return null;
      if (!Array.isArray(data) || data[0]?.id !== messageId)
        throw new Error("Invalid chat history context");
      return data as ChatMessage[];
    },
  });

/** Refresh a contiguous prefix after new inserts without shifting the older page cursors. */
export async function refreshChatHistoryHead(
  client: QueryClient,
  actor: string,
  room: string,
  insertedIds: ReadonlySet<string>,
  signal: AbortSignal,
) {
  const queryKey = [...chatKeys.messages(actor, room), ""];
  const query = client.getQueryCache().find<InfiniteData<ChatMessage[]>>({
    queryKey,
    exact: true,
    type: "active",
  });
  const snapshot = query?.state;
  const pages = snapshot?.data?.pages;
  if (
    !query ||
    !snapshot?.data ||
    !pages ||
    pages.length < 2 ||
    snapshot.status !== "success" ||
    snapshot.fetchStatus !== "idle" ||
    snapshot.isInvalidated ||
    Date.now() - snapshot.dataUpdatedAt >= fullHistoryRecheckMs
  )
    return false;

  const auth = db().auth;
  const before = await auth.getSession();
  const session = before.data.session;
  signal.throwIfAborted();
  // Let the identity boundary take over instead of sending a fallback read for
  // a room owned by a different native session.
  if (before.error || !session || session.user.id !== actor) return true;
  const recent = await readChatPage(
    room,
    "",
    null,
    signal,
    session.access_token,
  );
  const current = await auth.getSession();
  signal.throwIfAborted();
  if (current.error || !matchesNativeSession(session, current.data.session))
    return true;
  if (
    !query.isActive() ||
    query.state !== snapshot ||
    client.getQueryCache().find({ queryKey, exact: true }) !== query
  )
    return false;

  const oldest = recent.at(-1);
  const first = pages[0];
  const anchor = oldest
    ? first.findIndex(
        (item) =>
          item.id === oldest.id && item.created_at === oldest.created_at,
      )
    : -1;
  const remainder = first.slice(anchor + 1);
  const recentIds = new Set(recent.map(({ id }) => id));
  // A full refresh handles bursts with no overlap, an insert outside the
  // leading page, or a gap that cannot be reconciled with the old page boundary.
  if (
    recent.length !== chatHistoryPageSize ||
    anchor < 0 ||
    recent.length + remainder.length > chatHistoryPageSize * 2 ||
    remainder.some(({ id }) => recentIds.has(id)) ||
    [...insertedIds].some((id) => !recentIds.has(id))
  )
    return false;

  client.setQueryData(
    queryKey,
    {
      ...snapshot.data,
      pages: [[...recent, ...remainder], ...pages.slice(1)],
    },
    // The full-history deadline must not advance when the oldest pages were not read.
    { updatedAt: snapshot.dataUpdatedAt },
  );
  return true;
}
