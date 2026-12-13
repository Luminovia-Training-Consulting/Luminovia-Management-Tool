import { isDatabasePermissionDenied } from "../../lib/database-errors";
import { infiniteQueryOptions, type QueryClient } from "@tanstack/react-query";
import { z } from "zod";
import { throwPagedReadError } from "../../lib/paged-read";
import { db } from "../../lib/supabase";
import { requireOnline } from "../../lib/online";
import { validZone, resolveScheduleWindow } from "../../lib/dates";
import {
  globalEventSchema,
  globalEventsPageSchema,
  validEventLink,
  type GlobalEvent,
} from "./publications-schema";
export type { GlobalEvent } from "./publications-schema";

export const globalEventFormSchema = z.object({
  title: z.string().trim().min(1).max(200),
  description: z.string().max(8000),
  link_url: z.string().trim().refine(validEventLink),
  starts_at: z.string().min(1),
  ends_at: z.string().min(1),
  time_zone: z.string().refine(validZone),
});
export type GlobalEventForm = z.infer<typeof globalEventFormSchema>;

export function globalEventPayload(
  values: GlobalEventForm,
  previous?: GlobalEvent,
) {
  const parsed = globalEventFormSchema.parse(values);
  const window = resolveScheduleWindow(parsed, previous);
  if (!window) throw Error("invalid-time");
  return { ...parsed, ...window };
}

const pageSize = 50;
const timestamp = z.iso.datetime({ offset: true });
const pageCursor = z.object({ at: timestamp, id: z.uuid() });
const publishedRows = z
  .array(
    globalEventSchema.extend({
      published: z.literal(true),
      archived_at: z.null(),
    }),
  )
  .max(pageSize);

async function publishedPage(
  from: string,
  to: string,
  before: z.infer<typeof pageCursor> | null,
  signal: AbortSignal,
) {
  // Keep the 93-day range boundary. Only use the direct path for the
  // calendar's millisecond precision windows.
  const interval = Date.parse(to) - Date.parse(from);
  if (
    ![from, to].every(
      (value) =>
        timestamp.safeParse(value).success &&
        value === new Date(value).toISOString(),
    ) ||
    !(interval > 0 && interval <= 93 * 86400000)
  )
    return null;
  const query = db()
    .from("global_events")
    .select(
      "id,title,description,link_url,starts_at,ends_at,time_zone,published,archived_at,version,updated_at",
      { count: "exact" },
    )
    .eq("published", true)
    .is("archived_at", null)
    .lt("starts_at", to)
    .gt("ends_at", from)
    .order("updated_at", { ascending: false })
    .order("id", { ascending: false })
    .limit(pageSize);
  if (before) {
    // Validate both components before constructing a PostgREST expression.
    const { at, id } = pageCursor.parse(before);
    query.or(`updated_at.lt.${at},and(updated_at.eq.${at},id.lt.${id})`);
  }
  const { data, count, error, status } = await query.abortSignal(signal);
  if (error) throwPagedReadError(error, status);
  signal.throwIfAborted();
  const items = publishedRows.parse(data);
  // A low server row cap may return fewer than 50 records with more left.
  if (count === null || count < items.length || (!items.length && count > 0))
    return null;
  const last = items.at(-1);
  if (last && count > items.length)
    return {
      items,
      has_more: true as const,
      next_cursor: { at: last.updated_at, id: last.id },
    };
  return { items, has_more: false as const, next_cursor: null };
}

export const globalEventsQuery = (
  actor: string,
  from: string,
  to: string,
  manage = false,
  search = "",
) =>
  infiniteQueryOptions({
    queryKey: ["global-events", actor, from, to, manage, search],
    initialPageParam: null as { at: string; id: string } | null,
    queryFn: async ({ pageParam, signal }) => {
      if (!manage && search === "") {
        const page = await publishedPage(from, to, pageParam, signal);
        if (page) return page;
      }
      const { data, error, status } = await db()
        .rpc("global_calendar_events", {
          p_from: from,
          p_to: to,
          p_manage: manage,
          p_search: search,
          p_before_at: pageParam?.at ?? null,
          p_before_id: pageParam?.id ?? null,
          p_limit: pageSize,
        })
        .abortSignal(signal);
      if (error) throwPagedReadError(error, status);
      return globalEventsPageSchema.parse(data);
    },
    getNextPageParam: (p) =>
      p.has_more ? (p.next_cursor ?? undefined) : undefined,
    staleTime: 15000,
    retry: (attempt, error) =>
      !(error instanceof z.ZodError) &&
      !isDatabasePermissionDenied(error) &&
      attempt < 1,
  });

export async function manageGlobalEvent(
  id: string | null,
  action: "save" | "publish" | "unpublish" | "archive" | "recover",
  version: number,
  key: string,
  payload: Record<string, unknown> = {},
) {
  requireOnline();
  const { data, error } = await db().rpc("manage_global_event", {
    p_id: id,
    p_action: action,
    p_expected_version: version,
    p_request_id: key,
    p_payload: payload,
  });
  if (error) throw error;
  return globalEventSchema.parse(data);
}

export async function refreshGlobalEvents(client: QueryClient) {
  await client.invalidateQueries({ queryKey: ["global-events"] });
}
