/**
 * Validated inbox DTOs, stable cursors and versioned personal preferences. Destinations must be
 * safe internal paths; only confirmed RPCs change read state or refresh reminders.
 */
import { mergeCursorItems } from "../../lib/cursor-rows";
import {
  infiniteQueryOptions,
  queryOptions,
  type InfiniteData,
} from "@tanstack/react-query";
import { z } from "zod";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";

import {
  inboxPageSchema,
  inboxWindowSchema,
  notificationInboxPageSize,
  notificationInboxWindowPages,
  notificationPreferencesSchema,
  type InboxPage,
  type NotificationPreferences,
} from "./schema";
export {
  notificationPreferencesSchema,
  type InboxPage,
  type NotificationItem,
  type NotificationPreferences,
} from "./schema";

/** Stable timestamp/ID continuation for an inbox page. */
interface Cursor {
  at: string;
  id: string;
}

/** Deduplicate inbox rows by ID while retaining the order from newer loaded pages. */
export function mergeNotificationPages(pages: InboxPage[] | undefined) {
  // Newer pages come first. For overlapping IDs, keep their first occurrence
  // instead of overwriting it with an older read state.
  return mergeCursorItems(pages);
}

/** Shared actor keys connect preview/inbox views with targeted read-state revalidation. */
export const notificationKeys = {
  all: (actor: string) => ["notifications", actor] as const,
  preferences: (actor: string) => ["notification-preferences", actor] as const,
};
/** Read the notification_inbox server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const notificationPreviewQuery = (actor: string, unreadOnly = false) =>
  queryOptions({
    queryKey: unreadOnly
      ? ([...notificationKeys.all(actor), "preview", "unread"] as const)
      : ([...notificationKeys.all(actor), "preview"] as const),
    queryFn: async ({ signal }) => {
      const { data, error } = await db()
        .rpc("notification_inbox", {
          p_limit: 8,
          ...(unreadOnly ? { p_unread_only: true } : {}),
        })
        .abortSignal(signal);
      if (error) throw error;
      return inboxPageSchema.parse(data);
    },
    staleTime: 15000,
    refetchInterval: 30000,
  });
/** Use the identical read filter and cursor for individual and grouped reads. */
async function readInboxPage(
  unreadOnly: boolean,
  cursor: Cursor | null,
  signal: AbortSignal,
  windowPages?: number,
) {
  const { data, error, status } = await db()
    .rpc("notification_inbox", {
      p_unread_only: unreadOnly,
      p_before_at: cursor?.at ?? null,
      p_before_id: cursor?.id ?? null,
      ...(windowPages
        ? { p_window_pages: windowPages }
        : { p_limit: notificationInboxPageSize }),
    })
    .abortSignal(signal);
  if (error) throwPagedReadError(error, status);
  return (windowPages ? inboxWindowSchema : inboxPageSchema).parse(data);
}

/** Revalidate all loaded history while keeping each load-more request bounded. */
export function notificationInboxQuery(actor: string, unreadOnly: boolean) {
  const queryKey = [
    ...notificationKeys.all(actor),
    "inbox",
    unreadOnly,
  ] as const;
  // TanStack uses one AbortSignal for an entire refetch, including every cursor
  // step. Keep only the authorised slices for that fetch under that signal.
  const windows = new WeakMap<
    AbortSignal,
    { remaining: number; pages: InboxPage[] }
  >();
  return infiniteQueryOptions({
    queryKey,
    initialPageParam: null as Cursor | null,
    queryFn: async ({ pageParam, signal, client }) => {
      signal.throwIfAborted();
      let window = windows.get(signal);
      if (!window && pageParam === null) {
        const cached =
          client.getQueryData<InfiniteData<InboxPage, Cursor | null>>(queryKey);
        const remaining = cached?.pages.length ?? 0;
        if (remaining > 1) {
          window = { remaining, pages: [] };
          windows.set(signal, window);
        }
      }
      if (!window) return readInboxPage(unreadOnly, pageParam, signal);

      if (!window.pages.length && window.remaining > 1) {
        const count = Math.min(window.remaining, notificationInboxWindowPages);
        let current: InboxPage;
        try {
          current = await readInboxPage(unreadOnly, pageParam, signal, count);
        } catch (error) {
          // A pre-upgrade backend can still authorise the same cursor one page at a time.
          // Permission failures and other errors must remain visible to the inbox.
          if (
            !error ||
            typeof error !== "object" ||
            !("code" in error) ||
            error.code !== "PGRST202"
          )
            throw error;
          windows.delete(signal);
          return readInboxPage(unreadOnly, pageParam, signal);
        }
        const size = notificationInboxPageSize;
        if (current.items.length > count * size)
          throw new Error("notification_inbox_window_invalid");
        for (let offset = 0; offset < current.items.length; offset += size) {
          window.pages.push({
            ...current,
            items: current.items.slice(offset, offset + size),
          });
        }
        // A short window ending on a full page already proves the next page is empty.
        if (
          current.items.length < count * size &&
          current.items.length % size === 0
        ) {
          window.pages.push({ ...current, items: [] });
        }
      }
      const page = window.pages.shift();
      if (!page) {
        windows.delete(signal);
        const lastPage = await readInboxPage(unreadOnly, pageParam, signal);
        signal.throwIfAborted();
        return lastPage;
      }
      signal.throwIfAborted();
      window.remaining--;
      if (
        window.remaining === 0 ||
        page.items.length < notificationInboxPageSize
      )
        windows.delete(signal);
      return page;
    },
    getNextPageParam: (page): Cursor | undefined => {
      const last = page.items.at(-1);
      return last && page.items.length === notificationInboxPageSize
        ? { at: last.created_at, id: last.id }
        : undefined;
    },
    // The inbox chooses its required refresh cadence. Opening further history is explicit.
    staleTime: 15000,
  });
}
/** Read the notification_preferences server projection, propagate RPC errors and scope cached data to the actor and requested resource. */
export const notificationPreferencesQuery = (actor: string) =>
  queryOptions({
    queryKey: notificationKeys.preferences(actor),
    queryFn: async ({ signal }) => {
      const { data, error, status } = await db()
        .rpc("notification_preferences")
        .abortSignal(signal);
      if (error) throwPagedReadError(error, status);
      return notificationPreferencesSchema.parse(data);
    },
    staleTime: 15000,
  });

/** Change selected IDs or the confirmed timestamp and validate the server's affected-row count. */
export async function markNotifications(
  ids: string[] | null,
  before: string | null,
  read: boolean,
) {
  const { data, error } = await db().rpc("mark_notifications", {
    p_ids: ids,
    p_all_before: before,
    p_read: read,
  });
  if (error) throw error;
  return z.number().int().nonnegative().parse(data);
}

/** Save personal categories against the expected version and validate the returned server version. */
export async function saveNotificationPreferences(
  values: NotificationPreferences,
) {
  // Version is a comparison token, not an arbitrarily writable preference field.
  // The server must reject a version changed by another operation in the meantime.
  const { version, ...preferences } = values;
  const { data, error } = await db().rpc("save_notification_preferences", {
    p_payload: preferences,
    p_expected_version: version,
  });
  if (error) throw error;
  return notificationPreferencesSchema.parse(data);
}

/** Request an explicit refresh of the actor's reminders; this call is not a background scheduler. */
export async function refreshNotifications() {
  const { data, error } = await db().rpc("refresh_my_notifications");
  if (error) throw error;
  return z.number().int().nonnegative().parse(data);
}
